//! Apache HttpClient 5.5.2 的 EXTENDED 表单编码。分段发送和固定边界测试共用头部编码。

/// 用于固定边界比对的单个表单项。对应 Java: org.apache.hc.client5.http.entity.mime.FormBodyPart
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct MultipartPart<'a> {
    pub(crate) name: &'a str,
    pub(crate) filename: Option<&'a str>,
    pub(crate) content_type: &'a str,
    pub(crate) body: &'a [u8],
}

/// 仅供测试捕获完整实体。对应 Java: org.apache.hc.client5.http.entity.mime.MultipartFormEntity
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SerializedMultipart {
    pub(crate) content_type: String,
    pub(crate) body: Vec<u8>,
}

/// 按指定边界和有序表单项生成完整测试实体，用于与 Java 样本逐字节对照。
#[cfg(test)]
pub(crate) fn serialize_hc5_extended(
    boundary: &str,
    parts: &[MultipartPart<'_>],
) -> Result<SerializedMultipart, String> {
    validate_boundary(boundary)?;
    if parts.is_empty() {
        return Err("Apache multipart probe requires at least one part".to_owned());
    }

    let mut body = Vec::new();
    for part in parts {
        write_part_header(
            &mut body,
            boundary,
            part.name,
            part.filename,
            part.content_type,
            false,
        )?;
        body.extend_from_slice(part.body);
        body.extend_from_slice(b"\r\n");
    }

    write_end(&mut body, boundary);
    Ok(SerializedMultipart {
        content_type: outer_content_type(boundary),
        body,
    })
}

/// 根据已校验的边界生成外层 Content-Type。
pub(super) fn outer_content_type(boundary: &str) -> String {
    format!("multipart/form-data; charset=ISO-8859-1; boundary={boundary}")
}

/// 将单个表单项的边界及头部写入目标缓冲区，拒绝无效的字段和头部值。
pub(super) fn write_part_header(
    output: &mut Vec<u8>,
    boundary: &str,
    name: &str,
    filename: Option<&str>,
    content_type: &str,
    preserve_names: bool,
) -> Result<(), String> {
    if !preserve_names {
        validate_parameter_name(name)?;
    }
    validate_header_value(content_type, "part Content-Type")?;
    output.extend_from_slice(b"--");
    output.extend_from_slice(boundary.as_bytes());
    output.extend_from_slice(b"\r\n");
    write_content_disposition(output, name, filename, preserve_names);
    output.extend_from_slice(b"Content-Type: ");
    output.extend_from_slice(content_type.as_bytes());
    output.extend_from_slice(b"\r\n\r\n");
    Ok(())
}

/// 将指定边界的结束行追加到目标缓冲区。
pub(super) fn write_end(output: &mut Vec<u8>, boundary: &str) {
    output.extend_from_slice(b"--");
    output.extend_from_slice(boundary.as_bytes());
    output.extend_from_slice(b"--\r\n");
}

/// 校验调用方提供的边界，返回无效字符错误。
pub(super) fn validate_boundary(boundary: &str) -> Result<(), String> {
    if boundary.is_empty()
        || !boundary.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'\''
                        | b'('
                        | b')'
                        | b'+'
                        | b'_'
                        | b','
                        | b'-'
                        | b'.'
                        | b'/'
                        | b':'
                        | b'='
                        | b'?'
                )
        })
    {
        return Err("multipart boundary contains unsupported characters".to_owned());
    }
    Ok(())
}

fn validate_parameter_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().any(|ch| ch == '"' || ch.is_control()) {
        return Err("multipart field name is blank or unsafe for a quoted parameter".to_owned());
    }
    Ok(())
}

fn validate_header_value(value: &str, label: &str) -> Result<(), String> {
    if value
        .chars()
        .any(|ch| ch == '\r' || ch == '\n' || ch == '\0')
    {
        return Err(format!("{label} contains a line break or NUL"));
    }
    Ok(())
}

