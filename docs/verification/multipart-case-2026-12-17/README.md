# 小程序默认 Multipart 上传的自定义请求头拼写

2026-12-17 · OpenSpec wxjava-1to1-migration-closure T032

## 使用方式

在转换为 HeaderName 前保留原始字符串。调用 WxMaServiceImpl::new_arc_with_upload_header_names 时，将小程序配置、拦截器以及这些字符串一起传入。仍由 SDK 自建客户端走 Hyper 默认上传。

~~~rust
let service = WxMaServiceImpl::new_arc_with_upload_header_names(
    config,
    interceptors,
    vec!["X-WxRust-Dynamic".into(), "X-API-Key".into()],
)?;
~~~

名称列表只确定拼写，拦截器决定是否发送、发送的值和顺序。单个拼写可用于多个值。若同名字段需要不同拼写，请按值的顺序登记，超出登记数量的值沿用第一个拼写。非法头名在构建服务时返回错误。原构造器和未登记的头继续使用 Hyper 的标题式拼写，已归一化的 HeaderName 无法恢复原始拼写。注入客户端仍使用 Reqwest，其他请求和实验上传不变。

Hyper 的 HTTP/1 解析器在内存中解析只含校验后头名的空值模板，生成保留大小写的扩展。不会监听网络端口，也不会将上传正文或凭据写入模板。每个服务只缓存第一组实际头名对应的扩展，后续头集合或重复数量变化时重新解析。HTTP/1 发送端按原有头序使用该扩展。

## 回环结果

WxJava 4.8.4.B 固定提交 a49d6e1461752c06b752d2afd8aeeb7e6e78cefe。两端分别向相同的回环端口发送请求，均使用合成凭据。Rust 通过公开构造器登记样本提供的头名，未启用实验上传。采集文件中的 rust_head 为变更前基线，rust_dirty 为真，source_sha256 对应抓包时源码。

| 场景 | Java POST | Rust POST | 原始头名和顺序 |
|---|---:|---:|---|
| [默认样本](../default-multipart-2026-12-16/fixtures.jsonl) · [原始记录](order.jsonc) | 10 | 12 | 10 对相同，两次 40001 重放同样保留 X-WxRust-Dynamic、X-WxRust-Probe 和 X-WxRust-Trace |
| [显式头样本](../multipart-headers-2026-12-17/explicit.jsonl) · [原始记录](explicit.jsonc) | 3 | 3 | 3 对相同，保留 X-Probe、显式 Accept 和 User-Agent |

28 次上传均使用独立 UUID v4 边界。12 次 Rust 默认请求均无 Accept，身份为 WxRust/0.1.5。两组中文样本均保留“描述”的可逆 UTF-8 编码，比 Java 问号替代多 22 字节。其他 11 对首发实体只在分隔符上有差异。全部 13 对完整报文仍严格判定为 DIFFERENT。真实微信业务按要求跳过，保持 UNVERIFIED。

## 复验

分别将 FIXTURES 指向表中两份样本，使用不同输出目录。严格差分预期返回 1，报告须无基础设施错误。Python 回归逐行核对原始头名，覆盖额外重放。Rust 另校验重复头的不同拼写、未出现的登记项、非法头名、HTTP 代理和注入客户端。

~~~sh
python tools/compat/run_http_diff.py --java-root "$JAVA_ROOT" --fixtures "$FIXTURES" --out "$OUT"
python -m unittest discover -s tools/compat
cargo test -p wx-rust-common --features apache-multipart-experimental --lib util::http
cargo test -p wx-rust-miniapp --example phase1_http_oracle
cargo test -p wx-rust-miniapp --example phase1_http_oracle --features apache-multipart-experimental
~~~
