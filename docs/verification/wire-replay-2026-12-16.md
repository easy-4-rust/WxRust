# WxJava 迁移 · 共享随机输入的 HTTP 逐字节验收

2026-12-16，关联 [T017、T018、P0-10、P0-17](../../openspec/changes/wxjava-1to1-migration-closure/tasks.md)。本报告补充[上一轮离线验收](migration-closure-2026-12-16.md)。

## 结论

Java 使用 WxJava 4.8.4.B 的固定提交 `a49d6e1461752c06b752d2afd8aeeb7e6e78cefe` 和 HttpClient 5.5.2。Rust 使用工作区的 MP、MiniApp 和 Common，回环探针单独启用 Reqwest 0.13.5 的 gzip。两轮各自启动监听端口，按用例分别运行 Java 和 Rust 进程。12 对完整 HTTP/1.1 请求逐字节相等，包含请求行、原始头块、空行和完整实体。每端每例恰好一次请求。两轮的 8 个上传 UUID 均不同。

| 场景 | 每端每次请求字节数 | 第 1 轮 | 第 2 轮 |
|---|---:|---|---|
| MP GET 签名、分块 gzip | 236 | 一致 | 一致 |
| MiniApp GET 签名、分块 gzip | 241 | 一致 | 一致 |
| Media 二进制上传 | 581 | 一致 | 一致 |
| CommonUpload 单字段 | 765 | 一致 | 一致 |
| CommonUpload 中文文件名及表单 | 941 | 一致 | 一致 |
| CommonUpload 多字段 | 1,078 | 一致 | 一致 |

[第 1 轮原始字节和摘要](wire-1-2026-12-16.jsonc) · [第 2 轮原始字节和摘要](wire-2-2026-12-16.jsonc)。只含合成凭证和回环样本。每条记录均保留两份十六进制原文，检查时直接比较字节，独立复算两份 SHA-256。

## 实现和验收范围

- [Java](../../tools/compat/http/java/WireProbe.java) 通过真实 WxMaServiceImpl 的媒体服务和通用文件上传接口产生随机边界。[Rust](../../tools/compat/wire_probe/main.rs) 使用同一份文件名、二进制内容和文本字段，仅从 Java 报文提取本次 UUID 作为额外输入。实验执行器自行建立分段正文并计算长度。两端都显式使用中性客户端标识 WxCompat/1 和约定的头顺序、编码协商及端口。Rust 端通过发送前拦截器排列自己的头，未复制 Java 的头块或正文。比较器没有对捕获的字节做替换、排序或大小写变换。
- 首轮签名测试暴露公众号 GET 参数顺序不一致。此前 Rust 先追加 scene，Java 先追加 access_token。修复后 MP 的 GET 管线保留已有 URL 参数，然后注入 Token、追加业务查询串，再执行有序拦截器。[刷新回归](../../crates/wx-rust-mp/tests/signed_query_replay.rs) 覆盖 40001 后更换 Token、重新执行拦截器、保留百分号编码和拒绝重复 Token。下游若直接对旧顺序签名，需要按实际发送 URL 计算。
- Java 与 Rust 分别对 GET 原始路径和查询串计算 HMAC-SHA256，Python 独立计算并验证。回环服务器按 9 字节分块返回 gzip。两个 SDK 的 GET 返回值必须与解压前的原始 JSON 字符串相同。媒体上传另核对返回的 media_id。签名属于测试协议，未验证真实微信密钥。
- [负向测试](../../tools/compat/test_wire_probe.py) 拒绝头名大小写变化、双端相同的伪造签名、缺失样本和截断实体。工作区 CI 复核两轮留存证据并运行 Rust 回归。完整 Java/Rust 对照在本地另行执行。

**边界**　逐字节通过仅适用于共享随机输入和显式头配置。普通上传路径仍独立生成随机边界，默认客户端的[历史严格差异](wp03-multipart-headers-2026-12-16.md)继续保留为 DIFFERENT。未切换生产默认上传实现，未向生产客户端注入固定 UUID 或统一 User-Agent。Java 文件流重放差异仍为 ADAPTED，未将原方法矩阵升级为 VERIFIED。真实微信业务验收按要求跳过。

## 复现

使用 JDK 17、Maven 3.9.9 和已检出上述提交的干净 WxJava 目录。在 WxRust 根目录运行，BASE 指向 WxJava，OUT 为独立的临时目录。Windows 的 CLASSPATH 以分号分隔，二进制文件带 .exe 后缀。每次重跑需使用新的输出目录。

```sh
git -C "$BASE" rev-parse HEAD
mvn -f "$BASE/pom.xml" -pl weixin-java-miniapp,weixin-java-mp -am clean package dependency:build-classpath -Dmaven.test.skip=true -Dmdep.outputFile=target/phase1-http-classpath.txt
mkdir -p "$OUT/classes"
export CLASSPATH="$OUT/classes:$BASE/weixin-java-mp/target/classes:$BASE/weixin-java-miniapp/target/classes:$BASE/weixin-java-common/target/classes:$(cat "$BASE/weixin-java-miniapp/target/phase1-http-classpath.txt")"
javac -proc:none -encoding UTF-8 -d "$OUT/classes" tools/compat/http/java/WireProbe.java
cargo build --manifest-path tools/compat/wire_probe/Cargo.toml --target-dir "$OUT/target"
python tools/compat/run_wire_probe.py --rust "$OUT/target/debug/wire_probe" --out "$OUT/capture"
python -m unittest discover -s tools/compat
cargo test --workspace --test signed_query_replay
```

每次运行生成 12 个原始请求文件和一个 report.json。检查器对非预期请求次数、签名错误、边界不匹配或任何字节差异返回非零。不同轮次的端口和随机 UUID 会变化，应在同一轮的同一用例内进行对照。
