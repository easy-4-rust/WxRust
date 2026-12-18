"""在独立 Cargo 根中复用小程序回环用例，避免继承 WxRust 根补丁。"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]
SETUP = ROOT / "tools" / "wxrust_headers.py"


def run(cwd, *args, success=True):
    result = subprocess.run(args, cwd=cwd, capture_output=True, encoding="utf-8",
                            env={**os.environ, "PYTHONIOENCODING": "utf-8"})
    if (result.returncode == 0) != success:
        raise RuntimeError(f"{args} returned {result.returncode}\n{result.stdout}\n{result.stderr}")
    return result.stdout if success else result.stderr


def fixture(root, git):
    sdk = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]

    def dependency(name):
        if git:
            return 'git = "https://github.com/easy-4-rust/WxRust", rev = "a2be7108bf3921b52a59bf7d66cc4f5045cc1d48"'
        return f'path = {json.dumps((ROOT / "crates" / name).as_posix(), ensure_ascii=False)}'

    manifest = root / "Cargo.toml"
    manifest.write_text(f"""
[workspace]
[package]
name = "independent-upload"
version = "{sdk['package']['version']}"
edition = "2024"
[features]
apache-multipart-experimental = ["wx-rust-miniapp/apache-multipart-experimental"]
[dependencies]
wx-rust-miniapp = {{ {dependency('wx-rust-miniapp')} }}
wx-rust-common = {{ {dependency('wx-rust-common')} }}
reqwest = {{ version = "0.13", default-features = false }}
tokio = {{ version = "1", features = ["macros", "net", "rt", "time", "io-util"] }}
serde_json = "1"
hex = "0.4"
tempfile = "3"
[[example]]
name = "probe"
path = {json.dumps((ROOT / 'crates/wx-rust-miniapp/examples/phase1_http_oracle.rs').as_posix(), ensure_ascii=False)}
""", encoding="utf-8")
    return manifest


def verify(root, git):
    manifest = fixture(root, git)
    original = manifest.read_bytes()
    config = root / ".cargo" / "config.toml"
    cmd = [sys.executable, str(SETUP)]
    if not git:
        cmd.append("--local")
    member = root / "src"
    member.mkdir()
    run(member, *cmd, "--check", success=False)
    assert not config.exists() and not (root / "Cargo.lock").exists()
    if not git:
        config.parent.mkdir()
        # 已有配置先验证冲突保护，之后验证无关内容在成功及失败时均保留。
        conflict = b'[patch.crates-io.http]\npath = "nonexistent"\n'
        config.write_bytes(conflict)
        run(root, *cmd, success=False)
        assert config.read_bytes() == conflict
        config.write_bytes(b"# retain\r\n[build]\r\njobs = 2\r\n")
    prefix = config.read_bytes() if config.exists() else b""
    if not git:
        run(root, "cargo", "update", "-p", "registry+https://github.com/rust-lang/crates.io-index#http@1", "--precise", "1.4.1")
    run(member, *cmd)
    saved = config.read_bytes()
    assert saved.startswith(prefix)
    run(root, *cmd)
    assert config.read_bytes() == saved and manifest.read_bytes() == original
    run(member, *cmd, "--check")
    print(run(root, "cargo", "test", "--locked", "--example", "probe"))


def verify_rollback(root):
    # 无 SDK 依赖，Cargo 无法定位 wx-rust-common，不得遗留补丁。
    (root / "Cargo.toml").write_text(
        '[workspace]\n[package]\nname = "unrelated"\nversion = "0.1.0"\n[lib]\npath = "lib.rs"\n',
        encoding="utf-8",
    )
    (root / "lib.rs").touch()
    directory = root / ".cargo"
    directory.mkdir()
    run(root, sys.executable, str(SETUP), "--local", success=False)
    lock = root / "Cargo.lock"
    assert not (directory / "config.toml").exists() and not lock.exists()
    run(root, "cargo", "generate-lockfile")
    original = lock.read_bytes()
    shared = root / "shared.toml"
    shared.write_bytes(b"# shared")
    linked = directory / "config.toml"
    os.link(shared, linked)
    assert "不写入链接" in run(root, sys.executable, str(SETUP), "--local", success=False)
    assert shared.read_bytes() == b"# shared"
    linked.unlink()
    legacy = directory / "config"
    legacy.write_bytes(b"# legacy")
    run(root, sys.executable, str(SETUP), "--local", success=False)
    assert lock.read_bytes() == original
    assert legacy.read_bytes() == b"# legacy" and not (directory / "config.toml").exists()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--git", action="store_true", help="同时从固定 Git 修订加载 SDK 和补丁")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="wxrust downstream ") as folder:
        verify(Path(folder), args.git)
    with tempfile.TemporaryDirectory(prefix="wxrust rollback ") as folder:
        verify_rollback(Path(folder))
