//! 媒体上传请求执行器。
//!
//! 对应 Java `me.chanjar.weixin.common.util.http.MediaUploadRequestExecutor`
//! （及 Apache/OkHttp/Jodd/HttpComponents 四后端，均为 `PLATFORM_NA`）。
//! Rust 使用 Hyper 或调用方提供的 Reqwest 客户端发送 HC5 风格的分段实体。

use super::apache_upload_body::ApacheUploadBody;
use super::hyper_upload_client::HyperUploadClient;
use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Arc;

use crate::bean::CommonUploadParam;
use crate::enums::WxType;
use crate::error::WxErrorException;
use crate::http::HttpRequestInterceptor;
use crate::util::http::RequestExecutor;
use crate::util::http::simple_get_request_executor::SimpleGetRequestExecutor;

/// Reproduce the default Java HashMap table traversal used by WxJava's CommonUploadParam.
///
/// The pinned Java adapter fills its HashMap from Gson JsonObject entry iteration
/// (key-sorted), then Java HashMap iterates buckets in ascending order. Rust's
/// std::collections::HashMap has randomized iteration, so sort by Java's String
/// hash spread and default table capacity; lexical tie-breaking mirrors the
/// source adapter's insertion order for keys sharing a bucket.
pub(super) fn java_hashmap_iteration_order(
    fields: HashMap<String, String>,
) -> Vec<(String, String)> {
    let size = fields.len();
    let mut capacity = 16_usize;
    while size > (capacity * 3) / 4 {
        capacity *= 2;
    }

    let mut ordered: Vec<_> = fields.into_iter().collect();
    ordered.sort_by(|(left, _), (right, _)| {
        java_hashmap_bucket(left, capacity)
            .cmp(&java_hashmap_bucket(right, capacity))
            .then_with(|| left.cmp(right))
    });
    ordered
}

fn java_hashmap_bucket(key: &str, capacity: usize) -> usize {
    let hash = key.encode_utf16().fold(0_u32, |hash, unit| {
        hash.wrapping_mul(31).wrapping_add(u32::from(unit))
    });
    let spread = hash ^ (hash >> 16);
    (spread as usize) & (capacity - 1)
}

// 只处理上传接口的压缩 JSON，不改变下载的原始字节或其他客户端的内容协商。
async fn upload_response_text(mut response: reqwest::Response) -> Result<String, WxErrorException> {
    use flate2::read::{DeflateDecoder, MultiGzDecoder, ZlibDecoder};
    use std::io::Read;

    let Some(encoding) = response.headers().get(reqwest::header::CONTENT_ENCODING) else {
        return Ok(response.text().await?);
    };
    let gzip = match encoding.as_bytes().to_ascii_lowercase().as_slice() {
        b"gzip" | b"x-gzip" => true,
        b"deflate" => false,
        b"identity" => return Ok(response.text().await?),
        _ => {
            return Err(WxErrorException::Http(
                "unsupported upload response encoding".into(),
            ));
        }
    };
    // 同时限制压缩输入和解压输出，避免在异步执行线程上解压大响应。
    const LIMIT: usize = 8 * 1024 * 1024;
    let invalid =
        || WxErrorException::Http("invalid or oversized compressed upload response".into());
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() > LIMIT - bytes.len() {
            return Err(invalid());
        }
        bytes.extend_from_slice(&chunk);
    }
    tokio::task::spawn_blocking(move || {
        // HTTP deflate 通常带 zlib 头，兼容直接发送原始 DEFLATE 的服务器。
        let data = bytes.as_slice();
        let decoder: Box<dyn Read + '_> = if gzip {
            Box::new(MultiGzDecoder::new(data))
        } else if data.len() >= 2
            && data[0] & 15 == 8
            && u16::from_be_bytes([data[0], data[1]]).is_multiple_of(31)
        {
            Box::new(ZlibDecoder::new(data))
        } else {
            Box::new(DeflateDecoder::new(data))
        };
        let mut text = String::new();
        decoder
            .take(LIMIT as u64 + 1)
            .read_to_string(&mut text)
            .map_err(|_| invalid())?;
        if text.len() > LIMIT || text.is_empty() {
            return Err(invalid());
        }
        Ok(text)
    })
    .await
    .map_err(|_| invalid())?
}

