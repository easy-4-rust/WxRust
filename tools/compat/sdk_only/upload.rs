use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;
use wx_rust_miniapp::api::WxMaService;
use wx_rust_miniapp::api::r#impl::WxMaServiceImpl;
use wx_rust_miniapp::blocking::block_on;
use wx_rust_miniapp::config::r#impl::WxMaDefaultConfig;
use wx_rust_miniapp::native::{
    CommonUploadData, CommonUploadParam, HttpRequestInterceptor, reqwest,
};

fn hook() -> HttpRequestInterceptor {
    let key = HeaderName::from_bytes(b"x-aPi-ID").unwrap();
    Arc::new(move |request: &mut reqwest::Request| {
        *request.timeout_mut() = Some(Duration::from_secs(5));
        let headers: &mut HeaderMap = request.headers_mut();
        headers.insert("X-API-ID", HeaderValue::from_static("one"));
        headers.append(&key, HeaderValue::from_static("two"));
        headers
            .entry("X-Org-KEY")
            .or_insert(HeaderValue::from_static("stale"));
        headers.insert("x-DELETE", HeaderValue::from_static("gone"));
        Ok(())
    })
}

#[test]
fn sdk_only_upload() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/upload", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut previous = String::new();
        for _ in 0..2 {
            let mut stream = BufReader::new(listener.accept().unwrap().0);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert_ne!(stream.read_line(&mut head).unwrap(), 0);
            }
            let field = |name: &str| {
                head.lines()
                    .find_map(|line| line.strip_prefix(name))
                    .unwrap()
            };
            let mut bytes = vec![0; field("Content-Length: ").parse().unwrap()];
            stream.read_exact(&mut bytes).unwrap();
            let body = String::from_utf8(bytes).unwrap();
            let boundary = field("Content-Type: ").split_once("boundary=").unwrap().1;
            assert_ne!(boundary, previous);
            previous = boundary.to_owned();
            assert!(body.starts_with(&format!("--{boundary}\r\n")));
            assert!(body.ends_with(&format!("--{boundary}--\r\n")));
            assert!(body.contains("name*=utf-8''%E6%8F%8F%E8%BF%B0"));
            assert!(
                head.contains("\r\nX-API-ID: one\r\nx-aPi-ID: two\r\n"),
                "{head}"
            );
            assert!(head.contains("\r\nx-ORg-Key: last\r\n"));
            assert!(!head.contains("stale"));
            assert_eq!(head.to_ascii_lowercase().matches("x-org-key:").count(), 1);
            assert!(!head.to_ascii_lowercase().contains("x-delete:"));
            assert!(!head.to_ascii_lowercase().contains("\r\naccept:"));
            assert_eq!(field("User-Agent: "), "WxRust/0.1.5");
            stream
                .get_mut()
                .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\n{}")
                .unwrap();
        }
    });
    let service = WxMaServiceImpl::new_arc_with_native_interceptors(
        Arc::new(WxMaDefaultConfig::new("app", "secret")),
        vec![
            hook(),
            Arc::new(|request| {
                assert_eq!(request.headers().get_all("x-api-id").iter().count(), 2);
                request.headers_mut().remove("X-Delete");
                request
                    .headers_mut()
                    .insert("x-ORg-Key", HeaderValue::from_static("last"));
                Ok(())
            }),
        ],
    );
    service
        .wx_ma_config()
        .update_access_token("test-token", 7200);
    for _ in 0..2 {
        let data = CommonUploadData::new(Some("f.txt".into()), vec![65]);
        let param = CommonUploadParam::with_form_fields(
            "media",
            data,
            [("描述".into(), "text".into())].into(),
        );
        assert_eq!(block_on(service.upload(&url, param)).unwrap(), "{}");
    }
    server.join().unwrap();
}
