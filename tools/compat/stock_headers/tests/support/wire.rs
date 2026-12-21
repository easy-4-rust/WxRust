//! 独立下游测试只比较本地回环服务收到的自定义请求头。
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use wx_rust_common::bean::{CommonUploadData, CommonUploadParam};
use wx_rust_common::http::HttpRequestInterceptor;
use wx_rust_miniapp::api::WxMaService;
use wx_rust_miniapp::api::r#impl::WxMaServiceImpl;
use wx_rust_miniapp::config::r#impl::WxMaDefaultConfig;

/// 执行一次默认上传，按报文顺序返回所有 X- 头行。
pub(super) async fn wire(hooks: Vec<HttpRequestInterceptor>) -> Vec<String> {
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
