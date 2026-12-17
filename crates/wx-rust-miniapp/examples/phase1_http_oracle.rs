//! Real WxRust MiniApp HTTP adapter for the pinned WxJava differential.
use std::error::Error;
use std::fs;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use wx_rust_common::bean::{CommonUploadData, CommonUploadParam};
use wx_rust_common::error::WxErrorException;
use wx_rust_miniapp::api::WxMaService;
use wx_rust_miniapp::api::r#impl::WxMaServiceImpl;
use wx_rust_miniapp::config::WxMaConfig;
use wx_rust_miniapp::config::r#impl::WxMaDefaultConfig;

type AdapterResult<T> = Result<T, Box<dyn Error + Send + Sync>>;
type HttpResponseParts = (u16, String, String, Vec<(String, String)>);
fn decode_hex(value: &str) -> AdapterResult<Vec<u8>> {
    if value.len() % 2 != 0 {
        return Err("hex payload must have even length".into());
    }
    let mut bytes = Vec::with_capacity(value.len() / 2);
    for index in (0..value.len()).step_by(2) {
        bytes.push(u8::from_str_radix(&value[index..index + 2], 16)?);
    }
    Ok(bytes)
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(HEX[(byte >> 4) as usize] as char);
        result.push(HEX[(byte & 0x0f) as usize] as char);
    }
    result
}

fn response_parts(value: &Value) -> AdapterResult<HttpResponseParts> {
    if let Some(body) = value.as_str() {
        return Ok((
            200,
            body.to_owned(),
            "application/json; charset=UTF-8".to_string(),
            Vec::new(),
        ));
    }
    let status = value["status"].as_u64().ok_or("response status missing")? as u16;
    let body = value["body"]
        .as_str()
        .ok_or("response body missing")?
        .to_owned();
    let content_type = value["content_type"]
        .as_str()
        .unwrap_or("application/json; charset=UTF-8")
        .to_string();
    let response_headers = value["response_headers"]
        .as_object()
        .map(|headers| {
            headers
                .iter()
                .map(|(name, value)| {
                    Ok((
                        name.clone(),
                        value
                            .as_str()
                            .ok_or("response header value must be a string")?
                            .to_owned(),
                    ))
                })
                .collect::<Result<Vec<_>, Box<dyn Error + Send + Sync>>>()
        })
        .transpose()?
        .unwrap_or_default();
    Ok((status, body, content_type, response_headers))
}

struct Request {
    method: String,
    target: String,
    content_type: Option<String>,
    headers: Vec<(String, String)>,
    raw_header_block_hex: String,
    body: String,
    body_hex: String,
    stream: TcpStream,
}

async fn read_request(stream: TcpStream) -> Result<Request, Box<dyn Error + Send + Sync>> {
    let mut reader = BufReader::new(stream);
    let mut start_line_bytes = Vec::new();
    reader.read_until(b'\n', &mut start_line_bytes).await?;
    if start_line_bytes.is_empty() {
        return Err("HTTP request line missing".into());
    }
    let mut raw_header_block = start_line_bytes.clone();
    let start_line = String::from_utf8_lossy(&start_line_bytes);
    let mut parts = start_line.split_whitespace();
    let method = parts.next().ok_or("HTTP method missing")?.to_string();
    let target = parts
        .next()
        .ok_or("HTTP request target missing")?
        .to_string();

    let mut content_type = None;
    let mut content_length = 0usize;
    let mut headers = Vec::new();
    loop {
        let mut line_bytes = Vec::new();
        let read = reader.read_until(b'\n', &mut line_bytes).await?;
        if read == 0 {
            break;
        }
        raw_header_block.extend_from_slice(&line_bytes);
        if line_bytes == b"\r\n" || line_bytes == b"\n" {
            break;
        }
        let line = String::from_utf8_lossy(&line_bytes);
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_string();
            let value = value.trim().to_string();
            if name.eq_ignore_ascii_case("content-type") {
                content_type = Some(value.clone());
            } else if name.eq_ignore_ascii_case("content-length") {
                content_length = value.parse()?;
            }
            headers.push((name, value));
        }
    }

    let mut bytes = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut bytes).await?;
    }
    let body_hex = to_hex(&bytes);
    let raw_header_block_hex = to_hex(&raw_header_block);
    let body = String::from_utf8_lossy(&bytes).into_owned();
    Ok(Request {
        method,
        target,
        content_type,
        headers,
        raw_header_block_hex,
        body,
        body_hex,
        stream: reader.into_inner(),
    })
}

async fn write_http_response(
    mut stream: TcpStream,
    status: u16,
    content_type: &str,
    response_headers: &[(String, String)],
    body: &str,
) -> io::Result<()> {
    let bytes = body.as_bytes();
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Test Response",
    };
    let mut header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
        bytes.len()
    );
    for (name, value) in response_headers {
        header.push_str(&format!("{name}: {value}\r\n"));
    }
    header.push_str("\r\n");
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(bytes).await?;
    stream.flush().await
}

