# 小程序默认上传自动保留自定义头名

2026-12-17 · OpenSpec wxjava-1to1-migration-closure T033

## 使用方式

在原有 WxMaServiceImpl::new_arc_with_interceptors 的请求拦截器里使用字符串写入方法。无需向服务另传头名列表。

~~~rust
use std::sync::Arc;
use reqwest::header::HeaderValue;
use wx_rust_common::http::HttpRequestInterceptor;
use wx_rust_common::util::http::UploadRequestExt;

let hook: HttpRequestInterceptor = Arc::new(|request| {
    request.set_upload_header("X-WxRust-Trace", HeaderValue::from_static("first"))?;
    request.append_upload_header("X-WxRust-Trace", HeaderValue::from_static("second"))?;
    Ok(())
});
~~~

set_upload_header 替换同名值和之前的拼写，append_upload_header 逐值追加。两者在转换为 HeaderName 前保留输入字符串。只有 SDK 自建客户端的默认 Multipart 上传在同步执行拦截器时收集拼写。临时记录只保留名称，按请求隔离，离开拦截器链后释放作用域。发出请求时，显式登记优先，其次取自动记录，最后沿用 Hyper 的标题式拼写。只处理实际存在的自定义字段，标准传输头由原逻辑控制。

直接调用 request.headers_mut().insert 或 append 时，HeaderMap 已丢失原始大小写，SDK 无法逆推。需要精确拼写时，应对同一个字段统一使用上述字符串写入方法，或继续使用显式登记。外部注入客户端、非上传和实验入口仍使用 Reqwest，写入的值照常生效，线上的拼写由该客户端决定。

## 双端回环

固定 WxJava 4.8.4.B（a49d6e1461752c06b752d2afd8aeeb7e6e78cefe），使用合成数据。Rust 通过普通拦截器构建服务，动态和静态头均不登记。记录中的 rust_head 为修改前基线，rust_dirty 为真，source_sha256 对应采集时的源码。下表的“显式”仅指设置 Accept 和 User-Agent 的值。

| 场景 | Java POST | Rust POST | 验证结果 |
|---|---:|---:|---|
| [默认样本](../default-multipart-2026-12-16/fixtures.jsonl) · [报文](order.jsonc) | 10 | 12 | 首发和两次 40001 重放均保留 X-WxRust-Dynamic、X-WxRust-Probe 和 X-WxRust-Trace，默认不发 Accept |
| [显式头值](../multipart-headers-2026-12-17/explicit.jsonl) · [报文](explicit.jsonc) | 3 | 3 | X-Probe、Accept 和 User-Agent 按原值和原顺序发送 |

13 对首发的原始头名和顺序全部一致。28 次上传的 UUID v4 边界互不重复。默认身份保持 WxRust/0.1.5。两组中文键“描述”均保留可逆编码，比 Java 的问号替代多 22 字节。完整报文的严格差分仍为 13 项 DIFFERENT，真实微信业务保持 UNVERIFIED。

## 复验

分别将 FIXTURES 设为表中两份样本文件，使用不同输出目录。严格差分预期退出码为 1，报告不得出现基础设施错误。

~~~sh
python tools/compat/run_http_diff.py --java-root "$JAVA_ROOT" --fixtures "$FIXTURES" --out "$OUT"
python -m unittest discover -s tools/compat
cargo test -p wx-rust-common --features apache-multipart-experimental --lib util::http
cargo test -p wx-rust-miniapp --example phase1_http_oracle
cargo test -p wx-rust-miniapp --example phase1_http_oracle --features apache-multipart-experimental
~~~
