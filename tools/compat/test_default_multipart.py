"""Recheck actual default-path requests, independently of the experimental wire probe."""
import json
from pathlib import Path
import unittest

from compare import compare_records, load_jsonl
from run_http_diff import verify_rust_transport


class DefaultMultipartTests(unittest.TestCase):
    def test_independent_default_uploads(self):
        folder = Path(__file__).resolve().parents[2] / "docs/verification/default-multipart-2026-12-16"
        fixtures = load_jsonl(folder / "fixtures.jsonl")
        evidence = json.loads((folder / "captures.jsonc").read_text(encoding="utf8"))
        java, rust = evidence["java"], evidence["rust"]
        report = compare_records(fixtures, java, rust)
        self.assertEqual(report["errors"], [])
        self.assertEqual(report["counts"], {"DIFFERENT": 10})
        verify_rust_transport(rust, report["cases"], False)
        self.assertEqual(sum(len(c["rust_upload_boundaries"]) for c in report["cases"]), 12)
        for case in report["cases"]:
            with self.subTest(case=case["id"]):
                self.assertEqual(case["business_behavior_status"], "UNVERIFIED")
                self.assertFalse(case["raw_multipart_capture_equal"])
                self.assertEqual(case["unpaired_uploads"]["rust"], int("token-replay" in case["id"]))
                first = case.get("upload_attempts", [case])[0]
                self.assertEqual(first["boundary_length_delta"], 0)
                self.assertTrue(first["outer_header_differences"]["content_type_boundary_only"])
                if "unicode" in case["id"]:
                    self.assertEqual(first["part_differences"], [{"index": 1, "fields": ["name", "raw_headers"]}])
                    self.assertEqual(first["other_length_delta"], 22)
                else:
                    self.assertEqual(first["part_differences"], [])
                    self.assertEqual(first["other_length_delta"], 0)
                    self.assertTrue(first["forensic_only_boundary_substitution_equal"])
