use reqwest::header::HeaderName;

/// 根据传入拼写构造两个同名键，返回原版 Reqwest 头名。
pub(crate) fn keys(raw: &str) -> [HeaderName; 2] {
    [
        HeaderName::from_bytes(raw.as_bytes()).unwrap(),
        "X-AUTO-id".parse::<HeaderName>().unwrap(),
    ]
}
