# 独立构造 HeaderName 的回环对照

OpenSpec wxjava-1to1-migration-closure T047 · 2026-12-21

## 仅添加依赖能得到什么

仅添加 SDK 无法恢复从未传给 SDK 的任意大小写。独立项目使用 crates.io 的 Reqwest 0.13.5 和 http 1.6.0。对照组在创建回调之前独立构造两个同名键，保持值及插入顺序相同，仅交换大小写。回调只合并原生头表，不经过模板、宏或头名配置。

| 原始输入顺序 | 回调可读取的键 | 实际 HTTP/1.1 报文 |
| --- | --- | --- |
| `x-Probe-ID`、`X-PROBE-id` | `x-probe-id` | `X-Probe-Id: one`、`X-Probe-Id: two` |
| `X-PROBE-id`、`x-Probe-ID` | `x-probe-id` | `X-Probe-Id: one`、`X-Probe-Id: two` |

[原版 HeaderName](https://docs.rs/http/1.6.0/http/header/struct.HeaderName.html#representation)在构造时将自定义头名转为小写。[Reqwest 回调](https://docs.rs/reqwest/0.13.5/reqwest/struct.Request.html#method.headers_mut)使用这份头表。[Cargo](https://doc.rust-lang.org/cargo/reference/overriding-dependencies.html#the-patch-section)忽略仅在依赖包中提供的工作区补丁。两次原生头表相等，SDK 不能据此判断原始输入顺序。对照测试验证此限制，不能据其通过宣称完成无来源拼写恢复。

## 修复的混合写入

已知拼写与独立原生写入共存时，以前按同名头的最终位置套用旧记录。原生覆盖、删除重建或删除多值中的第一项时，旧拼写可能被发给错误的值。

现在默认上传在本次同步回调内分别核验自定义键与对应的值存储。可观察的写入使用独立存储并保留敏感标志，记录只包含键、拼写、存储身份和存活标识的弱引用，不保存头值内容。结束时按实际存活顺序匹配。外部注入客户端仍由 Reqwest 发送。

- 原生覆盖使用新值，或删除后使用独立构造的键重新插入原值，均不借用旧拼写。
- 同名、同值的两个独立写入，删除第一项后，第二项保留自己的拼写。若同一份存储在同一键下重复出现，无法判定的位置回退。
- 同步作用域的键和值索引各限 32,768 条。标准共享键、未观察到创建的既有键、超限或证据不完整的写入不新增自动记录。显式登记和部署设置沿用原有优先级。未观察到的代码若复用完全相同的键和值存储，最终状态可能与没有修改相同，无法辨别操作历史。
- 不扫描应用源码，不修改下游清单或 Cargo 配置。需要精确保留任意输入时，仍须在归一化前保留原名。已有[请求模板](upload-template-headers-2026-12-21.md)及[模块宏](auto-upload-modules-2026-12-21.md)可继续使用。

## 独立复验

在 `tools/compat/stock_headers` 目录执行以下命令。[独立对照测试](../../tools/compat/stock_headers/tests/independent.rs)无需 WxRust 宏。另有[回调混用回归](../../tools/compat/stock_headers/tests/deployment.rs)覆盖已标注的写入及筛选。

```sh
cargo build
cargo tree --locked --offline --depth 1 -p reqwest
cargo test --locked --offline --test independent -- --nocapture
cargo test --locked --offline
```

按要求跳过真实微信业务验收。