fn write_content_disposition(
    output: &mut Vec<u8>,
    name: &str,
    filename: Option<&str>,
    preserve_names: bool,
) {
    output.extend_from_slice(b"Content-Disposition: form-data; ");
    // 默认保留可逆的字段名，避免不同中文键在 Java 的 ISO-8859-1 转换后都变成问号。
    // 同时转义控制字符、引号和反斜杠，禁止用户输入形成额外的请求头。
    if preserve_names
        && name
            .chars()
            .any(|ch| !ch.is_ascii() || ch.is_control() || matches!(ch, '"' | '\\'))
    {
        output.extend_from_slice(b"name*=utf-8''");
        output.extend_from_slice(rfc5987_percent_encode(name).as_bytes());
    } else {
        output.extend_from_slice(b"name=\"");
        output.extend_from_slice(&encode_iso_8859_1_lossy(name));
        output.push(b'"');
    }

    if let Some(filename) = filename {
        output.extend_from_slice(b"; filename=\"");
        output.extend_from_slice(rfc5987_percent_encode(filename).as_bytes());
        output.push(b'"');

        if !is_iso_8859_1_encodable(filename) {
            // HC5 FormBodyPartBuilder first stores UTF-8'' + encoded filename in
            // filename*, then HttpRFC7578Multipart adds another UTF-8'' prefix
            // and RFC5987-encodes that stored value while writing the header.
            let first_encoding = format!("UTF-8''{}", rfc5987_percent_encode(filename));
            let serialized = format!("UTF-8''{}", rfc5987_percent_encode(&first_encoding));
            output.extend_from_slice(b"; filename*=\"");
            output.extend_from_slice(serialized.as_bytes());
            output.push(b'"');
        }
    }

    output.extend_from_slice(b"\r\n");
}

fn is_iso_8859_1_encodable(value: &str) -> bool {
    value.chars().all(|ch| u32::from(ch) <= 0xff)
}

fn encode_iso_8859_1_lossy(value: &str) -> Vec<u8> {
    value
        .chars()
        .map(|ch| {
            let scalar = u32::from(ch);
            if scalar <= 0xff { scalar as u8 } else { b'?' }
        })
        .collect()
}

fn rfc5987_percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if is_rfc5987_attr_char(*byte) {
            encoded.push(char::from(*byte));
        } else {
            use std::fmt::Write as _;
            write!(&mut encoded, "%{byte:02X}").expect("writing to String cannot fail");
        }
    }
    encoded
}

fn is_rfc5987_attr_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#' | b'$' | b'&' | b'+' | b'-' | b'.' | b'^' | b'_' | 0x60 | b'|' | b'~'
        )
}

/// 使用测试专用的完整缓冲区为分段发送提供对照字节。
#[cfg(test)]
pub(super) fn serialize_common_upload_param_for_probe(
    param: &crate::bean::CommonUploadParam,
    boundary: &str,
) -> Result<SerializedMultipart, String> {
    use crate::util::http::media_upload_request_executor::java_hashmap_iteration_order;

    let file_name = param.data.file_name.as_deref().unwrap_or("file");
    let ordered_fields = param
        .form_fields
        .clone()
        .map(java_hashmap_iteration_order)
        .unwrap_or_default();
    let mut parts = vec![MultipartPart {
        name: &param.name,
        filename: Some(file_name),
        content_type: "application/octet-stream",
        body: &param.data.content,
    }];
    for (name, value) in &ordered_fields {
        parts.push(MultipartPart {
            name,
            filename: None,
            content_type: "text/plain; charset=UTF-8",
            body: value.as_bytes(),
        });
    }
    serialize_hc5_extended(boundary, &parts)
}

#[cfg(test)]
mod tests {
    use super::{MultipartPart, serialize_common_upload_param_for_probe, serialize_hc5_extended};
    use serde_json::Value;

    #[test]
    fn common_upload_param_mapping_matches_hc5_multifield_golden() {
        use crate::bean::{CommonUploadData, CommonUploadParam};
        use std::collections::HashMap;

        let param = CommonUploadParam::with_form_fields(
            "media",
            CommonUploadData::new(
                Some("phase1-multifield.bin".to_owned()),
                hex::decode("00010203fffe0d0a4142437f8081").unwrap(),
            ),
            HashMap::from([
                ("scene".to_owned(), "promo".to_owned()),
                ("title".to_owned(), "phase1 title".to_owned()),
                ("description".to_owned(), "phase1 description".to_owned()),
            ]),
        );
        let actual =
            serialize_common_upload_param_for_probe(&param, "p017-fixed-boundary-03").unwrap();
        let goldens: Vec<Value> =
            include_str!("../../../tests/fixtures/hc5-multipart-serializer-golden.jsonl")
                .lines()
                .filter(|line| !line.trim().is_empty())
                .map(|line| serde_json::from_str(line).expect("valid HC5 golden JSON"))
                .collect();
        let golden = goldens
            .iter()
            .find(|row| row["id"] == "ascii-common-multifield")
            .expect("multi-field golden fixture exists");
        assert_eq!(
            actual.content_type,
            golden["content_type"].as_str().unwrap()
        );
        assert_eq!(
            actual.body,
            hex::decode(golden["body_hex"].as_str().unwrap()).unwrap()
        );
        assert_eq!(
            actual.body.len(),
            golden["content_length"].as_u64().unwrap() as usize
        );
    }

