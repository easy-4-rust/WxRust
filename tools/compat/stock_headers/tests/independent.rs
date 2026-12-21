//! 无入口宏的独立项目。分别验证纯原版对照和同一请求的历史记录隔离。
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

async fn wire(hooks: Vec<HttpRequestInterceptor>) -> Vec<String> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/upload", listener.local_addr().unwrap());
    let service = WxMaServiceImpl::new_arc_with_interceptors(
        Arc::new(WxMaDefaultConfig::new("app", "secret")),
        hooks,
    );
    service.wx_ma_config().update_access_token("fixture", 7200);
    let data = CommonUploadData::new(Some("file.txt".into()), vec![65]);
    let upload = service.upload(&url, CommonUploadParam::new("media", data));
    let server = async {
        let mut io = BufReader::new(listener.accept().await.unwrap().0);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert_ne!(io.read_line(&mut head).await.unwrap(), 0);
        }
        let size = head
            .lines()
            .find_map(|s| s.strip_prefix("Content-Length: "))
            .unwrap()
            .parse()
            .unwrap();
        io.read_exact(&mut vec![0; size]).await.unwrap();
        io.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\n{}")
            .await
            .unwrap();
        head.lines()
            .filter(|line| line.to_ascii_lowercase().starts_with("x-"))
            .map(str::to_owned)
            .collect()
    };
    let (result, lines) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(upload, server)
    })
    .await
    .unwrap();
    assert_eq!(result.unwrap(), "{}");
    lines
}

fn original(order: [&str; 2]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (raw, value) in order.into_iter().zip(["one", "two"]) {
        let key = HeaderName::from_bytes(raw.as_bytes()).unwrap();
        headers.append(key, HeaderValue::from_static(value));
    }
    headers
}

#[tokio::test]
async fn stock_header_names_lose_spelling_before_the_callback() {
    let first = original(["x-Probe-ID", "X-PROBE-id"]);
    let second = original(["X-PROBE-id", "x-Probe-ID"]);
    assert_eq!(first, second);
    for headers in [first, second] {
        assert_eq!(headers.keys().next().unwrap().as_str(), "x-probe-id");
        let hook: HttpRequestInterceptor = Arc::new(move |req: &mut reqwest::Request| {
            req.headers_mut().extend(headers.clone());
            Ok(())
        });
        let lines = wire(vec![hook]).await;
        eprintln!("原版无来源对照 {lines:?}");
        assert_eq!(lines, ["X-Probe-Id: one", "X-Probe-Id: two"]);
    }
}

#[tokio::test]
async fn independent_writes_do_not_inherit_old_spellings() {
    let prepare: HttpRequestInterceptor = Arc::new(|req| {
        for name in ["x-Replace-ID", "x-Rebuild-ID", "x-Filter-ID"] {
            req.set_upload_header(name, HeaderValue::from_static("same"))?;
        }
        req.append_upload_header("X-FILTER-id", HeaderValue::from_static("same"))?;
        Ok(())
    });
    let native: HttpRequestInterceptor = Arc::new(|req: &mut reqwest::Request| {
        let headers = req.headers_mut();
        headers.insert(
            HeaderName::from_bytes(b"X-REPLACE-id").unwrap(),
            HeaderValue::from_static("same"),
        );
        let value = headers.remove("x-rebuild-id").unwrap();
        headers.insert(HeaderName::from_bytes(b"X-REBUILD-id").unwrap(), value);
        let mut first = true;
        headers.retain(|name, _| name != "x-filter-id" || !std::mem::take(&mut first));
        Ok(())
    });
    let mut lines = wire(vec![prepare, native]).await;
    lines.sort();
    assert_eq!(
        lines,
        [
            "X-FILTER-id: same",
            "X-Rebuild-Id: same",
            "X-Replace-Id: same"
        ]
    );
}

#[tokio::test]
async fn temporarily_saved_map_and_duplicated_values_are_distinguished() {
    let hook: HttpRequestInterceptor = Arc::new(|request| {
        let mut value = HeaderValue::from_static("v");
        value.set_sensitive(true);
        request.set_upload_header("x-Saved-ID", value.clone())?;
        request.set_upload_header("x-Dup-ID", value)?;
        request.set_upload_header("x-Empty-ID", HeaderValue::from_static(""))?;
        let saved = request.headers().clone();
        let mut held = Vec::new();
        for _ in 0..70 {
            held.push(request.headers()["x-saved-id"].clone());
            request.set_upload_header("X-SAVED-id", HeaderValue::from_static("temp"))?;
        }
        *request.headers_mut() = saved;
        let duplicate = request.headers()["x-dup-id"].clone();
        request
            .headers_mut()
            .append(HeaderName::from_bytes(b"X-DUP-id").unwrap(), duplicate);
        assert!(request.headers()["x-saved-id"].is_sensitive());
        Ok(())
    });
    let mut lines = wire(vec![hook]).await;
    lines.sort();
    assert_eq!(
        lines,
        ["X-Dup-Id: v", "X-Dup-Id: v", "x-Empty-ID:", "x-Saved-ID: v"]
    );
}

#[tokio::test]
async fn observed_writes_after_native_overwrite_keep_their_own_names() {
    let hook: HttpRequestInterceptor = Arc::new(|request| {
        for raw in ["x-Retry-ID", "x-Append-ID"] {
            request.set_upload_header(raw, HeaderValue::from_static("first"))?;
            request.headers_mut().insert(
                HeaderName::from_bytes(raw.to_uppercase().as_bytes()).unwrap(),
                HeaderValue::from_static("second"),
            );
        }
        request.set_upload_header("X-RETRY-id", HeaderValue::from_static("third"))?;
        request.append_upload_header("X-APPEND-id", HeaderValue::from_static("third"))?;
        Ok(())
    });
    let lines = wire(vec![hook]).await;
    assert_eq!(
        lines,
        [
            "X-RETRY-id: third",
            "X-Append-Id: second",
            "X-APPEND-id: third"
        ]
    );
}

#[tokio::test]
async fn shared_static_name_does_not_prove_the_key_was_kept() {
    let hook: HttpRequestInterceptor = Arc::new(|request| {
        let raw = "x-static-id";
        request.headers_mut().insert(
            HeaderName::from_static(raw),
            HeaderValue::from_static("old"),
        );
        request.set_upload_header("x-STATIC-id", HeaderValue::from_static("same"))?;
        let marked = request.headers_mut().remove(raw).unwrap();
        request
            .headers_mut()
            .insert(HeaderName::from_static(raw), marked);
        Ok(())
    });
    assert_eq!(wire(vec![hook]).await, ["X-Static-Id: same"]);
}
