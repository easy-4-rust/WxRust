//! HTTP 抽象与执行器。
//!
//! 对应 Java `me.chanjar.weixin.common.util.http` 包。
//! Java 的 apache/okhttp/jodd/httpcomponents 四后端执行器均为 `PLATFORM_NA`
//! （Rust 使用 Reqwest 与小程序默认上传专用的 Hyper 客户端）；本模块保留接口抽象与 reqwest 实现。

mod apache_multipart_serializer;
mod apache_upload_body;
mod apache_upload_source;
mod captured_value;
pub mod http_client_type;
pub mod http_response_proxy;
mod hyper_upload_client;
pub mod input_stream_data;
pub mod media_download_request_executor;
pub mod media_upload_request_executor;
pub mod request_executor;
pub mod request_http;
pub mod simple_get_request_executor;
pub mod simple_post_request_executor;
mod upload_header_capture;
mod upload_header_names;
mod upload_header_origins;
mod upload_request_ext;
mod upload_template_value;
pub mod uri_util;
pub mod wx_dns_resolver;

#[cfg(feature = "apache-multipart-experimental")]
pub use apache_upload_body::ApacheUploadBody;
pub use http_client_type::HttpClientType;
pub use http_response_proxy::HttpResponseProxy;
pub use input_stream_data::InputStreamData;
pub use media_download_request_executor::MediaDownloadRequestExecutor;
pub use media_upload_request_executor::MediaUploadRequestExecutor;
pub use request_executor::{RequestExecutor, ResponseHandler};
pub use request_http::RequestHttp;
pub use simple_get_request_executor::SimpleGetRequestExecutor;
pub use simple_post_request_executor::SimplePostRequestExecutor;
#[doc(hidden)]
pub use upload_header_capture::{UploadHeaderCapture, UploadHeaderKey};
pub use upload_header_names::UploadHeaderNames;
#[doc(hidden)]
pub use upload_request_ext::NativeCapture;
pub use upload_request_ext::UploadRequestExt;
pub use uri_util::UriUtil;
