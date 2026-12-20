# 在一个入口捕获多个文件中的上传头名

OpenSpec wxjava-1to1-migration-closure T044 · 2026-12-20

在下游包的 `src/lib.rs` 或 `src/main.rs` 中，把原来的模块声明放进一次 `upload_modules!` 调用。不要重复保留原声明。已有工厂、拦截器和子模块文件均无需添加属性。保留原版 Reqwest 类型和依赖名称，直接执行 `cargo build`。不需要设置头名环境变量、安装工具或添加 Cargo 补丁。

```rust
wx_rust_miniapp::upload_modules! {
    mod factory;
    mod writer;
}
```

例如，`src/factory.rs` 中保留普通构造函数。

```rust
use reqwest::header::{HeaderName, InvalidHeaderName};

pub fn key(raw: &str) -> Result<HeaderName, InvalidHeaderName> {
    HeaderName::from_bytes(raw.as_bytes())
}
```

`src/writer.rs` 中的拦截器仍然接收原版请求。

```rust
use reqwest::header::{HeaderName, HeaderValue};
use std::sync::Arc;
use wx_rust_common::http::HttpRequestInterceptor;

pub fn hook(key: HeaderName) -> HttpRequestInterceptor {
    Arc::new(move |req: &mut reqwest::Request| {
        req.headers_mut().insert(&key, HeaderValue::from_static("one"));
        Ok(())
    })
}
```

将 `factory::key("x-App-ID")` 的成功结果传给 `writer::hook`，SDK 自建小程序 Multipart 上传会发送 `x-App-ID: one`。注入客户端继续由 Reqwest 发送。已有写入函数若使用 `#[wx_rust_miniapp::preserve_upload_headers]`，可以只把工厂模块放进新宏。

## 选择范围

- 宏仅在编译时处理明确列出的模块及其子模块，按声明加载当前 Cargo 包目录中的 Rust 文件，不遍历目录，不生成或改写源码。支持 `name.rs`、`name/mod.rs`、普通子模块、内联子模块、可见性和字符串形式的 `#[path]`。编译器先判断外部模块声明的 `cfg` 和 `cfg_attr`，再加载启用的模块。
- 选择范围需要覆盖实际的构造和写入点。中间只传递或克隆键的模块可以不选。支持的构造语法、原生头表操作和记录容量沿用[跨函数捕获](cross-function-headers-2026-12-20.md)。未选择的构造点和已编译的第三方库不会被改写。只收到已归一化的键时无法推断原名。
- 建议选择只包含上传逻辑的小模块。宏重新解析其中的 Rust 代码，所以编译器诊断、`file!()` 和 `line!()` 可能指向宏调用位置。直接使用的 `include_str!`、`include_bytes!` 和 `include!` 相对路径字面量按所在模块目录处理。其他宏内部的代码及计算生成的相对路径不保证转换。依赖精确源码位置的函数可沿用[单函数属性](attribute-headers-2026-12-20.md)。

## 验收

[未标注工厂和写入函数](../../tools/compat/stock_headers/tests/unmarked/mod.rs)及[独立项目回环测试](../../tools/compat/stock_headers/tests/deployment.rs)验证同名不同拼写、跨线程传递、嵌套模块、相对资源、条件编译和客户端隔离。回环服务应依次收到 `X-FILE-id: one` 和 `x-File-ID: two`，两次请求的边界不同，中文字段及 WxRust 标识保留。

[CI 独立构建检查](../../tools/compat/check_upload_modules.py)只在临时目录中创建下游包，验证普通构建、仅修改子文件后的重建、清单不变和拒绝包外模块。该脚本只用于 SDK 验收。真实微信业务验收按要求跳过。