// 对应 HC5 的请求处理顺序。按最终 URL 生成 Host，不携带 URL 中的用户信息。
fn order_upload_headers(request: &mut reqwest::Request) -> Result<(), WxErrorException> {
    use reqwest::header::{
        ACCEPT_ENCODING, CONNECTION, CONTENT_LENGTH, CONTENT_TYPE, HOST, HeaderMap, HeaderValue,
        USER_AGENT,
    };
    use url::Position;
    let authority = &request.url()[Position::BeforeHost..Position::AfterPort];
    let host = HeaderValue::from_str(authority)
        .map_err(|_| WxErrorException::Http("invalid multipart authority".into()))?;
    let headers = request.headers_mut();
    headers
        .entry(ACCEPT_ENCODING)
        .or_insert(HeaderValue::from_static("gzip, x-gzip, deflate"));
    headers.entry(HOST).or_insert(host);
    headers
        .entry(CONNECTION)
        .or_insert(HeaderValue::from_static("keep-alive"));

    // HeaderMap 删除元素会改变其余键的顺序，重建时逐值追加，保留重复业务头。
    let tail = [HOST, CONTENT_LENGTH, CONTENT_TYPE, CONNECTION];
    let mut ordered = HeaderMap::with_capacity(headers.len());
    for value in headers.get_all(ACCEPT_ENCODING) {
        ordered.append(ACCEPT_ENCODING, value.clone());
    }
    for (name, value) in headers.iter() {
        if name != ACCEPT_ENCODING && !tail.contains(name) {
            ordered.append(name, value.clone());
        }
    }
    for name in &tail {
        for value in headers.get_all(name) {
            ordered.append(name, value.clone());
        }
    }
    // HC5 仅在拦截器未提供客户端身份时，才在尾部补默认值。
    ordered
        .entry(USER_AGENT)
        .or_insert(HeaderValue::from_static(concat!(
            "WxRust/",
            env!("CARGO_PKG_VERSION")
        )));
    *headers = ordered;
    Ok(())
}

/// 媒体上传请求执行器。
///
/// 使用 multipart/form-data 上传媒体文件（对应 Java `MediaUploadRequestExecutor`）。
#[derive(Clone)]
pub struct MediaUploadRequestExecutor {
    /// reqwest 客户端
    client: reqwest::Client,
    /// 仅 SDK 自建的小程序默认上传共享 Hyper 连接池。
    hyper: Option<Arc<Result<HyperUploadClient, &'static str>>>,
    /// 有序的 per-request interceptor 链
    interceptors: Vec<HttpRequestInterceptor>,
}

impl MediaUploadRequestExecutor {
    /// 构建上传执行器。
    pub fn new(client: reqwest::Client) -> Self {
        Self::new_with_interceptors(client, Vec::new())
    }

    /// 使用调用方配置的 per-request interceptor 链构建上传执行器。
    pub fn new_with_interceptors(
        client: reqwest::Client,
        interceptors: Vec<HttpRequestInterceptor>,
    ) -> Self {
        Self {
            client,
            hyper: None,
            interceptors,
        }
    }

    /// 返回小程序 SDK 默认上传执行器，复用请求构建和拦截器，改由 Hyper 发送。
    pub fn with_sdk_hyper(self) -> Self {
        self.with_sdk_hyper_headers(Arc::default())
    }

    /// 使用指定自定义头拼写构建 Hyper 上传执行器，保留原拦截器和响应处理。
    pub fn with_sdk_hyper_headers(mut self, names: Arc<super::UploadHeaderNames>) -> Self {
        self.hyper = Some(Arc::new(HyperUploadClient::new(names)));
        self
    }

