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
        for name in ("x-Source-One", "x-Source-Two"):
            (nested / "inputs.rs").write_text(
                "use reqwest::header::HeaderName;\n"
                "pub fn key() -> HeaderName {\n"
                f'    HeaderName::from_bytes(b"{name}").unwrap()\n'
                "}\n",
                encoding="utf8",
            )
            subprocess.run(["cargo", "build"], cwd=app, env=env, check=True)
            target = app / env.get("CARGO_TARGET_DIR", "target")
            binary = "upload-module-check" + (".exe" if os.name == "nt" else "")
            result = subprocess.check_output([target / "debug" / binary], cwd=app, env=env)
            if result.strip() != name.lower().encode():
                raise RuntimeError("子模块变化未触发自动重建")
        if (app / "Cargo.toml").read_text(encoding="utf8") != manifest or (app / ".cargo").exists():
            raise RuntimeError("构建改写了下游项目配置")

        # 使用临时目录内、下游包目录外的自有文件验证拒绝路径。
        (app.parent / "outside.rs").write_text("pub fn key() {}\n", encoding="utf8")
        (src / "main.rs").write_text(
            'wx_rust_miniapp::upload_modules! { #[path = "../../outside.rs"] mod outside; }\n'
            "fn main() {}\n",
            encoding="utf8",
        )
        result = subprocess.run(["cargo", "build"], cwd=app, env=env, capture_output=True)
        if not result.returncode or "上传模块必须位于当前 Cargo 包内".encode() not in result.stderr:
            raise RuntimeError(result.stderr.decode("utf8", errors="replace"))
        print("独立构建、子模块增量重建、包外文件拒绝均已通过")


if __name__ == "__main__":
    main()
