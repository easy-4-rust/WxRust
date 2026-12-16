//! 仅连接本地比较器。输入为监听端口、用例名、表单参数和 Java 生成的 UUID。
use hmac::{Hmac, KeyInit, Mac};
use reqwest::Client;
use serde_json::Value;
use sha2::Sha256;
use std::sync::Arc;
use wx_rust_common::bean::{CommonUploadData, CommonUploadParam};
use wx_rust_common::config::WxConfigStorage;
use wx_rust_common::enums::WxType;
use wx_rust_common::http::HttpRequestInterceptor;
use wx_rust_common::util::http::MediaUploadRequestExecutor;
use wx_rust_miniapp::{
    api::{WxMaService, r#impl::WxMaServiceImpl},
    config::r#impl::WxMaDefaultConfig,
};
use wx_rust_mp::{
    api::{WxMpService, r#impl::WxMpServiceImpl},
    config::r#impl::WxMpDefaultConfig,
};

// 统一两端的回环请求头约定，长度、类型和签名均来自当前 Rust 请求。
fn profile() -> HttpRequestInterceptor {
    Arc::new(|request| {
        let host = request.url().authority().parse().unwrap();
        let headers = request.headers_mut();
        let length = headers.remove("content-length");
        let content_type = headers.remove("content-type");
        let signature = headers.remove("x-signature");
        headers.insert("accept-encoding", "gzip".parse().unwrap());
        headers.insert("accept", "*/*".parse().unwrap());
        if let Some(value) = signature {
            headers.insert("x-signature", value);
        }
        headers.insert("host", host);
        if let Some(value) = length {
            headers.insert("content-length", value);
        }
        if let Some(value) = content_type {
            headers.insert("content-type", value);
        }
        headers.insert("connection", "keep-alive".parse().unwrap());
        headers.insert("user-agent", "WxCompat/1".parse().unwrap());
        Ok(())
    })
}

fn sign() -> HttpRequestInterceptor {
    Arc::new(|request| {
        let mut mac = Hmac::<Sha256>::new_from_slice(b"fixture-key").unwrap();
        mac.update(request.url().path().as_bytes());
        if let Some(query) = request.url().query() {
            mac.update(b"?");
            mac.update(query.as_bytes());
        }
        let value = hex::encode(mac.finalize().into_bytes());
        request
            .headers_mut()
            .insert("x-signature", value.parse().unwrap());
        Ok(())
    })
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let port: u16 = args[1].parse()?;
    let base = format!("http://127.0.0.1:{port}");
    let client = Client::builder()
        .no_proxy()
        .http1_title_case_headers()
        .gzip(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(8))
        .build()?;
    let result = match args[2].as_str() {
        "mp" => {
            let config = Arc::new(WxMpDefaultConfig::new("app", "fixture"));
            config.update_access_token("TOKEN", 7200);
            WxMpServiceImpl::new_arc_with_http_client_and_interceptors(
                config,
                client,
                vec![sign(), profile()],
            )
            .get(&format!("{base}/mp"), "scene=wire")
            .await?
        }
        "miniapp" => {
            let config = Arc::new(WxMaDefaultConfig::new("app", "fixture"));
            config.update_access_token("TOKEN", 7200);
            WxMaServiceImpl::new_arc_with_http_client_and_interceptors(
                config,
                client,
                vec![sign(), profile()],
            )
            .get(&format!("{base}/miniapp"), "scene=wire")
            .await?
        }
        "media" | "common" => {
            let input: Value = serde_json::from_reader(std::io::stdin())?;
            let file = CommonUploadData::new(
                Some(input["file_name"].as_str().unwrap().into()),
                hex::decode(input["file_bytes_hex"].as_str().unwrap())?,
            );
            let data = CommonUploadParam::with_form_fields(
                "media",
                file,
                serde_json::from_value(input["form_fields"].clone())?,
            );
            let query = if args[2] == "media" {
                "type=image"
            } else {
                "probe=multipart"
            };
            let url = format!("{base}/cgi-bin/media/upload?{query}&access_token=TOKEN");
            MediaUploadRequestExecutor::new_with_interceptors(client, vec![profile()])
                .upload_with_apache_boundary(&url, data.into(), WxType::MiniApp, args[3].parse()?)
                .await?
        }
        _ => return Err("unexpected case".into()),
    };
    println!("{result}");
    Ok(())
}
