//! 无 WxRust 宏、无头名配置。原生拦截器只复制既有模板。
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use wx_rust_common::bean::{CommonUploadData, CommonUploadParam};
use wx_rust_common::http::HttpRequestInterceptor;
use wx_rust_common::util::http::UploadRequestExt;
use wx_rust_miniapp::api::WxMaService;
use wx_rust_miniapp::api::r#impl::WxMaServiceImpl;
use wx_rust_miniapp::config::r#impl::WxMaDefaultConfig;

fn template() -> HeaderMap {
    let mut request =
        reqwest::Request::new(reqwest::Method::GET, "http://localhost/".parse().unwrap());
    let mut value = HeaderValue::from_static("same");
    value.set_sensitive(true);
    request
        .set_upload_header("x-App-ID", value.clone())
        .unwrap();
    request
        .append_upload_header("X-APP-id", HeaderValue::from_static("drop"))
        .unwrap();
    request
        .append_upload_header("X-App-iD", value.clone())
        .unwrap();
    request
        .set_upload_header("X-Old-ID", value.clone())
        .unwrap();
    request
        .set_upload_header("x-OLD-id", value.clone())
        .unwrap();
    request
        .set_upload_header("x-Replace-ID", value.clone())
        .unwrap();
    request.set_upload_header("x-Mixed-ID", value).unwrap();
    request.headers().clone()
}

#[tokio::test]
async fn copied_template_keeps_only_verifiable_spellings() {
    check_template(false).await;
    check_template(true).await;
}

async fn check_template(injected: bool) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/upload", listener.local_addr().unwrap());
    let original = std::thread::spawn(template).join().unwrap();
    let hook: HttpRequestInterceptor = Arc::new(move |request: &mut reqwest::Request| {
        let headers: &mut HeaderMap = request.headers_mut();
        headers.extend(original.clone());
        headers.retain(|_, v| v != "drop");
        assert!(
            headers
                .get_all("x-app-id")
                .iter()
                .all(HeaderValue::is_sensitive)
        );
        // 原生 insert 可能保留旧键。值文本相同也不能沿用旧拼写。
        headers.insert("X-REPLACE-id", HeaderValue::from_static("same"));
        headers.append("X-MIXED-id", HeaderValue::from_static("same"));
        let value = headers.remove("x-old-id").unwrap();
        headers.insert(HeaderName::from_bytes(b"X-oLd-ID").unwrap(), value);
        Ok(())
    });
    let config = Arc::new(WxMaDefaultConfig::new("app", "secret"));
    let service = if injected {
        let client = reqwest::Client::builder()
            .user_agent("external")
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
            if injected {
                let lower = head.to_ascii_lowercase();
                assert!(lower.contains("\r\nuser-agent: external\r\n"));
                assert!(lower.contains("\r\naccept: */*\r\n"));
                assert!(lower.contains("\r\nx-app-id: same\r\nx-app-id: same\r\n"));
            } else {
                assert!(head.contains("\r\nx-App-ID: same\r\nX-App-iD: same\r\n"));
                assert!(head.contains("\r\nX-Replace-Id: same\r\n"));
                assert!(head.contains("\r\nX-Mixed-Id: same\r\nX-Mixed-Id: same\r\n"));
                assert!(head.contains("\r\nX-Old-Id: same\r\n"));
                assert!(!head.contains("drop"));
                assert!(head.contains("\r\nUser-Agent: WxRust/"));
                assert!(!head.to_ascii_lowercase().contains("\r\naccept:"));
            }
            let size = head
                .lines()
                .filter_map(|s| s.split_once(": "))
                .find_map(|(k, v)| k.eq_ignore_ascii_case("content-length").then_some(v))
                .unwrap()
                .parse()
                .unwrap();
            let boundary = head
                .lines()
                .find_map(|s| s.split_once("boundary="))
                .unwrap()
                .1;
            assert_ne!(boundary, previous);
            previous = boundary.to_owned();
            let mut body = vec![0; size];
            io.read_exact(&mut body).await.unwrap();
            let body = String::from_utf8(body).unwrap();
            assert!(body.starts_with(&format!("--{boundary}\r\n")));
            assert!(body.contains("name*=utf-8''%E6%8F%8F%E8%BF%B0"));
            io.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\n{}")
                .await
                .unwrap();
        };
        let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(service.upload(&url, param), server)
        })
        .await
        .unwrap();
        assert_eq!(result.unwrap(), "{}");
    }
}
