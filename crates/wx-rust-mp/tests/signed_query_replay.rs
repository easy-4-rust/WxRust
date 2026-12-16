//! 公众号 GET 按最终 URL 执行拦截器，验证令牌刷新后不会重用旧签名。
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use wx_rust_common::config::WxConfigStorage;
use wx_rust_mp::api::{WxMpService, r#impl::WxMpServiceImpl};
use wx_rust_mp::config::r#impl::WxMpDefaultConfig;

#[tokio::test]
async fn replay_intercepts_final_target_with_new_token() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mp?base=1", listener.local_addr().unwrap());
    let config = Arc::new(WxMpDefaultConfig::new("fixture", "fixture"));
    config.update_access_token("T1", 7200);
    let refreshed = config.clone();
    let server = tokio::spawn(async move {
        for (token, code) in [("T1", 40001), ("T2", 0)] {
            let (mut conn, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(&mut conn).lines();
            let query = format!("base=1&access_token={token}&scene=a%2Bb&n=2");
            assert_eq!(
                reader.next_line().await.unwrap().unwrap(),
                format!("GET /mp?{query} HTTP/1.1")
            );
            let mut signed = Vec::new();
            while let Some(line) = reader.next_line().await.unwrap() {
                if line.is_empty() {
                    break;
                }
                if let Some(value) = line.strip_prefix("x-signed-query: ") {
                    signed.push(value.to_owned());
                }
            }
            assert_eq!(signed, [query]);
            // 模拟另一实例在首个 40001 响应到达前已刷新同一缓存。
            refreshed.update_access_token("T2", 7200);
            let body = format!(r#"{{"errcode":{code}}}"#);
            conn.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        }
    });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let service = WxMpServiceImpl::new_arc_with_http_client_and_interceptors(
        config,
        client,
        vec![Arc::new(|req| {
            let query = req.url().query().unwrap().parse().unwrap();
            req.headers_mut().insert("x-signed-query", query);
            Ok(())
        })],
    );
    let err = service
        .get(&url, "access_token=duplicate")
        .await
        .unwrap_err();
    assert_eq!(err.error_code(), Some(-99));
    assert_eq!(
        service.get(&url, "scene=a%2Bb&n=2").await.unwrap(),
        r#"{"errcode":0}"#
    );
    server.await.unwrap();
}