    /// 为 SDK 自建客户端追加 HC5 头排序，返回保留调用方拦截器顺序的执行器。
    pub fn with_sdk_headers(mut self) -> Self {
        self.interceptors
            .push(std::sync::Arc::new(order_upload_headers));
        self
    }

    /// 将指定参数作为 HC5 表单上传到 uri，按 wx_type 解析成功响应或返回 HTTP 状态错误。
    /// 对应 Java: CommonUploadRequestExecutorHttpComponentsImpl#execute。
    #[cfg(feature = "apache-multipart-experimental")]
    pub async fn upload_with_apache_multipart_experimental(
        &self,
        uri: &str,
        param: CommonUploadParam,
        wx_type: WxType,
    ) -> Result<String, WxErrorException> {
        self.upload_prepared_apache_multipart_experimental(
            uri,
            super::ApacheUploadBody::from(param),
            wx_type,
        )
        .await
    }

    // 共用实体编码，响应处理仍由各入口决定。每次调用均重新执行原有拦截器。
    async fn prepare_multipart(
        &self,
        uri: &str,
        data: ApacheUploadBody,
        id: uuid::Uuid,
        preserve_names: bool,
    ) -> Result<(reqwest::Request, reqwest::header::HeaderMap<String>), WxErrorException> {
        use super::apache_multipart_serializer::outer_content_type;

        let boundary = format!("httpclient_boundary_{id}");
        let (length, segments) = data
            .into_segments(&boundary, preserve_names)
            .await
            .map_err(WxErrorException::Http)?;
        use reqwest::header::{CONTENT_LENGTH, CONTENT_TYPE, TRANSFER_ENCODING};
        let content_type = outer_content_type(&boundary);
        let mut request = self
            .client
            .post(uri)
            .header(CONTENT_LENGTH, length)
            .header(CONTENT_TYPE, &content_type)
            .body(reqwest::Body::wrap_stream(segments))
            .build()?;
        let spellings = if preserve_names && self.hyper.is_some() {
            super::upload_request_ext::capture(&mut request, &self.interceptors)?
        } else {
            for interceptor in &self.interceptors {
                interceptor(&mut request)?;
            }
            reqwest::header::HeaderMap::default()
        };
        // 实体已经按本次 UUID 编码。拒绝重复或冲突的实体头，不能让头和正文使用不同边界。
        let headers = request.headers();
        if preserve_names
            && (headers
                .get_all(CONTENT_TYPE)
                .iter()
                .map(|v| v.as_bytes())
                .ne([content_type.as_bytes()])
                || headers
                    .get_all(CONTENT_LENGTH)
                    .iter()
                    .map(|v| v.as_bytes())
                    .ne([length.to_string().as_bytes()])
                || headers.contains_key(TRANSFER_ENCODING))
        {
            return Err(WxErrorException::Http(
                "invalid multipart framing after interceptors".into(),
            ));
        }
        Ok((request, spellings))
    }

    /// 以 multipart 形式上传。采用 HC5 随机边界和文件名编码，非 ASCII 字段名使用 UTF-8 扩展参数。
    ///
    /// # 参数
    /// - `uri`：上传接口地址
    /// - `param`：上传参数（文件参数名 + 数据 + 额外表单字段）
    /// - `wx_type`：微信模块类型
    pub async fn upload(
        &self,
        uri: &str,
        param: CommonUploadParam,
        wx_type: WxType,
    ) -> Result<String, WxErrorException> {
        let (mut request, spellings) = self
            .prepare_multipart(uri, param.into(), uuid::Uuid::new_v4(), true)
            .await?;
        let body = if let Some(pool) = &self.hyper {
            order_upload_headers(&mut request)?;
            let client = pool
                .as_ref()
                .as_ref()
                .map_err(|message| WxErrorException::Http((*message).into()))?;
            // Hyper 不读取 Reqwest 的请求超时扩展，需覆盖发送和读取完整响应的过程。
            let timeout = request.timeout().copied();
            let exchange =
                async { upload_response_text(client.send(request, &spellings).await?).await };
            match timeout {
                Some(limit) => tokio::time::timeout(limit, exchange)
                    .await
                    .map_err(|_| WxErrorException::Http("multipart request timed out".into()))??,
                None => exchange.await?,
            }
        } else {
            upload_response_text(self.client.execute(request).await?).await?
        };
        SimpleGetRequestExecutor::handle_response(wx_type, &body)
    }
}

