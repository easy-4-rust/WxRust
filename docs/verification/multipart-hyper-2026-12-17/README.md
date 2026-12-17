# 小程序默认 Multipart 上传使用 Hyper

2026-12-17 · OpenSpec wxjava-1to1-migration-closure T031

## 发送路径

小程序 SDK 自建客户端的通用上传、媒体上传和图片安全检测共用默认执行器。Reqwest 构造请求供原拦截器修改。校验实体头并按 HC5 顺序排列后，由 Hyper 使用 HTTP/1.1 和流式正文发送。未显式设置 Accept 时不发送该头。User-Agent 默认使用真实的 WxRust 版本。

直连复用同一服务的连接池，HTTPS 通过 rustls 平台证书验证。环境代理按目标匹配，HTTP 使用绝对 URI，HTTPS 通过 CONNECT 隧道。拦截器设置的超时覆盖发送和完整响应读取。Hyper 不自动跟随重定向，调用方应直接指定上传目标。需要自定义代理、证书、重定向策略或客户端默认头的应用，仍可注入 Reqwest 客户端。实验上传与非上传请求继续走原路径。

## 双端回环验收

使用固定 WxJava 4.8.4.B（a49d6e1461752c06b752d2afd8aeeb7e6e78cefe）和本地默认构建。未启用实验功能。两端分别向本机回环端口发送请求，使用合成凭证。记录中的 rust_head 为改动前基线，rust_dirty 为真，source_sha256 对应采集源码。采集后仅调整了 Rust 模块声明格式、证据和验证文件。

| 场景 | Java POST | Rust POST | 结果 |
|---|---:|---:|---|
| [默认样本](../default-multipart-2026-12-16/fixtures.jsonl) · [报文](order.jsonc) | 10 | 12 | 双端均无 Accept。Rust 含两次 40001 重放，按不区分大小写的头名比较，顺序一致 |
| [显式设置](../multipart-headers-2026-12-17/explicit.jsonl) · [报文](explicit.jsonc) | 3 | 3 | Accept 为 application/json，User-Agent 为 WxCompat/1。两者各出现一次，原始头名和顺序一致 |

所有 28 次上传均使用不同的 HC5 格式 UUID v4 边界。默认身份分别为 WxRust/0.1.5 和 Apache-HttpClient/5.5.2 (Java/17.0.12)。自定义头 X-Wxrust-Probe 与 Java 的 X-WxRust-Probe 大小写仍不同。两组中文样本均保留“描述”的 UTF-8 扩展参数，比 Java 替换成问号的实体多 22 字节。其余 11 对首发实体仅分隔符不同。严格判定仍为 13 项 DIFFERENT，真实微信验收按要求跳过，保持 UNVERIFIED。

## 验证与复现

分别将 FIXTURES 指向表中两份样本文件，使用不同输出目录。严格差分预期返回 1，报告中不应出现基础设施错误。代理回环测试覆盖 HTTP 转发和 HTTPS CONNECT 被拒绝，不代表已经验证线上 TLS 或真实微信。

~~~sh
python tools/compat/run_http_diff.py --java-root "$JAVA_ROOT" --fixtures "$FIXTURES" --out "$OUT"
python -m unittest discover -s tools/compat
cargo test -p wx-rust-common --features apache-multipart-experimental --lib util::http
cargo test -p wx-rust-miniapp --example phase1_http_oracle
cargo test -p wx-rust-miniapp --example phase1_http_oracle --features apache-multipart-experimental
~~~
