//! 独立应用原样使用 Reqwest 类型，不引入 SDK 请求别名或头名扩展。
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use wx_rust_common::bean::{CommonUploadData, CommonUploadParam};
use wx_rust_common::http::HttpRequestInterceptor;
use wx_rust_miniapp::api::WxMaService;
use wx_rust_miniapp::api::r#impl::WxMaServiceImpl;
use wx_rust_miniapp::config::r#impl::WxMaDefaultConfig;

#[tokio::test]
async fn original_reqwest_callback() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/upload", listener.local_addr().unwrap());
    let key = HeaderName::from_bytes(b"x-App-ID").unwrap();
    let hook: HttpRequestInterceptor = Arc::new(move |request: &mut reqwest::Request| {
        let headers: &mut HeaderMap = request.headers_mut();
        headers.insert("x-APP-id", HeaderValue::from_static("drop"));
        headers.append(&key, HeaderValue::from_static("one"));
        headers.append("X-App-Id", HeaderValue::from_static("drop"));
        headers.append("X-APP-ID", HeaderValue::from_static("two"));
        headers.retain(|_, value| value != "drop");
        Ok(())
    });
    let service = WxMaServiceImpl::new_arc_with_interceptors(
        Arc::new(WxMaDefaultConfig::new("app", "secret")),
        vec![hook],
    );
    service.wx_ma_config().update_access_token("fixture", 7200);
    let data = CommonUploadData::new(Some("f.txt".into()), vec![65]);
    let upload = service.upload(&url, CommonUploadParam::new("media", data));
    let server = async {
        let mut stream = BufReader::new(listener.accept().await.unwrap().0);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert_ne!(stream.read_line(&mut head).await.unwrap(), 0);
        }
        let size = head
            .lines()
            .find_map(|s| s.strip_prefix("Content-Length: "))
            .unwrap();
        stream
            .read_exact(&mut vec![0; size.parse().unwrap()])
            .await
            .unwrap();
        assert!(
            head.contains("\r\nx-App-ID: one\r\nX-APP-ID: two\r\n"),
            "{head}"
        );
        assert!(!head.contains("drop"));
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\n{}")
            .await
            .unwrap();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(upload, server)
    })
    .await
    .unwrap();
    assert_eq!(result.unwrap(), "{}");
}
