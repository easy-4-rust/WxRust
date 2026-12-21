# 无入口宏复用请求模板的原始头名

OpenSpec wxjava-1to1-migration-closure T046 · 2026-12-21

## 适用范围

已有应用使用 `UploadRequestExt::set_upload_header` 或 `append_upload_header` 准备 Reqwest 请求模板，随后在拦截器中克隆模板头表或合并其中的键值对。这类应用使用包含 T046 的 WxRust 依赖，运行普通 `cargo build` 即可。入口、工厂及拦截器都无需添加宏。保留原版 Reqwest，无需设置头名环境变量、依赖别名、额外工具或 Cargo 补丁。

例如下面的原生回调可以保持原样。这里的 `template` 是已有的 `reqwest::header::HeaderMap`。

```rust
let hook: HttpRequestInterceptor = Arc::new(move |request: &mut reqwest::Request| {
    request.headers_mut().extend(template.clone());
    Ok(())
});
```

如果原应用从头到尾只使用原生 `HeaderName::from_bytes` 和 `HeaderMap::insert`，单独添加 SDK 无法得知任意原名。[http 的 HeaderName 表示](https://docs.rs/http/1.6.0/http/header/struct.HeaderName.html#representation)在构造时把自定义头名转为小写。[Cargo 的依赖覆盖规则](https://doc.rust-lang.org/cargo/reference/overriding-dependencies.html#the-patch-section)也不会套用依赖包里的补丁。原版回调对照实验中，`x-App-ID` 和 `X-APP-ID` 最终均以 `X-App-Id` 发出。SDK 不扫描源码、不按名称字典猜测。需要在这类构造点记录原名时，可继续使用[按目录发现模块](auto-upload-modules-2026-12-21.md)。

## 何时复用

- 在自建上传的同步采集范围外，SDK 已知原名的模板写入为每个合格的非空值分配独立字节存储，保留敏感标志。索引仅存储地址、长度、原生键的克隆和拼写，不保留头值内容。最后一个共享存储的克隆释放时注销记录。
- 仅在自建 Multipart 上传发送前，按最终头表验证键的名称存储身份、原名和完整的值存储范围。相同文本、同名的独立键、共享的静态键或截短的值不能用来推断来源。整组同名值都可验证时才按顺序复用。克隆同一对键值视为沿用原模板，无法判断一次原生写入是否有意更改这一对的历史拼写。
- 已登记名称、拦截期间已捕获的逐值记录和部署设置保持原有优先级。非模板写入、标准共享键、空值、超过 256 字节的头名、超过进程内 1024 条存活记录上限的新写入以及验证失败的键均沿用已有回退。头名索引不记录正文，也不会向请求增加头。注入客户端仍使用原版 Reqwest。

## 验收

[独立项目测试](../../tools/compat/stock_headers/tests/template.rs)没有 WxRust 宏。模板在另一线程构造，两个相同内容的值中间夹有待删除的值。删除后，默认上传应依序发出 `x-App-ID: same` 和 `X-App-iD: same`。用相同文本覆盖、将值配给独立构造的同名键、混合已知和未知来源时均应回退。两次上传分别核对 WxRust 标识、中文字段、随机 boundary 与正文，外部客户端核对自定义 User-Agent 和 Reqwest 默认 Accept。

在仓库的 `tools/compat/stock_headers` 目录执行以下命令可独立复验。

```sh
cargo build
cargo tree --locked --offline --depth 1 -p reqwest
cargo test --locked --offline --test template
```

真实微信业务验收按要求跳过。
