<a id="readme-top"></a>

<div align="center">

# WxRust

**A comprehensive Rust SDK for the WeChat ecosystem, ported from WxJava**

[![MSRV](https://img.shields.io/badge/MSRV-1.89-orange)](#3-rust-baseline)
[![License](https://img.shields.io/badge/license-Apache--2.0-green)](LICENSE)

[English](./README.md) | [简体中文](./README.zh-CN.md)

[Overview](#1-overview) · [Modules](#2-module-map) · [Architecture](#3-architecture) ·
[Quick Start](#5-quick-start) · [Features](#6-cargo-features) ·
[Quality](#8-quality-gates) · [Compatibility](#9-compatibility-with-wxjava) ·
[Contributing](#12-contributing--license)

</div>

---

> **Version**: `0.1.5`<br>
> **MSRV**: Rust `1.89`<br>
> **Edition**: `2024`<br>
> **Workspace Resolver**: `3`<br>
> **Maturity**: Experimental<br>
> **Last verified**: 2026-10-06

## 1. Overview

The four upstream additions (personal virtual payment, CP customer-service knowledge, passenger invoices, and the independent `wx-rust-store` module) are described in the [integration and migration guide](docs/wechat-upstream-capabilities.md).

### 1.1 What is WxRust?

**WxRust is a Rust workspace providing a full-stack SDK for WeChat backend development, covering Official Accounts (MP), Mini Programs, WeChat Pay, WeChat Work (CP), Open Platform, Channels/Shop, and AI Speech.**

It is a semantic port of [WxJava](https://github.com/binarywang/WxJava) (v4.8.4.B), aiming for 100% functional behavior parity while adopting idiomatic Rust patterns.

| Dimension | Value |
|---|---|
| Version | `0.1.5` |
| MSRV / Edition | `1.89` / `2024` |
| unsafe policy | `#![forbid(unsafe_code)]` |
| Async runtime | tokio |
| HTTP client | reqwest (rustls) |
| License | `Apache-2.0` |

### 1.2 What WxRust is NOT

- Not a binary-compatible drop-in for WxJava; API names are preserved but signatures use Rust idioms (`Result`, `Option`, `async fn`).
- Not a thin FFI wrapper; it is a pure Rust reimplementation.
- Not production-ready yet; the project is in experimental/migration phase.

### 1.3 Status Evidence

| Claim | Value | Evidence |
|---|---|---|
| Workspace compiles | cargo check --all-targets passed on Phase 1 working tree | current validation |
| Tests | cargo test --workspace --offline --locked: **5028 passed, 0 failed, 1 ignored** (2026-11-15; D-drive isolated target) | docs/verification/wp03-media-file-compat-2026-11-15.md |
| Clippy | cargo clippy --workspace --all-targets --all-features --offline --locked -- -D warnings passed (2026-11-15) | docs/verification/wp03-media-file-compat-2026-11-15.md |
| Coverage (line) | 39.81% historical snapshot; not re-measured on this working tree | historical cargo llvm-cov report |
| wx-rust-common coverage only | lines 92.94%, functions 72.81%, regions 90.93% (NOT full Workspace) | docs/verification/wp03-common-http-client-xml-2026-11-13.json |
| Java source files dispositioned | 3288 / 3288 (1 PARTIAL, 0 MISSING); not behavior parity | docs/verification/phase1-object-inventory-2026-11-09.md |
| Java declared methods inventoried | 57440; matrix 57440; VERIFIED=0 | docs/verification/phase1-method-matrix-2026-11-09.md |
| Live Java/Rust differential | 30 scenarios: 24 exact values, 3 category-only matches, 3 legacy API differences; overall parity NOT passed | docs/verification/wp03-common-error-2026-11-12.md |
| Live HTTP differential | Historical 7 HTTP scenarios + dynamic interceptor 1/1 equivalent; additive File-download 3/3 semantic/error scenarios equivalent (raw random file names differ); multipart raw-wire still DIFFERENT | docs/verification/wp03-media-file-compat-2026-11-15.md |
| Rust source files | 4541 in current worktree (4536 tracked) | `Get-ChildItem crates -Recurse -Filter '*.rs'` |

## 2. Module Map

| Java Module | Rust Crate | Objects | Scope |
|---|---|---:|---|
| `weixin-java-common` | `wx-rust-common` | 174 | Error model, token engine, HTTP, session, dedup |
| `weixin-java-mp` | `wx-rust-mp` | 428 | Official Accounts API, message router, XML crypto |
| `weixin-java-miniapp` | `wx-rust-miniapp` | 611 | Mini Program code2Session, 50+ sub-services |
| `weixin-java-pay` | `wx-rust-pay` | 570 | WeChat Pay v2/v3, certs, signatures, XML |
| `weixin-java-cp` | `wx-rust-cp` | 595 | WeChat Work, session archive, OA |
| `weixin-java-open` | `wx-rust-open` | 240 | Third-party platform, proxy mp/ma |
| `weixin-java-channel` | `wx-rust-channel` | 618 | Channels / WeChat Shop e-commerce |
| `weixin-java-store` | `wx-rust-store` | — | Independent WeChat Store SDK; no Channel dependency |
| `weixin-java-aispeech` | `wx-rust-aispeech` | 25 | AI Speech |
| `weixin-java-qidian` | `wx-rust-qidian` | 27 | Qidian call center |
| facade | `wx-rust` | — | Feature-gated re-exports |

## 3. Architecture

```text
┌─────────────────────────────────────────────────────────┐
│  Integration (future)  wx-rust-vernal / wx-rust-axum    │
├─────────────────────────────────────────────────────────┤
│  Business Layer  wx-rust-mp / miniapp / pay / cp /       │
│                  open / channel / aispeech / qidian      │
│                  Service traits + sub-domain services    │
├─────────────────────────────────────────────────────────┤
│  Foundation      wx-rust-common                          │
│                  error / config / http / bean / session  │
├─────────────────────────────────────────────────────────┤
│  Facade          wx-rust (feature-gated re-exports)      │
└─────────────────────────────────────────────────────────┘
```

### 3.1 Dependency Rules

- `wx-rust-common` has zero business-crate dependencies.
- Business crates depend only on `common`; no inter-business dependencies.
- Facade does re-exports only; no logic.

### 3.2 Key Java-to-Rust Mappings

| Java Mechanism | Rust Design | Reason |
|---|---|---|
| Inheritance chain (`ServiceImpl -> HttpComponentsImpl -> Base`) | trait + composition | No inheritance in Rust |
| `synchronized` / `ReentrantLock` | `tokio::sync::Mutex` / `RwLock` | Async-native |
| `Gson` | `serde` + `serde_json` | Compile-time zero-cost |
| `Apache HttpClient` / `OkHttp` / `Jodd` | `reqwest` (single backend) | Simplify to one HTTP stack |
| Checked exception | `thiserror` + `Result` | Explicit error propagation |
| `null` | `Option<T>` | Nullability visible in types |
| `ExecutorService` (Router) | `tokio::task::spawn` | Async task scheduling |

## 4. Rust Baseline

| Item | Value | Source |
|---|---|---|
| MSRV | `1.89` | `workspace.package.rust-version` |
| Edition | `2024` | `workspace.package.edition` |
| Resolver | `3` | `[workspace] resolver` |
| Clippy | `-D warnings` | CI |

## 5. Quick Start

### 5.1 Add dependency

```toml
[dependencies]
wx-rust-common = { git = "https://github.com/easy-4-rust/WxRust", branch = "main" }
```

### 5.2 Minimal example

```rust
use wx_rust_common::error::WxError;

fn main() {
    let json = r#"{"errcode":0,"errmsg":"ok"}"#;
    let err = WxError::from_json(json);
    println!("error_code={}", err.error_code);
}
```

### 5.3 Enable a business module

```toml
[dependencies]
wx-rust-mp = { git = "https://github.com/easy-4-rust/WxRust", branch = "main" }
```

### 5.4 Preserve native HeaderMap names on MiniApp uploads

Adding the SDK alone cannot recover casing discarded by the stock `HeaderName` constructor. When native writes and recorded spellings coexist, default uploads check the surviving keys and values to avoid assigning stale spellings to independently rebuilt headers. See the [loopback comparison and limits](docs/verification/independent-header-names-2026-12-21.md).

If your application already builds a template with `UploadRequestExt` and copies its native headers into an upload, a normal `cargo build` with the updated SDK preserves verifiable spellings without an entry macro. A bare normalized `HeaderName` carries no original spelling. See [template reuse and limitations](docs/verification/upload-template-headers-2026-12-21.md).

If a function or module already captures upload headers, updating the SDK also captures supported `HeaderName::try_from`, `from_lowercase`, and explicitly typed local `parse` and `try_into` calls. No new entry macro is needed. See [conversion support and limits](docs/verification/header-conversions-2026-12-21.md).

Add `#[wx_rust_miniapp::preserve_upload_headers]` to the function that creates your interceptor. This captures custom names at supported writes while keeping the original crates.io Request, HeaderMap and function body. Run a normal cargo build without a header environment variable, aliases, tools or patches. See the [attribute example and limits](docs/verification/attribute-headers-2026-12-20.md).

For automatic discovery, replace the module list with `wx_rust_miniapp::auto_upload_modules!();` at the crate root. Use a trusted `src/uploads/` directory. Its direct module roots become private modules at the call site. See [directory selection and rebuild behavior](docs/verification/auto-upload-modules-2026-12-21.md).

For separate files, put the existing module declarations inside `wx_rust_miniapp::upload_modules! { mod factory; mod writer; }` at the crate root. This covers the selected modules and their children without annotating individual functions. See the [multi-file example and limits](docs/verification/upload-modules-2026-12-20.md).

When a helper builds the key, apply the attribute to both the constructor and writer, or once on their enclosing inline module. See [cross-function capture and limits](docs/verification/cross-function-headers-2026-12-20.md) for moving and cloning stock HeaderName values across threads.

If you cannot add the attribute, set WXRUST_MINIAPP_UPLOAD_HEADER_NAMES before starting the application, for example `x-App-ID,X-APP-ID`. A plain cargo build needs no extra setup. The original map normalizes names, so the SDK needs the desired spellings for this option. See [runtime configuration and limits](docs/verification/stock-headers-2026-12-19.md).

To keep existing upload callback source without using a patch, choose the [three Cargo aliases](integrations/headers/dependencies.toml) under dependencies and run cargo build. The aliased reqwest::Request is an SDK request view. Client remains the upstream type. Check [scope and verification](docs/verification/dependency-headers-2026-12-19.md) before switching.

Applications requiring the upstream Request type can start from the [ready-made manifest](integrations/headers/reqwest_app.toml) with a root http patch.

For a single-package app using stock Reqwest 0.13, download the [cargo-wxrust executable from CI](https://github.com/easy-4-rust/WxRust/actions/workflows/ci.yml) and run it once in the application root.

~~~sh
cargo-wxrust add miniapp
cargo build
~~~

This command adds missing SDK dependencies and the required workspace-wide http override to Cargo.toml, then checks the resolved dependencies. Review and commit Cargo.toml and Cargo.lock. Builds need no extra tools, .cargo/config.toml, --config or local SDK checkout. Callbacks and Rust imports stay unchanged.

Cargo ignores overrides in dependencies. Adding the SDK alone cannot preserve original casing in stock Reqwest. See [usage and limitations](docs/verification/add-miniapp-2026-12-18.md), [workspace configuration](docs/verification/portable-reqwest-2026-12-18.md) or the [SDK-only request view](tools/compat/sdk_only/upload.rs).

## 6. Cargo Features

| Feature | Default | Description | Crate |
|---|:---:|---|---|
| `default` | Yes | Core types and traits | `wx-rust-common` |
| `redis` | No | Redis-backed storage (dedup, locks, config) | `wx-rust-common` |

```toml
[dependencies]
wx-rust-common = { version = "0.1.5", default-features = false, features = ["redis"] }
```

## 7. Project Structure

```text
WxRust/
├── Cargo.toml              # Workspace
├── crates/
│   ├── wx-rust/            # Facade (feature-gated)
│   ├── wx-rust-common/     # Foundation
│   ├── wx-rust-mp/         # Official Accounts
│   ├── wx-rust-miniapp/    # Mini Programs
│   ├── wx-rust-pay/        # WeChat Pay
│   ├── wx-rust-cp/         # WeChat Work
│   ├── wx-rust-open/       # Open Platform
│   ├── wx-rust-channel/    # Channels / Shop
│   ├── wx-rust-aispeech/   # AI Speech
│   └── wx-rust-qidian/     # Qidian
├── docs/                   # Architecture, migration, tech stack
├── scripts/                # Audit and generation scripts
├── integration/            # Framework integrations (future)
└── README.md
```

## 8. Quality Gates

### 8.1 Core gates

```bash
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

### 8.2 Coverage

```bash
cargo llvm-cov --workspace --summary-only
```

| Metric | Value |
|---|---|
| Line coverage | 39.81% |
| Function coverage | 25.67% |
| Region coverage | 38.00% |

> Coverage is a signal for gap detection, not a completion authority. Completion authority is the per-module object ledger + semantic table + name consistency check.

## 9. Compatibility with WxJava

### 9.1 Upstream reference

| Item | Value |
|---|---|
| Upstream project | [WxJava](https://github.com/binarywang/WxJava) |
| Pinned version | `4.8.4.B` (commit `a49d6e1`) |
| Authority source | WxJava source, tests, fixtures |
| Rust target | Behavioral parity + idiomatic Rust |
| Non-targets | ABI compatibility, JVM/bytecode/platform-specific classes |

### 9.2 Object migration status

| Java Module | Source files | IMPLEMENTED | PARTIAL | PLATFORM_NA | DEPENDENCY_REUSED | MISSING |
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
| **Total** | **3288** | **2966** | **1** | **231** | **90** | **0** |

These are Java source-file dispositions, not behavior-parity claims. PARTIAL, PLATFORM_NA and DEPENDENCY_REUSED are not VERIFIED.

Method-level inventory: 57,440 declared public/protected methods; 57,440 compatibility rows. Automatic matching has VERIFIED=0. See docs/verification/phase1-method-matrix-2026-11-09.md.

### 9.3 Key semantic mappings

| Java Pattern | Rust Implementation |
|---|---|
| AccessToken double-check lock | `async fn` + `tokio::sync::Mutex` + 3s timeout |
| Execute engine with retry | `loop` + exponential backoff (`1s, 2s, 4s, 8s, 16s`) |
| Token auto-refresh (single retry) | `execute_internal` with `no_auto_refresh` flag |
| Message router (builder pattern) | `WxMpMessageRouter` + `Vec<Rule>` + async dispatch |
| ConfigStorage multi-backend | `trait WxConfigStorage` + memory/Redis implementations |

### 9.4 Explicit non-migration items

| Java Component | Reason | Rust Alternative |
|---|---|---|
| Apache/OkHttp/Jodd HTTP backends | Java HTTP client adapters | `reqwest` unified |
| Gson TypeAdapter | Gson-specific | `serde` derive |
| Native-image config | GraalVM-specific | Rust native binary |
| Solon plugins | JVM framework | No Rust equivalent |

## 10. Documentation

| Document | Path | Purpose |
|---|---|---|
| Migration Roadmap | `docs/MIGRATION_ROADMAP.md` | B0-V6 phase plan |
| Object Mapping | docs/superpowers/data/inventory_java_objects.csv| 3287 object index |
| Semantic Mapping | `docs/SEMANTIC_MAPPING_TABLE.md` | Core call chain / error / serialization |
| Name Consistency | `docs/NAME_CONSISTENCY_CHECK.md` | Java-to-Rust naming |
| Tech Stack | `docs/TECH_STACK_SELECTION.md` | Dependency selection |
| Architecture | `docs/ARCHITECTURE.md` | Component replacement decisions |
| Module Migrations | `docs/migration/<module>/` | Per-module 4-document sets |

## 11. Troubleshooting

| Symptom | Common Cause | Fix |
|---|---|---|
| `cargo check` fails | MSRV too low | Use Rust >= 1.89 |
| Feature compile error | Missing optional dep | Enable required feature |
| Test timeout | Async runtime conflict | Ensure `tokio` features match |

## 12. Contributing & License

Contributions welcome. Before submitting, run:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

This project is licensed under [Apache-2.0](LICENSE).

Upstream: [WxJava](https://github.com/binarywang/WxJava) (Apache-2.0).

---

<div align="center">

[Back to top](#readme-top) · [Issues](https://github.com/easy-4-rust/WxRust/issues)

</div>