#[cfg(feature = "apache-multipart-experimental")]
impl MediaUploadRequestExecutor {
    /// 发送已准备的共享表单。uri 包含当前令牌，data 可从重试上下文克隆，wx_type 指定错误码表。
    /// 返回成功响应文本或状态、传输及微信业务错误。对应 Java: CommonUploadRequestExecutorHttpComponentsImpl#execute。
    pub async fn upload_prepared_apache_multipart_experimental(
        &self,
        uri: &str,
        data: super::ApacheUploadBody,
        wx_type: WxType,
    ) -> Result<String, WxErrorException> {
        // 默认每次重放都生成全新 UUID，绝不复用回环样本。
        self.upload_with_apache_boundary(uri, data, wx_type, uuid::Uuid::new_v4())
            .await
    }

    /// 按指定的 UUID 生成 HC5 边界，发送至 uri，按 wx_type 解析响应或返回传输错误。
    /// 对应 Java: MultipartEntityBuilder#setBoundary。用于重现已知请求，调用方需确保边界不与 data 冲突。
    /// 默认上传和实验文件上传均自动生成随机值。
    pub async fn upload_with_apache_boundary(
        &self,
        uri: &str,
        data: super::ApacheUploadBody,
        wx_type: WxType,
        id: uuid::Uuid,
    ) -> Result<String, WxErrorException> {
        use crate::error::WxRuntimeError;

        let (request, _) = self.prepare_multipart(uri, data, id, false).await?;
        let response = self.client.execute(request).await?;
        // HC5 先检查状态，防止错误页中的业务码触发刷新或重传。错误中不记录 URL 或响应体。
        let status = response.status().as_u16();
        if status >= 300 {
            return Err(WxErrorException::Runtime(WxRuntimeError::new(format!(
                "HTTP response status: {status}"
            ))));
        }
        let body = response.text().await?;
        SimpleGetRequestExecutor::handle_response(wx_type, &body)
    }
}

#[async_trait]
impl RequestExecutor<String, CommonUploadParam> for MediaUploadRequestExecutor {
    async fn execute(
        &self,
        uri: &str,
        data: CommonUploadParam,
        wx_type: WxType,
    ) -> Result<String, WxErrorException> {
        self.upload(uri, data, wx_type).await
    }
}

#[cfg(test)]
mod tests {
    use super::{java_hashmap_bucket, java_hashmap_iteration_order};
    use std::collections::HashMap;

