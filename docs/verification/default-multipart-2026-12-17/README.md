# 小程序默认上传的外层请求头与随机边界

2026-12-17 · OpenSpec wxjava-1to1-migration-closure T029

使用 [原 10 个样本](../default-multipart-2026-12-16/fixtures.jsonl) 和 WxJava 4.8.4.B（a49d6e1461752c06b752d2afd8aeeb7e6e78cefe）在本机回环抓取[原始报文](captures.jsonc)。凭证为合成数据。Rust 未启用实验上传，探针使用 SDK 自建客户端，通过拦截器追加样本头。记录中的 rust_head 是修改前的基线，rust_dirty 为真，source_sha256 标识采集时的源码。

| 首发 POST | Java | WxRust |
|---|---|---|
| Accept-Encoding | gzip, x-gzip, deflate | gzip, x-gzip, deflate |
| Connection | keep-alive | keep-alive |
| User-Agent | Apache-HttpClient/5.5.2 (Java/17.0.12) | WxRust/0.1.5 |
| Accept | 无 | */* |
| Content-Length | 按实际字节 | 9 对相同，中文键样本多 22 字节 |
| Content-Type | HC5 格式 | 10 对仅边界值不同 |

HTTP/1.1 标准头名采用首字母大写，长度头在类型头之前。Reqwest 默认增加 Accept，Host 由传输层生成。头顺序和自定义头大小写仍有差别，如 X-Wxrust-Probe 与 X-WxRust-Probe。使用真实客户端标识，保留自定义客户端的连接池、代理和默认头。SDK 只为小程序默认上传单独建立连接池。压缩上传响应在阻塞线程解码，压缩输入和解压输出分别限制为 8 MiB。未压缩时延续原处理。

Java 10 次和 Rust 12 次 POST 共 22 个独立 UUID v4。Rust 的两次额外 POST 来自 40001 刷新重放。每次按新边界生成实体并在拦截后检查类型、长度和传输编码。只在诊断时替换分隔符，9 对首发实体其余字节相同。中文样本保留可逆的字段名“描述”，Java 写成两个问号。严格比较仍为 10 项 DIFFERENT。未执行真实微信业务验收，状态 UNVERIFIED。

## 复验

运行 python tools/compat/run_http_diff.py --java-root <WxJava目录> --fixtures docs/verification/default-multipart-2026-12-16/fixtures.jsonl --out <新目录>。严格比较预期退出码为 1，报告必须无基础设施错误。使用 python -m unittest discover -s tools/compat 复核留存报文。

本地 Common HTTP 实验特性测试 20 项、小程序默认探针 7 项、实验特性探针 13 项、Python 兼容测试 81 项通过。另通过 rustfmt、Common 与小程序全部特性和目标的 Clippy、block_on 门禁及 OpenSpec 严格校验。
