"""Ensure diagnostic observations never mask requests or change strict evidence."""
import copy
import unittest

from closure_observations import observation


class ObservationTests(unittest.TestCase):
    def test_raw_header_is_separate_but_body_and_sequence_are_observed(self):
        row = {"result": {"kind": "exception", "category": "http_status",
                          "token_calls": 1, "api_calls": 0,
                          "request_trace": [{"sequence": 0, "raw_header_block_hex": "01",
                                             "body_hex": "02"}]}}
        original = copy.deepcopy(row)
        before, raw = observation(row)
        self.assertEqual(row, original)
        entry = row["result"]["request_trace"][0]
        entry["raw_header_block_hex"] = "03"
        after, new_raw = observation(row)
        self.assertEqual(before, after)
        self.assertNotEqual(raw, new_raw)
        entry["body_hex"] = "04"
        self.assertNotEqual(before, observation(row)[0])
        row["result"]["api_calls"] = 1
        with self.assertRaises(ValueError):
            observation(row)
