"""Regression tests for the isolated 4.8.6.B ledger."""
import csv
import unittest
from collections import Counter
from pathlib import Path

import upstream_delta as delta


class DeltaTests(unittest.TestCase):
    def test_overloads_and_body_changes(self):
        before = """public class a.Api {
  public int value(int);
    descriptor: (I)I
    Code:
       0: iconst_1
       1: ireturn

  public int value(java.lang.String);
    descriptor: (Ljava/lang/String;)I
    Code:
       0: iconst_2
       1: ireturn
}
"""
        after = before.replace("iconst_1", "iconst_3").replace("I)I", "J)I").replace("iconst_2", "iconst_4")
        rows = list(delta.changes(delta.parse(before), delta.parse(after)))
        self.assertCountEqual([r[0] for r in rows], ["ADDED", "REMOVED", "BODY_CHANGED"])

    def test_field_and_generic_signature(self):
        source = """public class a.Box {
  public static final int SIZE = 2;
    descriptor: I

  public java.util.List<java.lang.String> list();
    descriptor: ()Ljava/util/List;
}
"""
        updated = source.replace("SIZE = 2", "SIZE = 3").replace("String", "Long")
        rows = list(delta.changes(delta.parse(source), delta.parse(updated)))
        self.assertEqual([r[0] for r in rows], ["MODIFIED", "MODIFIED"])

    def test_incomplete_or_duplicate_input_is_rejected(self):
        with self.assertRaises(ValueError):
            delta.parse("public class a.Test {")
        with self.assertRaises(ValueError):
            delta.parse("public class a.Test {\n}\npublic class a.Test {\n}")

    def test_pinned_ledgers_are_unique_and_conservative(self):
        root = Path(__file__).resolve().parents[2] / "docs/migration/4.8.6.B"
        for name, keys, counts, statuses in [
            ("sources", ["path"], {"ADDED": 888, "MODIFIED": 496},
             {"CANDIDATE_FILE_ONLY": 1197, "NEEDS_REVIEW": 187}),
            ("api", ["module", "class", "member", "descriptor"],
             {"ADDED": 14425, "REMOVED": 89, "MODIFIED": 20, "BODY_CHANGED": 218},
             {"CANDIDATE_FILE_ONLY": 12209, "NEEDS_REVIEW": 2454, "REVIEW_REMOVAL": 89}),
        ]:
            with (root / (name + ".csv")).open(encoding="utf8", newline="") as f:
                rows = list(csv.DictReader(f))
            self.assertEqual(Counter(r["change"] for r in rows), counts)
            self.assertEqual(Counter(r["status"] for r in rows), statuses)
            self.assertEqual(len({tuple(r[k] for k in keys) for r in rows}), len(rows))
            for row in rows:
                self.assertEqual(bool(row["rust_candidate"]), row["status"] == "CANDIDATE_FILE_ONLY")
                self.assertEqual(row["change"] == "REMOVED", row["status"] == "REVIEW_REMOVAL")
