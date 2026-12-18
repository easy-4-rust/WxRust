# 原版 Reqwest 回调使用普通 Cargo 构建

OpenSpec wxjava-1to1-migration-closure T038 · 2026-12-18

## 一次接入

1. 应用继续使用含 T034 捕获逻辑的 WxRust、原版 reqwest::Request 和 WxMaServiceImpl::new_arc_with_interceptors。SDK 可使用 Git 依赖，见[独立工作区的依赖声明](../../tools/compat/reqwest_portable/Cargo.toml)。其中 bin 和 test 的相对路径仅复用仓库的验收源码。
2. 将[配置文件](../../tools/compat/reqwest_portable/.cargo/config.toml)保存为应用工作区根下的 .cargo/config.toml。已有 .cargo/config 或 .cargo/config.toml 时，合并到正在使用的文件。若已覆盖 http，先核对来源，避免重复定义或覆盖原设置。
3. 在应用根目录运行下列命令。首次允许 Cargo 更新锁文件并缓存 Git 依赖。检查后将配置和应用的 Cargo.lock 一起提交。其他开发者和 CI 正常构建，无需维护本地 SDK 目录。

~~~sh
cargo build
cargo tree -p reqwest --depth 1
cargo build --locked
~~~

Reqwest 的直接依赖应显示 http v1.6.0 来自 easy-4-rust/WxRust，修订为 1705ea9f。若显示 crates.io、提示补丁未使用或锁文件选中了其他版本，先检查版本约束和锁定来源。实测旧锁文件选用 http 1.5.0 时构建成功，但仍使用原版头表。确认应用允许升级后，执行 cargo update -p http@1.5.0 --precise 1.6.0，再运行 cargo tree 复查。定向更新后原版回调测试通过。

## 首次添加 SDK 时一起接入

独立应用首次引入 SDK 时，也可以把下列整段一次加入应用根 Cargo.toml，直接执行 cargo build。这一方式已通过原版回调测试，最后一节是必需的工作区补丁，使用此方式无需再添加 .cargo/config.toml。仅适用于根清单本身有 package 且尚未声明这些依赖或覆盖的项目。已接入 SDK 或使用虚拟工作区时，优先采用上面的配置文件方式。

~~~toml
[dependencies.wx-rust-miniapp]
git = "https://github.com/easy-4-rust/WxRust"
rev = "1705ea9fac3a764646057fb11c46fe536c3164e3"

[dependencies.wx-rust-common]
git = "https://github.com/easy-4-rust/WxRust"
rev = "1705ea9fac3a764646057fb11c46fe536c3164e3"

[patch.crates-io.http]
git = "https://github.com/easy-4-rust/WxRust"
rev = "1705ea9fac3a764646057fb11c46fe536c3164e3"
~~~

## 适用范围

- [Cargo 补丁规则](https://doc.rust-lang.org/cargo/reference/overriding-dependencies.html#the-patch-section)只接受根清单或构建配置中的覆盖。只添加 SDK 依赖无法改变原版 Reqwest 所用的 http。标准 HeaderMap 写入后已经丢失原始大小写。该文件让工作区中兼容的 crates.io 依赖共同使用带捕获功能的 http，更新 SDK 时也应复核固定修订。
- [Cargo 从执行目录向上发现配置](https://doc.rust-lang.org/cargo/reference/config.html#hierarchical-structure)。从应用外部单独传 --manifest-path 无法加载应用内的配置。请将 CI 和 IDE 的工作目录设在该工作区内。
- SDK 自建小程序默认上传才收集逐值拼写。注入客户端仍使用 Reqwest。预先小写化的名称、标准头和整表替换等限制见 [T034](multipart-native-case-2026-12-17/README.md)。无法接受工作区覆盖时可选用 [SDK 请求视图](sdk-only-headers-2026-12-18.md)，需调整回调类型及构造入口。

## 验证记录

独立应用保留[原版回调源码](../../tools/compat/reqwest_original/tests/original.rs)与依赖声明。使用原版 http 时，retain 后两个值的头名都变为 X-App-Id。加入配置并沿用已有锁文件重新解析，回环报文分别保留 x-App-ID 和 X-APP-ID，已删除的值没有发送。另以 SDK 分支依赖搭配固定修订的 http，原版回调测试同样通过。

在仓库之外另建应用，仅复制测试源码、夹具、配置和清单，SDK 由 Cargo 从 Git 获取。普通构建成功，锁定后离线运行 12 项测试全部通过。覆盖中文字段、独立随机 boundary、WxRust 标识、默认无 Accept、并发、重试与外部客户端。仓库内可按以下命令复验。

~~~sh
cd tools/compat/reqwest_portable
cargo build
cargo test --locked --offline
~~~

测试只访问回环服务，真实微信业务验收按要求跳过。
