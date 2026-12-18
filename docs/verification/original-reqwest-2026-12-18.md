# 原版 Reqwest 上传回调免改源码接入

OpenSpec wxjava-1to1-migration-closure T037 · 2026-12-18

需要普通 cargo build 和免检出接入时，使用 [T038 工作区配置](portable-reqwest-2026-12-18.md)。以下保留本地临时覆盖方式。

## 构建

保留原有依赖、类型导入、HttpRequestInterceptor 和 WxMaServiceImpl::new_arc_with_interceptors。SDK 需包含 T034 的上传捕获逻辑。将本分支 WxRust 检出在应用旁边，或把下面的路径换成实际检出路径。在应用目录执行相应的构建、测试或运行命令。

~~~sh
cargo --config ../WxRust/tools/wxrust-headers.toml build --release
cargo --config ../WxRust/tools/wxrust-headers.toml test
cargo --config ../WxRust/tools/wxrust-headers.toml run
~~~

[配置文件](../../tools/wxrust-headers.toml) 使用 Cargo 的 [paths 本地覆盖](https://doc.rust-lang.org/cargo/reference/overriding-dependencies.html#paths-overrides)。随附的 vendor/http 与配置需保持原相对位置。应用无需新增 .cargo 文件、改 Cargo.toml、运行 Python 或登记头名。已经编译的程序运行时无需 SDK 检出目录。

## 边界

- 仅对带 --config 的 Cargo 调用生效。CI、IDE 或其他构建入口也要传入该参数。独立应用只声明 SDK 依赖，无法更换原版 Reqwest 依赖的 HeaderMap；原名一旦被折叠成小写就无法恢复。
- 覆盖作用于本次构建的依赖图，不能只替换一个回调中的类型。随附实现基于 http 1.6.0。使用前检查应用的 http 版本和来源，尤其是多版本、已有覆盖或要求不同 API 的项目。不要将其当作任意版本的通用替换。如果不能统一来源，可采用 [SDK 请求视图](sdk-only-headers-2026-12-18.md)。
- 已有锁文件可加 --locked。Cargo.lock 不记录这个临时覆盖，复现构建时应同时固定 WxRust 检出修订。用以下命令核对 Reqwest 实际依赖的 http 路径，预期为当前检出的 vendor/http。

~~~sh
cargo --config ../WxRust/tools/wxrust-headers.toml tree -p reqwest --depth 1
~~~

SDK 自建小程序默认上传才收集逐值拼写。外部注入的 Reqwest 客户端保持其连接、代理、头名序列化等行为。已预先小写化的字符串、内置标准头和整表替换的限制见 [T034](multipart-native-case-2026-12-17/README.md)。

## 独立复验

在仓库根执行，独立工作区无应用补丁。第一步仅在没有锁文件时需要。

~~~sh
cargo generate-lockfile --manifest-path tools/compat/reqwest_original/Cargo.toml
cargo --config tools/wxrust-headers.toml test --locked --manifest-path tools/compat/reqwest_original/Cargo.toml --test original --example probe
~~~

[显式原版回调](../../tools/compat/reqwest_original/tests/original.rs) 直接使用 reqwest::Request 和 reqwest::header::HeaderMap。普通构建将两个值都写成 X-App-Id，带配置构建在 retain 删除首值和中间值后分别保留 x-App-ID、X-APP-ID。共用原有的 11 项回环用例验证重试、并发、外部客户端、中文字段、默认无 Accept、WxRust 标识和独立随机边界。使用合成数据，真实微信业务仍为 UNVERIFIED。
