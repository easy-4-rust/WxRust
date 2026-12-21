<a id="readme-top"></a>

<div align="center">

# WxRust

**面向微信生态的 Rust 全栈 SDK，移植自 WxJava**

本次新增个人主体虚拟支付、企业微信客服知识库、旅客运输电子发票和独立 `wx-rust-store` 模块，详见[接入与迁移指南](docs/wechat-upstream-capabilities.md)。旧 Channel 接口继续可用。

[![MSRV](https://img.shields.io/badge/MSRV-1.89-orange)](#3-rust-基线)
[![License](https://img.shields.io/badge/license-Apache--2.0-green)](LICENSE)

[English](./README.md) | [简体中文](./README.zh-CN.md)

[定位](#1-项目定位) · [模块](#2-模块总览) · [架构](#3-架构设计) ·
[快速开始](#5-快速开始) · [Features](#6-cargo-features) ·
[质量门禁](#8-质量门禁) · [兼容性](#9-与-wxjava-的兼容性) ·
[贡献](#12-贡献与许可证)

</div>

---

> **版本**：`0.1.5`<br>
> **MSRV**：Rust `1.89`<br>
> **Edition**：`2024`<br>
> **Workspace Resolver**：`3`<br>
> **成熟度**：实验性<br>
> **最后核验**：2026-10-06

## 1. 项目定位

### 1.1 是什么

**WxRust 是一个 Rust workspace，提供微信后端开发全场景 SDK，覆盖公众号（MP）、小程序、微信支付、企业微信（CP）、开放平台、视频号/小店和 AI 语音。**

它是 [WxJava](https://github.com/binarywang/WxJava)（v4.8.4.B）的语义移植版，目标是 100% 功能行为对齐，同时采用惯用 Rust 模式。

| 维度 | 值 |
|---|---|
| 版本 | `0.1.5` |
| MSRV / Edition | `1.89` / `2024` |
| unsafe 策略 | `#![forbid(unsafe_code)]` |
| 异步运行时 | tokio |
| HTTP 客户端 | reqwest（rustls） |
| 许可证 | `Apache-2.0` |

### 1.2 不是什么

- 不是 WxJava 的二进制兼容替代品；API 名称保留但签名使用 Rust 惯用法（`Result`、`Option`、`async fn`）。
- 不是 FFI 薄封装；是纯 Rust 重新实现。
- 尚未达到生产就绪状态；项目处于实验性/迁移阶段。

### 1.3 状态证据

| 声明 | 当前值 | 证据 |
|---|---|---|
| workspace 可编译 | Phase 1 工作区 cargo check --all-targets 通过 | 当前验证 |
| 测试 | cargo test --workspace --offline --locked：**5028 通过、0 失败、1 忽略**（2026-11-15；D 盘独立构建目录） | docs/verification/wp03-media-file-compat-2026-11-15.md |
| Clippy | cargo clippy --workspace --all-targets --all-features --offline --locked -- -D warnings 通过（2026-11-15） | docs/verification/wp03-media-file-compat-2026-11-15.md |
| 行覆盖率 | 39.81% 为历史快照，本工作区尚未重新测量 | 历史 cargo llvm-cov 报告 |
| wx-rust-common 单包覆盖率 | 行 92.94%、函数 72.81%、Region 90.93%（非整个 Workspace） | docs/verification/wp03-common-http-client-xml-2026-11-13.json |
| Java 主源码文件处置 | 3288 / 3288（1 PARTIAL，0 MISSING）；不代表行为兼容 | docs/verification/phase1-object-inventory-2026-11-09.md |
| Java 声明方法清点 | 57440；方法矩阵 57440；VERIFIED=0 | docs/verification/phase1-method-matrix-2026-11-09.md |
| Java/Rust 真实差分 | 30 场景：24 个完整值一致、3 个仅错误类别一致、3 个旧 API 差异；整体兼容未通过 | docs/verification/wp03-common-error-2026-11-12.md |
| Java/Rust HTTP 差分 | 原有 7 场景和动态拦截器单场景通过；新增文件式下载 3/3 语义/错误类别场景一致（原始随机文件名不同）；两类 Multipart Raw Wire 仍 DIFFERENT | docs/verification/wp03-media-file-compat-2026-11-15.md |
| Rust 源文件数 | 当前工作树 4541（Git 已跟踪 4536） | `Get-ChildItem crates -Recurse -Filter '*.rs'` |

## 2. 模块总览

| Java 模块 | Rust crate | 对象数 | 业务范围 |
|---|---|---:|---|
| `weixin-java-common` | `wx-rust-common` | 174 | 错误模型、token 执行引擎、HTTP、会话、重复检查 |
| `weixin-java-mp` | `wx-rust-mp` | 428 | 公众号 API、消息路由、XML 加解密 |
| `weixin-java-miniapp` | `wx-rust-miniapp` | 611 | 小程序 code2Session、50+ 子服务 |
| `weixin-java-pay` | `wx-rust-pay` | 570 | 微信支付 v2/v3、证书、签名、XML |
| `weixin-java-cp` | `wx-rust-cp` | 595 | 企业微信、会话存档、OA |
| `weixin-java-open` | `wx-rust-open` | 240 | 第三方平台、代 mp/ma |
| `weixin-java-channel` | `wx-rust-channel` | 618 | 视频号/微信小店电商 |
| `weixin-java-aispeech` | `wx-rust-aispeech` | 25 | AI 语音 |
| `weixin-java-qidian` | `wx-rust-qidian` | 27 | 企点呼叫中心 |
| facade | `wx-rust` | — | Feature 门控重导出 |

## 3. 架构设计

```text
┌─────────────────────────────────────────────────────────┐
│  集成层（后续）  wx-rust-vernal / wx-rust-axum            │
├─────────────────────────────────────────────────────────┤
│  业务层  wx-rust-mp / miniapp / pay / cp / open /        │
│          channel / aispeech / qidian                     │
│          门面 Service trait + 子域 Service                │
├─────────────────────────────────────────────────────────┤
│  基础层  wx-rust-common                                  │
│          error / config / http / bean / session          │
├─────────────────────────────────────────────────────────┤
│  Facade  wx-rust（feature 门控重导出）                     │
└─────────────────────────────────────────────────────────┘
```

### 3.1 依赖规则

- `wx-rust-common` 不依赖任何业务 crate。
- 业务 crate 仅依赖 `common`；业务 crate 之间不互相依赖。
- Facade 只做重导出，不含逻辑。

### 3.2 Java→Rust 关键映射

| Java 机制 | Rust 设计 | 原因 |
|---|---|---|
| 继承链（`ServiceImpl -> HttpComponentsImpl -> Base`） | trait + 组合 | Rust 无继承 |
| `synchronized` / `ReentrantLock` | `tokio::sync::Mutex` / `RwLock` | 原生异步 |
| `Gson` | `serde` + `serde_json` | 编译期零成本 |
| `Apache HttpClient` / `OkHttp` / `Jodd` | `reqwest`（单一后端） | 简化为一个 HTTP 栈 |
| checked exception | `thiserror` + `Result` | 显式错误传播 |
| `null` | `Option<T>` | 空值在类型中可见 |
| `ExecutorService`（Router） | `tokio::task::spawn` | 异步任务调度 |

## 4. Rust 基线

| 项目 | 值 | 来源 |
|---|---|---|
| MSRV | `1.89` | `workspace.package.rust-version` |
| Edition | `2024` | `workspace.package.edition` |
| Resolver | `3` | `[workspace] resolver` |
| Clippy | `-D warnings` | CI |

## 5. 快速开始

### 5.1 添加依赖

```toml
[dependencies]
wx-rust-common = { git = "https://github.com/easy-4-rust/WxRust", branch = "main" }
```

### 5.2 最小示例

```rust
use wx_rust_common::error::WxError;

fn main() {
    let json = r#"{"errcode":0,"errmsg":"ok"}"#;
    let err = WxError::from_json(json);
    println!("error_code={}", err.error_code);
}
```

### 5.3 启用业务模块

```toml
[dependencies]
wx-rust-mp = { git = "https://github.com/easy-4-rust/WxRust", branch = "main" }
```

### 5.4 小程序上传保留原生 HeaderMap 头名

仅添加 SDK 无法还原原版 `HeaderName` 构造时丢弃的大小写。混用原生写入和已有拼写记录时，默认上传会核验最终保留的键和值，避免独立重建的头继承旧拼写。见[无来源键的回环对照和限制](docs/verification/independent-header-names-2026-12-21.md)。

已有模板通过 `UploadRequestExt` 写入头名、拦截器再复制原生头表时，升级 SDK 后普通 `cargo build` 即可自动复用能核验的拼写，入口无需加宏。完全由原版 `HeaderName` 归一化且没有来源记录的名称仍按原规则发送。详见[模板复用条件与回环测试](docs/verification/upload-template-headers-2026-12-21.md)。

已启用头名捕获的函数或模块升级 SDK 后，还能在 `HeaderName::try_from`、`from_lowercase` 和显式类型的局部 `parse`、`try_into` 转换前保留原名，无需新增入口宏。见[支持的转换及限制](docs/verification/header-conversions-2026-12-21.md)。

在创建拦截器的函数上增加一行 `#[wx_rust_miniapp::preserve_upload_headers]`，即可在写入时捕获原版 HeaderMap 的自定义头名。保留原版 reqwest::Request 和函数体，普通 cargo build 无需头名环境变量、别名、额外工具或补丁。支持的写法见[函数属性示例及限制](docs/verification/attribute-headers-2026-12-20.md)。

如需自动发现，在包入口用 `wx_rust_miniapp::auto_upload_modules!();` 替换模块清单。宏将可信的 `src/uploads/` 目录下的直接模块根加载为调用处的私有模块。详见[目录选择和增量构建说明](docs/verification/auto-upload-modules-2026-12-21.md)。

多个独立文件可以在包入口统一声明 `wx_rust_miniapp::upload_modules! { mod factory; mod writer; }`，替换原来的模块声明。选中模块及其子模块内的工厂和拦截器无需逐个标注。详见[跨文件示例与边界](docs/verification/upload-modules-2026-12-20.md)。

头名由其他函数构造时，给构造函数和写入函数分别添加 `#[wx_rust_miniapp::preserve_upload_headers]`，或在共同的内联模块上只加一次。跨线程移动、克隆和借用原版 HeaderName 的示例及限制见[跨函数捕获](docs/verification/cross-function-headers-2026-12-20.md)。

若无法添加函数属性，可在应用启动前通过环境变量 WXRUST_MINIAPP_UPLOAD_HEADER_NAMES 指定固定拼写，例如 `x-App-ID,X-APP-ID`。普通 cargo build 无需配置。原版头表已经归一化名称，SDK 无法自动还原任意拼写。详见[原版回调的部署设置](docs/verification/stock-headers-2026-12-19.md)。

保留现有上传拦截器源码且不使用补丁时，在 Cargo.toml 的 dependencies 下选用[三个依赖别名](integrations/headers/dependencies.toml)，直接执行 cargo build。别名中的 reqwest::Request 是 SDK 请求视图，Client 仍为原版。请先查看[兼容范围与验证](docs/verification/dependency-headers-2026-12-19.md)。

需要 crates.io 原版 Request 类型时，新项目可采用[预置根清单](integrations/headers/reqwest_app.toml)，其中已包含 http 补丁。

单包应用使用原版 Reqwest 0.13 时，从 [CI 构建产物](https://github.com/easy-4-rust/WxRust/actions/workflows/ci.yml)下载并解压 cargo-wxrust，在应用根目录执行一次添加命令，之后正常构建。

~~~sh
cargo-wxrust add miniapp
cargo build
~~~

命令自动在根 Cargo.toml 补齐 SDK 依赖和工作区级 http 来源覆盖，核对解析结果。检查并提交 Cargo.toml 和 Cargo.lock 后，团队和 CI 无需该工具、.cargo/config.toml、--config 或 SDK 检出目录。保留原版 reqwest::Request、HeaderMap 和原构造器。

Cargo 会忽略依赖包中的补丁，仅添加普通 SDK 依赖无法保留原版 Reqwest 的头名拼写。详见[免手工配置接入](docs/verification/add-miniapp-2026-12-18.md)、[工作区配置](docs/verification/portable-reqwest-2026-12-18.md)和[仅依赖 SDK 的请求视图](docs/verification/sdk-only-headers-2026-12-18.md)。

## 6. Cargo Features

| Feature | 默认 | 说明 | Crate |
|---|:---:|---|---|
| `default` | 是 | 核心类型与 trait | `wx-rust-common` |
| `redis` | 否 | Redis 存储（重复检查/分布式锁/配置存储） | `wx-rust-common` |

```toml
[dependencies]
wx-rust-common = { version = "0.1.5", default-features = false, features = ["redis"] }
```

## 7. 项目结构

```text
WxRust/
├── Cargo.toml              # Workspace
├── crates/
│   ├── wx-rust/            # Facade（feature 门控）
│   ├── wx-rust-common/     # 基础层
│   ├── wx-rust-mp/         # 公众号
│   ├── wx-rust-miniapp/    # 小程序
│   ├── wx-rust-pay/        # 微信支付
│   ├── wx-rust-cp/         # 企业微信
│   ├── wx-rust-open/       # 开放平台
│   ├── wx-rust-channel/    # 视频号/小店
│   ├── wx-rust-aispeech/   # AI 语音
│   └── wx-rust-qidian/     # 企点
├── docs/                   # 架构、迁移、技术选型
├── scripts/                # 审计与生成脚本
├── integration/            # 框架集成（后续）
└── README.md
```

## 8. 质量门禁

### 8.1 基础门禁

```bash
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

### 8.2 覆盖率

```bash
cargo llvm-cov --workspace --summary-only
```

| 指标 | 值 |
|---|---|
| 行覆盖率 | 39.81% |
| 函数覆盖率 | 25.67% |
| 区域覆盖率 | 38.00% |

> 覆盖率是缺口发现的信号指标，不是完成权威。完成权威是模块对象台账 + 语义表 + 名称一致性检查。

## 9. 与 WxJava 的兼容性

### 9.1 上游参考

| 项目 | 值 |
|---|---|
| 上游项目 | [WxJava](https://github.com/binarywang/WxJava) |
| 固定版本 | `4.8.4.B`（commit `a49d6e1`） |
| 权威来源 | WxJava 源码、测试、fixtures |
| Rust 目标 | 行为等价 + 惯用 Rust |
| 非目标 | ABI 兼容、JVM/字节码/平台专属类 |

### 9.2 对象迁移状态

| Java 模块 | 主源码文件 | IMPLEMENTED | PARTIAL | PLATFORM_NA | DEPENDENCY_REUSED | MISSING |
|---|---:|---:|---:|---:|---:|---:|
| common | 174 | 81 | 0 | 75 | 18 | 0 |
| mp | 428 | 347 | 0 | 44 | 37 | 0 |
| miniapp | 611 | 559 | 0 | 42 | 10 | 0 |
| pay | 570 | 555 | 0 | 14 | 1 | 0 |
| cp | 595 | 565 | 1 | 20 | 9 | 0 |
| open | 240 | 213 | 0 | 17 | 10 | 0 |
| channel | 618 | 603 | 0 | 11 | 4 | 0 |
| aispeech | 25 | 23 | 0 | 2 | 0 | 0 |
| qidian | 27 | 20 | 0 | 6 | 1 | 0 |
| **合计** | **3288** | **2966** | **1** | **231** | **90** | **0** |

以上是 Java 主源码文件的处置统计，不是行为兼容结论。PARTIAL、PLATFORM_NA、DEPENDENCY_REUSED 均不能视为 VERIFIED。

方法级清点：57,440 条 public/protected 声明方法，兼容矩阵 57,440 行，自动映射 VERIFIED=0。详见 docs/verification/phase1-method-matrix-2026-11-09.md。

### 9.3 关键语义映射

| Java 模式 | Rust 实现 |
|---|---|
| AccessToken 双重检查锁 | `async fn` + `tokio::sync::Mutex` + 3s 超时 |
| 请求执行引擎 + 重试 | `loop` + 指数退避（`1s, 2s, 4s, 8s, 16s`） |
| Token 自动刷新（单次重试） | `execute_internal` + `no_auto_refresh` 标志 |
| 消息路由（builder 模式） | `WxMpMessageRouter` + `Vec<Rule>` + async 分发 |
| ConfigStorage 多后端 | `trait WxConfigStorage` + 内存/Redis 实现 |

### 9.4 明确不迁移项

| Java 组件 | 原因 | Rust 替代 |
|---|---|---|
| Apache/OkHttp/Jodd HTTP 后端 | Java HTTP 客户端适配层 | `reqwest` 统一 |
| Gson TypeAdapter | Gson 专属 | `serde` derive |
| Native-image 配置 | GraalVM 专属 | Rust 原生二进制 |
| Solon 插件 | JVM 框架 | 无 Rust 对应 |

## 10. 文档

| 文档 | 路径 | 用途 |
|---|---|---|
| 迁移路线图 | `docs/MIGRATION_ROADMAP.md` | B0-V6 阶段规划 |
| 对象级对照表 | docs/superpowers/data/inventory_java_objects.csv| 3287 对象索引 |
| 语义迁移对照表 | `docs/SEMANTIC_MAPPING_TABLE.md` | 核心调用链/错误/序列化 |
| 名称一致性检查 | `docs/NAME_CONSISTENCY_CHECK.md` | Java→Rust 命名一致性 |
| 技术选型 | `docs/TECH_STACK_SELECTION.md` | 依赖选型决策 |
| 架构设计 | `docs/ARCHITECTURE.md` | 组件替换决策 |
| 模块迁移文档 | `docs/migration/<module>/` | 每模块 4 件套 |

## 11. 故障排查

| 症状 | 常见原因 | 处理 |
|---|---|---|
| `cargo check` 失败 | MSRV 过低 | 使用 Rust >= 1.89 |
| Feature 编译错误 | 可选依赖缺失 | 启用对应 feature |
| 测试超时 | 异步运行时冲突 | 确保 `tokio` features 匹配 |

## 12. 贡献与许可证

欢迎贡献。提交前请运行：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

本项目采用 [Apache-2.0](LICENSE) 许可证。

上游来源：[WxJava](https://github.com/binarywang/WxJava)（Apache-2.0）。

---

<div align="center">

[返回顶部](#readme-top) · [Issues](https://github.com/easy-4-rust/WxRust/issues)

</div>
