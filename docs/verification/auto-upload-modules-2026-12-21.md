# 自动发现上传模块

OpenSpec wxjava-1to1-migration-closure T045 · 2026-12-21

把上传工厂和拦截器放在专用的 `src/uploads/` 下。在 `src/main.rs` 或 `src/lib.rs` 用这一行替换原来的模块声明或清单，执行普通 `cargo build` 即可。保留 crates.io 原版 Reqwest，无需环境变量、依赖别名、额外工具或 Cargo 补丁。

```rust
wx_rust_miniapp::auto_upload_modules!();
```

例如，`src/uploads/factory.rs` 中保留普通构造函数。

```rust
use reqwest::header::{HeaderName, InvalidHeaderName};

pub fn key(raw: &str) -> Result<HeaderName, InvalidHeaderName> {
    HeaderName::from_bytes(raw.as_bytes())
}
```

`src/uploads/writer.rs` 中的拦截器仍然接收原版请求。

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

把 `factory::key("x-App-ID")` 的成功结果传给 `writer::hook`，SDK 自建小程序 Multipart 上传发送 `x-App-ID: one`。外部注入客户端继续走 Reqwest。

## 目录与兼容性

- 宏在调用位置定义私有的 `factory` 和 `writer` 模块，不额外创建 `uploads` 命名空间。请移除相同模块的旧声明。若文件原本在入口旁且该目录只含需要接入的模块，可以直接写 `wx_rust_miniapp::auto_upload_modules!(".");`，无需移动文件。也可以传 `"http/uploads"` 等包内相对目录。
- 仅选择可信目录。每次宏展开时，直接子项中的 `name.rs` 和 `name/mod.rs` 都会按名称排序后编译，重名时报错。忽略调用文件、隐藏项和直接列出的 `main.rs`、`lib.rs`、`build.rs`、`mod.rs`。发现时拒绝链接、目录联接、绝对目录、含冒号的路径和 `..`。更深层文件仍按普通子模块声明加载。需要为顶层模块单独指定可见性、路径或条件时，沿用[显式模块宏](upload-modules-2026-12-20.md)。
- 已加载的模块文件会参与 Cargo 增量重建。新增文件并在已有代码中引用时，普通构建即可发现。仅在目录中新增文件、没有更改任何已追踪输入时，Cargo 可能复用上次结果，需等入口或已有模块发生变更后才会重新发现。
- 请覆盖实际构造与写入点。目录外未标注的构造函数或第三方库如果只交出归一化的键，宏无法推断原始拼写。支持的构造语法、记录容量及回退行为沿用[跨函数捕获](cross-function-headers-2026-12-20.md)。宏展开位置及资源路径限制见[跨文件示例](upload-modules-2026-12-20.md)。

## 验收

[独立回环测试](../../tools/compat/stock_headers/tests/deployment.rs)检查未标注的工厂和深层写入函数，要求连续收到 `x-Auto-ID: one` 和 `X-AUTO-id: two`。同时检查真实 WxRust 标识、中文字段名、每次独立的随机 boundary 和注入客户端行为。

[CI 构建检查](../../tools/compat/check_upload_modules.py)验证就地接入、默认目录、关键字模块、新增引用、子文件增量重建、目录隔离、冲突和越界诊断。脚本仅供 SDK 验收使用。按要求跳过真实微信业务验收。
