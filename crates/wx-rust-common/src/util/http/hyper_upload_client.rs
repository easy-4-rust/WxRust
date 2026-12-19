use super::UploadHeaderNames;
use crate::error::WxErrorException;
use hyper::{Request, Response, body::Incoming};
use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::{
    Client,
    connect::{HttpConnector, proxy::Tunnel},
};
use hyper_util::client::proxy::matcher::{Intercept, Matcher};
use hyper_util::rt::{TokioExecutor, TokioTimer};
use rustls_platform_verifier::BuilderVerifierExt;
use std::sync::Arc;
use tower_service::Service;

/// 小程序默认上传专用的 HTTP/1.1 连接池。对应 Java: DefaultHttpComponentsClientBuilder。
pub(super) struct HyperUploadClient {
    pool: Client<HttpsConnector<HttpConnector>, reqwest::Body>,
    connector: HttpsConnector<HttpConnector>,
    tls: Arc<rustls::ClientConfig>,
    proxies: Matcher,
    header_names: Arc<UploadHeaderNames>,
    fallback: reqwest::header::HeaderMap<String>,
}

impl HyperUploadClient {
    pub(super) fn new(header_names: Arc<UploadHeaderNames>) -> Result<Self, &'static str> {
        let fallback = UploadHeaderNames::environment()?;
        // 与 Reqwest 的 rustls 后端使用同一证书验证策略和进程加密提供方。
        let provider = rustls::crypto::CryptoProvider::get_default()
            .cloned()
            .unwrap_or_else(|| Arc::new(rustls::crypto::aws_lc_rs::default_provider()));
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .and_then(|b| b.with_platform_verifier())
            .map_err(|_| "multipart TLS initialization failed")?
            .with_no_client_auth();
        let tls = Arc::new(tls);
        let mut http = HttpConnector::new();
        http.enforce_http(false);
        http.set_nodelay(true);
        let connector = HttpsConnector::from((http, tls.clone()));
        let pool = Self::pool(&connector);
        Ok(Self {
            pool,
            connector,
            tls,
            proxies: Matcher::from_system(),
            header_names,
            fallback,
        })
    }

    fn pool<C: hyper_util::client::legacy::connect::Connect + Clone>(
        connector: &C,
    ) -> Client<C, reqwest::Body> {
        Client::builder(TokioExecutor::new())
            .pool_timer(TokioTimer::new())
            .http1_title_case_headers(true)
            .build(connector.clone())
    }

    pub(super) async fn send(
        &self,
        mut request: reqwest::Request,
        spellings: &reqwest::header::HeaderMap<String>,
    ) -> Result<reqwest::Response, WxErrorException> {
        // URL 片段仅供客户端使用。沿用已校验的头和流式 Body，绕开 Reqwest 的默认头合并。
        request.url_mut().set_fragment(None);
        let mut request: Request<reqwest::Body> = request.try_into()?;
        self.header_names
            .apply(&mut request, spellings, &self.fallback)
            .await?;
        let response = match self.proxies.intercept(request.uri()) {
            Some(proxy) => self.via_proxy(request, proxy).await?,
            None => self
                .pool
                .request(request)
                .await
                .map_err(|_| WxErrorException::Http("multipart transport failed".into()))?,
        };
        Ok(response.map(reqwest::Body::wrap).into())
    }

    async fn via_proxy(
        &self,
        mut request: Request<reqwest::Body>,
        proxy: Intercept,
    ) -> Result<Response<Incoming>, WxErrorException> {
        let failed = || WxErrorException::Http("multipart proxy request failed".into());
        // TLS 目标先 CONNECT，再校验目标证书。代理凭据只发送给代理。
        if request.uri().scheme_str() == Some("https") {
            let mut tunnel = Tunnel::new(proxy.uri().clone(), self.connector.clone());
            if let Some(auth) = proxy.basic_auth() {
                tunnel = tunnel.with_auth(auth.clone());
            }
            let connector = HttpsConnector::from((tunnel, self.tls.clone()));
            return Self::pool(&connector)
                .request(request)
                .await
                .map_err(|_| failed());
        }

        // 普通 HTTP 代理需要绝对形式的请求目标。
        if let Some(auth) = proxy.basic_auth() {
            request
                .headers_mut()
                .entry(reqwest::header::PROXY_AUTHORIZATION)
                .or_insert(auth.clone());
        }
        let io = self
            .connector
            .clone()
            .call(proxy.uri().clone())
            .await
            .map_err(|_| failed())?;
        let (mut sender, connection) = hyper::client::conn::http1::Builder::new()
            .title_case_headers(true)
            .handshake(io)
            .await
            .map_err(|_| failed())?;
        tokio::spawn(connection);
        sender.send_request(request).await.map_err(|_| failed())
    }
}

#[cfg(test)]
mod tests {
    use super::{HyperUploadClient, Matcher};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    #[tokio::test]
    async fn proxy_uses_absolute_uri_or_connect_without_implicit_accept() {
        for secure in [false, true] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let mut client = HyperUploadClient::new(std::sync::Arc::new(
                super::UploadHeaderNames::new(vec!["X-API-Id".into()]).unwrap(),
            ))
            .unwrap();
            let proxy = format!("http://{}", listener.local_addr().unwrap());
            client.proxies = Matcher::builder().all(proxy.as_str()).build();
            let url = if secure {
                "https://upload.invalid/file"
            } else {
                "http://upload.invalid/file"
            };
            let request = reqwest::Client::new()
                .post(url)
                .header("host", "upload.invalid")
                .header("x-api-id", "proxy-test")
                .body("sample")
                .build()
                .unwrap();
            let server = async {
                let mut stream = BufReader::new(listener.accept().await.unwrap().0);
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    assert_ne!(stream.read_line(&mut head).await.unwrap(), 0);
                }
                assert!(!head.to_ascii_lowercase().contains("\r\naccept:"));
                if secure {
                    assert!(head.starts_with("CONNECT upload.invalid:443 HTTP/1.1"));
                    stream
                        .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                        .await
                        .unwrap();
                } else {
                    assert!(head.contains("\r\nX-API-Id: proxy-test\r\n"));
                    assert!(head.starts_with("POST http://upload.invalid/file HTTP/1.1"));
                    stream
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                        .await
                        .unwrap();
                }
            };
            let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
                let names = Default::default();
                tokio::join!(client.send(request, &names), server)
            })
            .await
            .unwrap();
            if secure {
                assert!(result.is_err());
            } else {
                assert_eq!(result.unwrap().text().await.unwrap(), "{}");
            }
        }
    }
}
