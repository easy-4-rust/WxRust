# 独立应用保留原生上传头名

OpenSpec wxjava-1to1-migration-closure T035 · 2026-12-18

若希望保留原版回调且不运行 Python，参见[纯 Cargo 构建](original-reqwest-2026-12-18.md)。本页旧脚本的默认 Git 模式固定 http 1.5.0，无法接管已解析为 1.6.0 的新项目。使用 --local 可选用当前仓库的 1.6.0，定向更新仅针对低于目标的 1.x 版本。

## 一次接入

应用已依赖本分支的小程序 SDK（a2be710 或之后的兼容版本）。在应用目录用 Python 3.11+ 运行以下命令。路径指向 [WxRust 接入脚本](../../tools/wxrust_headers.py)，默认模式也可单独下载此文件使用。

~~~sh
python ../WxRust/tools/wxrust_headers.py
~~~

脚本找到应用的工作区根目录，向 .cargo/config.toml（或已使用的旧式 .cargo/config）追加项目级配置。Cargo 获取 [http 1.5.0 的固定修订](https://github.com/easy-4-rust/WxRust/tree/a2be7108bf3921b52a59bf7d66cc4f5045cc1d48/vendor/http)，并可能生成或更新 Cargo.lock。脚本核对 wx-rust-common 直接依赖的实际来源。若锁文件仍选择注册表的 http 1.0 至 1.4 系列，脚本尝试仅将对应 http 定向更新至 1.5.0，不降级较新版本。脚本不会改写拦截器、Cargo.toml、全局 Cargo 配置或注册表源码。接入后从应用根目录或其子目录照常运行 cargo build、cargo test。团队和 CI 可随应用锁文件提交该配置，无需每台机器重新运行脚本。

- 只验证时加 --check。使用 --locked 检查已有解析结果，不写配置或锁文件。
- 本地源码模式加 --local，使用当前脚本所在仓库的 vendor/http，相对路径从应用根计算。要求两者位于同一文件系统盘符，并且其他构建机保持相同相对布局。依赖已缓存时可设 CARGO_NET_OFFLINE=true。复验用 --local --check。
- 重复运行不会重复追加。已配置其他 http 补丁时保留原配置。依赖冲突、锁定其他版本或无法访问 Git 时，若无法确认目标来源，接入命令失败，撤回本次新增的配置，并尝试恢复带本次补丁标记的标准 Cargo.lock。接入时请避免同时运行其他修改依赖的命令，完成后核对版本控制中的锁文件差异。
- 取消接入可撤销生成的 patch.crates-io.http 表，并从应用根重新运行 Cargo。不要删除其他项目配置。

## 范围

[Cargo 只采用根工作区的补丁](https://doc.rust-lang.org/cargo/reference/overriding-dependencies.html#the-patch-section)，[配置发现从当前目录向上进行](https://doc.rust-lang.org/cargo/reference/config.html#hierarchical-structure)。从外部目录仅用 --manifest-path 定位应用时，Cargo 可能读不到应用的 .cargo 文件。单独添加 SDK 依赖不会激活此补丁，头名已归一化时无法逆推原拼写。未启用时仍可使用 T033 的扩展方法或显式登记。

补丁影响整个应用工作区中匹配的 http 依赖。仅 SDK 自建的小程序默认 Multipart 上传收集逐值拼写。外部注入客户端沿用 Reqwest。保留范围、额外内存及可恢复信息的限制见 [T034](multipart-native-case-2026-12-17/README.md)。

## 回环验证

使用独立临时工作区和未改动的 phase1_http_oracle.rs。接入前，合成请求中的 X-Api-ID 被发送为 X-Api-Id，x-ORg-Token 被发送为 X-Org-Token。接入后，本地路径与固定 Git 修订两种模式分别运行 11 项测试，覆盖原生写入、重复值、并发隔离、真实 WxRust 标识、无默认 Accept、中文字段、独立随机边界、重试及外部客户端。本地模式先锁定 http 1.4.1，验证定向更新。额外检查配置冲突、硬链接保护、重复执行、只读检查和失败后的配置与锁文件回退。使用本机 HTTP 服务，未调用真实微信。

~~~sh
python tools/compat/check_downstream_headers.py
python tools/compat/check_downstream_headers.py --git
~~~