    #[cfg(feature = "apache-multipart-experimental")]
    #[tokio::test]
    #[allow(
        clippy::useless_conversion,
        reason = "回归旧调用方依赖的 .into() 类型推导"
    )]
    async fn legacy_executor_infers_upload_param_with_feature_enabled() {
        use super::{MediaUploadRequestExecutor, RequestExecutor};
        use crate::bean::{CommonUploadData, CommonUploadParam};
        use crate::enums::WxType;
        use crate::error::WxErrorException;
        use crate::http::HttpRequestInterceptor;
        use std::sync::Arc;

        // 启用实验功能后，旧入口仍须唯一推导 CommonUploadParam 并发送默认表单。
        let stop: HttpRequestInterceptor = Arc::new(|request| {
            let ct = request.headers()[reqwest::header::CONTENT_TYPE]
                .to_str()
                .unwrap();
            assert!(ct.contains("boundary=httpclient_boundary_"));
            Err(WxErrorException::Http("default form".into()))
        });
        let executor =
            MediaUploadRequestExecutor::new_with_interceptors(reqwest::Client::new(), vec![stop]);
        let param = CommonUploadParam::new("media", CommonUploadData::new(None, vec![1]));
        let result = executor
            .execute("http://127.0.0.1:1/upload", param.into(), WxType::MiniApp)
            .await;
        assert!(
            matches!(result, Err(WxErrorException::Http(message)) if message == "default form")
        );
    }

    #[cfg(feature = "apache-multipart-experimental")]
    #[tokio::test]
    async fn large_experimental_request_is_segmented_before_network_io() {
        use super::MediaUploadRequestExecutor;
        use crate::bean::{CommonUploadData, CommonUploadParam};
        use crate::enums::WxType;
        use crate::error::WxErrorException;
        use crate::http::HttpRequestInterceptor;
        use std::sync::Arc;

        let size = 8 * 1024 * 1024;
        let interceptor: HttpRequestInterceptor = Arc::new(move |request| {
            assert!(
                request.body().unwrap().as_bytes().is_none(),
                "full entity was buffered"
            );
            let length = request.headers()[reqwest::header::CONTENT_LENGTH]
                .to_str()
                .unwrap()
                .parse::<usize>()
                .unwrap();
            assert!(length > size && length < size + 1024);
            Err(WxErrorException::Http("stop before send".to_owned()))
        });
        let executor = MediaUploadRequestExecutor::new_with_interceptors(
            reqwest::Client::new(),
            vec![interceptor],
        );
        let data = CommonUploadData::new(Some("large.bin".into()), vec![42; size]);
        let result = executor
            .upload_with_apache_multipart_experimental(
                "http://127.0.0.1:1/upload",
                CommonUploadParam::new("media", data),
                WxType::MiniApp,
            )
            .await;
        assert!(
            matches!(result, Err(WxErrorException::Http(message)) if message == "stop before send")
        );
    }

    #[cfg(feature = "apache-multipart-experimental")]
    #[tokio::test]
    async fn experimental_upload_cancellation_during_file_transfer_closes_socket() {
        for disk in [false, true] {
            check_cancel(disk).await;
        }
    }

    #[cfg(feature = "apache-multipart-experimental")]
    async fn check_cancel(disk: bool) {
        use super::super::ApacheUploadBody;
        use super::MediaUploadRequestExecutor;
        use crate::bean::{CommonUploadData, CommonUploadParam};
        use crate::enums::WxType;
        use std::time::Duration;
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/upload", listener.local_addr().unwrap());
        let client = reqwest::Client::new();
        let executor = MediaUploadRequestExecutor::new(client.clone());
        let file_size = 32 * 1024 * 1024;
        let upload = tokio::spawn(async move {
            let body = if disk {
                use std::io::Write;
                let mut file = tempfile::tempfile().unwrap();
                for _ in 0..file_size / 65536 {
                    file.write_all(&[0x5a; 65536]).unwrap();
                }
                ApacheUploadBody::from_file("media", "large.bin", file, Default::default()).unwrap()
            } else {
                let data = CommonUploadData::new(Some("large.bin".into()), vec![0x5a; file_size]);
                ApacheUploadBody::from(CommonUploadParam::new("media", data))
            };
            executor
                .upload_prepared_apache_multipart_experimental(&url, body, WxType::MiniApp)
                .await
        });
        tokio::time::timeout(Duration::from_secs(10), async {
            let (socket, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(socket);
            // 分别越过 HTTP 和文件项头部，收到真实文件字节后停止读取并取消请求。
            for _ in 0..2 {
                loop {
                    let mut line = String::new();
                    assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
                    if line == "\r\n" {
                        break;
                    }
                }
            }
            let mut buf = vec![0u8; 16 * 1024];
            reader.read_exact(&mut buf).await.unwrap();
            assert!(buf.iter().all(|b| *b == 0x5a));
            upload.abort();
            assert!(upload.await.unwrap_err().is_cancelled());
            let mut received = buf.len();
            loop {
                match reader.read(&mut buf).await {
                    Ok(0) => break,
                    Ok(n) => received += n,
                    Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => break,
                    Err(e) => panic!("unexpected socket error: {e}"),
                }
            }
            assert!(
                received < file_size,
                "cancelled send still delivered the whole file"
            );
        })
        .await
        .expect("cancelled upload did not close its socket");
        drop(client);
    }

    #[cfg(feature = "apache-multipart-experimental")]
    #[tokio::test]
    async fn feature_gated_apache_upload_executor_sends_hc5_body_with_java_boundary_shape() {
        use super::MediaUploadRequestExecutor;
        use crate::bean::{CommonUploadData, CommonUploadParam};
        use crate::enums::WxType;
        use crate::http::HttpRequestInterceptor;
        use reqwest::header::HeaderValue;
        use std::collections::HashMap;
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let response_body = r#"{"errcode":0,"media_id":"experimental-001"}"#.to_owned();
        let response_for_server = response_body.clone();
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
            let headers = String::from_utf8(raw_headers).unwrap();
            let content_length = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            let mut body = vec![0_u8; content_length];
            socket.read_exact(&mut body).await.unwrap();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_for_server.len(),
                response_for_server
            );
            socket.write_all(response.as_bytes()).await.unwrap();
            (headers, body)
        });

        let param = CommonUploadParam::with_form_fields(
            "media",
            CommonUploadData::new(
                Some("phase1-experimental.bin".to_owned()),
                hex::decode("00010203fffe0d0a4142437f8081").unwrap(),
            ),
            HashMap::from([
                ("scene".to_owned(), "promo".to_owned()),
                ("title".to_owned(), "phase1 title".to_owned()),
                ("description".to_owned(), "phase1 description".to_owned()),
            ]),
        );
        let expected_param = param.clone();
        let interceptor: HttpRequestInterceptor = Arc::new(|request| {
            request
                .headers_mut()
                .insert("x-wxrust-experimental", HeaderValue::from_static("enabled"));
            Ok(())
        });
        let executor = MediaUploadRequestExecutor::new_with_interceptors(
            reqwest::Client::new(),
            vec![interceptor],
        );
        let result = executor
            .upload_with_apache_multipart_experimental(
                &format!("http://{address}/upload"),
                param,
                WxType::MiniApp,
            )
            .await
            .unwrap();
        assert_eq!(result, response_body);

        let (headers, body) = server.await.unwrap();
        let content_type = headers
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-type")
                    .then_some(value.trim())
            })
            .unwrap();
        let boundary = content_type.split("boundary=").nth(1).unwrap();
        let uuid = boundary
            .strip_prefix("httpclient_boundary_")
            .expect("Apache HC5 boundary prefix");
        assert!(uuid::Uuid::parse_str(uuid).is_ok());
        let expected =
            super::super::apache_multipart_serializer::serialize_common_upload_param_for_probe(
                &expected_param,
                boundary,
            )
            .unwrap();
        assert_eq!(content_type, expected.content_type);
        assert_eq!(body, expected.body);
        let content_length = headers
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().unwrap())
            })
            .unwrap();
        assert_eq!(content_length, body.len());
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("x-wxrust-experimental: enabled"))
        );
    }

    #[test]
    fn common_upload_fields_follow_pinned_java_hashmap_bucket_order() {
        let fields = HashMap::from([
            ("scene".to_owned(), "promo".to_owned()),
            ("title".to_owned(), "phase1 title".to_owned()),
            ("description".to_owned(), "phase1 description".to_owned()),
        ]);
        let names: Vec<_> = java_hashmap_iteration_order(fields)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["description", "title", "scene"]);
    }

    #[test]
    fn java_hashmap_bucket_uses_utf16_string_hash() {
        assert_eq!(java_hashmap_bucket("描述", 16), 13);
    }
}