    #[test]
    fn fixed_boundary_serializer_matches_apache_httpclient_5_5_2_golden_bytes() {
        let inputs = include_str!("../../../tests/fixtures/hc5-multipart-serializer-inputs.jsonl");
        let goldens = include_str!("../../../tests/fixtures/hc5-multipart-serializer-golden.jsonl");

        let input_rows: Vec<Value> = inputs
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str(line).expect("valid serializer input JSON"))
            .collect();
        let golden_rows: Vec<Value> = goldens
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str(line).expect("valid Apache golden JSON"))
            .collect();

        assert_eq!(input_rows.len(), golden_rows.len());
        for (input, golden) in input_rows.iter().zip(golden_rows.iter()) {
            let file_bytes = hex::decode(input["file_bytes_hex"].as_str().unwrap())
                .expect("valid file payload hex");
            let file_name = input["file_name"].as_str().unwrap();
            let file_field_name = input["file_field_name"].as_str().unwrap();
            let mut parts = vec![MultipartPart {
                name: file_field_name,
                filename: Some(file_name),
                content_type: "application/octet-stream",
                body: &file_bytes,
            }];

            for pair in input["form_fields"].as_array().unwrap() {
                let name = pair[0].as_str().unwrap();
                let value = pair[1].as_str().unwrap();
                parts.push(MultipartPart {
                    name,
                    filename: None,
                    content_type: "text/plain; charset=UTF-8",
                    body: value.as_bytes(),
                });
            }

            let actual = serialize_hc5_extended(input["boundary"].as_str().unwrap(), &parts)
                .unwrap_or_else(|error| panic!("{}: {error}", input["id"]));
            assert_eq!(
                actual.content_type,
                golden["content_type"].as_str().unwrap(),
                "{} outer Content-Type",
                input["id"]
            );
            let expected_body =
                hex::decode(golden["body_hex"].as_str().unwrap()).expect("valid golden body hex");
            assert_eq!(
                actual.body, expected_body,
                "{} exact multipart entity bytes",
                input["id"]
            );
            assert_eq!(
                actual.body.len(),
                golden["content_length"].as_u64().unwrap() as usize,
                "{} exact entity content length",
                input["id"]
            );
        }
    }

    #[tokio::test]
    async fn reqwest_raw_body_path_transmits_hc5_entity_bytes_without_multipart_reencoding() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw_headers = Vec::new();
            loop {
                let mut byte = [0_u8; 1];
                socket.read_exact(&mut byte).await.unwrap();
                raw_headers.push(byte[0]);
                if raw_headers.ends_with(b"\r\n\r\n") {
                    break;
                }
            }

            let header_text = String::from_utf8(raw_headers.clone()).unwrap();
            let content_length = header_text
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .expect("Reqwest should set Content-Length for a byte body");
            let mut body = vec![0_u8; content_length];
            socket.read_exact(&mut body).await.unwrap();
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                .await
                .unwrap();
            (header_text, body)
        });

        let file = b"\x00\x01\r\n--payload\xff";
        let part = MultipartPart {
            name: "media",
            filename: Some("wire-probe.bin"),
            content_type: "application/octet-stream",
            body: file,
        };
        let serialized = serialize_hc5_extended("fixed-reqwest-body-boundary", &[part]).unwrap();

        let response = reqwest::Client::new()
            .post(format!("http://{address}/upload"))
            .header(
                reqwest::header::CONTENT_TYPE,
                serialized.content_type.clone(),
            )
            .body(serialized.body.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        assert_eq!(response.bytes().await.unwrap().as_ref(), b"{}");

        let (raw_headers, received_body) = server.await.unwrap();
        assert_eq!(received_body, serialized.body);
        let content_type = raw_headers
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-type")
                    .then_some(value.trim())
            })
            .unwrap();
        assert_eq!(content_type, serialized.content_type);
    }

    #[tokio::test]
    async fn reqwest_raw_body_path_runs_ordered_request_interceptors() {
        use crate::http::{HttpRequestInterceptor, send_with_interceptors};
        use reqwest::header::HeaderValue;
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw_headers = Vec::new();
            loop {
                let mut byte = [0_u8; 1];
                socket.read_exact(&mut byte).await.unwrap();
                raw_headers.push(byte[0]);
                if raw_headers.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            let header_text = String::from_utf8(raw_headers).unwrap();
            let content_length = header_text
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            let mut body = vec![0_u8; content_length];
            socket.read_exact(&mut body).await.unwrap();
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                .await
                .unwrap();
            (header_text, body)
        });

        let serialized = serialize_hc5_extended(
            "fixed-interceptor-boundary",
            &[MultipartPart {
                name: "media",
                filename: Some("interceptor.bin"),
                content_type: "application/octet-stream",
                body: b"\x00\xffpayload",
            }],
        )
        .unwrap();
        let interceptor: HttpRequestInterceptor = Arc::new(|request| {
            request.headers_mut().insert(
                "x-wxrust-p017-interceptor",
                HeaderValue::from_static("applied"),
            );
            Ok(())
        });
        let interceptors = [interceptor];
        let client = reqwest::Client::new();
        let response = send_with_interceptors(
            &client,
            client
                .post(format!("http://{address}/upload"))
                .header(
                    reqwest::header::CONTENT_TYPE,
                    serialized.content_type.clone(),
                )
                .body(serialized.body.clone()),
            &interceptors,
        )
        .await
        .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        assert_eq!(response.bytes().await.unwrap().as_ref(), b"{}");

        let (headers, body) = server.await.unwrap();
        assert_eq!(body, serialized.body);
        let content_length = headers
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().unwrap())
            })
            .unwrap();
        assert_eq!(content_length, serialized.body.len());
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("x-wxrust-p017-interceptor: applied"))
        );
    }

    #[tokio::test]
    async fn reqwest_raw_multipart_path_preserves_http_error_body_for_wx_error_mapping() {
        use crate::http::send_with_interceptors;
        use crate::util::http::SimpleGetRequestExecutor;
        use crate::{enums::WxType, error::WxErrorException};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw_headers = Vec::new();
            loop {
                let mut byte = [0_u8; 1];
                socket.read_exact(&mut byte).await.unwrap();
                raw_headers.push(byte[0]);
                if raw_headers.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            let header_text = String::from_utf8(raw_headers).unwrap();
            let content_length = header_text
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            let mut body = vec![0_u8; content_length];
            socket.read_exact(&mut body).await.unwrap();
            socket
                .write_all(
                    b"HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\nContent-Length: 42\r\nConnection: close\r\n\r\n{\"errcode\":40013,\"errmsg\":\"invalid appid\"}",
                )
                .await
                .unwrap();
            body
        });

        let serialized = serialize_hc5_extended(
            "fixed-error-boundary",
            &[MultipartPart {
                name: "media",
                filename: Some("error.bin"),
                content_type: "application/octet-stream",
                body: b"payload",
            }],
        )
        .unwrap();
        let client = reqwest::Client::new();
        let response = send_with_interceptors(
            &client,
            client
                .post(format!("http://{address}/upload"))
                .header(reqwest::header::CONTENT_TYPE, serialized.content_type)
                .body(serialized.body.clone()),
            &[],
        )
        .await
        .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::SERVICE_UNAVAILABLE);
        let response_body = response.text().await.unwrap();
        let error = SimpleGetRequestExecutor::handle_response(WxType::MiniApp, &response_body)
            .expect_err("the Wx error body must be mapped even for HTTP 503");
        assert_eq!(error.error_code(), Some(40013));
        assert!(matches!(error, WxErrorException::Wx(_)));
        assert_eq!(server.await.unwrap(), serialized.body);
    }

    #[tokio::test]
    async fn reqwest_interceptor_error_prevents_multipart_request_from_being_sent() {
        use crate::http::{HttpRequestInterceptor, send_with_interceptors};
        use std::sync::Arc;
        use std::time::Duration;
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let interceptor: HttpRequestInterceptor = Arc::new(|_| {
            Err(crate::error::WxErrorException::Http(
                "p017-interceptor-blocked".to_owned(),
            ))
        });
        let interceptors = [interceptor];
        let client = reqwest::Client::new();
        let result = send_with_interceptors(
            &client,
            client
                .post(format!("http://{address}/upload"))
                .body(b"multipart-body".to_vec()),
            &interceptors,
        )
        .await;

        assert!(matches!(
            result,
            Err(crate::error::WxErrorException::Http(message))
                if message == "p017-interceptor-blocked"
        ));
        assert!(
            tokio::time::timeout(Duration::from_millis(50), listener.accept())
                .await
                .is_err(),
            "an interceptor failure must prevent network I/O"
        );
    }

    #[tokio::test]
    async fn reqwest_raw_stream_cancellation_closes_the_upload_connection() {
        use crate::http::send_with_interceptors;
        use bytes::Bytes;
        use futures_util::StreamExt;
        use std::time::Duration;
        use tokio::io::AsyncReadExt;
        use tokio::net::TcpListener;
        use tokio::sync::oneshot;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (prefix_received_tx, prefix_received_rx) = oneshot::channel();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw_headers = Vec::new();
            loop {
                let mut byte = [0_u8; 1];
                socket.read_exact(&mut byte).await.unwrap();
                raw_headers.push(byte[0]);
                if raw_headers.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            let mut prefix = [0_u8; 6];
            socket.read_exact(&mut prefix).await.unwrap();
            let _ = prefix_received_tx.send(());
            let mut remainder = Vec::new();
            let eof =
                tokio::time::timeout(Duration::from_secs(2), socket.read_to_end(&mut remainder))
                    .await;
            (
                String::from_utf8(raw_headers).unwrap(),
                prefix,
                remainder,
                eof,
            )
        });

        let serialized = serialize_hc5_extended(
            "fixed-cancellation-boundary",
            &[MultipartPart {
                name: "media",
                filename: Some("cancel.bin"),
                content_type: "application/octet-stream",
                body: b"payload-that-will-not-be-fully-sent",
            }],
        )
        .unwrap();
        let body_stream = futures_util::stream::once(async {
            Ok::<Bytes, std::io::Error>(Bytes::from_static(b"prefix"))
        })
        .chain(futures_util::stream::pending());
        let body = reqwest::Body::wrap_stream(body_stream);
        let client = reqwest::Client::new();
        let request = client
            .post(format!("http://{address}/upload"))
            .header(
                reqwest::header::CONTENT_TYPE,
                serialized.content_type.clone(),
            )
            .header(reqwest::header::CONTENT_LENGTH, serialized.body.len())
            .body(body);
        let upload =
            tokio::spawn(async move { send_with_interceptors(&client, request, &[]).await });

        prefix_received_rx.await.unwrap();
        upload.abort();
        let (headers, prefix, remainder, eof) = server.await.unwrap();
        assert_eq!(&prefix, b"prefix");
        assert!(headers.lines().any(|line| {
            line.eq_ignore_ascii_case(&format!("content-length: {}", serialized.body.len()))
        }));
        assert!(eof.is_ok(), "cancelled upload connection should reach EOF");
        assert!(
            remainder.is_empty(),
            "no bytes should be sent after cancellation"
        );
    }

    #[test]
    fn serializer_rejects_header_injection_in_field_names_and_content_types() {
        let file = b"payload";
        let unsafe_name = MultipartPart {
            name: "media\r\nX-Injected: yes",
            filename: Some("probe.bin"),
            content_type: "application/octet-stream",
            body: file,
        };
        assert!(serialize_hc5_extended("fixed-boundary", &[unsafe_name]).is_err());

        let unsafe_content_type = MultipartPart {
            name: "media",
            filename: Some("probe.bin"),
            content_type: "application/octet-stream\r\nX-Injected: yes",
            body: file,
        };
        assert!(serialize_hc5_extended("fixed-boundary", &[unsafe_content_type]).is_err());
    }

    #[test]
    fn serializer_rejects_quoted_field_names_instead_of_emitting_ambiguous_headers() {
        let part = MultipartPart {
            name: "bad\"name",
            filename: Some("probe.bin"),
            content_type: "application/octet-stream",
            body: b"payload",
        };
        assert!(serialize_hc5_extended("fixed-boundary", &[part]).is_err());
    }

    #[test]
    fn serializer_rejects_invalid_boundary_octets() {
        let part = MultipartPart {
            name: "media",
            filename: Some("probe.bin"),
            content_type: "application/octet-stream",
            body: b"payload",
        };
        assert!(serialize_hc5_extended("bad\r\nboundary", &[part]).is_err());
    }
}
