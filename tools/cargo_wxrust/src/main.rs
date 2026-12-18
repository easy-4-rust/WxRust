//! 显式添加 SDK，普通构建不运行此工具。对应 Java: HttpRequestInterceptor 的接入配置。
#![forbid(unsafe_code)]

use std::error::Error;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::{env, fs};
use toml_edit::{DocumentMut, Item};

mod transaction;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const REPO: &str = "https://github.com/easy-4-rust/WxRust";
const REV: &str = "1705ea9fac3a764646057fb11c46fe536c3164e3";
const HTTP: &str = "1.6.0";

fn cargo(args: &[&str]) -> Result<String> {
    let output = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn has_http_override(doc: &DocumentMut) -> bool {
    doc.get("patch")
        .and_then(|p| p.get("crates-io"))
        .and_then(Item::as_table_like)
        .is_some_and(|patch| {
            patch.iter().any(|(name, spec)| {
                name == "http" || spec.get("package").and_then(Item::as_str) == Some("http")
            })
        })
}

fn check_config(directory: &Path) -> Result<()> {
    for name in ["config", "config.toml"] {
        let path = directory.join(name);
        if path.try_exists()? {
            let config = fs::read_to_string(&path)?.parse::<DocumentMut>()?;
            if has_http_override(&config) {
                return Err(format!("{} 已覆盖 http，保留原配置", path.display()).into());
            }
        }
    }
    Ok(())
}

fn plan(before: &str) -> Result<String> {
    let doc = before.parse::<DocumentMut>()?;
    if !doc.contains_key("package") {
        return Err("请在独立应用根目录运行，暂不修改虚拟工作区".into());
    }
    let mut after = before.to_owned();
    let newline = if before.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut append = |key: &str| {
        after.push_str(
            &format!("\n[{key}]\ngit = \"{REPO}\"\nrev = \"{REV}\"\n").replace('\n', newline),
        );
    };
    let deps = doc.get("dependencies");
    let has = |name: &str| {
        deps.and_then(Item::as_table_like).is_some_and(|d| {
            d.iter().any(|(key, spec)| {
                spec.get("package").and_then(Item::as_str).unwrap_or(key) == name
            })
        })
    };
    // 已有小程序 SDK 时继续用它选定的公共库，避免混入第二份同名 Rust 类型。
    if !has("wx-rust-miniapp") {
        append("dependencies.wx-rust-miniapp");
        if !has("wx-rust-common") {
            append("dependencies.wx-rust-common");
        }
    }
    if has_http_override(&doc) {
        let http = doc
            .get("patch")
            .and_then(|p| p.get("crates-io"))
            .and_then(|c| c.get("http"));
        let attr = |key: &str| http.and_then(|h| h.get(key)).and_then(Item::as_str);
        if attr("git") != Some(REPO) || attr("rev") != Some(REV) {
            return Err("根清单已有其他 http 覆盖，未修改".into());
        }
    } else {
        append("patch.crates-io.http");
    }
    // 先验证合并后的 TOML，避免覆盖内联表、同名别名等已有声明。
    after.parse::<DocumentMut>()?;
    Ok(after)
}

fn verify(locked: bool) -> Result<()> {
    // 同时验证原版 Reqwest 和 SDK，避免只匹配 SDK 自带的另一份 http。
    let mut args = vec![
        "tree",
        "--color",
        "never",
        "--prefix",
        "none",
        "--depth",
        "1",
        "--edges",
        "normal",
        "-p",
        "reqwest@0.13",
        "-p",
        "wx-rust-common",
    ];
    if locked {
        args.push("--locked");
    }
    let tree = cargo(&args)?;
    let expected = format!("http v{HTTP} ({REPO}?rev={REV}#{})", &REV[..8]);
    let mut count = 0;
    for line in tree.lines().filter(|l| l.starts_with("http v")) {
        if line.trim_end_matches(" (*)") == expected {
            count += 1;
            continue;
        }
        // 只升级已锁定的旧版注册表 http，不自动降级或更换其他 Git/路径来源。
        if !locked
            && let Some(version) = line.trim_end_matches(" (*)").strip_prefix("http v1.")
            && let Some((minor, patch)) = version.split_once('.')
            && minor.parse::<u32>().is_ok_and(|m| m < 6)
            && patch.parse::<u32>().is_ok()
        {
            cargo(&[
                "update",
                "-p",
                &format!("http@1.{version}"),
                "--precise",
                HTTP,
            ])?;
            return verify(true);
        }
        return Err(format!("未选中 WxRust 的 http {HTTP}，实际为 {line}").into());
    }
    if count != 2 {
        return Err("无法确认 Reqwest 和 wx-rust-common 的 http 来源".into());
    }
    // 应用可另外依赖旧版 Reqwest，不能只验证 SDK 的传递依赖。
    let direct = cargo(&[
        "tree",
        "--locked",
        "--color",
        "never",
        "--depth",
        "1",
        "--prefix",
        "depth",
        "--edges",
        "normal",
        "--no-dedupe",
    ])?;
    let sdk = tree
        .lines()
        .find(|l| l.starts_with("reqwest v0.13."))
        .ok_or("未找到 SDK 的 Reqwest")?;
    for dependency in direct.lines().filter_map(|l| l.strip_prefix('1')) {
        if dependency.starts_with("reqwest v") && dependency != sdk {
            return Err(format!("应用的 {dependency} 与 SDK 的 {sdk} 类型不同").into());
        }
    }
    Ok(())
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args != ["wxrust", "add", "miniapp"] && args != ["add", "miniapp"] {
        return Err("用法：cargo wxrust add miniapp".into());
    }
    let dir = env::current_dir()?;
    // 先判断作用域，不给同一工作区的其他成员添加全局来源覆盖。
    let metadata: serde_json::Value =
        serde_json::from_str(&cargo(&["metadata", "--format-version", "1", "--no-deps"])?)?;
    let root = metadata["workspace_root"].as_str().ok_or("找不到工作区")?;
    if fs::canonicalize(root)? != dir.canonicalize()?
        || metadata["workspace_members"].as_array().map(Vec::len) != Some(1)
    {
        return Err("仅支持在单包应用根目录运行".into());
    }
    for parent in dir.ancestors() {
        check_config(&parent.join(".cargo"))?;
    }
    if let Some(home) = env::var_os("CARGO_HOME")
        .map(Into::into)
        .or_else(|| env::home_dir().map(|p| p.join(".cargo")))
    {
        check_config(&home)?;
    }
    transaction::apply(plan, || verify(false))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => {
            println!(
                "已核对小程序 SDK 和 Reqwest 的 http 来源。请检查 Cargo.toml、Cargo.lock 并运行 cargo build。"
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("WxRust 接入失败：{error}");
            ExitCode::FAILURE
        }
    }
}
