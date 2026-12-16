//! Common 传输层线级回归，覆盖签名顺序、临时响应和压缩流的字节保真。
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use wx_rust_common::http::{ReqwestTransport, TransportBody, TransportMethod, TransportRequest};

#[tokio::test]
async fn signed_request_uses_current_header_and_preserves_gzip_stream_after_early_hints() {
    // gzip.compress(b"wxrust", mtime=0)；签名期望由 Python hmac 独立生成。
    let payload = hex::decode("1f8b080000000000020a2baf282a2d2e0100686a31ae06000000").unwrap();
    let expected = payload.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        for (path, signature) in [
            (
                "/mp",
                "e1ba728dd8ec8f22be850f5c419675e70ba2d4ba4118e9145f442be48e04d466",
            ),
            (
                "/miniapp",
                "f839fa1fc50310a96b823a6efbb1b0ee932e3a57a3f95244dcb402230979488b",
            ),
        ] {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut lines = BufReader::new(&mut socket).lines();
            assert_eq!(
                lines.next_line().await.unwrap().unwrap(),
                format!("GET {path} HTTP/1.1")
            );
            let mut signatures = Vec::new();
            while let Some(line) = lines.next_line().await.unwrap() {
                if line.is_empty() {
                    break;
                }
                if let Some((key, value)) = line.split_once(':')
                    && key.eq_ignore_ascii_case("x-signature")
                {
                    signatures.push(value.trim().to_owned());
                }
            }
            assert_eq!(signatures, [signature]);
            socket.write_all(b"HTTP/1.1 103 Early Hints\r\n\r\nHTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n").await.unwrap();
            for piece in payload.chunks(7) {
                socket
                    .write_all(format!("{:x}\r\n", piece.len()).as_bytes())
                    .await
                    .unwrap();
                socket.write_all(piece).await.unwrap();
                socket.write_all(b"\r\n").await.unwrap();
            }
            socket.write_all(b"0\r\n\r\n").await.unwrap();
        }
    });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let transport = ReqwestTransport::new_with_interceptors(
        client,
        vec![
            Arc::new(|request| {
                request
                    .headers_mut()
                    .insert("x-version", "current".parse().unwrap());
                Ok(())
            }),
            Arc::new(|request| {
                let mut signer = Hmac::<Sha256>::new_from_slice(b"fixture").unwrap();
                signer.update(request.url().path().as_bytes());
                signer.update(request.headers()["x-version"].as_bytes());
                let signature = hex::encode(signer.finalize().into_bytes());
                request
                    .headers_mut()
                    .insert("x-signature", signature.parse().unwrap());
                Ok(())
            }),
        ],
    );
    for path in ["/mp", "/miniapp"] {
        let mut stream = transport
            .send_stream(TransportRequest {
                url: format!("http://{address}{path}"),
                method: TransportMethod::Get,
                headers: vec![
                    ("x-version".into(), "old".into()),
                    ("x-signature".into(), "stale".into()),
                ],
                body: TransportBody::None,
            })
            .await
            .unwrap();
        let mut bytes = Vec::new();
        while let Some(piece) = stream.next().await {
            bytes.extend_from_slice(&piece.unwrap());
        }
        assert_eq!(bytes, expected);
    }
    server.await.unwrap();
}
