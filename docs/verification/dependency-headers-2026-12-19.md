# 小程序上传拦截器免工具接入

OpenSpec wxjava-1to1-migration-closure T040 · 2026-12-19

| 需求 | 接入方式 | 约束 |
|---|---|---|
| 不改已有上传拦截器源码，应用不使用补丁 | [三项依赖声明](../../integrations/headers/dependencies.toml) | 回调使用 SDK 请求视图 |
| 保留 crates.io 的 reqwest::Request 类型 | [单包起始清单](../../integrations/headers/reqwest_app.toml) | 根清单预置 http 补丁，对整个应用中兼容的依赖生效 |

两种方案均直接运行 cargo build，无需 cargo-wxrust、Python、--config、.cargo/config.toml 或保留本地 SDK 目录。首次解析 Git 和注册表依赖需要网络。建议提交应用的 Cargo.lock。

## 只改依赖声明

在应用 Cargo.toml 的 [dependencies] 下使用下面三项。已有同名声明时逐项替换，其他依赖保持不变。三项使用相同的 Git 修订。

~~~toml
wx-rust-common = { package = "wx-rust-headers-common", git = "https://github.com/easy-4-rust/WxRust", rev = "cb6cb28e9fef7d6166e91378370052e98f2fa254" }
wx-rust-miniapp = { package = "wx-rust-headers-miniapp", git = "https://github.com/easy-4-rust/WxRust", rev = "cb6cb28e9fef7d6166e91378370052e98f2fa254" }
reqwest = { package = "wx-rust-headers-reqwest", git = "https://github.com/easy-4-rust/WxRust", rev = "cb6cb28e9fef7d6166e91378370052e98f2fa254", default-features = false }
~~~

[独立应用](../../tools/compat/dependency_headers/main.rs)保留 reqwest::Request、reqwest::header::HeaderMap、wx_rust_common::http::HttpRequestInterceptor 和 WxMaServiceImpl::new_arc_with_interceptors 的写法。无需登记自定义头名。原生头表按写入逐值记录原名，整条拦截器链共享同一头表，结束时把最终结果交给原上传管线。

### 类型与适用边界

- [Cargo 包重命名](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#renaming-dependencies-in-cargotoml)改变源码中引用的包。此处 reqwest::Request 借用底层请求，header 来自 SDK 的 http。它们与 crates.io 的 Request、HeaderMap 属于不同 Rust 类型。依赖其他库的原版回调、直接使用 http::HeaderMap 或向原版 ClientBuilder::default_headers 传入头表时，应选择原版清单。
- reqwest::Client 是上游 Client。外部注入保留连接与默认请求头。兼容包面向小程序上传，未覆盖全部通用 API 和 feature。根据原项目设置保留所需的 Reqwest feature。上游 API 可经 reqwest::upstream、wx_rust_common::upstream、wx_rust_miniapp::upstream 访问。
- WxMaServiceImpl 在兼容包中提供构造方法，返回原 SDK 的服务。适合推断返回类型或使用 Arc<dyn WxMaService> 的代码。显式要求 Arc<WxMaServiceImpl> 或使用通用 ReqwestTransport 回调时，建议保留原版清单。

## 保留原版类型

新项目把起始清单保存为 Cargo.toml 并使用自己的包信息。既有项目不要直接覆盖清单，可按[既有工作区接入](portable-reqwest-2026-12-18.md)合并或使用[原有工具](add-miniapp-2026-12-18.md)。仅添加普通 SDK 依赖时，[Cargo 忽略依赖包的补丁](https://doc.rust-lang.org/cargo/reference/overriding-dependencies.html#the-patch-section)，原版 [HeaderName](https://docs.rs/http/latest/http/header/struct.HeaderName.html#method.as_str) 只暴露小写形式，发送时无法还原原始拼写。

用 cargo tree -p reqwest@0.13 --depth 1 检查。原版方案应解析到清单中指定的 Git 版 http 1.6.0。免补丁方案的上游 Reqwest 仍使用注册表 http，SDK 另有独立的头表实现。

## 验证

- [同一份回调](../../tools/compat/reqwest_original/tests/original.rs)在没有覆盖的原版依赖下得到两条 X-App-Id。别名和预置清单分别通过回环断言，retain 后头名为 x-App-ID 和 X-APP-ID。
- [两次连续上传](../../tools/compat/dependency_headers/tests/injected.rs)验证中文字段、独立随机 boundary、默认 WxRust 标识、无自动 Accept。独立引入 crates.io 客户端，验证注入后保留其 User-Agent、Accept 和回调写入。
- 仓库内可进入 tools/compat/dependency_headers 运行 cargo build 和 cargo test --locked --offline。真实微信业务按要求跳过。
