"""Compare full loopback HTTP requests. Never edit either captured byte string."""
import argparse
import gzip
import hashlib
import hmac
import json
import tempfile
from pathlib import Path
import re
import socketserver
import subprocess
import threading

HERE = Path(__file__).resolve().parent
RESPONSE = '{"errcode":0,"type":"image","media_id":"WIRE","created_at":1794614400}'
BOUNDARY = re.compile(rb'boundary=httpclient_boundary_([0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12})$')


def parse(raw):
    block, body = raw.split(b"\r\n\r\n", 1)
    first, *lines = block.split(b"\r\n")
    headers = {}
    for line in lines:
        key, value = line.split(b":", 1)
        if key.lower() in headers:
            raise ValueError("duplicate header")
        headers[key.lower()] = value.strip()
    return first, headers, body


class Capture(socketserver.StreamRequestHandler):
    timeout = 8

    def handle(self):
        block = bytearray()
        while len(block) < 65536:
            line = self.rfile.readline(65536)
            if not line:
                raise ValueError("truncated header")
            block.extend(line)
            if line == b"\r\n":
                break
        _, headers, _ = parse(bytes(block))
        length = int(headers.get(b"content-length", b"0"))
        if not 0 <= length <= 1048576 or b"transfer-encoding" in headers:
            raise ValueError("unexpected framing")
        body = self.rfile.read(length)
        if len(body) != length:
            raise ValueError("truncated body")
        self.server.calls.append(bytes(block) + body)
        self.wfile.write(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\n"
                         b"Content-Encoding: gzip\r\nTransfer-Encoding: chunked\r\n\r\n")
        data = gzip.compress(RESPONSE.encode(), mtime=0)
        for offset in range(0, len(data), 9):
            chunk = data[offset:offset + 9]
            self.wfile.write(b"%x\r\n" % len(chunk) + chunk + b"\r\n")
        self.wfile.write(b"0\r\n\r\n")


def check(raw, kind):
    first, headers, body = parse(raw)
    if b"gzip" not in headers[b"accept-encoding"].split(b", "):
        raise ValueError("gzip not requested")
    if kind in ("mp", "miniapp"):
        target = f"/{kind}?access_token=TOKEN&scene=wire".encode()
        signature = hmac.digest(b"fixture-key", target, "sha256").hex().encode()
        if first != b"GET " + target + b" HTTP/1.1" or body or not hmac.compare_digest(
                headers[b"x-signature"], signature):
            raise ValueError(f"invalid signed request {first!r}")
        return ""
    query = b"type=image" if kind == "media" else b"probe=multipart"
    if first != b"POST /cgi-bin/media/upload?" + query + b"&access_token=TOKEN HTTP/1.1":
        raise ValueError(f"unexpected target {first!r}")
    match = BOUNDARY.search(headers[b"content-type"])
    if (not match or len(body) != int(headers[b"content-length"])
            or not headers[b"content-type"].startswith(b"multipart/form-data; charset=ISO-8859-1; boundary=")):
        raise ValueError("invalid multipart framing")
    delimiter = b"--httpclient_boundary_" + match[1]
    if not body.startswith(delimiter + b"\r\n") or not body.endswith(delimiter + b"--\r\n"):
        raise ValueError("boundary mismatch")
    return match[1].decode()


def invoke(server, cmd, kind, data, seed=""):
    before = len(server.calls)
    result = subprocess.run([*cmd, str(server.server_address[1]), kind, seed],
                            input=json.dumps(data).encode(), stdout=subprocess.PIPE,
                            timeout=30, check=True)
    if len(server.calls) != before + 1:
        raise ValueError(f"expected one request, got {len(server.calls) - before}")
    line = result.stdout.decode().splitlines()[-1]
    if line.removeprefix("WIRE_RESULT=") != ("WIRE" if kind == "media" and cmd[0] == "java" else RESPONSE):
        raise ValueError(f"response mismatch: {line[:120]}")
    return server.calls[before]


def cases():
    for kind in ("mp", "miniapp"):
        yield kind, kind, {}
    path = HERE / "http/multipart-phase1-fixtures.jsonl"
    for line in path.read_text(encoding="utf8").splitlines():
        row = json.loads(line)
        kind = {"miniapp.http.media-upload": "media", "miniapp.http.common-upload": "common"}[row["operation"]]
        yield row["id"], kind, row["input"]


def verify_pairs(results):
    expected = {name: kind for name, kind, _ in cases()}
    if len(expected) != 6 or set(expected) != set(results):
        raise ValueError("incomplete case set")
    boundaries = set()
    for name, kind in expected.items():
        row = results[name]
        java, rust = (bytes.fromhex(row[lang + "_hex"]) for lang in ("java", "rust"))
        seed = check(java, kind)
        if seed:
            if seed in boundaries:
                raise ValueError("reused Java boundary")
            boundaries.add(seed)
        if (not java or check(rust, kind) != seed or java != rust or row["raw_equal"] is not True
                or row["kind"] != kind or len(java) != row["bytes"]):
            raise ValueError(f"raw mismatch: {name}")
        for lang, raw in (("java", java), ("rust", rust)):
            if hashlib.sha256(raw).hexdigest() != row[lang + "_sha256"]:
                raise ValueError(f"invalid digest: {name}")
    if len(boundaries) != 4:
        raise ValueError("missing boundary evidence")
    return boundaries


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rust", required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    results = {}
    with socketserver.TCPServer(("127.0.0.1", 0), Capture) as server:
        server.calls = []
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            for name, kind, data in cases():
                if name in results:
                    raise ValueError("duplicate fixture")
                java = invoke(server, ["java", "-Djava.io.tmpdir=" + tempfile.gettempdir(),
                                       "-Dfile.encoding=UTF-8", "WireProbe"], kind, data)
                (args.out / (name + ".java.bin")).write_bytes(java)
                seed = check(java, kind)
                rust = invoke(server, [args.rust], kind, data, seed)
                (args.out / (name + ".rust.bin")).write_bytes(rust)
                if check(rust, kind) != seed:
                    raise ValueError("wrong boundary")
                results[name] = {"kind": kind, "java_sha256": hashlib.sha256(java).hexdigest(),
                                 "rust_sha256": hashlib.sha256(rust).hexdigest(),
                                 "java_hex": java.hex(), "rust_hex": rust.hex(),
                                 "raw_equal": java == rust, "bytes": len(java)}
                print(name, results[name]["raw_equal"])
        finally:
            server.shutdown()
            worker.join()
    if len(server.calls) != 12:
        raise ValueError("unexpected request count")
    (args.out / "report.json").write_text(json.dumps(results, indent=2) + "\n", encoding="utf8")
    verify_pairs(results)


if __name__ == "__main__":
    main()
