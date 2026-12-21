//! 复用已有函数属性，入口不声明上传模块。构造和写入使用 crates.io 原版类型。
use reqwest::header::{self, HeaderName, HeaderValue, InvalidHeaderName};
use std::sync::Arc;
use wx_rust_common::http::HttpRequestInterceptor;
#[path = "support/wire.rs"]
mod wire;
use wire::wire;

#[wx_rust_miniapp::preserve_upload_headers]
fn hook(opaque: HeaderName) -> HttpRequestInterceptor {
    fn keys() -> Result<Vec<HeaderName>, InvalidHeaderName> {
        let mut count = 0;
        let owned = HeaderName::try_from({
            count += 1;
            format!("{}-ID", "x-Convert")
        })?;
        assert_eq!(count, 1);
        let text = String::from("X-convert-iD");
        let typed: HeaderName = text.parse()?;
        assert_eq!(text, "X-convert-iD");
        let formatted: header::HeaderName = format!("x-{}-ID", "CONvert").parse()?;
        let array = <HeaderName as TryFrom<&[u8]>>::try_from(b"x-COnvert-Id")?;
        let via_module = header::HeaderName::try_from("X-CoNvert-id")?;
        let bytes = b"x-CONVERT-Id".to_vec();
        let inferred: reqwest::header::HeaderName = bytes.try_into().unwrap();
        let invalid: Result<HeaderName, InvalidHeaderName> = HeaderName::try_from("X Bad");
        assert!(invalid.is_err());
        assert!(HeaderName::from_lowercase(b"x-UPPER").is_err());
        Ok(vec![
            owned,
            HeaderName::try_from("X-CONVERT-id")?,
            HeaderName::try_from(&format!("{}-ID", "X-CoNvErT"))?,
            HeaderName::try_from(b"x-Convert-id".as_slice())?,
            HeaderName::try_from(b"x-cOnvert-ID".to_vec())?,
            typed,
            formatted,
            array,
            via_module,
            inferred,
            <HeaderName as TryFrom<&str>>::try_from("X-conVert-ID")?,
            HeaderName::from_lowercase(b"x-lower-id")?,
        ])
    }

    let keys = std::thread::spawn(keys).join().unwrap().unwrap();
    let identity: Result<HeaderName, std::convert::Infallible> = HeaderName::try_from(opaque);
    let identity = identity.unwrap();
    Arc::new(move |request: &mut reqwest::Request| {
        let headers = request.headers_mut();
        for key in &keys {
            headers.append(key.clone(), HeaderValue::from_static("same"));
        }
        headers.append(&identity, HeaderValue::from_static("opaque"));
        Ok(())
    })
}

#[tokio::test]
async fn capture_precedes_owned_and_borrowed_conversions() {
    let unknown = HeaderName::from_bytes(b"X-UNSEEN-id").unwrap();
    let lines = wire(vec![hook(unknown)]).await;
    assert_eq!(
        lines,
        [
            "x-Convert-ID: same",
            "X-CONVERT-id: same",
            "X-CoNvErT-ID: same",
            "x-Convert-id: same",
            "x-cOnvert-ID: same",
            "X-convert-iD: same",
            "x-CONvert-ID: same",
            "x-COnvert-Id: same",
            "X-CoNvert-id: same",
            "x-CONVERT-Id: same",
            "X-conVert-ID: same",
            "x-lower-id: same",
            "X-Unseen-Id: opaque",
        ]
    );
}

/// 模拟下游自定义输入，不能调用它额外提供的字节转换。
struct External(String);

impl AsRef<[u8]> for External {
    fn as_ref(&self) -> &[u8] {
        panic!("unexpected AsRef")
    }
}

impl TryFrom<External> for HeaderName {
    type Error = &'static str;

    fn try_from(value: External) -> Result<Self, Self::Error> {
        HeaderName::from_bytes(value.0.as_bytes()).map_err(|_| "original")
    }
}

impl External {
    fn parse(self) -> Result<HeaderName, &'static str> {
        self.try_into()
    }
}

#[wx_rust_miniapp::preserve_upload_headers]
#[test]
fn custom_conversion_keeps_its_own_error() {
    let external = External("X-External".into());
    let key: HeaderName = external.parse().unwrap();
    assert_eq!(key, "x-external");
    let result = HeaderName::try_from(External("bad key".into()));
    assert_eq!(result.unwrap_err(), "original");
}
