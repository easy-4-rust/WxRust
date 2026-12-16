# 生产默认 Multipart 上传验收

2026-12-16。范围为 WxRust Common 的 MediaUploadRequestExecutor 和复用它的 CommonUploadRequestExecutor，使用 MiniApp 默认服务调用链验证。未调用真实微信。

## 默认行为

- 仍由 Reqwest 客户端发送。默认执行器和实验执行器共用 HC5 分段编码，边界为 `httpclient_boundary_` 加独立随机 UUID v4。长度按实际文件和编码后的字段计算，文件内容按最多 64 KiB 分块读取。未启用实验文件直读，默认文件入口仍会先加载文件。
- 文件名使用 HC5 格式的百分号编码及扩展参数，文本字段头使用 `text/plain; charset=UTF-8`。非 ASCII 字段名使用可逆的 `name*=utf-8''` 参数。保留中文键，避免不同键都变成问号。文件字节和文本值不参与头部编码。
- 既有客户端、请求拦截器、Token 刷新、业务错误处理及自定义上传覆写保持原调用路径。503 加微信错误码 40013 时默认仍上报 40013，实验入口优先报告 HTTP 状态。40001 时 Rust 会换 Token 和新边界重放，Java 文件流已经关闭的两个用例没有第二次 POST。
- 不手动设置客户端身份、连接或压缩协商头。使用原始 URL 或请求体进行签名的调用方应针对实际发送的内容签名。未改变其他业务模块自行构建的表单。

## 真实双运行时回环

[原始请求记录](captures.jsonc) 与 [10 个用例](fixtures.jsonl) 全部使用合成凭证。WxJava 4.8.4.B 提交为 `a49d6e1461752c06b752d2afd8aeeb7e6e78cefe`。未启用 Rust 实验特性，未传递或复用 Java 边界。逐一核对 10 对首发 POST，Rust 另有 2 次重放，12 个边界互不重复。

| 首发场景 | 个数 | Java 实体字节 | 改前 Rust | 改后 Rust |
|---|---:|---:|---:|---:|
| Media 成功、业务错误、503、刷新 | 4 | 262 | 284 | 262 |
| CommonUpload 单字段成功、业务错误、503、刷新 | 4 | 441 | 474 | 441 |
| 多字段 | 1 | 754 | 809 | 754 |
| 中文字段名和文件名 | 1 | 617 | 487 | 639 |

与[上次默认路径记录](../wp03-multipart-headers-2026-12-16.md)使用同一组输入。分段头逐字节一致从 4/10 提升到 9/10，实体长度一致从 0/10 提升到 9/10。中文场景仅第 2 个分段的字段名及对应原始头不同，文件名参数、二进制及文本内容均已对齐。保留可逆编码的字段名比 Java 的两个问号长 22 字节。

**完整请求严格比较仍为 0/10 一致**。随机边界内容不同，外层字段顺序和大小写不同。Java 独有 Accept-Encoding、Connection、User-Agent，Rust 独有 Accept。若仅作诊断地替换分隔符，9 对实体一致。此诊断不参与严格结论。实际微信业务保持 UNVERIFIED，未升级方法矩阵。

## 复测

在仓库根目录设置 JAVA_ROOT 指向上述提交的干净源码目录，使用 JDK 17、Maven 和 Rust 工具链。OUT 为未使用过的输出目录。

```sh
python tools/compat/run_http_diff.py --java-root "$JAVA_ROOT" --fixtures docs/verification/default-multipart-2026-12-16/fixtures.jsonl --out "$OUT"
python -m unittest discover -s tools/compat
cargo test -p wx-rust-common --features apache-multipart-experimental --lib util::http
cargo test --workspace --example phase1_http_oracle
cargo test --workspace --example phase1_http_oracle --features wx-rust-miniapp/apache-multipart-experimental
```

首条命令的严格比较预期退出 1，退出 2 表示基础设施异常。勿将退出 1 当作行为等价。Python 回归重新解析留存报文，核对分段差异、独立边界、字段长度和未配对重放。Rust 回归覆盖特殊字符、中文字段不碰撞、空文件、伪装成请求头的正文、分块和取消。