async fn serve(
    listener: TcpListener,
    input: Value,
    trace: Arc<Mutex<Vec<Value>>>,
) -> Result<(usize, usize), Box<dyn Error + Send + Sync>> {
    let token_path = input["token_path"].as_str().ok_or("token_path missing")?;
    let token_responses = input["token_responses"]
        .as_array()
        .ok_or("token_responses missing")?
        .iter()
        .map(response_parts)
        .collect::<Result<Vec<_>, _>>()?;
    let api_responses = input["api_responses"]
        .as_array()
        .ok_or("api_responses missing")?
        .iter()
        .map(response_parts)
        .collect::<Result<Vec<_>, _>>()?;

    let mut sequence = 0usize;
    let mut token_calls = 0usize;
    let mut api_calls = 0usize;

    // A short idle timeout makes an absent replay observable instead of hanging the runner.
    let expected_requests = token_responses.len() + api_responses.len();
    for _ in 0..expected_requests {
        let accepted = timeout(Duration::from_secs(3), listener.accept()).await;
        let (stream, _) = match accepted {
            Ok(result) => result?,
            Err(_) => break,
        };
        let request = read_request(stream).await?;
        sequence += 1;
        let request_path = request.target.split('?').next().unwrap_or_default();
        let kind = if request_path == token_path {
            "token"
        } else {
            "api"
        };
        let (response_status, response_body, response_content_type, response_headers) =
            if kind == "token" {
                let index = token_calls;
                token_calls += 1;
                token_responses.get(index).cloned().unwrap_or_else(|| {
                    (
                        200,
                        r#"{"errcode":-1,"errmsg":"unexpected extra token request"}"#.to_string(),
                        "application/json; charset=UTF-8".to_string(),
                        Vec::new(),
                    )
                })
            } else {
                let index = api_calls;
                api_calls += 1;
                api_responses.get(index).cloned().unwrap_or_else(|| {
                    (
                        200,
                        r#"{"errcode":-1,"errmsg":"unexpected extra API request"}"#.to_string(),
                        "application/json; charset=UTF-8".to_string(),
                        Vec::new(),
                    )
                })
            };
        let mut custom_headers = serde_json::Map::new();
        if let Some(expected_headers) = input["default_headers"].as_object() {
            for name in expected_headers.keys() {
                let values = request
                    .headers
                    .iter()
                    .filter(|(actual, _)| actual.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.clone())
                    .collect::<Vec<_>>();
                custom_headers.insert(name.to_ascii_lowercase(), json!(values));
            }
        }
        if let Some(dynamic) = input["dynamic_headers"].as_object() {
            let name = dynamic["name"]
                .as_str()
                .ok_or("dynamic header name missing")?;
            let values = request
                .headers
                .iter()
                .filter(|(actual, _)| actual.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect::<Vec<_>>();
            custom_headers.insert(name.to_ascii_lowercase(), json!(values));
        }

        trace
            .lock()
            .map_err(|_| "request trace mutex poisoned")?
            .push(json!({
                "sequence": sequence,
                "kind": kind,
                "method": request.method,
                "target": request.target,
                "content_type": request.content_type,
                "custom_headers": custom_headers,
                "raw_header_block_hex": request.raw_header_block_hex,
                "body": request.body,
                "body_hex": request.body_hex,
                "response_status": response_status,
                "response_content_type": response_content_type,
                "response_headers": response_headers.iter().cloned().collect::<std::collections::BTreeMap<_, _>>(),
                "response_body": response_body,
                "response_body_hex": to_hex(response_body.as_bytes())
            }));
        write_http_response(
            request.stream,
            response_status,
            &response_content_type,
            &response_headers,
            &response_body,
        )
        .await?;
    }
    Ok((token_calls, api_calls))
}

#[cfg(feature = "apache-multipart-experimental")]
#[path = "phase1_http_oracle/apache_upload_service.rs"]
mod apache_upload_service;

#[cfg(test)]
fn execute_fixture(fixture: &Value, experimental: bool) -> AdapterResult<Value> {
    execute_with_source(fixture, experimental, false)
}

fn execute_with_source(fixture: &Value, experimental: bool, disk: bool) -> AdapterResult<Value> {
    if disk && !experimental {
        return Err("file source requires experimental mode".into());
    }
    if experimental {
        if !cfg!(feature = "apache-multipart-experimental") {
            return Err("apache-multipart-experimental feature required".into());
        }
        if fixture["comparison"] != "multipart"
            || !matches!(
                fixture["operation"].as_str(),
                Some("miniapp.http.media-upload" | "miniapp.http.common-upload")
            )
        {
            return Err("experimental mode requires multipart upload fixtures".into());
        }
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let input = &fixture["input"];
        let loopback_port = input["loopback_port"]
            .as_u64()
            .and_then(|port| u16::try_from(port).ok())
            .ok_or("loopback_port missing or outside u16 range")?;
        let listener = TcpListener::bind(("127.0.0.1", loopback_port)).await?;
        let address = listener.local_addr()?;
        let base_url = format!("http://127.0.0.1:{}", address.port());
        let trace = Arc::new(Mutex::new(Vec::<Value>::new()));
        let server_trace = Arc::clone(&trace);
        let server_input = input.clone();
        let server = tokio::spawn(async move { serve(listener, server_input, server_trace).await });

        let config = WxMaDefaultConfig::new(
            input["app_id"].as_str().ok_or("app_id missing")?,
            input["app_secret"].as_str().ok_or("app_secret missing")?,
        );
        config.set_api_host_url(&base_url);
        let token_url = format!(
            "{}{}?grant_type=client_credential&appid=%s&secret=%s",
            base_url,
            input["token_path"].as_str().ok_or("token_path missing")?
        );
        config.set_access_token_url(&token_url);
        let mut default_headers = reqwest::header::HeaderMap::new();
        if let Some(headers) = input["default_headers"].as_object() {
            for (name, value) in headers {
                let key = reqwest::header::HeaderName::from_bytes(name.as_bytes())?;
                let value = reqwest::header::HeaderValue::from_bytes(
                    value
                        .as_str()
                        .ok_or("default header value must be a string")?
                        .as_bytes(),
                )?;
                default_headers.insert(key, value);
            }
        }
        let mut interceptors: Vec<wx_rust_common::http::HttpRequestInterceptor> = Vec::new();
        if let Some(dynamic) = input["dynamic_headers"].as_object() {
            let name = dynamic["name"].as_str().ok_or("dynamic header name missing")?.to_owned();
            let token_value = reqwest::header::HeaderValue::from_str(
                dynamic["token_value"].as_str().ok_or("dynamic token header value missing")?
            )?;
            let api_value = reqwest::header::HeaderValue::from_str(
                dynamic["api_value"].as_str().ok_or("dynamic api header value missing")?
            )?;
            let token_path = input["token_path"].as_str().ok_or("token_path missing")?.to_owned();
            let name = reqwest::header::HeaderName::from_bytes(name.as_bytes())?;
            let duplicate = default_headers.iter()
                .find(|(key, _)| *key == name)
                .map(|(key, value)| (key.clone(), value.clone()));
            interceptors.push(Arc::new(move |request: &mut reqwest::Request| {
                let value = if request.url().path() == token_path {
                    token_value.clone()
                } else {
                    api_value.clone()
                };
                request.headers_mut().insert(&name, value);
                // 此用例模拟 Apache 在动态头之后追加静态头的注册顺序。
                if let Some((original,default)) = &duplicate {
                    request.headers_mut().append(original, default.clone());
                }
                Ok(())
            }));
        }
        let service: Arc<dyn WxMaService> = if !experimental && fixture["comparison"] == "multipart" {
            // 默认上传走 SDK 自建客户端，样本的附加头仍按动态、静态顺序注册。
            interceptors.push(Arc::new(move |request| {
                for (name, value) in &default_headers {
                    if !request.headers().contains_key(name) {
                        request.headers_mut().insert(name, value.clone());
                    }
                }
                Ok(())
            }));
            WxMaServiceImpl::new_arc_with_interceptors(Arc::new(config), interceptors)
        } else {
            let client = reqwest::Client::builder().default_headers(default_headers).build()?;
            WxMaServiceImpl::new_arc_with_http_client_and_interceptors(
                Arc::new(config), client, interceptors
            )
        };

        #[cfg(feature = "apache-multipart-experimental")]
        let adapter = experimental.then(|| apache_upload_service::ApacheUploadService::wrap(service.clone(), disk, disk && fixture["operation"] == "miniapp.http.media-upload"));
        #[cfg(feature = "apache-multipart-experimental")]
        let service: Arc<dyn WxMaService> = match &adapter {
            Some(upload) => upload.clone(),
            None => service,
        };

        let api_url = format!(
            "https://api.weixin.qq.com{}?{}",
            input["api_path"].as_str().ok_or("api_path missing")?,
            input["api_query"].as_str().ok_or("api_query missing")?
        );
        let operation = fixture["operation"].as_str();
        let call: Result<String, WxErrorException> = if operation == Some("miniapp.http.media-download-file") {
            let media_service = service.media_service().ok_or("MiniApp media service unavailable")?;
            match media_service.get_media_file(
                input["media_id"].as_str().ok_or("media_id missing")?
            ).await {
                Ok(path) => {
                    let file_name = path.file_name()
                        .and_then(|value| value.to_str())
                        .ok_or("downloaded file name is not UTF-8")?.to_owned();
                    let temp_dir_name = path.parent()
                        .and_then(|parent| parent.file_name())
                        .and_then(|value| value.to_str())
                        .ok_or("downloaded temporary directory missing")?.to_owned();
                    let file_exists = path.is_file();
                    let bytes = fs::read(&path)?;
                    fs::remove_file(&path)?;
                    if let Some(parent) = path.parent() {
                        fs::remove_dir(parent)?;
                    }
                    Ok(json!({
                        "file_name": file_name,
                        "bytes_hex": to_hex(&bytes),
                        "file_exists": file_exists,
                        "temp_dir_name": temp_dir_name
                    }).to_string())
                }
                Err(error) => Err(error),
            }
        } else if operation == Some("miniapp.http.media-download") {
            let media_service = service.media_service().ok_or("MiniApp media service unavailable")?;
            match media_service.get_media(
                input["media_id"].as_str().ok_or("media_id missing")?
            ).await {
                Ok(bytes) => Ok(json!({
                    "file_name": null,
                    "bytes_hex": to_hex(&bytes)
                }).to_string()),
                Err(error) => Err(error),
            }
        } else if matches!(
            operation,
            Some("miniapp.http.media-upload" | "miniapp.http.common-upload")
        ) {
            let bytes = decode_hex(input["file_bytes_hex"].as_str().ok_or("file_bytes_hex missing")?)?;
            let file_name = input["file_name"].as_str().ok_or("file_name missing")?.to_owned();
            if operation == Some("miniapp.http.media-upload") {
                let nonce = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|value| value.as_nanos())
                    .unwrap_or_default();
                let temp_dir = std::env::temp_dir().join(format!(
                    "wxrust-phase1-{}-{nonce}", std::process::id()
                ));
                fs::create_dir(&temp_dir)?;
                let file_path = temp_dir.join(&file_name);
                fs::write(&file_path, bytes)?;
                let media_service = service.media_service().ok_or("MiniApp media service unavailable")?;
                let upload_result = media_service.upload_media(
                    input["media_type"].as_str().ok_or("media_type missing")?,
                    file_path.to_str().ok_or("temporary upload path is not UTF-8")?,
                ).await;
                let _ = fs::remove_file(&file_path);
                let _ = fs::remove_dir(&temp_dir);
                match upload_result {
                    Ok(result) => serde_json::to_string(&result)
                        .map_err(|error| WxErrorException::Serde(error.to_string())),
                    Err(error) => Err(error),
                }
            } else {
                let fields = input["form_fields"].as_object()
                    .ok_or("form_fields missing")?
                    .iter()
                    .map(|(name, value)| {
                        Ok((name.clone(), value.as_str().ok_or("form field value must be a string")?.to_owned()))
                    })
                    .collect::<Result<std::collections::HashMap<_, _>, Box<dyn Error + Send + Sync>>>()?;
                let data = CommonUploadData::new(Some(file_name), bytes);
                let param = CommonUploadParam::with_form_fields("media", data, fields);
                service.upload(&api_url, param).await
            }
        } else if matches!(
            operation,
            Some("miniapp.http.get-query-order" | "miniapp.http.get-custom-client-headers" | "miniapp.http.get-dynamic-interceptor")
        ) {
            service
                .get(
                    &api_url,
                    input["query_param"].as_str().ok_or("query_param missing")?,
                )
                .await
        } else {
            service
                .post(
                    &api_url,
                    input["api_body"].as_str().ok_or("api_body missing")?,
                )
                .await
        };
        let (token_calls, api_calls) = timeout(Duration::from_secs(8), server)
            .await
            .map_err(|_| "loopback server did not finish")??
            .map_err(|error| format!("loopback server failed: {error}"))?;

        #[cfg(feature = "apache-multipart-experimental")]
        if adapter.as_ref().is_some_and(|upload| api_calls == 0 || upload.attempts() != api_calls) {
            return Err("upload source evidence does not match captured attempts".into());
        }
        let request_trace = trace
            .lock()
            .map_err(|_| "request trace mutex poisoned")?
            .clone();
        let mut result = match call {
            Ok(response_body) => json!({
                "kind": "value",
                "value": {
                    "response_body": response_body,
                    "request_trace": request_trace,
                    "token_calls": token_calls,
                    "api_calls": api_calls
                }
            }),
            Err(error) => {
                let api_response = request_trace
                    .iter()
                    .rev()
                    .find(|entry| entry["kind"] == "api");
                let category = if matches!(&error, WxErrorException::Serde(msg) if msg == "expected JSON, received markup") {
                    Some("syntax_error")
                } else if matches!(&error, WxErrorException::Runtime(_)) {
                    request_trace.last().and_then(|entry| {
                        if entry["response_status"].as_u64().unwrap_or(200) >= 300 {
                            Some("http_status")
                        } else if entry["response_body"].as_str() == Some("") {
                            Some("empty_response_runtime")
                        } else {
                            None
                        }
                    })
                } else if error.wx_error().is_some_and(|value| {
                    value.error_code == -99
                        && value.error_msg.as_deref() == Some("无法获取到文件名，Content-disposition为空")
                }) {
                    Some("missing_content_disposition")
                } else if error.wx_error().is_some_and(|value| {
                    value.error_code == -99 && value.error_msg.as_deref() == Some("无响应内容")
                }) {
                    Some("empty_response_business")
                } else if matches!(&error, WxErrorException::Wx(_))
                    && api_response.is_some_and(|entry| entry["response_body"].as_str() == Some(""))
                {
                    Some("business_error")
                } else {
                    None
                };
                let error_type = match &error {
                    WxErrorException::Runtime(_) => "WxErrorException::Runtime",
                    WxErrorException::Wx(_) => "WxErrorException::Wx",
                    WxErrorException::Http(_) => "WxErrorException::Http",
                    WxErrorException::Io(_) => "WxErrorException::Io",
                    WxErrorException::Serde(_) => "WxErrorException::Serde",
                };
                let mut result = json!({
                    "kind": "exception",
                    "type": error_type,
                    "message": error.to_string(),
                    "debug": format!("{error:?}"),
                    "request_trace": request_trace,
                    "token_calls": token_calls,
                    "api_calls": api_calls
                });
                if let Some(category) = category {
                    result["category"] = json!(category);
                }
                if let Some(error_code) = error.error_code() {
                    result["error_code"] = json!(error_code);
                }
                result
            }
        };
        // Keep the result protocol explicit even if an adapter returns an unexpected shape.
        if !result.is_object() {
            result = json!({"kind":"adapter_error","message":"non-object result"});
        }
        Ok::<Value, Box<dyn Error + Send + Sync>>(result)
    })
}

