//! 直接使用 crates.io 的请求及原生头表，子进程隔离每组运行时环境。
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use std::process::Command;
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

const NAMES: &str = "WXRUST_MINIAPP_UPLOAD_HEADER_NAMES";

#[test]
fn stock_header_map_cannot_distinguish_two_spellings() {
    let make = |raw: &[u8]| {
        let mut req =
            reqwest::Request::new(reqwest::Method::POST, "http://localhost/".parse().unwrap());
        let headers: &mut HeaderMap = req.headers_mut();
        headers.insert(
            HeaderName::from_bytes(raw).unwrap(),
            HeaderValue::from_static("same"),
        );
        req
    };
    let first = make(b"x-Custom-ID");
    let second = make(b"X-CUSTOM-id");
    assert_eq!(first.headers(), second.headers());
    assert_eq!(
        first.headers().keys().next().unwrap().as_str(),
        "x-custom-id"
    );
    assert_eq!(
        second.headers().keys().next().unwrap().as_str(),
        "x-custom-id"
    );
}

// 函数体只使用原版类型。相同值删除后仍应按位置匹配，不能通过值反查拼写。
#[wx_rust_miniapp::preserve_upload_headers]
fn interceptor(raw: String, opaque: HeaderName) -> HttpRequestInterceptor {
    let mut calls = 0;
    let key = HeaderName::from_bytes({
        calls += 1;
        raw.as_bytes()
    })
    .unwrap();
    assert_eq!(calls, 1);
    Arc::new(move |request: &mut reqwest::Request| {
        let value = HeaderValue::from_static("42");
        let mut other =
            reqwest::Request::new(reqwest::Method::POST, "http://localhost/".parse().unwrap());
        request.headers_mut().insert("X-CUSTOM-ID", value.clone());
        let headers: &mut HeaderMap = request.headers_mut();
        let before = headers.insert("x-custom-id", value.clone());
        assert_eq!(before.unwrap(), "42");
        let added = headers.append(key.clone(), value.clone());
        assert!(added);
        headers.append("x-Custom-id", value.clone());
        headers.append("X-CUSTOM-id", value.clone());
        let mut index = 0;
        headers.retain(|name, _| {
            if name == "x-custom-id" {
                index += 1;
                return index % 2 == 0;
            }
            true
        });
        headers
            .try_insert(
                HeaderName::from_bytes(b"x-More-ID").unwrap(),
                headers["x-custom-id"].clone(),
            )
            .unwrap();
        headers.try_append("X-MORE-ID", value.clone()).unwrap();
        let previous = HeaderName::from_bytes(b"x-OPAQUE-ID").unwrap();
        headers.insert(&previous, value.clone());
        for previous in [&previous, &opaque] {
            headers.insert(previous, value.clone());
        }
        let write_other = |req: &mut reqwest::Request| {
            req.headers_mut().insert("x-custom-ID", value);
        };
        write_other(&mut other);
        #[cfg(any())]
        headers.insert("X-Disabled", disabled_value());
        let mut unrelated = std::collections::HashMap::new();
        unrelated.insert("x-custom-id", 1);
        assert_eq!(unrelated.len(), 1);
        Ok(())
    })
}

#[tokio::test]
async fn deployment() {
    let Ok(case) = std::env::var("WXRUST_TEST_UPLOAD_CASE") else {
        // 不在多线程测试进程中修改环境，也不在构建时提供头名。
        for (case, names) in [
            ("native", None),
            ("attribute", None),
            ("unset", None),
            (
                "configured",
                Some("x-Custom-ID, X-Captured, X-Not-Sent, aCcept, UsER-Agent"),
            ),
            ("invalid", Some("X-Header: secret")),
            ("injected", Some("X-Header: secret")),
        ] {
            let mut child = Command::new(std::env::current_exe().unwrap());
            child
                .args(["--exact", "deployment"])
                .env("WXRUST_TEST_UPLOAD_CASE", case)
                .env_remove(NAMES);
            if let Some(names) = names {
                child.env(NAMES, names);
            }
            let result = child.output().unwrap();
            assert!(
                result.status.success(),
                "{case}: {} {}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
        }
        return;
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/upload", listener.local_addr().unwrap());
    let native_only = case == "native";
    let hook: HttpRequestInterceptor = Arc::new(move |req: &mut reqwest::Request| {
        let headers: &mut HeaderMap = req.headers_mut();
        headers.insert("x-Custom-ID", HeaderValue::from_static("42"));
        if native_only {
            // 两个同名值来自不同写法，移除中间值后仍需核验每一行。
            headers.append("X-Custom-Id", HeaderValue::from_static("drop"));
            let raw = ["X-CUSTOM", "-id"].concat();
            headers.append(
                HeaderName::from_bytes(raw.as_bytes()).unwrap(),
                HeaderValue::from_static("43"),
            );
            headers.retain(|_, value| value != "drop");
            return Ok(());
        }
        req.set_upload_header("X-CAPtured", HeaderValue::from_static("before"))
    });
    let hook = if case == "attribute" || case == "injected" {
        interceptor(
            ["x-Custom", "-ID"].concat(),
            HeaderName::from_bytes(b"X-OPAQUE-id").unwrap(),
        )
    } else {
        hook
    };
    let config = Arc::new(WxMaDefaultConfig::new("app", "secret"));
    let service = if case == "injected" {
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
        let upload = service.upload(&url, param);
        if case == "invalid" {
            tokio::select! {
                result = upload => {
                    let message = result.unwrap_err().to_string();
                    assert!(message.contains(NAMES));
                    assert!(!message.contains("secret"));
                },
                _ = listener.accept() => panic!("非法配置不应建立连接"),
                _ = tokio::time::sleep(Duration::from_secs(5)) => panic!("校验超时"),
            }
            return;
        }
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
            assert_eq!(field("x-not-sent"), None);
            assert_eq!(field("x-custom-id"), Some("42"));
            if case == "injected" {
                assert_eq!(field("user-agent"), Some("external"));
                assert_eq!(field("accept"), Some("*/*"));
            } else {
                assert!(head.contains("\r\nUser-Agent: WxRust/0.1.5\r\n"));
                assert_eq!(field("accept"), None);
                if native_only || case == "attribute" {
                    assert_eq!(field("x-captured"), None);
                    let lines: Vec<_> = head
                        .lines()
                        .filter(|line| {
                            line.split_once(':')
                                .is_some_and(|(name, _)| name.eq_ignore_ascii_case("x-custom-id"))
                        })
                        .collect();
                    if native_only {
                        // 这是原版头表的对照组。仅按标题式输出，不代表已捕获原名。
                        assert_eq!(lines, ["X-Custom-Id: 42", "X-Custom-Id: 43"]);
                    } else {
                        assert_eq!(lines, ["x-Custom-ID: 42", "X-CUSTOM-id: 42"]);
                        assert!(head.contains("\r\nx-More-ID: 42\r\nX-MORE-ID: 42\r\n"));
                        assert!(head.contains("\r\nX-Opaque-Id: 42\r\n"));
                    }
                } else {
                    assert!(head.contains("\r\nX-CAPtured: before\r\n"));
                    let name = if case == "unset" {
                        "X-Custom-Id"
                    } else {
                        "x-Custom-ID"
                    };
                    assert!(head.contains(&format!("\r\n{name}: 42\r\n")), "{head}");
                }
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
            tokio::join!(upload, server)
        })
        .await
        .unwrap();
        assert_eq!(reply.unwrap(), "{}");
    }
}
