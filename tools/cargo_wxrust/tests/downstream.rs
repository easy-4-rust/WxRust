//! 使用原版 Reqwest 类型，在不继承 SDK 工作区配置的独立应用中验收。
use std::{fs, path::Path, process::Command};

fn cargo(dir: &Path, args: &[&str]) {
    let result = Command::new(env!("CARGO"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn add(dir: &Path, ok: bool) {
    let result = Command::new(env!("CARGO_BIN_EXE_cargo-wxrust"))
        .args(["wxrust", "add", "miniapp"])
        .current_dir(dir)
        .output()
        .unwrap();
    assert_eq!(
        result.status.success(),
        ok,
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

const APP: &str = r#"[workspace]
[package]
name = "unchanged-upload"
version = "0.0.0"
edition = "2024"

[dependencies]
# 用户的客户端配置原样保留
reqwest = { version = "0.13", default-features = false }
tokio = { version = "1", features = ["macros", "net", "rt", "time", "io-util"] }
"#;

fn app() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(dir.join("src/main.rs"), "fn main() { println!(\"app\"); }").unwrap();
    fs::write(dir.join("Cargo.toml"), APP).unwrap();
    tmp
}

#[test]
fn upgrade_existing_lock_and_reject_incompatible_pin() {
    let tmp = app();
    let dir = tmp.path();
    let manifest = dir.join("Cargo.toml");
    let pinned = format!("{APP}http = \"=1.5.0\"\n");
    fs::write(&manifest, &pinned).unwrap();
    cargo(dir, &["generate-lockfile"]);
    let original_lock = fs::read(dir.join("Cargo.lock")).unwrap();
    add(dir, false);
    assert_eq!(fs::read_to_string(&manifest).unwrap(), pinned);
    assert_eq!(fs::read(dir.join("Cargo.lock")).unwrap(), original_lock);

    // 放宽应用约束，保留之前的锁文件，应只更新旧版 http。
    fs::write(&manifest, APP).unwrap();
    add(dir, true);
    let lock = fs::read_to_string(dir.join("Cargo.lock")).unwrap();
    assert!(!lock.contains("name = \"http\"\nversion = \"1.5.0\""));
    assert!(lock.contains("name = \"http\"\nversion = \"1.6.0\"\nsource = \"git+"));
}

#[test]
fn existing_miniapp_keeps_its_dependency_source() {
    let tmp = app();
    let dir = tmp.path();
    let manifest = dir.join("Cargo.toml");
    let before = format!(
        "{APP}wx-rust-miniapp = {{ git = \"https://github.com/easy-4-rust/WxRust\", rev = \"be9913193850ecb4c479405801b436f0c9221b55\" }}\n"
    );
    fs::write(&manifest, &before).unwrap();
    add(dir, true);
    let after = fs::read_to_string(&manifest).unwrap();
    assert!(after.starts_with(&before));
    assert!(!after.contains("[dependencies.wx-rust-common]"));
}

#[test]
fn unchanged_original_callback() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("src")).unwrap();
    fs::create_dir(dir.join("tests")).unwrap();
    fs::write(dir.join("src/main.rs"), "fn main() { println!(\"{}\", std::any::type_name::<wx_rust_miniapp::api::r#impl::WxMaServiceImpl>()); }").unwrap();
    let original = include_str!("../../compat/reqwest_original/tests/original.rs");
    fs::write(dir.join("tests/original.rs"), original).unwrap();
    let manifest = dir.join("Cargo.toml");
    fs::write(&manifest, APP).unwrap();
    add(dir, true);
    let first = fs::read_to_string(&manifest).unwrap();
    assert!(first.starts_with(APP));
    assert!(first.contains("[patch.crates-io.http]"));
    cargo(dir, &["build"]);
    cargo(dir, &["test", "--locked", "--offline"]);
    let lock = fs::read(dir.join("Cargo.lock")).unwrap();
    add(dir, true);
    assert_eq!(fs::read(dir.join("Cargo.lock")).unwrap(), lock);
    assert_eq!(fs::read_to_string(manifest).unwrap(), first);
    assert_eq!(
        fs::read_to_string(dir.join("tests/original.rs")).unwrap(),
        original
    );
    assert!(!dir.join(".cargo").exists());
}

#[test]
fn reject_multi_package_root() {
    let tmp = app();
    let dir = tmp.path();
    fs::create_dir_all(dir.join("member/src")).unwrap();
    fs::write(
        dir.join("member/Cargo.toml"),
        "[package]\nname='member'\nversion='1.0.0'\n",
    )
    .unwrap();
    fs::write(dir.join("member/src/lib.rs"), "pub const VALUE: u32 = 1;").unwrap();
    let manifest = dir.join("Cargo.toml");
    let before = APP.replace("[workspace]", "[workspace]\nmembers = ['member']");
    fs::write(&manifest, &before).unwrap();
    add(dir, false);
    assert_eq!(fs::read_to_string(manifest).unwrap(), before);
    assert!(!dir.join("Cargo.lock").exists());
}

#[test]
fn reject_incompatible_direct_reqwest() {
    let tmp = app();
    let dir = tmp.path();
    let manifest = dir.join("Cargo.toml");
    let before = APP.replace("0.13", "0.12");
    fs::write(&manifest, &before).unwrap();
    add(dir, false);
    assert_eq!(fs::read_to_string(manifest).unwrap(), before);
    assert!(!dir.join("Cargo.lock").exists());
}

#[test]
fn conflicts_leave_application_untouched() {
    for file in ["Cargo.toml", ".cargo/config", ".cargo/config.toml"] {
        let tmp = app();
        let dir = tmp.path();
        fs::create_dir(dir.join(".cargo")).unwrap();
        let before = format!(
            "{}[patch.crates-io]\ncustom = {{ package = 'http', path = 'custom' }}\n",
            if file == "Cargo.toml" { APP } else { "" }
        );
        fs::write(dir.join(file), &before).unwrap();
        add(dir, false);
        assert_eq!(fs::read_to_string(dir.join(file)).unwrap(), before);
        if file != "Cargo.toml" {
            assert_eq!(fs::read_to_string(dir.join("Cargo.toml")).unwrap(), APP);
        }
        assert!(!dir.join("Cargo.lock").exists());
    }
}
