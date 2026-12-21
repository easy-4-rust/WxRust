use reqwest::header::{HeaderMap, HeaderName, HeaderValue};

/// 将工厂提供的键依次写入原生头表，验证借用与克隆后逐值保留拼写。
pub(crate) fn apply(headers: &mut HeaderMap, keys: &[HeaderName; 2]) {
    headers.insert(&keys[0], HeaderValue::from_static("one"));
    headers.append(keys[1].clone(), HeaderValue::from_static("two"));
}
