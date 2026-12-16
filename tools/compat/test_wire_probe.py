"""Recheck the recorded requests and reject malformed or re-labelled evidence."""
import hashlib
import json
from pathlib import Path
import unittest

from run_wire_probe import verify_pairs


class WireTests(unittest.TestCase):
    def setUp(self):
        directory = Path(__file__).resolve().parents[2] / "docs/verification"
        self.runs = [json.loads((directory / f"wire-{n}-2026-12-16.jsonc").read_text(encoding="utf8"))
                     for n in [1, 2]]

    def test_all_bytes_and_unique_boundaries(self):
        a, b = map(verify_pairs, self.runs)
        self.assertTrue(a.isdisjoint(b))

    def test_changed_header_case_fails_even_with_new_hash(self):
        run = self.runs[0]
        row = run["http-common-upload-unicode-p017"]
        raw = bytes.fromhex(row["rust_hex"]).replace(b"Host:", b"host:", 1)
        row["rust_hex"] = raw.hex()
        row["rust_sha256"] = hashlib.sha256(raw).hexdigest()
        with self.assertRaisesRegex(ValueError, "raw mismatch"):
            verify_pairs(run)

    def test_shared_invalid_signature_rejected(self):
        run = self.runs[0]
        row = run["mp"]
        raw = bytearray.fromhex(row["java_hex"])
        raw[raw.index(b"X-Signature: ") + len(b"X-Signature: ")] ^= 1
        for lang in ("java", "rust"):
            row[lang + "_hex"] = raw.hex()
            row[lang + "_sha256"] = hashlib.sha256(raw).hexdigest()
        with self.assertRaisesRegex(ValueError, "invalid signed request"):
            verify_pairs(run)

    def test_missing_case_rejected(self):
        run = self.runs[0]
        del run["http-media-upload-multipart-p017"]
        with self.assertRaisesRegex(ValueError, "incomplete case set"):
            verify_pairs(run)

    def test_truncated_multipart_rejected(self):
        run = self.runs[0]
        row = run["http-common-upload-multifield-p017"]
        row["rust_hex"] = row["rust_hex"][:-2]
        with self.assertRaisesRegex(ValueError, "invalid multipart framing"):
            verify_pairs(run)
