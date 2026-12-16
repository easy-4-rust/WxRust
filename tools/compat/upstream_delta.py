"""Audit the pinned upstream separately from the original nine-module inventory."""
import argparse
import csv
import hashlib
import re
import subprocess
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

BASE = "a49d6e1461752c06b752d2afd8aeeb7e6e78cefe"
UPSTREAM = "b650e5d2b80496816adb76b05dcc64865bff4feb"
MODULES = "common pay cp mp miniapp open channel aispeech qidian store".split()


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def parse(output):
    """Use javap descriptors for overload identity and keep code changes separate."""
    result = {}
    owner = member = decl = None
    body = []

    def record(key, signature, code):
        if key in result:
            raise ValueError(f"duplicate declaration: {key}")
        result[key] = (signature, digest("\n".join(code)))

    for line in output.splitlines():
        if line.endswith(" {") and not line.startswith(" "):
            if owner:
                raise ValueError("truncated class")
            match = re.search(r"\b(?:class|interface|enum) ([^ <]+)", line)
            if not match:
                raise ValueError(line)
            owner = match[1]
            record((owner, "<type>", ""), line[:-2], [])
        elif line == "}" or re.match(r"^  \S", line):
            if not owner:
                raise ValueError("member without class")
            if member:
                record(member, decl, body)
                member = None
            elif decl:
                raise ValueError(f"missing descriptor: {decl}")
            decl = None if line == "}" else line.strip()
            body = []
            if line == "}":
                owner = None
        elif line.startswith("    descriptor:"):
            if not decl or member:
                raise ValueError("unexpected descriptor")
            desc = line.split()[1]
            name = decl.split(" = ", 1)[0].split("(", 1)[0].rstrip(";").split()[-1]
            member = (owner, name, desc)
        elif member and line.strip():
            # Constant pool indexes can change without modifying the instruction.
            body.append(re.sub(r"#\d+", "#", line.split("//", 1)[0].strip()) +
                        ("//" + line.split("//", 1)[1] if "//" in line else ""))
    if owner or not result:
        raise ValueError("empty or truncated javap output")
    return result


def changes(old, new):
    for key in sorted(old.keys() | new.keys()):
        if old.get(key) == new.get(key):
            continue
        if key not in old:
            kind = "ADDED"
        elif key not in new:
            kind = "REMOVED"
        elif old[key][0] != new[key][0]:
            kind = "MODIFIED"
        else:
            kind = "BODY_CHANGED"
        yield kind, key


def tree(repo, rev, root):
    raw = subprocess.check_output(["git", "-C", repo, "ls-tree", "-r", "-z", rev])
    files = {}
    for item in raw.split(b"\0"):
        if not item:
            continue
        info, path = item.decode().split("\t", 1)
        if not re.fullmatch(r"weixin-java-[^/]+/src/main/java/.+\.java", path):
            continue
        name = path.split("/")[0].removeprefix("weixin-java-")
        if name not in MODULES:
            raise ValueError(f"unknown module {name}")
        blob = info.split()[-1]
        data = (root / path).read_bytes()
        if not any(hashlib.sha1(b"blob %d\0" % len(x) + x).hexdigest() == blob
                   for x in (data, data.replace(b"\r\n", b"\n"))):
            raise ValueError(f"wrong Java source: {path}")
        files[path] = blob
    if not files:
        raise ValueError("missing source inventory")
    return files


def scan(root, module):
    target = root / ("weixin-java-" + module) / "target/classes"
    names = sorted(p.relative_to(target).as_posix()[:-6].replace("/", ".")
                   for p in target.rglob("*.class")
                   if not re.search(r"\$\d|package-info|module-info", p.stem))
    if not names:
        raise ValueError(f"missing compiled classes in {target}")
    result = {}
    for i in range(0, len(names), 100):
        batch = names[i:i + 100]
        out = subprocess.check_output(["javap", "-J-Dfile.encoding=UTF-8", "-classpath", target,
                                       "-protected", "-constants", "-s", "-c", *batch])
        rows = parse(out.decode())
        if {key[0] for key in rows} != set(batch):
            raise ValueError(f"class coverage failed: {target}")
        result.update(rows)
    expected = {p.relative_to(root / ("weixin-java-" + module) / "src/main/java").as_posix()[:-5].replace("/", ".")
                for p in (root / ("weixin-java-" + module) / "src/main/java").rglob("*.java")
                if p.stem not in {"package-info", "module-info"}}
    actual = {key[0].split("$")[0] for key in result}
    if expected - actual:
        raise ValueError(f"missing compiled sources: {sorted(expected - actual)}")
    return result


def rust_types(root):
    """Index explicit public declarations without resolving imports or aliases."""
    index = defaultdict(set)
    for module in MODULES:
        for src in (root / "crates" / ("wx-rust-" + module) / "src").rglob("*.rs"):
            content = src.read_text(encoding="utf8")
            for name in re.findall(r"(?m)^\s*pub\s+(?:struct|enum|type|trait)\s+(\w+)", content):
                index[module, name].add(src.relative_to(root).as_posix())
    return index


def disposition(index, module, owner, change):
    if change == "REMOVED":
        return "", "REVIEW_REMOVAL"
    top = owner.split("$")[0].split(".")[-1]
    paths = sorted(index.get((module, top), ()))
    if len(paths) != 1:
        return "", "NEEDS_REVIEW"
    return paths[0], "CANDIDATE_FILE_ONLY"


def write(path, header, rows):
    with path.open("w", encoding="utf-8", newline="") as f:
        writer = csv.writer(f, lineterminator="\n")
        writer.writerow(header)
        writer.writerows(rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("repo", "base", "upstream", "out"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    before = tree(args.repo, BASE, args.base)
    after = tree(args.repo, UPSTREAM, args.upstream)
    index = rust_types(Path(__file__).resolve().parents[2])
    sources = []
    for path in sorted(before.keys() | after.keys()):
        if before.get(path) == after.get(path):
            continue
        module = path.split("/")[0].removeprefix("weixin-java-")
        change = "ADDED" if path not in before else "REMOVED" if path not in after else "MODIFIED"
        sources.append((path, change, before.get(path, ""), after.get(path, ""),
                        *disposition(index, module, Path(path).stem, change)))
    api = []
    jobs = [(root, m) for root in (args.base, args.upstream) for m in MODULES
            if m != "store" or root != args.base]
    with ThreadPoolExecutor(max_workers=3) as pool:
        data = dict(zip(jobs, pool.map(lambda pair: scan(*pair), jobs), strict=True))
    for module in MODULES:
        left = data.get((args.base, module), {})
        right = data[(args.upstream, module)]
        for change, key in changes(left, right):
            old, new = left.get(key, ("", "")), right.get(key, ("", ""))
            api.append((module, change, *key, *old, *new, *disposition(index, module, key[0], change)))
    args.out.mkdir(parents=True, exist_ok=True)
    write(args.out / "sources.csv", ["path", "change", "base_blob", "upstream_blob", "rust_candidate", "status"], sources)
    write(args.out / "api.csv", ["module", "change", "class", "member", "descriptor",
          "before", "before_code_sha256", "after", "after_code_sha256", "rust_candidate", "status"], api)
    print(BASE, UPSTREAM, len(before), len(after), Counter(r[1] for r in sources),
          Counter(r[1] for r in api))


if __name__ == "__main__":
    main()
