//! 通过独立的 crates.io 依赖注入真正的 Reqwest 客户端。
use std::{sync::Arc, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use wx_rust_common::bean::{CommonUploadData, CommonUploadParam};
use wx_rust_common::http::HttpRequestInterceptor;
use wx_rust_miniapp::api::{WxMaService, r#impl::WxMaServiceImpl};
use wx_rust_miniapp::config::r#impl::WxMaDefaultConfig;

#[tokio::test]
async fn injected_client_preserves_defaults_and_runs_hooks() {
    check_upload(true).await;
}

#[tokio::test]
async fn default_upload_keeps_identity_and_distinct_boundaries() {
    check_upload(false).await;
}

async fn check_upload(injected: bool) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/upload", listener.local_addr().unwrap());
    let hook: HttpRequestInterceptor = Arc::new(|request: &mut reqwest::Request| {
        request.headers_mut().insert(
            "x-Custom-ID",
            reqwest::header::HeaderValue::from_static("42"),
        );
        Ok(())
    });
    let config = Arc::new(WxMaDefaultConfig::new("app", "secret"));
    let service = if injected {
        let client: reqwest::Client = stock::Client::builder()
            .user_agent("injected-uploader")
            .build()
            .unwrap();
        WxMaServiceImpl::new_arc_with_http_client_and_interceptors(config, client, vec![hook])
    } else {
        WxMaServiceImpl::new_arc_with_interceptors(config, vec![hook])
    };
    service.wx_ma_config().update_access_token("fixture", 7200);
    let mut previous = String::new();
    for _ in 0..2 {
        let param = CommonUploadParam::with_form_fields(
            "media",
            CommonUploadData::new(Some("a.txt".into()), vec![65]),
            [("描述".into(), "text".into())].into(),
        );
        let server = async {
            let mut io = BufReader::new(listener.accept().await.unwrap().0);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert_ne!(io.read_line(&mut head).await.unwrap(), 0);
            }
            let field = |name: &str| {
                head.lines()
                    .filter_map(|l| l.split_once(": "))
                    .find_map(|(k, v)| k.eq_ignore_ascii_case(name).then_some(v))
            };
            if injected {
                assert_eq!(field("user-agent"), Some("injected-uploader"));
                assert_eq!(field("accept"), Some("*/*"));
                assert_eq!(field("x-custom-id"), Some("42"));
            } else {
                assert_eq!(field("user-agent"), Some("WxRust/0.1.5"));
                assert_eq!(field("accept"), None);
                assert!(head.contains("\r\nx-Custom-ID: 42\r\n"));
            }
            let boundary = field("content-type")
                .unwrap()
                .split_once("boundary=")
                .unwrap()
                .1;
            assert_ne!(boundary, previous);
            previous = boundary.to_owned();
            let mut body = vec![0; field("content-length").unwrap().parse().unwrap()];
            io.read_exact(&mut body).await.unwrap();
            let body = String::from_utf8(body).unwrap();
            assert!(body.starts_with(&format!("--{boundary}\r\n")));
            assert!(body.ends_with(&format!("--{boundary}--\r\n")));
            assert!(body.contains("name*=utf-8''%E6%8F%8F%E8%BF%B0"));
            io.get_mut()
                .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\n{}")
                .await
                .unwrap();
        };
        let (reply, ()) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(service.upload(&url, param), server)
        })
        .await
        .unwrap();
        assert_eq!(reply.unwrap(), "{}");
    }
}
