"""CI 回归。独立项目的普通构建、子文件增量重建和模块越界检查。"""
from pathlib import Path
import os
import subprocess
import tempfile


def main():
    sdk = Path(__file__).resolve().parents[2] / "crates" / "wx-rust-miniapp"
    with tempfile.TemporaryDirectory() as tmp:
        app = Path(tmp) / "app"
        src = app / "src"
        nested = src / "factory"
        nested.mkdir(parents=True)
        manifest = f"""[workspace]
[package]
name = "upload-module-check"
version = "0.1.0"
edition = "2024"

[dependencies]
wx-rust-miniapp = {{ path = "{sdk.as_posix()}" }}
reqwest = {{ version = "0.13", default-features = false }}
"""
        entry = """wx_rust_miniapp::upload_modules! { mod factory; mod writer; }
fn main() {
    let key: reqwest::header::HeaderName = factory::key();
    println!("{}", writer::name(key));
}
"""
        (app / "Cargo.toml").write_text(manifest, encoding="utf8")
        (src / "main.rs").write_text(entry, encoding="utf8")
        (src / "factory.rs").write_text(
            "mod inputs;\npub use inputs::key;\n", encoding="utf8"
        )
        (src / "writer.rs").write_text(
            "pub fn name(key: reqwest::header::HeaderName) -> String { key.to_string() }\n",
            encoding="utf8",
        )
        env = os.environ.copy()
        env.pop("WXRUST_MINIAPP_UPLOAD_HEADER_NAMES", None)
        target = app / env.get("CARGO_TARGET_DIR", "target")
        binary = "upload-module-check" + (".exe" if os.name == "nt" else "")

        def check_build(expected):
            subprocess.run(["cargo", "build"], cwd=app, env=env, check=True)
            result = subprocess.check_output([target / "debug" / binary], cwd=app, env=env)
            if result.strip() != expected.encode():
                raise RuntimeError(f"构建输出不符，预期 {expected}，收到 {result!r}")

        def check_error(source, message):
            (src / "main.rs").write_text(source, encoding="utf8")
            result = subprocess.run(["cargo", "build"], cwd=app, env=env, capture_output=True)
            if not result.returncode or message.encode() not in result.stderr:
                raise RuntimeError(result.stderr.decode("utf8", errors="replace"))

        for name in ("x-Source-One", "x-Source-Two"):
            (nested / "inputs.rs").write_text(
                "use reqwest::header::HeaderName;\n"
                "pub fn key() -> HeaderName {\n"
                f'    HeaderName::from_bytes(b"{name}").unwrap()\n'
                "}\n",
                encoding="utf8",
            )
            check_build(name.lower())

        # 现有文件就地接入，入口不再列出任何模块名。
        body = entry.split("\n", 1)[1]
        (src / "main.rs").write_text(
            'wx_rust_miniapp::auto_upload_modules!(".");\n' + body, encoding="utf8"
        )
        check_build("x-source-two")

        # 默认只发现 uploads 内的模块。目录外、隐藏文件和无声明的孙模块不应参与编译。
        uploads = src / "uploads"
        uploads.mkdir()
        for path in (src / "unrelated.rs", uploads / ".hidden.rs", uploads / "mod.rs"):
            path.write_text('compile_error!("不应加载");\n', encoding="utf8")
        factory = uploads / "factory"
        factory.mkdir()
        (factory / "mod.rs").write_text("mod inputs;\npub use inputs::key;\n", encoding="utf8")
        (factory / "ignored.rs").write_text('compile_error!("不应加载");\n', encoding="utf8")
        (uploads / "writer.rs").write_bytes((src / "writer.rs").read_bytes())
        auto = "wx_rust_miniapp::auto_upload_modules!();\n" + body
        (src / "main.rs").write_text(auto, encoding="utf8")
        for name in ("x-Discovered-One", "x-Discovered-Two"):
            (factory / "inputs.rs").write_text(
                "use reqwest::header::HeaderName;\n"
                f'pub fn key() -> HeaderName {{ "{name}".parse::<HeaderName>().unwrap() }}\n',
                encoding="utf8",
            )
            check_build(name.lower())

        # 引用新增模块时，普通构建直接发现新文件。关键字模块按原始标识符访问。
        (uploads / "type.rs").write_text('pub const EXTRA: &str = "found";\n', encoding="utf8")
        (src / "main.rs").write_text(
            auto.replace('println!("{}"', 'println!("{}-{}", r#type::EXTRA'), encoding="utf8"
        )
        check_build("found-x-discovered-two")
        (uploads / "factory.rs").write_text("", encoding="utf8")
        check_error(auto, "同时存在 factory.rs 和 factory/mod.rs")
        check_error('wx_rust_miniapp::auto_upload_modules!("../../");\nfn main() {}\n',
                    "上传模块目录只允许包内相对路径")
        # 盘符出现在中间组件时，逐段拼接也不能让 Windows 重置目录。
        check_error('wx_rust_miniapp::auto_upload_modules!("uploads/D:missing_module_guard");\nfn main() {}\n',
                    "上传模块目录只允许包内相对路径")
        if os.name != "nt":
            outside = app.parent / "outside"
            outside.mkdir()
            (src / "linked").symlink_to(outside, target_is_directory=True)
            check_error('wx_rust_miniapp::auto_upload_modules!("linked");\nfn main() {}\n',
                        "不支持链接")
            plain = src / "plain"
            plain.mkdir()
            (plain / "key.rs").write_text("", encoding="utf8")
            (plain / "key").symlink_to(uploads / "factory", target_is_directory=True)
            check_error('wx_rust_miniapp::auto_upload_modules!("plain");\nfn main() {}\n',
                        "不支持链接")

        if (app / "Cargo.toml").read_text(encoding="utf8") != manifest or (app / ".cargo").exists():
            raise RuntimeError("构建改写了下游项目配置")

        # 使用临时目录内、下游包目录外的自有文件验证拒绝路径。
        (app.parent / "outside.rs").write_text("pub fn key() {}\n", encoding="utf8")
        check_error(
            'wx_rust_miniapp::upload_modules! { #[path = "../../outside.rs"] mod outside; }\n'
            "fn main() {}\n",
            "上传模块必须位于当前 Cargo 包内",
        )
        print("显式和自动发现构建、增量重建、目录隔离、冲突及包外文件拒绝均已通过")


if __name__ == "__main__":
    main()
