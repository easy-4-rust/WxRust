"""一次性为独立 Cargo 工作区启用 WxRust 原生上传头名。需要 Python 3.11+。"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

REPO = "https://github.com/easy-4-rust/WxRust.git"
REV = "a2be7108bf3921b52a59bf7d66cc4f5045cc1d48"
LOCAL = Path(__file__).resolve().parents[1] / "vendor/http"


def cargo(*args):
    return subprocess.check_output(["cargo", *args], encoding="utf-8").strip()


def expected_git(source):
    # Cargo 可能复用下游 SDK 依赖的等价 GitHub URL（不带 .git）。
    url, _, revision = source.removeprefix("git+").partition("?rev=")
    return (url.rstrip("/").removesuffix(".git").lower() == REPO.removesuffix(".git").lower()
            and revision in (f"{REV}#{REV[:8]}", f"{REV}#{REV}"))


def verify(local, *, locked):
    # 从应用目录运行，核对实际解析结果，不能把存在补丁配置当成已生效。
    tree = cargo("tree", "--color", "never", "--prefix", "none", "--depth", "1",
                 "--edges", "normal", "-p", "wx-rust-common", *(["--locked"] if locked else []))
    version = "1.6.0" if local else "1.5.0"
    match = re.search(rf"^http v{re.escape(version)} \((.+)\)$", tree, re.MULTILINE)
    if match:
        if (Path(match[1]) == LOCAL if local else expected_git(match[1])):
            return
    # Cargo 会优先沿用锁定的旧版。只尝试更新来自注册表的旧 1.x，不降级或升级整个工作区。
    old = re.search(r"^http v(1\.\d+\.\d+)$", tree, re.MULTILINE)
    if not locked and old and tuple(map(int, old[1].split("."))) < tuple(map(int, version.split("."))):
        cargo("update", "-p", f"http@{old[1]}", "--precise", version)
        verify(local, locked=True)
        return
    raise ValueError(f"wx-rust-common 未解析到指定的 http {version}。请检查依赖版本、来源和 Cargo.lock。")


def config_path(directory):
    legacy = directory / "config"
    return legacy if legacy.exists() else directory / "config.toml"


def has_patch(data):
    table = data.get("patch", {}).get("crates-io", {})
    return any(key == "http" or (isinstance(value, dict) and value.get("package") == "http")
               for key, value in table.items())


def enable(root, local):
    directory = root / ".cargo"
    config = config_path(directory)
    lock = root / "Cargo.lock"
    if directory.resolve() != root.resolve() / ".cargo" or any(
        p.is_symlink() or (p.exists() and (not p.is_file() or p.stat().st_nlink != 1))
        for p in (config, lock)
    ):
        raise ValueError("不写入链接指向的 Cargo 配置或锁文件。")
    # 不覆盖根清单、父级或 Cargo Home 的来源设置。兼容旧式无后缀文件。
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")).resolve()
    if directory.resolve() in (home, (Path.home() / ".cargo").resolve()):
        raise ValueError("工作区配置与全局 Cargo 配置重合，已停止。")
    for path in [root / "Cargo.toml", config_path(home),
                 *(config_path(p / ".cargo") for p in (Path.cwd(), *Path.cwd().parents))]:
        if path.is_file() and has_patch(tomllib.loads(path.read_text(encoding="utf-8"))):
            verify(local, locked=True)
            return
    if local:
        if not (LOCAL / "Cargo.toml").is_file():
            raise ValueError("--local 需要在 WxRust 源码目录中保留脚本和 vendor/http。")
        source = {"path": Path(os.path.relpath(LOCAL, root)).as_posix()}
    else:
        source = {"git": REPO, "rev": REV}
    original_lock = lock.read_bytes() if lock.exists() else None
    existed = config.exists()
    before = config.read_bytes() if existed else b""
    lines = ["", "[patch.crates-io.http]"]
    lines.extend(f"{k} = {json.dumps(v, ensure_ascii=False)}" for k, v in source.items())
    addition = ("\n".join(lines) + "\n").encode()
    tomllib.loads((before + addition).decode("utf-8"))
    directory.mkdir(exist_ok=True)
    with config.open("r+b" if existed else "x+b") as target:
        if target.read() != before:
            raise ValueError("Cargo 配置已变更，停止写入。")
        target.write(addition)
    try:
        verify(local, locked=False)
    except BaseException:
        # 只撤回本次追加，避免覆盖同时发生的编辑。
        if config.read_bytes() == before + addition:
            if existed:
                with config.open("r+b") as target:
                    target.truncate(len(before))
            else:
                config.unlink()
        # Cargo 在解析失败前也可能写入 [[patch.unused]]。仅回退由这次补丁标记的锁文件。
        if lock.is_file() and not lock.is_symlink() and lock.stat().st_nlink == 1:
            current = lock.read_bytes()
            if current != original_lock and current.startswith(b"# This file is automatically"):
                data = tomllib.loads(current.decode())
                packages = data.get("package", []) + data.get("patch", {}).get("unused", [])
                if any(p["name"] == "http" and p["version"] == ("1.6.0" if local else "1.5.0")
                       and ("source" not in p if local else expected_git(p.get("source", "")))
                       for p in packages) and lock.read_bytes() == current:
                    if original_lock is None:
                        lock.unlink()
                    else:
                        lock.write_bytes(original_lock)
        raise
    print(f"已添加项目配置 {config}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--local", action="store_true", help="使用脚本所在 WxRust 的相对路径，默认用固定 Git 修订")
    parser.add_argument("--check", action="store_true", help="只验证当前解析结果，不修改配置或锁文件")
    args = parser.parse_args()
    if args.check:
        verify(args.local, locked=True)
    else:
        manifest = cargo("locate-project", "--workspace", "--message-format", "plain")
        enable(Path(manifest).parent, args.local)
    print("WxRust 原生上传头名已启用。")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"接入失败，未确认原生头名支持。{error}")
