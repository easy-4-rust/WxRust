# 原版 Reqwest 跨函数保留上传头名

OpenSpec wxjava-1to1-migration-closure T043 · 2026-12-20

同一个内联模块里的工厂和拦截器可以共用一行属性。保留原版 `reqwest::Request`、`HeaderName` 和 `HeaderMap`，直接执行 `cargo build`。不需要头名环境变量、额外工具、依赖别名或 Cargo 补丁。

```rust
#[wx_rust_miniapp::preserve_upload_headers]
mod upload {
    use reqwest::header::{HeaderName, HeaderValue, InvalidHeaderName};
    use std::sync::Arc;
    use wx_rust_common::http::HttpRequestInterceptor;

    pub fn make_key(raw: &str) -> Result<HeaderName, InvalidHeaderName> {
        HeaderName::from_bytes(raw.as_bytes())
    }

    pub fn hook(first: HeaderName, second: HeaderName) -> HttpRequestInterceptor {
        Arc::new(move |request: &mut reqwest::Request| {
            let headers = request.headers_mut();
            headers.insert(&first, HeaderValue::from_static("one"));
            headers.append(second.clone(), HeaderValue::from_static("two"));
            Ok(())
        })
    }
}
```

把 `make_key("x-App-ID")` 和 `make_key("X-APP-id")` 返回的两个键按顺序传给 `hook`，SDK 自建上传会分别发送 `x-App-ID: one` 和 `X-APP-id: two`。原生头表查询仍然不区分大小写。

## 不同文件中的函数

保留创建拦截器函数的原有属性，在实际构造头名的函数上也加 `#[wx_rust_miniapp::preserve_upload_headers]`。如果写入委托给其他函数，也需覆盖该写入点。中间仅移动、借用或克隆原版键的函数无需标注。也可以标注整个 `impl`。内联模块覆盖其函数、方法及嵌套内联模块，函数内的局部工厂也受该属性覆盖。单独文件的 `mod name;` 可使用[集中声明模块](upload-modules-2026-12-20.md)覆盖，无需逐个标注工厂。

## 能力边界

- 捕获显式 `HeaderName::from_bytes`、`HeaderName::from_str` 和 `parse::<HeaderName>()`。解析仍由原版类型执行，错误原样返回。支持的写入方式见[原生头表写入示例](attribute-headers-2026-12-20.md)。其他宏展开中的代码、别名和仅靠类型推断的解析不保证捕获。
- [HeaderName](https://docs.rs/http/1.6.0/http/header/struct.HeaderName.html) 将自定义键归一化。SDK 在构造时记录拼写，并保留一份原版键克隆。在已验证的 http 1.6.0 中，自定义键克隆共享名称存储。写入时校验存储身份和内容，不按小写名称猜测。若上游改为深拷贝或共享所有同名键，身份检查不通过时回退。标准头共享静态名称，不能依靠这种机制区分。
- 记录在同一 SDK 实例内跨线程共享。最多保留 1,024 种拼写，原始名称字节总计至多 256 KiB，不保存头值或请求。相同拼写复用记录，超限按登记顺序淘汰。已淘汰的旧键、未标注来源以及重新解析小写字符串得到的键，均不能借用另一实例的原名。局部捕获与显式登记继续生效。注入的客户端仍由 Reqwest 发送。
- 仅收到已经归一化的键时，SDK 无法追溯未观测到的原始拼写。需要在构造时捕获后重新创建该键。

## 验证

[独立项目回环测试](../../tools/compat/stock_headers/tests/deployment.rs)使用两个线程创建同名不同拼写的键，再以相反顺序通过克隆和借用写入，删除中间值，追加未标注来源的键。服务器应依次收到 `X-FACTORY-id: 42`、`x-Factory-ID: 42` 和默认拼写 `X-Factory-Id: 42`。另覆盖模块、局部工厂、删除再追加、中文表单字段、独立随机边界、WxRust 标识和注入客户端。

```sh
cd tools/compat/stock_headers
cargo build
cargo test --locked --offline
```

真实微信业务验收按要求跳过。
