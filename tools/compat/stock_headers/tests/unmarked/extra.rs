use reqwest::header::HeaderName;

pub(crate) fn another_key() -> HeaderName {
    HeaderName::from_bytes(b"x-Other-ID").unwrap()
}
