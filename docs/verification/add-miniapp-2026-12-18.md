# 添加小程序 SDK 并保留原版 Reqwest 回调的头名

OpenSpec wxjava-1to1-migration-closure T039 · 2026-12-18

## 单包应用

从 [WxRust 构建记录](https://github.com/easy-4-rust/WxRust/actions/workflows/ci.yml)选择本分支成功的 CI，按系统下载 cargo-wxrust-Windows-X64 或 cargo-wxrust-Linux-X64。解压后可直接用完整路径运行，无需安装。以下命令在单包应用的 Cargo.toml 所在目录执行。把工具路径替换为解压位置。

~~~powershell
& 'D:\tools\cargo-wxrust.exe' add miniapp
cargo build
~~~

~~~sh
chmod +x ~/tools/cargo-wxrust
~/tools/cargo-wxrust add miniapp
cargo build
~~~

工具在 PATH 上时也可执行 cargo wxrust add miniapp。已有 WxRust 源码的开发者可在仓库根目录用 cargo build --release --manifest-path tools/cargo_wxrust/Cargo.toml 自行编译工具。默认产物位于 tools/cargo_wxrust/target/release。

首次接入需能获取 Git 和注册表依赖。接入时避免同时执行其他操作更新应用清单和锁文件。检查并提交 Cargo.toml、Cargo.lock。团队后续使用普通 cargo build 或 cargo build --locked 即可，无需安装工具、配置 .cargo、执行 Python 或保留 SDK 检出。

## 变更范围

- 新项目添加 wx-rust-miniapp、wx-rust-common 和根清单的 [patch.crates-io.http]。默认 Git 修订固定为 1705ea9fac3a764646057fb11c46fe536c3164e3。已有小程序 SDK 时保留其依赖声明，要求具备 [T034](multipart-native-case-2026-12-17/README.md) 的捕获逻辑。
- [Cargo 只读取工作区根清单中的补丁](https://doc.rust-lang.org/cargo/reference/overriding-dependencies.html#the-patch-section)。上游 [HeaderName](https://docs.rs/http/latest/http/header/struct.HeaderName.html#method.as_str) 已归一化拼写。仅写普通依赖或执行 cargo add wx-rust-miniapp 无法启用原版回调的逐值保留。工具在添加依赖时显式写入这一项，构建脚本不修改应用文件。
- 来源覆盖作用于整个应用中兼容的 http 依赖。用 cargo tree -p reqwest@0.13 --depth 1 复核，应显示 http v1.6.0 来自 WxRust 的 1705ea9f。工具同时核对公共库和 Reqwest，必要时尝试定向升级兼容的旧版注册表 http。不会自动降级。升级 SDK 或刷新锁文件后应复查来源。
- 多包工作区、已有其他 http 补丁或不兼容的直接 Reqwest 依赖会阻止接入。请保留原有配置。多包应用可参照[工作区方案](portable-reqwest-2026-12-18.md)。无法接受工作区覆盖时，可改用[SDK 请求视图](sdk-only-headers-2026-12-18.md)，该入口需要调整回调类型和构造器。

## 验收

[独立应用测试](../../tools/cargo_wxrust/tests/downstream.rs)复用[原版回调](../../tools/compat/reqwest_original/tests/original.rs)。应用在临时目录中创建，保留原生 HeaderMap、reqwest::Request 和 new_arc_with_interceptors。无覆盖时回环报文将两个值都写成 X-App-Id。添加后分别为 x-App-ID 和 X-APP-ID，retain 删除的值不会发送。

~~~sh
cargo test --manifest-path tools/cargo_wxrust/Cargo.toml
~~~

接入工具的 6 项测试通过，覆盖重复接入、已有 SDK 来源、旧锁更新和冲突回退、多包工作区、客户端版本冲突及原版回调。另用仓库外的应用复用 [T038 上传用例](portable-reqwest-2026-12-18.md)，核对中文字段、独立随机 boundary、WxRust 标识、无自动 Accept、并发及注入客户端。普通构建成功，锁定后离线运行 12 项测试全部通过，应用目录未生成 .cargo。只使用合成数据和回环服务，按要求跳过真实微信业务验收。
