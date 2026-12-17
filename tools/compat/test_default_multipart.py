"""Recheck actual default-path requests, independently of the experimental wire probe."""
import json
from pathlib import Path
import unittest

from compare import compare_records, load_jsonl
from run_http_diff import verify_rust_transport


class DefaultMultipartTests(unittest.TestCase):
    def test_sdk_header_order_and_explicit_identity(self):
        self.check_sdk_headers("multipart-headers-2026-12-17", automatic_accept=True)

    def test_hyper_upload_headers_and_retries(self):
        self.check_sdk_headers("multipart-hyper-2026-12-17", automatic_accept=False)

    def test_hyper_custom_header_spelling_and_retries(self):
        self.check_sdk_headers("multipart-case-2026-12-17", automatic_accept=False, exact_names=True)

    def test_unregistered_headers_keep_original_spelling(self):
        self.check_sdk_headers("multipart-auto-case-2026-12-17", automatic_accept=False, exact_names=True)

    def test_native_header_map_keeps_custom_names(self):
        self.check_sdk_headers("multipart-native-case-2026-12-17", automatic_accept=False, exact_names=True)

    def check_sdk_headers(self, directory, automatic_accept, exact_names=False):
        root = Path(__file__).resolve().parents[2] / "docs/verification"
        folder = root / directory
        for profile, path, count in (
            ("order", root / "default-multipart-2026-12-16/fixtures.jsonl", 10),
            ("explicit", root / "multipart-headers-2026-12-17/explicit.jsonl", 3),
        ):
            evidence = json.loads((folder / f"{profile}.jsonc").read_text(encoding="utf8"))
            report = compare_records(load_jsonl(path), evidence["java"], evidence["rust"])
            self.assertEqual(report["errors"], [])
            self.assertEqual(report["counts"], {"DIFFERENT": count})
            verify_rust_transport(evidence["rust"], report["cases"], False)
            self.assertEqual(sum(len(c["rust_upload_boundaries"]) for c in report["cases"]),
                             12 if profile == "order" else 3)
            for case, row in zip(report["cases"], evidence["rust"], strict=True):
                with self.subTest(profile=profile, case=case["id"]):
                    first = case.get("upload_attempts", [case])[0]
                    self.assertFalse(case["raw_multipart_capture_equal"])
                    self.assertEqual(case["business_behavior_status"], "UNVERIFIED")
                    self.assertEqual(first["boundary_length_delta"], 0)
                    unicode_name = "unicode" in case["id"]
                    self.assertEqual(first["other_length_delta"], 22 if unicode_name else 0)
                    self.assertEqual(first["forensic_only_boundary_substitution_equal"], not unicode_name)
                    diff = first["outer_header_differences"]
                    self.assertTrue(diff["content_type_boundary_only"])
                    self.assertEqual(diff["java_only"], [])
                    self.assertEqual(diff["rust_only"], ["accept"] if automatic_accept and profile == "order" else [])
                    changed = (["content-length"] if unicode_name else []) + ["content-type"]
                    if profile == "explicit":
                        self.assertTrue(first["raw_header_name_sequence_equal"])
                    else:
                        changed.append("user-agent")
                    self.assertEqual(diff["changed_values"], changed)
                    expected = [name.lower() for name in first["java_raw_http_header_names"]]
                    if automatic_accept and profile == "order":
                        expected.append("accept")
                    result = row["result"]
                    for req in result.get("value", result)["request_trace"]:
                        if req["method"] == "POST":
                            head = bytes.fromhex(req["raw_header_block_hex"]).decode("ascii")
                            original = [line.split(":", 1)[0] for line in head.split("\r\n")[1:] if line]
                            if exact_names:
                                self.assertTrue(first["raw_header_name_sequence_equal"])
                                self.assertEqual(original, first["java_raw_http_header_names"])
                            names = [name.lower() for name in original]
                            self.assertEqual(names, expected)
                            if profile == "explicit":
                                self.assertIn("Accept: application/json", head.splitlines())
                                self.assertIn("User-Agent: WxCompat/1", head.splitlines())
                            else:
                                if automatic_accept:
                                    self.assertIn("Accept: */*", head.splitlines())
                                else:
                                    self.assertNotIn("accept", names)
                                self.assertIn("User-Agent: WxRust/0.1.5", head.splitlines())
                            if unicode_name:
                                self.assertIn(b"name*=utf-8''%E6%8F%8F%E8%BF%B0", bytes.fromhex(req["body_hex"]))

    def test_sdk_upload_headers_and_boundaries(self):
        root = Path(__file__).resolve().parents[2] / "docs/verification"
        fixtures = load_jsonl(root / "default-multipart-2026-12-16/fixtures.jsonl")
        evidence = json.loads((root / "default-multipart-2026-12-17/captures.jsonc").read_text(encoding="utf8"))
        report = compare_records(fixtures, evidence["java"], evidence["rust"])
        self.assertEqual(report["errors"], [])
        self.assertEqual(report["counts"], {"DIFFERENT": 10})
        cases = report["cases"]
        verify_rust_transport(evidence["rust"], cases, False)
        for lang, count in (("java", 10), ("rust", 12)):
            self.assertEqual(sum(len(c[f"{lang}_upload_boundaries"]) for c in cases), count)
        for case in cases:
            with self.subTest(case=case["id"]):
                first = case.get("upload_attempts", [case])[0]
                self.assertFalse(case["raw_multipart_capture_equal"])
                self.assertEqual(case["business_behavior_status"], "UNVERIFIED")
                unicode_name = "unicode" in case["id"]
                self.assertEqual(first["outer_header_differences"], {
                    "java_only": [], "rust_only": ["accept"],
                    "changed_values": (["content-length"] if unicode_name else []) + ["content-type", "user-agent"],
                    "content_type_boundary_only": True,
                })
                self.assertEqual(first["boundary_length_delta"], 0)
                self.assertEqual(first["other_length_delta"], 22 if unicode_name else 0)
                self.assertEqual(first["forensic_only_boundary_substitution_equal"], not unicode_name)
        for row in evidence["rust"]:
            result = row["result"]
            for req in result.get("value", result)["request_trace"]:
                if req["method"] != "POST":
                    continue
                head = bytes.fromhex(req["raw_header_block_hex"]).decode("ascii").split("\r\n")
                body = bytes.fromhex(req["body_hex"])
                for header in ("Accept-Encoding: gzip, x-gzip, deflate", "Connection: keep-alive",
                               "User-Agent: WxRust/0.1.5", f"Content-Length: {len(body)}",
                               "Content-Type: " + req["content_type"]):
                    self.assertEqual(head.count(header), 1)
                boundary = req["content_type"].split("boundary=")[1].encode("ascii")
                self.assertTrue(body.startswith(b"--" + boundary + b"\r\n"))
                self.assertTrue(body.endswith(b"--" + boundary + b"--\r\n"))
                if "unicode" in row["id"]:
                    self.assertIn(b"name*=utf-8''%E6%8F%8F%E8%BF%B0", body)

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
