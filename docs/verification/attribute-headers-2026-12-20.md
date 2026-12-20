# 在原版 Reqwest 拦截器中保留上传头名

OpenSpec wxjava-1to1-migration-closure T042 · 2026-12-20

使用包含 T042 的 wx-rust-miniapp 修订，保留现有的 crates.io reqwest 0.13 和原版 HeaderMap。在创建拦截器的函数上增加一行属性，执行普通 `cargo build`。宏由小程序 SDK 重新导出。应用无需直接添加宏包、设置头名环境变量、重命名依赖、安装工具或配置 Cargo 补丁。

```rust
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use std::sync::Arc;
use wx_rust_common::http::HttpRequestInterceptor;

#[wx_rust_miniapp::preserve_upload_headers]
fn upload_hook(name: &str) -> HttpRequestInterceptor {
    let key = HeaderName::from_bytes(name.as_bytes()).unwrap();
    Arc::new(move |request: &mut reqwest::Request| {
        let headers: &mut HeaderMap = request.headers_mut();
        headers.insert(&key, HeaderValue::from_static("one"));
        headers.append("X-APP-ID", HeaderValue::from_static("two"));
        Ok(())
    })
}
```

调用 `upload_hook("x-App-ID")` 时，自建小程序 Multipart 上传发送 `x-App-ID: one` 和 `X-APP-ID: two`。原生头表仍按大小写不敏感的键读取。若函数还有 `#[tokio::test]` 等属性，将本属性放在其前面。

## 适用范围

- 属性只处理标注函数内直接可见的语法，包括内联闭包。支持 Request 参数的 `headers_mut()` 及其直接局部借用上的 `insert`、`append`、`try_insert`、`try_append` 和 `retain`。实际写入、返回值和保留条件仍由原生 HeaderMap 决定。
- 可使用字符串键，或直接使用 `HeaderName::from_bytes(...)` 配合 `?`、`unwrap()`、`expect(...)`。构造表达式可放在写入处或同函数的不可变局部绑定中，支持按值、借用或 `key.clone()` 写入。动态字节只求值一次。
- 其他函数构造的键可通过[跨函数捕获](cross-function-headers-2026-12-20.md)传递拼写。未标注的构造点、宏内部、类型别名、复杂数据流以及 entry、extend 等操作不保证捕获。避免在同一键上混用无法追踪的写入。未使用属性时沿用[原版回调的部署设置](stock-headers-2026-12-19.md)。
- 服务显式登记优先，其次为捕获到的拼写，最后才使用可选的环境设置。只对当前自建上传记录名称。注入客户端仍走 Reqwest，其发出的头名格式由该客户端决定。

## 验证

[独立应用测试](../../tools/compat/stock_headers/tests/deployment.rs)用回环服务器检查重复值、同名变量遮蔽、其他请求、中文字段、真实 WxRust 标识、无隐式 Accept 和连续两次请求的随机边界。运行以下命令即可复测。

```sh
cd tools/compat/stock_headers
cargo build
cargo test --locked --offline
```

CI 另将[原始回调](../../tools/compat/reqwest_original/tests/original.rs)仅加一行属性后在同一独立项目运行，核验保留下来的两行头名。未连接真实微信。
