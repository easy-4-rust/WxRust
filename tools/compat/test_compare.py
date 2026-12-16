"""Regression tests for the fail-closed differential comparator."""
import copy
import importlib.util
from pathlib import Path
import unittest


class ComparatorTests(unittest.TestCase):
    def setUp(self):
        path = Path(__file__).with_name('compare.py')
        self.assertTrue(path.is_file(), 'WP-03 comparator is not implemented yet')
        spec = importlib.util.spec_from_file_location('compat_compare', path)
        self.api = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.api)

    def compare(self, left, right, mode='json'):
        fixture = {'id': 'case1', 'operation': 'test', 'comparison': mode, 'input': {}}
        a = {'id': 'case1', 'operation': 'test', 'result': {'kind': 'value', 'value': left}}
        b = {'id': 'case1', 'operation': 'test', 'result': {'kind': 'value', 'value': right}}
        return self.api.compare_records([fixture], [a], [b])

    def test_json_object_order_is_semantic(self):
        self.assertTrue(self.compare({'a': 1, 'b': 2}, {'b': 2, 'a': 1})['passed'])

    def test_missing_null_and_empty_are_not_collapsed(self):
        for left, right in [({}, {'a': None}), ({'a': None}, {'a': ''})]:
            with self.subTest(left=left):
                self.assertEqual(self.compare(left, right)['cases'][0]['status'], 'DIFFERENT')

    def test_boolean_is_not_numeric_one(self):
        self.assertFalse(self.compare({'a': True}, {'a': 1})['passed'])

    def test_large_integers_are_not_rounded(self):
        self.assertFalse(self.compare(9007199254740992, 9007199254740993)['passed'])

    def test_array_order_is_preserved(self):
        self.assertFalse(self.compare([1, 2], [2, 1])['passed'])

    def test_xml_attribute_order_only_is_ignored(self):
        self.assertTrue(self.compare('<x a="1" b="2"/>', '<x b="2" a="1"/>', 'xml')['passed'])
        self.assertFalse(self.compare('<x> </x>', '<x/>', 'xml')['passed'])
        self.assertFalse(self.compare('<x><a/><b/></x>', '<x><b/><a/></x>', 'xml')['passed'])

    def test_xml_doctype_is_infrastructure_error_not_pass(self):
        report = self.compare('<!DOCTYPE x><x/>', '<!DOCTYPE x><x/>', 'xml')
        self.assertFalse(report['passed'])
        self.assertEqual(report['cases'][0]['status'], 'INFRA_ERROR')

    def test_empty_fixture_set_cannot_pass(self):
        report = self.api.compare_records([], [], [])
        self.assertFalse(report['passed'])
        self.assertTrue(report['errors'])

    def test_missing_duplicate_and_unexpected_outputs_fail_closed(self):
        fixture = {'id': 'case1', 'operation': 'test', 'input': {}}
        row = {'id': 'case1', 'operation': 'test', 'result': {'kind': 'value', 'value': 1}}
        for rows in [[], [row, row], [dict(row, id='unexpected')]]:
            with self.subTest(rows=rows):
                report = self.api.compare_records([fixture], [row], rows)
                self.assertFalse(report['passed'])
                self.assertTrue(report['errors'])

    def test_unsupported_is_never_equivalent(self):
        fixture = {'id': 'case1', 'operation': 'test', 'input': {}}
        row = {'id': 'case1', 'operation': 'test', 'result': {'kind': 'unsupported', 'reason': 'native SDK missing'}}
        report = self.api.compare_records([fixture], [row], [copy.deepcopy(row)])
        self.assertFalse(report['passed'])
        self.assertEqual(report['cases'][0]['status'], 'UNSUPPORTED')

    def test_exceptions_are_not_silently_coerced_to_values(self):
        fixture = {'id': 'case1', 'operation': 'test', 'input': {}}
        a = {'id': 'case1', 'operation': 'test', 'result': {'kind': 'exception', 'type': 'ParseError'}}
        b = {'id': 'case1', 'operation': 'test', 'result': {'kind': 'value', 'value': {'error_code': -99}}}
        self.assertEqual(self.api.compare_records([fixture], [a], [b])['cases'][0]['status'], 'DIFFERENT')

    def test_missing_operation_cannot_pass(self):
        fixture = {'id': 'case1', 'input': {}}
        row = {'id': 'case1', 'result': {'kind': 'value', 'value': 1}}
        report = self.api.compare_records([fixture], [row], [row])
        self.assertFalse(report['passed'])
        self.assertTrue(report['errors'])

    def test_exception_requires_a_type(self):
        fixture = {'id': 'case1', 'operation': 'test', 'input': {}}
        row = {'id': 'case1', 'operation': 'test', 'result': {'kind': 'exception'}}
        report = self.api.compare_records([fixture], [row], [row])
        self.assertFalse(report['passed'])
        self.assertEqual(report['cases'][0]['status'], 'INFRA_ERROR')

    def test_error_category_mode_compares_only_declared_error_category(self):
        fixture = {'id': 'case1', 'operation': 'test', 'comparison': 'error_category', 'input': {}}
        java = {'id': 'case1', 'operation': 'test', 'result': {
            'kind': 'exception', 'type': 'com.google.gson.JsonSyntaxException',
            'message': 'Gson parse failed', 'category': 'syntax_error'}}
        rust = {'id': 'case1', 'operation': 'test', 'result': {
            'kind': 'exception', 'type': 'WxErrorParseError::MalformedJson',
            'message': 'Rust parse failed', 'category': 'syntax_error'}}
        report = self.api.compare_records([fixture], [java], [rust])
        self.assertTrue(report['passed'])
        self.assertEqual(report['cases'][0]['java']['type'], 'com.google.gson.JsonSyntaxException')
        self.assertEqual(report['cases'][0]['rust']['type'], 'WxErrorParseError::MalformedJson')

    def test_error_category_mode_rejects_mismatched_category_and_success_values(self):
        fixture = {'id': 'case1', 'operation': 'test', 'comparison': 'error_category', 'input': {}}
        java = {'id': 'case1', 'operation': 'test', 'result': {
            'kind': 'exception', 'type': 'JsonSyntaxException', 'category': 'syntax_error'}}
        mismatched = {'id': 'case1', 'operation': 'test', 'result': {
            'kind': 'exception', 'type': 'WxErrorParseError::NullRoot', 'category': 'null_root'}}
        value = {'id': 'case1', 'operation': 'test', 'result': {'kind': 'value', 'value': -99}}
        for rust in [mismatched, value]:
            with self.subTest(rust=rust):
                report = self.api.compare_records([fixture], [java], [rust])
                self.assertFalse(report['passed'])
                self.assertEqual(report['cases'][0]['status'], 'DIFFERENT')

    def test_error_category_requires_actual_category_from_both_adapters(self):
        fixture = {'id': 'case1', 'operation': 'test', 'comparison': 'error_category', 'input': {}}
        java = {'id': 'case1', 'operation': 'test', 'result': {
            'kind': 'exception', 'type': 'JsonSyntaxException', 'category': 'syntax_error'}}
        rust = {'id': 'case1', 'operation': 'test', 'result': {
            'kind': 'exception', 'type': 'WxErrorParseError'}}
        report = self.api.compare_records([fixture], [java], [rust])
        self.assertFalse(report['passed'])
        self.assertEqual(report['cases'][0]['status'], 'INFRA_ERROR')


    def test_file_semantics_ignores_only_random_names_and_preserves_raw_values(self):
        import json
        operation = "miniapp.http.media-download-file"
        fixture = {
            'id': 'case1', 'operation': operation, 'comparison': 'file_semantics',
            'input': {
                'expected_file_prefix': 'phase1-download',
                'expected_file_extension': '.bin',
                'expected_bytes_hex': '000102030d0a4142437f',
            }
        }
        trace = [
            {'kind': 'token', 'method': 'GET', 'target': '/cgi-bin/token', 'response_status': 200},
            {'kind': 'api', 'method': 'GET', 'target': '/cgi-bin/media/get?media_id=M1',
             'response_status': 200, 'response_body_hex': '000102030d0a4142437f'},
        ]
        def make_row(file_name, directory, *, payload='000102030d0a4142437f', actual_trace=trace, exists=True):
            return {'id': 'case1', 'operation': operation, 'result': {
                'kind': 'value',
                'value': {
                    'response_body': json.dumps({
                        'file_name': file_name, 'bytes_hex': payload,
                        'file_exists': exists, 'temp_dir_name': directory,
                    }),
                    'request_trace': actual_trace,
                    'token_calls': 1,
                    'api_calls': 1,
                },
            }}
        java = make_row('phase1-download123456.bin', 'wxma1234567')
        rust = make_row('phase1-download987654.bin', 'wxma9012-345')
        report = self.api.compare_records([fixture], [java], [rust])
        self.assertTrue(report['passed'])
        self.assertEqual(report['cases'][0]['status'], 'EQUIVALENT')
        self.assertEqual(report['cases'][0]['comparison_scope'], 'file_semantics')
        self.assertFalse(report['cases'][0]['raw_value_equal'])
        self.assertNotEqual(
            json.loads(report['cases'][0]['java']['value']['response_body'])['file_name'],
            json.loads(report['cases'][0]['rust']['value']['response_body'])['file_name'],
        )

        for bad in [
            make_row('wrong123.bin', 'wxma2'),
            make_row('phase1-download123.txt', 'wxma2'),
            make_row('phase1-download123.bin', 'wrongdir'),
            make_row('phase1-download123.bin', 'wxma2', payload='ffff'),
            make_row('phase1-download123.bin', 'wxma2', exists=False),
            make_row('phase1-download123.bin', 'wxma2',
                     actual_trace=[dict(trace[0]), {**trace[1], 'response_status': 503}]),
        ]:
            with self.subTest(bad=bad):
                result = self.api.compare_records([fixture], [java], [bad])
                self.assertFalse(result['passed'])
                self.assertNotEqual(result['cases'][0]['status'], 'EQUIVALENT')

    def test_file_semantics_missing_required_evidence_fails_closed(self):
        import json
        fixture = {'id': 'case1', 'operation': 'miniapp.http.media-download-file',
                   'comparison': 'file_semantics', 'input': {}}
        record = {'id': 'case1', 'operation': 'miniapp.http.media-download-file',
                  'result': {'kind': 'value', 'value': {
                      'response_body': json.dumps({
                          'file_name':'a.bin','bytes_hex':'00',
                          'file_exists':True,'temp_dir_name':'wxma1'
                      }),
                      'request_trace': [], 'token_calls': 1, 'api_calls': 1
                  }}}
        result = self.api.compare_records([fixture], [record], [record])
        self.assertFalse(result['passed'])
        self.assertEqual(result['cases'][0]['status'], 'INFRA_ERROR')

    def test_http_error_mode_compares_category_and_wire_trace_but_preserves_raw_types(self):
        fixture = {"id": "case1", "operation": "http", "comparison": "http_error", "input": {}}
        trace = [{
            "sequence": 1, "kind": "api", "method": "GET",
            "target": "/probe?access_token=T1", "content_type": None,
            "body": "", "response_status": 503, "response_body": "{}"
        }]
        java = {"id": "case1", "operation": "http", "result": {
            "kind": "exception", "type": "WxRuntimeException",
            "cause_type": "HttpResponseException", "category": "http_status",
            "request_trace": trace, "token_calls": 1, "api_calls": 1
        }}
        rust = {"id": "case1", "operation": "http", "result": {
            "kind": "exception", "type": "WxErrorException::Runtime",
            "category": "http_status", "request_trace": trace,
            "token_calls": 1, "api_calls": 1
        }}
        report = self.api.compare_records([fixture], [java], [rust])
        self.assertTrue(report["passed"])
        self.assertEqual(report["cases"][0]["java"]["type"], "WxRuntimeException")
        self.assertEqual(report["cases"][0]["rust"]["type"], "WxErrorException::Runtime")

    def test_http_error_mode_rejects_trace_status_or_category_mismatch(self):
        fixture = {"id": "case1", "operation": "http", "comparison": "http_error", "input": {}}
        trace = [{
            "sequence": 1, "kind": "api", "method": "GET",
            "target": "/probe", "content_type": None, "body": "",
            "response_status": 503, "response_body": "{}"
        }]
        java = {"id": "case1", "operation": "http", "result": {
            "kind": "exception", "type": "JavaException", "category": "http_status",
            "request_trace": trace, "token_calls": 1, "api_calls": 1
        }}
        variants = [
            {"kind": "exception", "type": "RustException", "category": "empty_response_runtime",
             "request_trace": trace, "token_calls": 1, "api_calls": 1},
            {"kind": "exception", "type": "RustException", "category": "http_status",
             "request_trace": [{**trace[0], "response_status": 200}], "token_calls": 1, "api_calls": 1},
            {"kind": "value", "value": "not an exception"}
        ]
        for result in variants:
            rust = {"id": "case1", "operation": "http", "result": result}
            report = self.api.compare_records([fixture], [java], [rust])
            self.assertFalse(report["passed"])
            self.assertEqual(report["cases"][0]["status"], "DIFFERENT")

    def test_http_error_mode_compares_business_error_code(self):
        fixture = {"id": "case1", "operation": "http", "comparison": "http_error", "input": {}}
        trace = [{
            "sequence": 1, "kind": "api", "method": "POST", "target": "/probe",
            "content_type": "application/json; charset=UTF-8", "custom_headers": {},
            "body": "{}", "response_status": 200, "response_content_type": "text/xml; charset=UTF-8",
            "response_body": ""
        }]
        java = {"id": "case1", "operation": "http", "result": {
            "kind": "exception", "type": "WxErrorException", "category": "empty_response_business",
            "error_code": -99, "request_trace": trace, "token_calls": 1, "api_calls": 1
        }}
        rust = {"id": "case1", "operation": "http", "result": {
            "kind": "exception", "type": "WxErrorException::Wx", "category": "empty_response_business",
            "error_code": -99, "request_trace": trace, "token_calls": 1, "api_calls": 1
        }}
        self.assertTrue(self.api.compare_records([fixture], [java], [rust])["passed"])
        rust["result"]["error_code"] = -1
        report = self.api.compare_records([fixture], [java], [rust])
        self.assertFalse(report["passed"])
        self.assertEqual(report["cases"][0]["status"], "DIFFERENT")
        rust["result"].pop("error_code")
        report = self.api.compare_records([fixture], [java], [rust])
        self.assertFalse(report["passed"])
        self.assertEqual(report["cases"][0]["status"], "DIFFERENT")

    def test_http_error_mode_requires_observed_trace_and_call_counts(self):
        fixture = {"id": "case1", "operation": "http", "comparison": "http_error", "input": {}}
        row = {"id": "case1", "operation": "http", "result": {
            "kind": "exception", "type": "SomeException", "category": "http_status"
        }}
        report = self.api.compare_records([fixture], [row], [row])
        self.assertFalse(report["passed"])
        self.assertEqual(report["cases"][0]["status"], "INFRA_ERROR")


    def multipart_record(self, boundary, *, text_header='Content-Type', outer_header_name='Content-Type', payload=b'FILE', response='{"errcode":0}'):
        import json
        body = (
            f'--{boundary}\r\n'
            'Content-Disposition: form-data; name="media"; filename="probe.bin"\r\n'
            'Content-Type: application/octet-stream\r\n\r\n'
        ).encode('ascii') + payload + (
            f'\r\n--{boundary}\r\n'
            'Content-Disposition: form-data; name="description"\r\n'
            f'{text_header}: text/plain; charset=UTF-8\r\n\r\n'
            'probe text\r\n'
            f'--{boundary}--\r\n'
        ).encode('ascii')
        content_type = f'multipart/form-data; charset=ISO-8859-1; boundary={boundary}'
        raw_header_block = (
            'POST /cgi-bin/media/upload?access_token=T1 HTTP/1.1\r\n'
            'Host: 127.0.0.1:12345\r\n'
            f'{outer_header_name}: {content_type}\r\n'
            f'Content-Length: {len(body)}\r\n'
            'Connection: close\r\n\r\n'
        ).encode('ascii')
        trace = [
            {
                'kind': 'token', 'method': 'GET', 'target': '/cgi-bin/token',
                'content_type': None, 'body_hex': '', 'custom_headers': {},
                'response_status': 200, 'response_content_type': 'application/json; charset=UTF-8',
                'response_headers': {}, 'response_body': '{"access_token":"T1"}',
                'response_body_hex': '7b226163636573735f746f6b656e223a225431227d',
            },
            {
                'kind': 'api', 'method': 'POST', 'target': '/cgi-bin/media/upload?access_token=T1',
                'content_type': content_type,
                'raw_header_block_hex': raw_header_block.hex(),
                'body': body.decode('latin1'), 'body_hex': body.hex(),
                'custom_headers': {'x-probe': ['wp03']},
                'response_status': 200, 'response_content_type': 'application/json; charset=UTF-8',
                'response_headers': {}, 'response_body': response,
                'response_body_hex': response.encode('utf-8').hex(),
            },
        ]
        return {
            'id': 'multipart-case', 'operation': 'upload',
            'result': {'kind': 'value', 'value': {
                'response_body': response, 'request_trace': trace,
                'token_calls': 1, 'api_calls': 1,
            }},
        }

    def compare_multipart(self, java, rust):
        fixture = {
            'id': 'multipart-case', 'operation': 'upload',
            'comparison': 'multipart', 'input': {},
        }
        return self.api.compare_records([fixture], [java], [rust])

    def test_default_upload_separates_framing_header_and_content(self):
        left = self.multipart_record("a")
        right = self.multipart_record("bb", text_header="content-type")
        case = self.compare_multipart(left, right)["cases"][0]
        self.assertEqual(case["boundary_length_delta"], 3)
        self.assertEqual(case["other_length_delta"], 0)
        self.assertEqual(case["part_differences"], [{"index": 1, "fields": ["raw_headers"]}])
        self.assertFalse(case["raw_multipart_capture_equal"])
        right = self.multipart_record("bb", payload=b"FILES")
        case = self.compare_multipart(left, right)["cases"][0]
        self.assertEqual(case["other_length_delta"], 1)
        self.assertEqual(case["part_differences"], [{"index": 0, "fields": ["body"]}])

    def test_exact_raw_and_mime_parity_does_not_claim_business_behavior(self):
        java = self.multipart_record('fixed-boundary')
        rust = self.multipart_record('fixed-boundary')
        report = self.compare_multipart(java, rust)
        case = report['cases'][0]
        self.assertFalse(report['passed'])
        self.assertEqual(case['status'], 'DIFFERENT')
        self.assertTrue(case['strict_equal'])
        self.assertTrue(case['raw_multipart_capture_equal'])
        self.assertTrue(case['raw_http_header_block_captured'])
        self.assertTrue(case['raw_http_header_block_equal'])
        self.assertTrue(case['raw_header_name_sequence_equal'])
        self.assertTrue(case['http_header_semantics_equal'])
        self.assertTrue(case['raw_part_header_fields_equal'])
        self.assertTrue(case['raw_multipart_body_equal'])
        self.assertTrue(case['raw_content_type_equal'])
        self.assertTrue(case['raw_content_type_header_line_equal'])
        self.assertTrue(case['mime_semantics_equal'])
        self.assertTrue(case['business_payload_equal'])
        self.assertIsNone(case['business_behavior_equal'])
        self.assertEqual(case['business_behavior_status'], 'UNVERIFIED')

    def test_early_exception_does_not_hide_missing_or_inconsistent_capture(self):
        early = self.multipart_record("unused")
        early["result"] = {"kind": "exception", "type": "WxError", "request_trace": [],
                           "api_calls": 0, "token_calls": 0}
        self.assertEqual(self.compare_multipart(early, early)["cases"][0]["status"], "DIFFERENT")
        bad = self.multipart_record("broken")
        bad["result"]["value"]["request_trace"][1].pop("raw_header_block_hex")
        self.assertEqual(self.compare_multipart(early, bad)["cases"][0]["status"], "INFRA_ERROR")
        early["result"]["api_calls"] = 1
        self.assertEqual(self.compare_multipart(early, early)["cases"][0]["status"], "INFRA_ERROR")
        early["result"].pop("request_trace")
        self.assertEqual(self.compare_multipart(early, early)["cases"][0]["status"], "INFRA_ERROR")

    def test_multipart_first_attempt_cannot_be_hidden_by_equal_retry(self):
        rows = []
        for payload in (b"LEFT", b"RIGHT"):
            row = self.multipart_record("first", payload=payload)
            value = row["result"]["value"]
            value["request_trace"].append(self.multipart_record("retry")["result"]["value"]["request_trace"][1])
            value["api_calls"] = 2
            rows.append(row)
        case = self.compare_multipart(*rows)["cases"][0]
        self.assertFalse(case["mime_semantics_equal"])
        self.assertFalse(case["business_payload_equal"])
        self.assertFalse(case["raw_multipart_capture_equal"])
        self.assertTrue(case["upload_attempts"][1]["raw_multipart_capture_equal"])

    def test_outer_header_diagnostics_identify_extra_replay_and_changed_charset(self):
        java = self.multipart_record("boundary")
        rust = self.multipart_record("alternate")
        value = rust["result"]["value"]
        trace = value["request_trace"][1]
        original = trace["content_type"]
        trace["content_type"] = original + "; charset=UTF-8"
        raw = bytes.fromhex(trace["raw_header_block_hex"])
        trace["raw_header_block_hex"] = raw.replace(original.encode(), trace["content_type"].encode()).hex()
        value["request_trace"].append(self.multipart_record("retry")["result"]["value"]["request_trace"][1])
        value["api_calls"] = 2
        case = self.compare_multipart(java, rust)["cases"][0]
        self.assertEqual(case["unpaired_uploads"], {"java": 0, "rust": 1})
        self.assertFalse(case["upload_attempts"][0]["outer_header_differences"]["content_type_boundary_only"])
        self.assertFalse(case["raw_multipart_capture_equal"])

    def test_quoted_boundary_preserves_wire_but_recognizes_uuid(self):
        boundary = "httpclient_boundary_016bfd56-4e20-4658-af7c-0c6bde8e5ddf"
        rust = self.multipart_record(boundary)
        trace = rust["result"]["value"]["request_trace"][1]
        raw = bytes.fromhex(trace["raw_header_block_hex"])
        quoted = f'"{boundary}"'
        trace["content_type"] = trace["content_type"].replace(boundary, quoted)
        trace["raw_header_block_hex"] = raw.replace(boundary.encode(), quoted.encode()).hex()
        case = self.compare_multipart(self.multipart_record(boundary), rust)["cases"][0]
        self.assertTrue(case["rust_boundary_hc5_uuid_v4"])
        self.assertFalse(case["raw_content_type_equal"])
        self.assertFalse(case["raw_http_header_block_equal"])

    def test_invalid_exception_trace_fails_closed(self):
        row = self.multipart_record("sample")
        row["result"] = {"kind": "exception", "type": "WxError", "request_trace": None}
        report = self.compare_multipart(row, row)
        self.assertEqual(report["cases"][0]["status"], "INFRA_ERROR")
        self.assertFalse(report["passed"])

    def test_hc5_uuid_shape_is_diagnostic_only(self):
        valid = "httpclient_boundary_016bfd56-4e20-4658-af7c-0c6bde8e5ddf"
        for boundary in (valid, valid.replace("-4658-", "-1658-"),
                         valid.replace("-af7c-", "-0f7c-"), valid + "0"):
            with self.subTest(boundary=boundary):
                report = self.compare_multipart(self.multipart_record(valid),
                                                self.multipart_record(boundary))
                case = report["cases"][0]
                self.assertTrue(case["java_boundary_hc5_uuid_v4"])
                self.assertEqual(case["rust_boundary_hc5_uuid_v4"], boundary == valid)
                self.assertFalse(report["passed"])

    def test_multipart_error_preserves_wire_evidence_without_passing(self):
        java = self.multipart_record("java-boundary")
        rust = self.multipart_record("rust-boundary")
        for row in (java, rust):
            row["result"] = dict(row["result"]["value"], kind="exception",
                                 type="WxErrorException", error_code=40013)
        report = self.compare_multipart(java, rust)
        case = report["cases"][0]
        self.assertFalse(report["passed"])
        self.assertEqual(case["status"], "DIFFERENT")
        self.assertTrue(case["raw_http_header_block_captured"])
        self.assertFalse(case["raw_multipart_capture_equal"])
        self.assertTrue(case["mime_semantics_equal"])
        self.assertEqual(case["business_behavior_status"], "UNVERIFIED")

    def test_outer_header_diagnostics_keep_duplicate_order_and_raw_verdict(self):
        java = self.multipart_record('java-boundary')
        rust = self.multipart_record('rust-boundary')
        for row, headers in [(java, b'User-Agent: java\r\nX-Probe: a\r\nX-Probe: b'),
                             (rust, b'Accept: */*\r\nx-probe: b\r\nx-probe: a')]:
            trace = row['result']['value']['request_trace'][1]
            raw = bytes.fromhex(trace['raw_header_block_hex'])
            trace['raw_header_block_hex'] = raw.replace(b'Connection: close', headers).hex()
        case = self.compare_multipart(java, rust)['cases'][0]
        self.assertEqual(case['outer_header_differences'], {
            'java_only': ['user-agent'], 'rust_only': ['accept'],
            'changed_values': ['content-type', 'x-probe'],
            'content_type_boundary_only': True,
        })
        self.assertFalse(case['strict_equal'])
        self.assertEqual(case['business_behavior_status'], 'UNVERIFIED')

    def test_multipart_boundary_difference_is_not_normalized_to_pass(self):
        java = self.multipart_record('java-boundary')
        rust = self.multipart_record('rust-boundary')
        report = self.compare_multipart(java, rust)
        case = report['cases'][0]
        self.assertFalse(report['passed'])
        self.assertEqual(case['status'], 'DIFFERENT')
        self.assertFalse(case['strict_equal'])
        self.assertFalse(case['raw_multipart_capture_equal'])
        self.assertFalse(case['raw_http_header_block_equal'])
        self.assertTrue(case['raw_header_name_sequence_equal'])
        self.assertFalse(case['http_header_semantics_equal'])
        self.assertTrue(case['raw_part_header_fields_equal'])
        self.assertFalse(case['raw_multipart_body_equal'])
        self.assertFalse(case['raw_content_type_equal'])
        self.assertTrue(case['forensic_only_boundary_substitution_equal'])
        self.assertEqual(case['forensic_boundary_occurrences_java'], 3)
        self.assertEqual(case['forensic_boundary_occurrences_rust'], 3)
        self.assertTrue(case['mime_semantics_equal'])
        self.assertTrue(case['business_payload_equal'])
        self.assertIsNone(case['business_behavior_equal'])

    def test_multipart_header_case_difference_is_raw_different_but_mime_equivalent(self):
        java = self.multipart_record('fixed-boundary', text_header='Content-Type')
        rust = self.multipart_record('fixed-boundary', text_header='content-type')
        report = self.compare_multipart(java, rust)
        case = report['cases'][0]
        self.assertFalse(report['passed'])
        self.assertEqual(case['status'], 'DIFFERENT')
        self.assertFalse(case['raw_multipart_body_equal'])
        self.assertTrue(case['raw_http_header_block_equal'])
        self.assertTrue(case['http_header_semantics_equal'])
        self.assertFalse(case['raw_part_header_fields_equal'])
        self.assertTrue(case['mime_semantics_equal'])
        self.assertTrue(case['business_payload_equal'])
        self.assertIsNone(case['business_behavior_equal'])

    def test_multipart_payload_difference_fails_mime_and_business_semantics(self):
        java = self.multipart_record('fixed-boundary', payload=b'FILE')
        rust = self.multipart_record('fixed-boundary', payload=b'FAIL')
        report = self.compare_multipart(java, rust)
        case = report['cases'][0]
        self.assertFalse(report['passed'])
        self.assertEqual(case['status'], 'DIFFERENT')
        self.assertFalse(case['mime_semantics_equal'])
        self.assertFalse(case['business_payload_equal'])
        self.assertIsNone(case['business_behavior_equal'])

    def test_multipart_business_response_difference_is_not_hidden(self):
        java = self.multipart_record('fixed-boundary', response='{"errcode":0}')
        rust = self.multipart_record('fixed-boundary', response='{"errcode":-1}')
        report = self.compare_multipart(java, rust)
        case = report['cases'][0]
        self.assertFalse(report['passed'])
        self.assertEqual(case['status'], 'DIFFERENT')
        self.assertTrue(case['mime_semantics_equal'])
        self.assertTrue(case['business_payload_equal'])
        self.assertIsNone(case['business_behavior_equal'])


    def test_multipart_field_order_is_preserved_in_business_payload_comparison(self):
        boundary = 'fixed-boundary'
        def record(order):
            row = self.multipart_record(boundary)
            parts = [
                f'--{boundary}\r\n'
                'Content-Disposition: form-data; name="media"; filename="probe.bin"\r\n'
                'Content-Type: application/octet-stream\r\n\r\n'
            ]
            body = parts[0].encode('ascii') + b'FILE\r\n'
            for name, value in order:
                body += (
                    f'--{boundary}\r\n'
                    f'Content-Disposition: form-data; name="{name}"\r\n'
                    'Content-Type: text/plain; charset=UTF-8\r\n\r\n'
                    f'{value}\r\n'
                ).encode('ascii')
            body += f'--{boundary}--\r\n'.encode('ascii')
            trace = row['result']['value']['request_trace'][1]
            trace['body'] = body.decode('latin1')
            trace['body_hex'] = body.hex()
            head = bytes.fromhex(trace['raw_header_block_hex'])
            import re
            head = re.sub(rb'(?m)^Content-Length: [0-9]+(?=\r\n)', b'Content-Length: ' + str(len(body)).encode('ascii'), head)
            trace['raw_header_block_hex'] = head.hex()
            return row

        java = record([('description', 'phase1 description'), ('title', 'phase1 title')])
        rust = record([('title', 'phase1 title'), ('description', 'phase1 description')])
        report = self.compare_multipart(java, rust)
        case = report['cases'][0]
        self.assertFalse(report['passed'])
        self.assertEqual(case['status'], 'DIFFERENT')
        self.assertFalse(case['raw_multipart_body_equal'])
        self.assertFalse(case['mime_semantics_equal'])
        self.assertFalse(case['raw_part_header_fields_equal'])
        self.assertFalse(case['business_payload_equal'])
        self.assertIsNone(case['business_behavior_equal'])

    def test_multipart_non_ascii_field_name_is_not_misreported_as_equivalent(self):
        boundary = 'fixed-boundary'
        java = self.multipart_record(boundary)
        rust = self.multipart_record(boundary)
        def replace_field_name(row, raw_parameter):
            trace = row['result']['value']['request_trace'][1]
            body = bytes.fromhex(trace['body_hex'])
            body = body.replace(
                b'Content-Disposition: form-data; name="description"',
                b'Content-Disposition: form-data; ' + raw_parameter,
            )
            trace['body'] = body.decode('latin1')
            trace['body_hex'] = body.hex()
            head = bytes.fromhex(trace['raw_header_block_hex'])
            import re
            head = re.sub(rb'(?m)^Content-Length: [0-9]+(?=\r\n)', b'Content-Length: ' + str(len(body)).encode('ascii'), head)
            trace['raw_header_block_hex'] = head.hex()
        replace_field_name(java, b'name="??"')
        replace_field_name(rust, b"name*=utf-8''%E6%8F%8F%E8%BF%B0")
        report = self.compare_multipart(java, rust)
        case = report['cases'][0]
        self.assertFalse(report['passed'])
        self.assertEqual(case['status'], 'DIFFERENT')
        self.assertFalse(case['mime_semantics_equal'])
        self.assertFalse(case['raw_part_header_fields_equal'])
        self.assertFalse(case['business_payload_equal'])
        self.assertIsNone(case['business_behavior_equal'])


    def test_outer_http_content_type_header_serialization_is_compared_as_raw_bytes(self):
        java = self.multipart_record('fixed-boundary', outer_header_name='Content-Type')
        rust = self.multipart_record('fixed-boundary', outer_header_name='content-type')
        report = self.compare_multipart(java, rust)
        case = report['cases'][0]
        self.assertFalse(report['passed'])
        self.assertEqual(case['status'], 'DIFFERENT')
        self.assertTrue(case['raw_http_header_block_captured'])
        self.assertFalse(case['raw_http_header_block_equal'])
        self.assertFalse(case['raw_header_name_sequence_equal'])
        self.assertTrue(case['http_header_semantics_equal'])
        self.assertTrue(case['raw_multipart_body_equal'])
        self.assertTrue(case['raw_content_type_equal'])
        self.assertFalse(case['raw_content_type_header_line_equal'])
        self.assertTrue(case['raw_part_header_fields_equal'])
        self.assertTrue(case['mime_semantics_equal'])
        self.assertTrue(case['business_payload_equal'])
        self.assertIsNone(case['business_behavior_equal'])

    def test_multipart_missing_raw_http_header_capture_fails_closed(self):
        java = self.multipart_record('fixed-boundary')
        rust = self.multipart_record('fixed-boundary')
        rust['result']['value']['request_trace'][1].pop('raw_header_block_hex')
        report = self.compare_multipart(java, rust)
        self.assertFalse(report['passed'])
        self.assertEqual(report['cases'][0]['status'], 'INFRA_ERROR')
        self.assertTrue(report['errors'])

    def test_multipart_raw_content_type_must_match_header_block(self):
        java = self.multipart_record('fixed-boundary')
        rust = self.multipart_record('fixed-boundary')
        trace = rust['result']['value']['request_trace'][1]
        head = bytes.fromhex(trace['raw_header_block_hex'])
        trace['raw_header_block_hex'] = head.replace(
            b'charset=ISO-8859-1', b'charset=UTF-8'
        ).hex()
        report = self.compare_multipart(java, rust)
        self.assertFalse(report['passed'])
        self.assertEqual(report['cases'][0]['status'], 'INFRA_ERROR')
        self.assertTrue(report['errors'])

    def test_deliberate_output_mutation_is_detected(self):
        self.assertEqual(self.compare({'signature': 'ABC'}, {'signature': 'ABD'})['cases'][0]['status'], 'DIFFERENT')


if __name__ == '__main__':
    unittest.main()