fn main() -> AdapterResult<()> {
    let path = std::env::args()
        .nth(1)
        .ok_or("fixture JSONL path required")?;
    let (experimental, disk) = match std::env::args().nth(2).as_deref() {
        None => (false, false),
        Some("--apache-multipart-experimental") if std::env::args().len() == 3 => (true, false),
        Some("--apache-multipart-file") if std::env::args().len() == 3 => (true, true),
        _ => return Err("unexpected HTTP adapter arguments".into()),
    };
    let content = fs::read_to_string(path)?;
    for line in content.lines().filter(|line| !line.trim().is_empty()) {
        let fixture: Value = serde_json::from_str(line)?;
        let result = execute_with_source(&fixture, experimental, disk)?;
        let row = json!({
            "id": fixture["id"],
            "operation": fixture["operation"],
            "apache_multipart_experimental": experimental,
            "apache_multipart_file": disk,
            "result": result
        });
        println!("{}", serde_json::to_string(&row)?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn simultaneous_uploads_keep_their_own_header_spellings() {
        use super::{
            Arc, CommonUploadData, CommonUploadParam, Duration, TcpListener, WxMaDefaultConfig,
            WxMaService, WxMaServiceImpl, read_request,
        };
        use reqwest::header::HeaderValue;
        use tokio::io::AsyncWriteExt;
        use wx_rust_common::util::http::UploadRequestExt;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let service = WxMaServiceImpl::new_arc_with_interceptors(
            Arc::new(WxMaDefaultConfig::new("app", "secret")),
            vec![Arc::new(|request| {
                let first = request.url().path() == "/one";
                request.set_upload_header("X-Old", HeaderValue::from_static("unused"))?;
                request.headers_mut().remove("x-old");
                request.set_upload_header("X-api-Id", HeaderValue::from_static("old"))?;
                let headers: &mut reqwest::header::HeaderMap = request.headers_mut();
                headers.insert(
                    if first { "X-API-ID" } else { "x-api-ID" },
                    HeaderValue::from_static("a"),
                );
                let key = reqwest::header::HeaderName::from_bytes(b"x-Api-id").unwrap();
                headers.append(&key, HeaderValue::from_static("b"));
                headers.insert("x-legacy", HeaderValue::from_static("c"));
                Ok(())
            })],
        );
        service
            .wx_ma_config()
            .update_access_token("fixture-token", 7200);
        let param = || {
            CommonUploadParam::new(
                "media",
                CommonUploadData::new(Some("test.bin".into()), vec![1]),
            )
        };
        let one = format!("{base}/one");
        let two = format!("{base}/two");
        let server = async {
            for _ in 0..2 {
                let mut req = read_request(listener.accept().await.unwrap().0)
                    .await
                    .unwrap();
                let custom: Vec<_> = req
                    .headers
                    .iter()
                    .filter(|(k, _)| k.to_ascii_lowercase().starts_with("x-"))
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect();
                let name = if req.target.starts_with("/one?") {
                    "X-API-ID"
                } else {
                    "x-api-ID"
                };
                assert_eq!(custom, [(name, "a"), ("x-Api-id", "b"), ("x-legacy", "c")]);
                req.stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\n{}",
                    )
                    .await
                    .unwrap();
            }
        };
        let (a, b, ()) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(
                service.upload(&one, param()),
                service.upload(&two, param()),
                server
            )
        })
        .await
        .unwrap();
        a.unwrap();
        b.unwrap();
    }

    #[test]
    fn default_upload_preserves_header_case_without_registration() {
        let mut fixture: Value = serde_json::from_str(
            include_str!("../../../docs/verification/default-multipart-2026-12-16/fixtures.jsonl")
                .lines()
                .next()
                .unwrap(),
        )
        .unwrap();
        fixture["input"]["loopback_port"] = json!(0);
        fixture["input"]["dynamic_headers"]["name"] = json!("X-Api-ID");
        fixture["input"]["default_headers"] = json!({"x-ORg-Token":"one","X-WxRust-Trace":"two"});
        let result = execute_fixture(&fixture, false).unwrap();
        let trace = result["value"]["request_trace"].as_array().unwrap();
        let post = trace.iter().find(|req| req["method"] == "POST").unwrap();
        let head = String::from_utf8(
            super::decode_hex(post["raw_header_block_hex"].as_str().unwrap()).unwrap(),
        )
        .unwrap();
        for expected in [
            "X-Api-ID: api-hook-v1",
            "x-ORg-Token: one",
            "X-WxRust-Trace: two",
        ] {
            assert!(head.lines().any(|line| line == expected), "{head}");
        }
    }

    #[tokio::test]
    async fn sdk_upload_timeout_covers_response_body() {
        use super::{
            Arc, CommonUploadData, CommonUploadParam, Duration, TcpListener, WxMaDefaultConfig,
            WxMaService, WxMaServiceImpl, read_request,
        };
        use tokio::io::AsyncWriteExt;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/upload", listener.local_addr().unwrap());
        let service = WxMaServiceImpl::new_arc_with_interceptors(
            Arc::new(WxMaDefaultConfig::new("app", "secret")),
            vec![Arc::new(|request| {
                *request.timeout_mut() = Some(Duration::from_millis(300));
                Ok(())
            })],
        );
        service
            .wx_ma_config()
            .update_access_token("fixture-token", 7200);
        let data = CommonUploadData::new(Some("test.bin".into()), vec![1]);
        let task = tokio::spawn(async move {
            service
                .upload(&url, CommonUploadParam::new("media", data))
                .await
        });
        let (socket, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
            .await
            .unwrap()
            .unwrap();
        let mut req = read_request(socket).await.unwrap();
        req.stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{")
            .await
            .unwrap();
        let result = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(result, Err(super::WxErrorException::Http(_))));
    }

    #[tokio::test]
    async fn sdk_upload_orders_explicit_headers_after_url_rewrite() {
        use super::{
            Arc, CommonUploadData, CommonUploadParam, TcpListener, WxMaDefaultConfig, WxMaService,
            WxMaServiceImpl, read_request,
        };
        use reqwest::header::HeaderValue;
        use tokio::io::AsyncWriteExt;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let service = WxMaServiceImpl::new_arc_with_upload_header_names(
            Arc::new(WxMaDefaultConfig::new("app", "secret")),
            vec![Arc::new(move |request| {
                request.url_mut().set_port(Some(addr.port())).unwrap();
                let headers = request.headers_mut();
                headers.insert("user-agent", HeaderValue::from_static("WxCompat/1"));
                use wx_rust_common::util::http::UploadRequestExt;
                request.append_upload_header("x-HOOK", HeaderValue::from_static("first"))?;
                request.append_upload_header("X-HOOK", HeaderValue::from_static("second"))?;
                request
                    .headers_mut()
                    .insert("accept", HeaderValue::from_static("application/json"));
                Ok(())
            })],
            vec!["X-HOoK".into(), "X-HooK".into(), "X-Unused".into()],
        )
        .unwrap();
        service
            .wx_ma_config()
            .update_access_token("fixture-token", 7200);
        let data = CommonUploadData::new(Some("test.bin".into()), vec![1]);
        let upload = service.upload(
            "http://127.0.0.1:1/upload",
            CommonUploadParam::new("media", data),
        );
        let server = async {
            let mut req = read_request(listener.accept().await.unwrap().0)
                .await
                .unwrap();
            let headers: Vec<_> = req
                .headers
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str()))
                .collect();
            assert_eq!(
                headers,
                [
                    ("Accept-Encoding", "gzip, x-gzip, deflate"),
                    ("User-Agent", "WxCompat/1"),
                    ("X-HOoK", "first"),
                    ("X-HooK", "second"),
                    ("Accept", "application/json"),
                    ("Host", addr.to_string().as_str()),
                    (
                        "Content-Length",
                        (req.body_hex.len() / 2).to_string().as_str()
                    ),
                    ("Content-Type", req.content_type.as_deref().unwrap()),
                    ("Connection", "keep-alive"),
                ]
            );
            req.stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                .await
                .unwrap();
        };
        let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            tokio::join!(upload, server)
        })
        .await
        .unwrap();
        assert_eq!(result.unwrap(), "{}");
    }

    #[tokio::test]
    async fn upload_respects_injected_client_headers() {
        use super::{
            Arc, CommonUploadData, CommonUploadParam, TcpListener, WxMaDefaultConfig, WxMaService,
            WxMaServiceImpl, read_request,
        };
        use tokio::io::AsyncWriteExt;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/upload", listener.local_addr().unwrap());
        let client = reqwest::Client::builder()
            .user_agent("custom-uploader")
            .no_gzip()
            .no_deflate()
            .build()
            .unwrap();
        let service = WxMaServiceImpl::new_arc_with_http_client(
            Arc::new(WxMaDefaultConfig::new("app", "secret")),
            client,
        );
        service
            .wx_ma_config()
            .update_access_token("fixture-token", 7200);
        let data = CommonUploadData::new(Some("test.bin".into()), vec![1]);
        let upload = service.upload(&url, CommonUploadParam::new("media", data));
        let server = async {
            let mut req = read_request(listener.accept().await.unwrap().0)
                .await
                .unwrap();
            assert!(
                req.headers
                    .iter()
                    .any(|(k, v)| k.eq_ignore_ascii_case("user-agent") && v == "custom-uploader")
            );
            assert!(
                req.headers
                    .iter()
                    .any(|(k, v)| k.eq_ignore_ascii_case("accept") && v == "*/*")
            );
            assert!(!req.headers.iter().any(|(k,v)| k.eq_ignore_ascii_case("accept-encoding") && v.contains("x-gzip")));
            req.stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                .await
                .unwrap();
        };
        let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            tokio::join!(upload, server)
        })
        .await
        .unwrap();
        assert_eq!(result.unwrap(), "{}");
    }

    #[tokio::test]
    async fn default_upload_rejects_conflicting_headers() {
        use super::{
            Arc, CommonUploadData, CommonUploadParam, WxErrorException, WxMaDefaultConfig,
            WxMaService, WxMaServiceImpl,
        };
        use reqwest::header::{CONTENT_LENGTH, CONTENT_TYPE, HeaderValue, TRANSFER_ENCODING};
        for (name, value) in [
            (CONTENT_TYPE, "multipart/form-data; boundary=fixed"),
            (CONTENT_LENGTH, "1"),
            (TRANSFER_ENCODING, "chunked"),
        ] {
            let service = WxMaServiceImpl::new_arc_with_http_client_and_interceptors(
                Arc::new(WxMaDefaultConfig::new("app", "secret")),
                reqwest::Client::new(),
                vec![Arc::new(move |request| {
                    if name == CONTENT_TYPE {
                        request
                            .headers_mut()
                            .insert(name.clone(), HeaderValue::from_static(value));
                    } else {
                        request
                            .headers_mut()
                            .append(name.clone(), HeaderValue::from_static(value));
                    }
                    Ok(())
                })],
            );
            service
                .wx_ma_config()
                .update_access_token("fixture-token", 7200);
            let param = CommonUploadParam::new(
                "media",
                CommonUploadData::new(Some("a.bin".into()), vec![0]),
            );
            let result = service.upload("http://127.0.0.1:1/upload", param).await;
            assert!(
                matches!(result,Err(WxErrorException::Http(reason)) if reason.contains("multipart framing"))
            );
        }
    }

    #[tokio::test]
    async fn default_upload_outer_headers_and_compression() {
        use super::{
            Arc, CommonUploadData, CommonUploadParam, TcpListener, WxMaDefaultConfig, WxMaService,
            WxMaServiceImpl, decode_hex, read_request,
        };
        use tokio::io::AsyncWriteExt;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/upload", listener.local_addr().unwrap());
        let service = WxMaServiceImpl::new_arc(Arc::new(WxMaDefaultConfig::new("app", "secret")));
        service
            .wx_ma_config()
            .update_access_token("fixture-token", 7200);
        let gzip: &[u8] = &[
            31, 139, 8, 0, 0, 0, 0, 0, 2, 10, 171, 86, 74, 45, 42, 74, 206, 79, 73, 85, 178, 50,
            168, 5, 0, 234, 86, 49, 152, 13, 0, 0, 0,
        ];
        let zlib: &[u8] = &[
            120, 156, 171, 86, 74, 45, 42, 74, 206, 79, 73, 85, 178, 50, 168, 5, 0, 33, 54, 4, 139,
        ];
        let mut boundaries = std::collections::HashSet::new();
        for (encoding, payload) in [
            ("gzip", gzip),
            ("x-gzip", gzip),
            ("deflate", zlib),
            ("deflate", &zlib[2..zlib.len() - 4]),
        ] {
            let data = CommonUploadData::new(Some("test.bin".into()), vec![0, 1]);
            let upload = service.upload(&url, CommonUploadParam::new("media", data));
            let server = async {
                let mut req = read_request(listener.accept().await.unwrap().0)
                    .await
                    .unwrap();
                let headers =
                    String::from_utf8(decode_hex(&req.raw_header_block_hex).unwrap()).unwrap();
                assert!(
                    headers.contains("\r\nAccept-Encoding: gzip, x-gzip, deflate\r\n"),
                    "{headers}"
                );
                assert!(
                    !req.headers
                        .iter()
                        .any(|(name, _)| name.eq_ignore_ascii_case("accept")),
                    "{headers}"
                );
                assert!(headers.contains("\r\nConnection: keep-alive\r\n"));
                assert!(headers.contains(concat!(
                    "\r\nUser-Agent: WxRust/",
                    env!("CARGO_PKG_VERSION"),
                    "\r\n"
                )));
                assert!(headers.contains(&format!(
                    "\r\nContent-Length: {}\r\nContent-Type: ",
                    req.body_hex.len() / 2
                )));
                let ct = req.content_type.unwrap();
                let boundary = ct.split_once("boundary=").unwrap().1;
                assert!(boundaries.insert(boundary.to_owned()));
                assert!(req.body.starts_with(&format!("--{boundary}\r\n")));
                assert!(req.body.ends_with(&format!("--{boundary}--\r\n")));
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Encoding: {encoding}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                req.stream.write_all(head.as_bytes()).await.unwrap();
                req.stream.write_all(payload).await.unwrap();
            };
            let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
                tokio::join!(upload, server)
            })
            .await
            .unwrap();
            assert_eq!(result.unwrap(), r#"{"errcode":0}"#);
        }
    }

    use super::{Value, execute_fixture, json};

    #[test]
    fn closure_status_syntax_and_header_order() {
        let cases = include_str!("../../../tools/compat/http/closure-fixtures.jsonl");
        assert_eq!(cases.lines().count(), 7);
        for line in cases.lines() {
            let mut fixture: Value = serde_json::from_str(line).unwrap();
            fixture["input"]["loopback_port"] = json!(0);
            let result = execute_fixture(&fixture, false).unwrap();
            let data = result.get("value").unwrap_or(&result);
            let (category, tokens, calls) = match fixture["id"].as_str().unwrap() {
                "closure-token-503" => (Some("http_status"), 1, 0),
                "closure-api-302" => (Some("http_status"), 1, 1),
                "closure-get-xml" | "closure-post-declaration" | "closure-post-space" => {
                    assert!(!result["message"].as_str().unwrap().contains('<'));
                    (Some("syntax_error"), 1, 1)
                }
                "closure-post-schema" => (None, 1, 1),
                "closure-get-replay" => (None, 2, 2),
                id => panic!("unknown fixture {id}"),
            };
            assert_eq!(result["category"].as_str(), category);
            assert_eq!(
                result["kind"],
                if category.is_some() {
                    "exception"
                } else {
                    "value"
                }
            );
            assert_eq!(data["api_calls"], calls);
            assert_eq!(data["token_calls"], tokens);
            for entry in data["request_trace"].as_array().unwrap() {
                let value = if entry["kind"] == "token" {
                    "token-override"
                } else {
                    "api-override"
                };
                assert_eq!(
                    entry["custom_headers"]["x-wxrust-probe"],
                    json!([value, "phase1"])
                );
            }
        }
    }

    fn upload_case(id: &str) -> Value {
        let mut row = include_str!("../../../tools/compat/http/multipart-error-fixture.jsonl")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .find(|row| row["id"] == id)
            .unwrap();
        row["input"]["loopback_port"] = json!(0);
        row
    }

    #[cfg(feature = "apache-multipart-experimental")]
    #[test]
    fn experimental_upload_checks_status_before_parsing_error_or_refreshing() {
        let mut fixture = upload_case("http-common-upload-503-p017");
        let legacy = execute_fixture(&fixture, false).unwrap();
        assert_eq!(legacy["error_code"], 40013);
        for (status, code) in [(503, 40013), (503, 40001), (300, 40001), (429, -1)] {
            fixture["input"]["api_responses"][0] = json!({
                "status": status,
                "body": json!({"errcode":code,"errmsg":"response must not leak"}).to_string()
            });
            let result = execute_fixture(&fixture, true).unwrap();
            assert_eq!(
                result["category"], "http_status",
                "status={status}, errcode={code}"
            );
            assert_eq!(result["type"], "WxErrorException::Runtime");
            assert!(result.get("error_code").is_none());
            assert_eq!(result["token_calls"], 1);
            assert_eq!(result["api_calls"], 1);
            let message = result["message"].as_str().unwrap();
            assert!(message.contains(&status.to_string()));
            assert!(!message.contains("MEDIA2") && !message.contains("response must not leak"));
        }
        let business =
            execute_fixture(&upload_case("http-common-upload-error-p017"), true).unwrap();
        assert_eq!(business["error_code"], 40013);
    }

    #[cfg(feature = "apache-multipart-experimental")]
    #[test]
    fn experimental_upload_refreshes_only_once_and_replays_all_parts() {
        let mut fixture = upload_case("http-common-upload-token-replay-p017");
        for (disk, repeated_error) in [(false, false), (true, false), (false, true), (true, true)] {
            if repeated_error {
                fixture["input"]["api_responses"][1] = fixture["input"]["api_responses"][0].clone();
            }
            let result = super::execute_with_source(&fixture, true, disk).unwrap();
            let value = if repeated_error {
                assert_eq!(result["error_code"], 40001);
                &result
            } else {
                assert_eq!(result["kind"], "value");
                assert!(
                    result["value"]["response_body"]
                        .as_str()
                        .unwrap()
                        .contains("AFTER-REFRESH")
                );
                &result["value"]
            };
            assert_eq!(value["token_calls"], 2);
            assert_eq!(value["api_calls"], 2);
            let trace = value["request_trace"].as_array().unwrap();
            assert_eq!(trace.len(), 4);
            assert_ne!(trace[1]["content_type"], trace[3]["content_type"]);
            for (i, token) in [(1, "MEDIA2"), (3, "REFRESHED")] {
                assert!(trace[i]["target"].as_str().unwrap().ends_with(token));
                assert_eq!(
                    trace[i]["custom_headers"]["x-wxrust-dynamic"],
                    json!(["api-hook-v1"])
                );
                let body = trace[i]["body_hex"].as_str().unwrap();
                assert!(body.contains("00010203fffe0d0a4142437f8081"));
                assert!(body.contains(&hex::encode("phase1 multipart probe")));
            }
        }
    }

    #[cfg(feature = "apache-multipart-experimental")]
    #[test]
    fn busy_retry_starts_a_new_bounded_token_refresh_cycle() {
        let mut fixture = upload_case("http-common-upload-token-replay-p017");
        fixture["input"]["token_responses"]
            .as_array_mut()
            .unwrap()
            .push(json!(r#"{"access_token":"THIRD","expires_in":7200}"#));
        fixture["input"]["api_responses"] = json!([
            r#"{"errcode":40001,"errmsg":"expired"}"#,
            r#"{"errcode":-1,"errmsg":"busy"}"#,
            r#"{"errcode":40001,"errmsg":"expired"}"#,
            r#"{"errcode":40001,"errmsg":"expired again"}"#
        ]);
        let result = execute_fixture(&fixture, true).unwrap();
        assert_eq!(result["error_code"], 40001);
        assert_eq!(result["token_calls"], 3);
        assert_eq!(result["api_calls"], 4);
        let uploads: Vec<_> = result["request_trace"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["kind"] == "api")
            .collect();
        for (row, token) in uploads
            .iter()
            .zip(["MEDIA2", "REFRESHED", "REFRESHED", "THIRD"])
        {
            assert!(row["target"].as_str().unwrap().ends_with(token));
        }
    }

    #[cfg(feature = "apache-multipart-experimental")]
    #[tokio::test]
    async fn cancelling_experimental_upload_closes_connection_while_awaiting_response() {
        use super::apache_upload_service::ApacheUploadService;
        use super::{
            Arc, AsyncReadExt, CommonUploadData, CommonUploadParam, Duration, TcpListener,
            WxMaDefaultConfig, WxMaService, WxMaServiceImpl, read_request, timeout,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/upload", listener.local_addr().unwrap());
        let config = Arc::new(WxMaDefaultConfig::new("fixture-app", "fixture-secret"));
        let service = ApacheUploadService::wrap(WxMaServiceImpl::new_arc(config), false, false);
        service
            .wx_ma_config()
            .update_access_token("fixture-token", 7200);
        let task_service = Arc::clone(&service);
        let task = tokio::spawn(async move {
            let data = CommonUploadData::new(Some("cancel.bin".to_owned()), vec![0x61; 128]);
            task_service
                .upload(&url, CommonUploadParam::new("media", data))
                .await
        });

        // 服务端已读完整实体但不发送响应。保持客户端存活，单独验证取消是否释放连接。
        timeout(Duration::from_secs(5), async {
            let (socket, _) = listener.accept().await.unwrap();
            let mut request = read_request(socket).await.unwrap();
            assert_eq!(request.target, "/upload?access_token=fixture-token");
            assert!(
                request
                    .content_type
                    .unwrap()
                    .contains("boundary=httpclient_boundary_")
            );
            assert!(request.body.contains(&"a".repeat(128)));
            task.abort();
            assert!(task.await.unwrap_err().is_cancelled());
            match request.stream.read(&mut [0; 1]).await {
                Ok(0) => {}
                Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => {}
                other => panic!("expected a closed upload connection, got {other:?}"),
            }
        })
        .await
        .expect("upload or cancellation timed out");
    }

    #[cfg(feature = "apache-multipart-experimental")]
    #[tokio::test]
    async fn direct_media_rejects_missing_files_and_directories_before_token_request() {
        use super::{Arc, WxErrorException, WxMaDefaultConfig, WxMaService, WxMaServiceImpl};
        use wx_rust_miniapp::api::{WxMaMediaService, r#impl::WxMaMediaServiceImpl};
        let config = Arc::new(WxMaDefaultConfig::new("fixture-app", "fixture-secret"));
        let service: Arc<dyn WxMaService> =
            WxMaServiceImpl::new_arc_with_http_client_and_interceptors(
                config,
                reqwest::Client::new(),
                vec![Arc::new(|_| panic!("unexpected network request"))],
            );
        let media = WxMaMediaServiceImpl::new_with_apache_file_upload_experimental(Arc::downgrade(
            &service,
        ));
        let dir = tempfile::tempdir().unwrap();
        for path in [dir.path().join("missing"), dir.path().to_owned()] {
            let result = media.upload_media("image", path.to_str().unwrap()).await;
            assert!(matches!(result, Err(WxErrorException::Io(_))));
        }
    }

    #[cfg(feature = "apache-multipart-experimental")]
    #[test]
    fn direct_media_refresh_replays_file_and_preserves_headers() {
        let mut fixture: Value = serde_json::from_str(
            include_str!("../../../tools/compat/http/multipart-phase1-fixtures.jsonl")
                .lines()
                .next()
                .unwrap(),
        )
        .unwrap();
        let input = &mut fixture["input"];
        input["loopback_port"] = json!(0);
        let success = input["api_responses"][0].clone();
        input["api_responses"] = json!([r#"{"errcode":40001,"errmsg":"expired"}"#, success]);
        input["token_responses"]
            .as_array_mut()
            .unwrap()
            .push(json!(r#"{"access_token":"SECOND","expires_in":7200}"#));
        let result = super::execute_with_source(&fixture, true, true).unwrap();
        let value = &result["value"];
        assert_eq!(value["api_calls"], 2, "{result}");
        assert_eq!(value["token_calls"], 2);
        assert!(
            value["response_body"]
                .as_str()
                .unwrap()
                .contains("MEDIA-ID-001")
        );
        for (i, token) in [(1, "MEDIA1"), (3, "SECOND")] {
            let row = &value["request_trace"][i];
            let target = row["target"].as_str().unwrap();
            assert!(target.contains("type=image") && target.ends_with(token));
            assert_eq!(
                row["custom_headers"]["x-wxrust-dynamic"],
                json!(["api-hook-v1"])
            );
            assert!(
                row["body_hex"]
                    .as_str()
                    .unwrap()
                    .contains(fixture["input"]["file_bytes_hex"].as_str().unwrap())
            );
            assert!(
                row["body_hex"]
                    .as_str()
                    .unwrap()
                    .contains(&super::to_hex(b"phase1-binary-probe.bin"))
            );
        }
    }

    #[test]
    fn default_form_preserves_status_and_refresh_contracts() {
        let failure = execute_fixture(&upload_case("http-common-upload-503-p017"), false).unwrap();
        assert_eq!(failure["error_code"], 40013);
        let fixture = upload_case("http-common-upload-token-replay-p017");
        let result = execute_fixture(&fixture, false).unwrap();
        let trace = &result["value"]["request_trace"];
        assert_eq!(result["value"]["api_calls"], 2);
        assert_eq!(result["value"]["token_calls"], 2);
        assert_ne!(trace[1]["content_type"], trace[3]["content_type"]);
        for (index, token) in [(1, "MEDIA2"), (3, "REFRESHED")] {
            let request = &trace[index];
            assert!(request["target"].as_str().unwrap().ends_with(token));
            assert_eq!(
                request["custom_headers"]["x-wxrust-dynamic"],
                json!(["api-hook-v1"])
            );
            let body = request["body_hex"].as_str().unwrap();
            assert!(body.contains("00010203fffe0d0a4142437f8081"));
            assert!(body.contains(&super::to_hex(
                b"Content-Type: text/plain; charset=UTF-8\r\n"
            )));
        }
    }

    #[test]
    fn default_form_aligns_metadata_without_editing_payloads() {
        let mut fixture =
            include_str!("../../../tools/compat/http/multipart-phase1-fixtures.jsonl")
                .lines()
                .map(|line| serde_json::from_str::<Value>(line).unwrap())
                .find(|row| row["id"] == "http-common-upload-unicode-p017")
                .unwrap();
        let payload = "Content-Type: text/plain; charset=utf-8\r\n\r\n; filename=\"a b\"";
        fixture["input"]["loopback_port"] = json!(0);
        fixture["input"]["file_bytes_hex"] = json!(super::to_hex(payload.as_bytes()));
        fixture["input"]["form_fields"] = json!({"描述":payload});
        let result = execute_fixture(&fixture, false).unwrap();
        let trace = &result["value"]["request_trace"][1];
        assert!(
            trace["content_type"]
                .as_str()
                .unwrap()
                .contains("boundary=httpclient_boundary_")
        );
        let body = trace["body"].as_str().unwrap();
        assert_eq!(body.matches(payload).count(), 2);
        assert!(body.contains("name*=utf-8''%E6%8F%8F%E8%BF%B0"));
        assert!(body.contains("Content-Type: text/plain; charset=UTF-8\r\n"));
        assert!(body.contains("filename=\"%E9%98%B6%E6%AE%B5"));
        assert!(body.contains("filename*=\"UTF-8''UTF-8%27%27%25E9"));
        assert_eq!(super::to_hex(body.as_bytes()), trace["body_hex"]);
    }

    #[test]
    fn multipart_transport_requires_explicit_selection() {
        let matrix = include_str!("../../../tools/compat/http/multipart-phase1-fixtures.jsonl");
        for line in matrix.lines() {
            let mut fixture: Value = serde_json::from_str(line).unwrap();
            fixture["input"]["loopback_port"] = json!(0);
            for experimental in [false, true] {
                let outcome = execute_fixture(&fixture, experimental);
                if experimental && !cfg!(feature = "apache-multipart-experimental") {
                    assert!(outcome.unwrap_err().to_string().contains("feature"));
                    continue;
                }
                let result = outcome.unwrap();
                let value = &result["value"];
                assert_eq!(value["token_calls"], 1, "{result}");
                assert_eq!(value["api_calls"], 1);
                let trace = &value["request_trace"];
                assert_eq!(
                    trace[0]["custom_headers"]["x-wxrust-dynamic"],
                    json!(["token-hook-v1"])
                );
                assert_eq!(
                    trace[1]["custom_headers"]["x-wxrust-dynamic"],
                    json!(["api-hook-v1"])
                );
                let content_type = trace[1]["content_type"].as_str().unwrap();
                assert!(content_type.contains("boundary=httpclient_boundary_"));
                if fixture["id"] == "http-common-upload-unicode-p017" {
                    let body = trace[1]["body"].as_str().unwrap();
                    assert_eq!(
                        body.contains("name*=utf-8''%E6%8F%8F%E8%BF%B0"),
                        !experimental
                    );
                    assert_eq!(body.contains("name=\"??\""), experimental);
                }
            }
        }
    }
}
