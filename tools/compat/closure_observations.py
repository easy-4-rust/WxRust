"""Summarize loopback evidence without modifying strict HTTP verdicts."""
import hashlib
import json
import sys
from pathlib import Path


def observation(row):
    result = row["result"]
    data = result.get("value", result)
    if result["kind"] == "exception":
        outcome = [result.get("category") or result["type"], result.get("error_code")]
    elif result["kind"] == "value":
        outcome = data["response_body"]
    else:
        raise ValueError(result["kind"])
    trace = data["request_trace"]
    if len(trace) != data["token_calls"] + data["api_calls"] or not trace:
        raise ValueError("missing request evidence")
    raw = [bytes.fromhex(entry["raw_header_block_hex"]) for entry in trace]
    if not all(raw):
        raise ValueError("empty raw request header")
    observed = [{k: v for k, v in entry.items() if k != "raw_header_block_hex"} for entry in trace]
    return (result["kind"], outcome, data["token_calls"], data["api_calls"], observed), raw


def summarize(directory):
    fixture = Path(__file__).with_name("http") / "closure-fixtures.jsonl"
    paths = [directory / (name + ".stdout.log") for name in ("java", "rust")]
    rows = [[json.loads(line) for line in src.read_text(encoding="utf8").splitlines()]
            for src in [fixture, *paths]]
    cases = {}
    for source, java, rust in zip(*rows, strict=True):
        key = source["id"]
        if key in cases or any((row["id"], row["operation"]) != (key, source["operation"])
                               for row in (java, rust)):
            raise ValueError("duplicate or mismatched fixture")
        left, a = observation(java)
        right, b = observation(rust)
        cases[key] = {"observed_equal": left == right, "raw_headers_equal": a == b,
                      "java_requests": len(a), "rust_requests": len(b)}
    if not cases:
        raise ValueError("missing fixtures")
    return {"sha256": {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in [fixture, *paths]},
            "cases": cases}


if __name__ == "__main__":
    print(json.dumps(summarize(Path(sys.argv[1])), indent=2))
