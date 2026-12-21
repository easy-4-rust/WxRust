# 原版 HeaderName 转换前的拼写捕获

OpenSpec wxjava-1to1-migration-closure T048 · 2026-12-21

## 哪些项目可以直接升级

构造和写入已在 `#[wx_rust_miniapp::preserve_upload_headers]` 函数、impl、内联模块或已有上传模块宏覆盖范围内的项目，升级 SDK 后执行普通 `cargo build` 即可。不需要新增入口宏、改动拦截器、登记头名、设置环境变量、使用依赖别名、安装工具或配置补丁。拦截器仍使用原版 `reqwest::Request`。

完全未标注的独立构造仍受上游限制。[http 1.6.0](https://docs.rs/http/1.6.0/http/header/struct.HeaderName.html#representation) 在构造时将自定义头名转成小写，其[可用特性](https://docs.rs/crate/http/1.6.0/features)没有提供构造前回调。[Cargo 的补丁规则](https://doc.rust-lang.org/cargo/reference/overriding-dependencies.html#the-patch-section)也不允许 SDK 通过自身清单替换应用的依赖。仅添加 SDK 无法自动观察这种构造。SDK 不扫描应用源码，不修改构建配置，不按字典猜测原名。

## 支持的写法

| 调用 | 可观察的输入 |
| --- | --- |
| `HeaderName::try_from(input)` 和 `<HeaderName as TryFrom<&str>>::try_from(input)` | `&str`、`&String`、`String`、`&[u8]`、`Vec<u8>` |
| `HeaderName::from_lowercase(bytes)` | 有效小写字节保留原样，大写输入仍返回原版错误 |
| `let key: HeaderName = text.parse()?;` | 字符串变量、字面量、`format!(...)` 和直接调用结果，原来的 String 仍可使用 |
| `let key: HeaderName = bytes.try_into().unwrap();` | 同上表的原生 TryFrom 输入 |

显式类型的局部转换支持 `?`、`unwrap()` 和 `expect(...)`。新增写法识别 `HeaderName`、`header::HeaderName`、`http::HeaderName`、`reqwest::header::HeaderName` 和 `http::header::HeaderName`。支持直接表达式及 `vec![a, b]` 列表。类型别名、需要推导目标类型的局部变量、其他宏内部及复杂字段或索引上的隐式 parse 均不保证捕获。

原始输入在转换消耗所有权前取样。仅在原生转换成功且原始字节与结果忽略 ASCII 大小写相等时复用[有界来源记录](cross-function-headers-2026-12-20.md)。对已归一化的键和任意下游自定义输入，SDK 不调用额外的 `AsRef`，也不重新登记小写拼写。记录被淘汰或无法验证存储身份时沿用原有回退。

## 本地回环复验

在 `tools/compat/stock_headers` 目录执行以下命令。

```sh
cargo build
cargo tree --locked --offline --depth 1 -p reqwest
cargo test --locked --offline
```

- [转换测试](../../tools/compat/stock_headers/tests/constructors.rs)在另一线程构造名称，克隆后向原生头表追加相同的值。首次回归中八种拼写都变为 `X-Convert-Id`。补充格式化字符串、模块短路径和显式 `TryFrom<&[u8]>` 的数组强转后，逐行核对十一种原名、小写键和未观测键的回退，还检查输入只求值一次、错误类型和自定义转换。
- [无宏对照](../../tools/compat/stock_headers/tests/independent.rs)交换原始拼写顺序后，原生头表和回环报文仍相同。详见[上游限制](independent-header-names-2026-12-21.md)。
- [模板及客户端回归](../../tools/compat/stock_headers/tests/template.rs)核对 WxRust 标识、中文字段名、两次上传独立生成的 boundary 和外部注入的 Reqwest 客户端。

按要求跳过真实微信业务验收。
