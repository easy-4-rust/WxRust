# 只依赖小程序 SDK 的上传拦截器

OpenSpec wxjava-1to1-migration-closure T036 · 2026-12-18

## 接入

应用仅需声明本分支的 Git 或路径依赖。生产环境可将 branch 换成已验证的固定 rev。

~~~toml
[dependencies]
wx-rust-miniapp = { git = "https://github.com/easy-4-rust/WxRust", branch = "feature/wxjava-1to1-phase1" }
~~~

在拦截器所在模块引入 SDK 类型，服务创建时选择原生头表入口。无需登记头名、运行脚本或修改应用 Cargo 配置。

~~~rust
use std::sync::Arc;
use wx_rust_miniapp::api::r#impl::WxMaServiceImpl;
use wx_rust_miniapp::config::r#impl::WxMaDefaultConfig;
use wx_rust_miniapp::native::{HttpRequestInterceptor, reqwest};
use reqwest::header::{HeaderMap, HeaderValue};

let hook: HttpRequestInterceptor = Arc::new(|request: &mut reqwest::Request| {
    let headers: &mut HeaderMap = request.headers_mut();
    headers.insert("X-API-ID", HeaderValue::from_static("one"));
    headers.append("x-Api-id", HeaderValue::from_static("two"));
    Ok(())
});
let config = Arc::new(WxMaDefaultConfig::new("app", "secret"));
let service = WxMaServiceImpl::new_arc_with_native_interceptors(config, vec![hook]);
~~~

## 类型与行为

示例中的 reqwest 是 SDK 提供的局部兼容模块。也可直接导入 wx_rust_miniapp::native::Request 和 wx_rust_miniapp::native::header。原生 HeaderMap 来自 SDK 直接依赖的 [http 源码](../../vendor/http/WXRUST.md)。请求视图按调用借用 URL、方法、版本、超时和正文，只转换头表。所有拦截器按顺序共用该表，首个错误中断执行。默认上传仍通过原有的校验、排序、重试和 Hyper 发送路径。外部注入客户端继续使用原版 Reqwest。

- 仅增加依赖无法改变已有原版 Reqwest 回调中的 Rust 类型。若拦截器已绑定外部类型、需使用未提供的 Request 方法或第三方直接接收原版请求，可保留原构造器并[直接加载 Cargo 配置](original-reqwest-2026-12-18.md)。不要将局部别名用于构建外部客户端的头表。
- 独立项目可能同时编译两个来源的 http，头表需要转换，敏感标记和二进制值保留，上传正文不复制。已丢失拼写的键、整体替换头表和内置标准头不保证恢复原拼写。
- Cargo 发布到注册表会移除路径来源。本次只验证 Git 和路径依赖，注册表使用标准 http 时不能依赖该保留能力。

## 复验

[独立工作区](../../tools/compat/sdk_only/Cargo.toml) 只依赖小程序 SDK。样例的 sync 特性用于在同步测试中启动运行时，异步业务不需要此特性。运行以下命令即可执行[原始报文断言](../../tools/compat/sdk_only/upload.rs)。

~~~sh
cargo test --manifest-path tools/compat/sdk_only/Cargo.toml
~~~

两次本地上传检查逐值大小写、跨拦截器删除和追加、中文字段名“描述”、WxRust 标识、无默认 Accept、边界独立且与正文一致。另有错误中止和敏感二进制头的单元测试。所有验证使用合成数据，真实微信业务验收仍为 UNVERIFIED。
