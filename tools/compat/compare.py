"""Strict, fail-closed comparison for the WP-03 JSONL adapter protocol."""
from __future__ import annotations

from collections import Counter
from email import policy
from email.parser import BytesParser
from email.utils import collapse_rfc2231_value
import json
import re
from pathlib import Path
from typing import Any
import xml.etree.ElementTree as ET


def load_jsonl(path: Path) -> list[dict[str, Any]]:
    def reject_constant(value: str):
        raise ValueError(f'non-JSON constant: {value}')

    def unique_object(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise ValueError(f'duplicate JSON member: {key}')
            result[key] = value
        return result

    rows = []
    for line_number, line in enumerate(path.read_text(encoding='utf-8-sig').splitlines(), 1):
        if not line.strip():
            continue
        try:
            row = json.loads(line, parse_constant=reject_constant, object_pairs_hook=unique_object)
            if not isinstance(row, dict):
                raise ValueError('record must be an object')
            rows.append(row)
        except ValueError as error:
            raise ValueError(f'{path.name}:{line_number}: {error}') from error
    return rows


def _strict(value: Any):
    """JSON object order is irrelevant; primitive types and array order are not."""
    if isinstance(value, dict):
        return ('object', tuple((key, _strict(item)) for key, item in sorted(value.items())))
    if isinstance(value, list):
        return ('array', tuple(_strict(item) for item in value))
    return (type(value).__name__, value)


def _xml(value: Any):
    if not isinstance(value, str):
        raise ValueError('XML comparison requires a string value')
    if '<!DOCTYPE' in value.upper() or '<!ENTITY' in value.upper():
        raise ValueError('DTD/entity declarations are not allowed')
    def element(node):
        return (node.tag, tuple(sorted(node.attrib.items())), node.text,
                tuple((element(child), child.tail) for child in node))
    return element(ET.fromstring(value))



def _file_semantics(fixture: dict, java: dict, rust: dict) -> bool:
    """Compare explicit file-contract invariants, retaining raw names and traces.

    This intentionally does NOT establish byte-for-byte result equality: both SDKs
    allocate independent random temporary names. Any other difference remains a
    failure, including a changed HTTP request/response, file bytes or metadata.
    """
    expected = fixture['input']
    required = ('expected_file_prefix', 'expected_file_extension', 'expected_bytes_hex')
    for key in required:
        if not isinstance(expected.get(key), str) or not expected[key]:
            raise ValueError(f'file_semantics requires {key}')
    prefix = expected['expected_file_prefix']
    extension = expected['expected_file_extension']
    if not extension.startswith('.') or '/' in prefix or '\\' in prefix:
        raise ValueError('file_semantics invalid expected filename contract')
    try:
        desired_bytes = bytes.fromhex(expected['expected_bytes_hex'])
    except ValueError as error:
        raise ValueError('file_semantics invalid expected_bytes_hex') from error

    results = []
    for entry in (java, rust):
        if entry['kind'] != 'value':
            return False
        value = entry.get('value')
        if not isinstance(value, dict):
            raise ValueError('file_semantics requires value object')
        for key in ('response_body', 'request_trace', 'token_calls', 'api_calls'):
            if key not in value:
                raise ValueError(f'file_semantics missing {key}')
        if not isinstance(value['request_trace'], list):
            raise ValueError('file_semantics requires request_trace')
        if type(value['token_calls']) is not int or type(value['api_calls']) is not int:
            raise ValueError('file_semantics requires integer request counts')
        if value['token_calls'] < 1 or value['api_calls'] != 1:
            raise ValueError('file_semantics requires one API request and token evidence')

        if not isinstance(value['response_body'], str):
            raise ValueError('file_semantics requires JSON response_body')
        try:
            file = json.loads(value['response_body'])
        except (ValueError, TypeError) as error:
            raise ValueError('file_semantics requires JSON file result') from error
        if not isinstance(file, dict) or set(file) != {
            'file_name', 'temp_dir_name', 'file_exists', 'bytes_hex',
        }:
            raise ValueError('file_semantics requires exact file evidence fields')
        name, directory = file['file_name'], file['temp_dir_name']
        if not isinstance(name, str) or not isinstance(directory, str):
            raise ValueError('file_semantics filename and directory must be strings')
        try:
            content = bytes.fromhex(file['bytes_hex'])
        except (TypeError, ValueError) as error:
            raise ValueError('file_semantics invalid downloaded bytes_hex') from error

        valid = (
            file['file_exists'] is True
            and name.startswith(prefix)
            and name.endswith(extension)
            and len(name) > len(prefix) + len(extension)
            and '/' not in name and '\\' not in name
            and directory.startswith('wxma')
            and len(directory) > 4
            and '/' not in directory and '\\' not in directory
            and content == desired_bytes
        )
        results.append((valid, value))

    left, right = results
    return (
        left[0] and right[0]
        and _strict(left[1]['request_trace']) == _strict(right[1]['request_trace'])
        and left[1]['token_calls'] == right[1]['token_calls']
        and left[1]['api_calls'] == right[1]['api_calls']
    )



def _multipart_uploads(result: dict, label: str) -> list:
    """Validate every upload attempt, including errors and requests before a retry."""
    value = result if result.get('kind') == 'exception' else result.get('value')
    if not isinstance(value, dict) or not isinstance(value.get('request_trace'), list):
        raise ValueError(f'{label}: multipart comparison requires request_trace')
    trace = value['request_trace']
    if not all(isinstance(entry, dict) for entry in trace):
        raise ValueError(f'{label}: malformed trace entry')
    uploads = [_multipart_request(entry, label) for entry in trace if entry.get('method') == 'POST']
    if type(value.get('api_calls')) is not int or value['api_calls'] != len(uploads):
        raise ValueError(f'{label}: multipart POST count differs from api_calls')
    if not uploads and result.get('kind') != 'exception':
        raise ValueError(f'{label}: multipart POST request missing')
    return uploads


def _multipart_request(trace: dict, label: str) -> tuple:
    """Parse the captured multipart body without normalizing the raw evidence."""
    content_type = trace.get('content_type')
    body_hex = trace.get('body_hex')
    raw_header_hex = trace.get('raw_header_block_hex')
    if not isinstance(content_type, str) or not isinstance(body_hex, str):
        raise ValueError(f'{label}: raw multipart Content-Type/body_hex missing')
    if not isinstance(raw_header_hex, str) or not raw_header_hex:
        raise ValueError(f'{label}: raw HTTP header block capture missing')
    try:
        body = bytes.fromhex(body_hex)
        raw_header_block = bytes.fromhex(raw_header_hex)
        if not raw_header_block.endswith(b'\r\n\r\n'):
            raise ValueError('raw HTTP header block must end with CRLF CRLF')
        lines = raw_header_block[:-4].split(b'\r\n')
        request_line = lines[0].split()
        if len(request_line) < 2:
            raise ValueError('raw HTTP request line is malformed')
        if request_line[0].decode('ascii') != trace.get('method'):
            raise ValueError('raw HTTP request line method differs from trace')
        if request_line[1].decode('ascii') != trace.get('target'):
            raise ValueError('raw HTTP request line target differs from trace')
        content_type_lines = [
            line for line in lines[1:]
            if line.split(b':', 1)[0].strip().lower() == b'content-type'
        ]
        if len(content_type_lines) != 1:
            raise ValueError('raw HTTP header block must contain exactly one Content-Type')
        raw_content_type_line = content_type_lines[0]
        raw_content_type_value = raw_content_type_line.split(b':', 1)[1].strip(b' \t').decode('latin-1')
        if raw_content_type_value != content_type:
            raise ValueError('raw Content-Type line differs from parsed request trace')
        content_length_lines = [
            line for line in lines[1:]
            if line.split(b':', 1)[0].strip().lower() == b'content-length'
        ]
        if len(content_length_lines) != 1:
            raise ValueError('raw HTTP header block must contain exactly one Content-Length')
        content_length_value = content_length_lines[0].split(b':', 1)[1].strip(b' \t')
        if not content_length_value.isdigit() or int(content_length_value) != len(body):
            raise ValueError('raw Content-Length differs from captured multipart entity bytes')
        if any(line.split(b':', 1)[0].strip().lower() == b'transfer-encoding' for line in lines[1:]):
            raise ValueError('chunked transfer encoding is outside this fixed-length multipart capture')
        raw_header_names = []
        raw_header_lines = []
        grouped_headers = {}
        for line in lines[1:]:
            if b':' not in line:
                raise ValueError('malformed raw HTTP header field')
            raw_name, raw_value = line.split(b':', 1)
            name = raw_name.decode('ascii')
            value = raw_value.strip(b' \t').decode('latin-1')
            raw_header_names.append(name)
            raw_header_lines.append(line.decode('latin-1'))
            grouped_headers.setdefault(name.lower(), []).append(value)
        header_semantics = tuple((name, tuple(values)) for name, values in sorted(grouped_headers.items()))
        envelope = (
            b'Content-Type: ' + content_type.encode('ascii')
            + b'\r\nMIME-Version: 1.0\r\n\r\n' + body
        )
    except (ValueError, UnicodeEncodeError, IndexError) as error:
        raise ValueError(f'{label}: invalid raw multipart/header evidence: {error}') from error

    message = BytesParser(policy=policy.default).parsebytes(envelope)
    if message.get_content_type().lower() != 'multipart/form-data' or not message.is_multipart():
        raise ValueError(f'{label}: request is not a parseable multipart/form-data body')
    boundary = message.get_boundary()
    if not boundary:
        raise ValueError(f'{label}: multipart boundary missing')

    def parameter_value(value):
        if isinstance(value, tuple):
            return collapse_rfc2231_value(value, errors='replace')
        return value

    outer_params = message.get_params(header='content-type', unquote=True) or []
    outer_semantics = (
        message.get_content_type().lower(),
        tuple(sorted(
            (str(key).lower(),
             str(parameter_value(value)).casefold() if str(key).lower() == 'charset'
             else str(parameter_value(value)))
            for key, value in outer_params[1:]
            if str(key).lower() != 'boundary'
        )),
    )

    parts = []
    raw_part_header_fields = []
    for part in message.iter_parts():
        # email.policy preserves non-ASCII raw header octets as surrogate escapes.
        # Store their exact bytes as hex so the report remains valid UTF-8 JSON.
        raw_part_header_fields.append(tuple(
            (name.encode('ascii', 'surrogateescape').hex(),
             value.encode('ascii', 'surrogateescape').hex())
            for name, value in part.raw_items()
        ))
        disposition = part.get_content_disposition()
        disposition_params = part.get_params(header='content-disposition', unquote=True) or []
        normalized_disposition_params = tuple(sorted(
            (str(key).lower(), str(parameter_value(value)))
            for key, value in disposition_params[1:]
        ))
        content_type_params = part.get_params(header='content-type', unquote=True) or []
        normalized_content_type_params = tuple(sorted(
            (str(key).lower(),
             str(parameter_value(value)).casefold() if str(key).lower() == 'charset'
             else str(parameter_value(value)))
            for key, value in content_type_params[1:]
        ))
        extra_headers = []
        for header_name, header_value in part.items():
            lower_name = header_name.lower()
            if lower_name not in ('content-disposition', 'content-type'):
                extra_headers.append((lower_name, header_value.strip()))
        payload = part.get_payload(decode=True)
        if payload is None:
            payload = b''
        parts.append({
            'disposition': (disposition or '').lower(),
            'disposition_params': normalized_disposition_params,
            'name': part.get_param('name', header='content-disposition'),
            'filename': part.get_filename(),
            'content_type': part.get_content_type().lower(),
            'content_type_params': normalized_content_type_params,
            'extra_headers': tuple(sorted(extra_headers)),
            'body': payload,
        })
    return trace, body, raw_header_block, raw_content_type_line, raw_header_names, raw_header_lines, header_semantics, outer_semantics, parts, raw_part_header_fields, boundary


def _multipart_business_payload(parts: list) -> tuple:
    """Compare ordered business fields without claiming the canned stub proves remote behavior."""
    names = [part['name'] for part in parts]
    if any(name is None for name in names):
        raise ValueError('multipart part missing Content-Disposition name')
    # Preserve order and duplicates: multipart/form-data is a sequence, and endpoint
    # order-insensitivity has not been established for every upload API.
    return tuple(
        (part['name'], part['filename'], part['content_type'], part['body'])
        for part in parts
    )


def _forensic_boundary_substitution(body: bytes, boundary: str, expected_count: int):
    """Diagnostic-only delimiter substitution; never used for an equivalence verdict."""
    pattern = re.compile(rb'(?m)^--' + re.escape(boundary.encode('ascii')) + rb'(?=(?:--)?\r\n)')
    normalized, count = pattern.subn(b'--<BOUNDARY>', body)
    return normalized, count, count == expected_count


def is_hc5_boundary(boundary: str) -> bool:
    return re.fullmatch(
        r'httpclient_boundary_[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}',
        boundary,
    ) is not None


def _multipart_comparison(java: dict, rust: dict) -> dict:
    left = _multipart_uploads(java, 'java')
    right = _multipart_uploads(rust, 'rust')
    attempts = {
        'java_upload_boundaries': [item[-1] for item in left],
        'rust_upload_boundaries': [item[-1] for item in right],
        'unpaired_uploads': {'java': max(0, len(left) - len(right)),
                             'rust': max(0, len(right) - len(left))},
    }
    if not left or not right:
        return {
            **attempts,
            'strict_equal': _strict(java) == _strict(rust),
            'raw_multipart_capture_equal': False,
            'raw_http_header_block_captured': False,
            'raw_http_header_block_equal': False,
            'raw_header_name_sequence_equal': False,
            'http_header_semantics_equal': False,
            'raw_multipart_body_equal': False,
            'raw_content_type_equal': False,
            'raw_content_type_header_line_equal': False,
            'raw_part_header_fields_equal': False,
            'mime_semantics_equal': False,
            'business_payload_equal': False,
            'business_behavior_equal': None,
            'business_behavior_status': 'UNVERIFIED',
        }
    pairs = [_compare_upload_attempt(a, b) for a, b in zip(left, right)]
    # Retain final POST details for existing report readers. A retry cannot
    # erase an earlier difference, and unpaired attempts fail all equality flags.
    summary = dict(pairs[-1])
    if len(left) > 1 or len(right) > 1:
        summary['upload_attempts'] = pairs
        for key in pairs[-1]:
            if key.endswith('_equal') and key != 'business_behavior_equal':
                summary[key] = len(left) == len(right) and all(pair[key] for pair in pairs)
    return {**summary, **attempts, 'strict_equal': _strict(java) == _strict(rust)}


def _compare_upload_attempt(left: tuple, right: tuple) -> dict:
    (left_trace, left_body, left_raw_head, left_ct_line, left_header_names,
     left_header_lines, left_header_semantics, left_outer, left_parts, left_part_headers, left_boundary) = left
    (right_trace, right_body, right_raw_head, right_ct_line, right_header_names,
     right_header_lines, right_header_semantics, right_outer, right_parts, right_part_headers, right_boundary) = right

    raw_body_equal = left_body == right_body
    raw_content_type_equal = left_trace['content_type'] == right_trace['content_type']
    raw_header_block_equal = left_raw_head == right_raw_head
    raw_content_type_line_equal = left_ct_line == right_ct_line
    raw_header_name_sequence_equal = left_header_names == right_header_names
    http_header_semantics_equal = left_header_semantics == right_header_semantics
    # 仅用于定位差异。保留原始字段值、重复值顺序以及严格比较结果。
    java_headers, rust_headers = dict(left_header_semantics), dict(right_header_semantics)
    common = java_headers.keys() & rust_headers.keys()
    boundary_only = False
    if left_boundary != right_boundary and left_outer == right_outer:
        pattern = r'(?i:(;\s*boundary\s*=\s*))("?)' + re.escape(left_boundary) + r'\2(?=\s*(?:;|$))'
        candidate, count = re.subn(pattern, lambda m: m[1] + m[2] + right_boundary + m[2],
                                   left_trace['content_type'])
        boundary_only = count == 1 and candidate == right_trace['content_type']
    header_differences = {
        'java_only': sorted(java_headers.keys() - rust_headers.keys()),
        'rust_only': sorted(rust_headers.keys() - java_headers.keys()),
        'changed_values': sorted(name for name in common if java_headers[name] != rust_headers[name]),
        'content_type_boundary_only': boundary_only,
    }
    raw_part_header_fields_equal = left_part_headers == right_part_headers
    raw_request_equal = (
        left_trace.get('method') == right_trace.get('method')
        and left_trace.get('target') == right_trace.get('target')
        and raw_header_block_equal
        and raw_body_equal
        and raw_content_type_equal
        and _strict(left_trace.get('custom_headers')) == _strict(right_trace.get('custom_headers'))
    )
    mime_equal = left_outer == right_outer and left_parts == right_parts
    left_neutral, left_boundary_count, left_boundary_count_valid = _forensic_boundary_substitution(
        left_body, left_boundary, len(left_parts) + 1
    )
    right_neutral, right_boundary_count, right_boundary_count_valid = _forensic_boundary_substitution(
        right_body, right_boundary, len(right_parts) + 1
    )
    boundary_substitution_diagnostic_equal = (
        left_boundary_count_valid and right_boundary_count_valid and left_neutral == right_neutral
    )

    business_payload_equal = (
        _multipart_business_payload(left_parts) == _multipart_business_payload(right_parts)
    )
    # 按发送顺序定位差异。只记录不同的字段，不在日志中复制文件或表单内容。
    differences = []
    for index in range(max(len(left_parts), len(right_parts))):
        if index >= len(left_parts) or index >= len(right_parts):
            fields = ["missing_java" if index >= len(left_parts) else "missing_rust"]
        else:
            fields = [key for key in ("name", "filename", "content_type", "body")
                      if left_parts[index][key] != right_parts[index][key]]
            if left_part_headers[index] != right_part_headers[index]:
                fields.append("raw_headers")
        if fields:
            differences.append({"index": index, "fields": fields})

    # 正值表示 Rust 更长。仅在分隔符计数完整时拆分长度，避免把文件内容计为边界。
    framing_delta = other_delta = None
    if left_boundary_count_valid and right_boundary_count_valid:
        framing_delta = len(right_boundary) * right_boundary_count - len(left_boundary) * left_boundary_count
        other_delta = len(right_body) - len(left_body) - framing_delta
    return {
        'part_differences': differences,
        'boundary_length_delta': framing_delta,
        'other_length_delta': other_delta,
        'raw_multipart_capture_equal': raw_request_equal,
        'raw_http_header_block_captured': True,
        'raw_http_header_block_equal': raw_header_block_equal,
        'raw_header_name_sequence_equal': raw_header_name_sequence_equal,
        'http_header_semantics_equal': http_header_semantics_equal,
        'outer_header_differences': header_differences,
        'java_raw_http_header_names': left_header_names,
        'rust_raw_http_header_names': right_header_names,
        'java_raw_http_header_lines': left_header_lines,
        'rust_raw_http_header_lines': right_header_lines,
        'raw_part_header_fields_equal': raw_part_header_fields_equal,
        'java_raw_part_header_fields': left_part_headers,
        'rust_raw_part_header_fields': right_part_headers,
        'raw_http_header_block_bytes_java': len(left_raw_head),
        'raw_http_header_block_bytes_rust': len(right_raw_head),
        'raw_multipart_body_equal': raw_body_equal,
        'raw_content_type_header_line_equal': raw_content_type_line_equal,
        # Forensic-only diagnostic. It is intentionally excluded from the PASS predicate.
        'forensic_only_boundary_substitution_equal': boundary_substitution_diagnostic_equal,
        'forensic_boundary_occurrences_java': left_boundary_count,
        'forensic_boundary_occurrences_rust': right_boundary_count,
        'raw_content_type_equal': raw_content_type_equal,
        'mime_semantics_equal': mime_equal,
        'business_payload_equal': business_payload_equal,
        # The loopback server returns fixture responses and does not emulate WeChat's
        # multipart endpoint logic. Do not infer business-behavior parity from that stub.
        'business_behavior_equal': None,
        'business_behavior_status': 'UNVERIFIED',
        'business_behavior_evidence': 'loopback response is canned; endpoint semantics are not emulated',
        'java_boundary': left_boundary,
        'rust_boundary': right_boundary,
        'java_boundary_hc5_uuid_v4': is_hc5_boundary(left_boundary),
        'rust_boundary_hc5_uuid_v4': is_hc5_boundary(right_boundary),
        'java_body_bytes': len(left_body),
        'rust_body_bytes': len(right_body),
        'java_part_count': len(left_parts),
        'rust_part_count': len(right_parts),
    }

def compare_records(fixtures: list[dict], java: list[dict], rust: list[dict]) -> dict:
    errors: list[str] = []
    def index(rows, label):
        result = {}
        for row in rows:
            key = row.get('id') if isinstance(row, dict) else None
            if not isinstance(key, str) or not key:
                errors.append(f'{label}: missing/non-string id')
            elif key in result:
                errors.append(f'{label}: duplicate id {key}')
            else:
                result[key] = row
        return result

    expected = index(fixtures, 'fixtures')
    left, right = index(java, 'java'), index(rust, 'rust')
    if not fixtures:
        errors.append('empty fixture set')
    for label, rows in [('java', left), ('rust', right)]:
        if set(rows) != set(expected):
            errors.append(f'{label}: missing={sorted(set(expected)-set(rows))}, unexpected={sorted(set(rows)-set(expected))}')
    cases = []
    for key, fixture in expected.items():
        item = {'id': key, 'operation': fixture.get('operation'), 'status': 'INFRA_ERROR'}
        try:
            if not isinstance(fixture.get('operation'), str) or not fixture['operation']:
                raise ValueError('fixture requires a non-empty operation')
            if not isinstance(fixture.get('input'), dict):
                raise ValueError('fixture requires an input object')
            if key not in left or key not in right:
                raise ValueError('adapter output missing')
            for row in (left[key], right[key]):
                if row.get('operation') != fixture.get('operation'):
                    raise ValueError('operation mismatch')
                if not isinstance(row.get('result'), dict):
                    raise ValueError('missing result object')
                if row['result'].get('kind') not in ('value', 'exception', 'unsupported', 'adapter_error'):
                    raise ValueError('unrecognized result kind')
                if row['result']['kind'] == 'value' and 'value' not in row['result']:
                    raise ValueError('value result requires value member')
                if row['result']['kind'] == 'exception' and not isinstance(row['result'].get('type'), str):
                    raise ValueError('exception result requires a type')
            a, b = left[key]['result'], right[key]['result']
            item.update(java=a, rust=b)
            kinds = {a['kind'], b['kind']}
            if 'adapter_error' in kinds:
                raise ValueError('adapter reported an infrastructure error')
            if 'unsupported' in kinds:
                item['status'] = 'UNSUPPORTED'
            else:
                mode = fixture.get('comparison', 'json')
                if mode == 'json':
                    equal = _strict(a) == _strict(b)
                elif mode == 'xml' and kinds == {'value'}:
                    equal = _xml(a['value']) == _xml(b['value'])
                elif mode == 'xml':
                    equal = _strict(a) == _strict(b)
                elif mode == 'error_category':
                    # Cross-language exception *category* parity is intentionally
                    # weaker than exact type/message parity. Do not apply it to
                    # existing non-fallible production APIs without an explicit fixture.
                    if kinds == {'exception'}:
                        allowed_categories = {'syntax_error', 'null_root', 'field_error'}
                        for result in (a, b):
                            if result.get('category') not in allowed_categories:
                                raise ValueError('error_category requires a recognized actual exception category')
                        equal = a['category'] == b['category']
                    else:
                        equal = False
                elif mode == 'http_error':
                    # Compare real HTTP failure category and server-observed wire trace,
                    # while retaining the original Java/Rust exception type and message.
                    if kinds == {'exception'}:
                        allowed_categories = {'syntax_error', 'http_status', 'empty_response_runtime', 'empty_response_business', 'business_error', 'missing_content_disposition'}
                        for result in (a, b):
                            if result.get('category') not in allowed_categories:
                                raise ValueError('http_error requires a recognized HTTP exception category')
                            if not isinstance(result.get('request_trace'), list):
                                raise ValueError('http_error requires request_trace')
                            if not isinstance(result.get('token_calls'), int) or not isinstance(result.get('api_calls'), int):
                                raise ValueError('http_error requires token_calls and api_calls')
                        error_codes_equal = (
                            a.get('error_code') == b.get('error_code')
                            and (a.get('error_code') is None or isinstance(a.get('error_code'), int))
                            and (b.get('error_code') is None or isinstance(b.get('error_code'), int))
                        )
                        equal = (
                            a['category'] == b['category']
                            and error_codes_equal
                            and _strict(a['request_trace']) == _strict(b['request_trace'])
                            and a['token_calls'] == b['token_calls']
                            and a['api_calls'] == b['api_calls']
                        )
                    else:
                        equal = False
                elif mode == 'file_semantics':
                    item['comparison_scope'] = 'file_semantics'
                    item['raw_value_equal'] = _strict(a) == _strict(b)
                    equal = _file_semantics(fixture, a, b)
                elif mode == 'multipart':
                    item['comparison_scope'] = 'multipart_strict_with_semantics'
                    multipart = _multipart_comparison(a, b)
                    item.update(multipart)
                    # This mode remains strict: semantic/business parity is reported
                    # independently but never substitutes for raw request equality.
                    equal = (
                        multipart['strict_equal']
                        and multipart['raw_multipart_capture_equal']
                        and multipart['mime_semantics_equal']
                        and multipart['business_behavior_equal'] is True
                    )
                else:
                    raise ValueError(f'unsupported comparison mode: {mode}')
                item['status'] = 'EQUIVALENT' if equal else 'DIFFERENT'
        except (ValueError, ET.ParseError) as error:
            item['reason'] = str(error)
            errors.append(f'{key}: {error}')
        cases.append(item)
    counts = Counter(item['status'] for item in cases)
    return {'schema_version': 1, 'passed': bool(cases) and not errors and counts['EQUIVALENT'] == len(cases),
            'counts': dict(counts), 'case_count': len(cases), 'errors': errors, 'cases': cases}
