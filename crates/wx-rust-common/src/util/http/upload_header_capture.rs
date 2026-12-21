//! 函数属性展开时使用的原生头表操作。仅在当前自建上传的同步回调内记录。
use super::upload_header_origins;
use super::upload_request_ext::{before_retain, owns, retain_value, untracked, write_known};
use http::header::{HeaderMap, HeaderName, HeaderValue, InvalidHeaderName};

/// 对应 Java: BasicHeader#getName。区分字符串原名和已归一化的键。
#[doc(hidden)]
pub trait UploadHeaderKey {
    /// 返回实际键与校验过的可选拼写，外部已归一化的键沿用原有回退。
    fn original(&self, raw: Option<&[u8]>) -> Option<(HeaderName, Option<String>)>;
}

impl UploadHeaderKey for &'static str {
    fn original(&self, _: Option<&[u8]>) -> Option<(HeaderName, Option<String>)> {
        Some((
            HeaderName::from_bytes(self.as_bytes()).ok()?,
            Some((*self).to_owned()),
        ))
    }
}

impl UploadHeaderKey for HeaderName {
    fn original(&self, raw: Option<&[u8]>) -> Option<(HeaderName, Option<String>)> {
        let name = raw
            .filter(|bytes| bytes.eq_ignore_ascii_case(self.as_str().as_bytes()))
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .map(str::to_owned)
            .or_else(|| upload_header_origins::lookup(self));
        Some((self.clone(), name))
    }
}

impl UploadHeaderKey for &HeaderName {
    fn original(&self, raw: Option<&[u8]>) -> Option<(HeaderName, Option<String>)> {
        (*self).original(raw)
    }
}

/// 对应 Java: org.apache.hc.core5.http.HttpRequest 的逐值头名捕获。
#[doc(hidden)]
pub struct UploadHeaderCapture;

impl UploadHeaderCapture {
    /// 使用原始字节调用原生解析器一次，成功后关联拼写，失败时原样返回错误。
    pub fn parse_bytes(
        raw: &[u8],
        parse: fn(&[u8]) -> Result<HeaderName, InvalidHeaderName>,
    ) -> Result<HeaderName, InvalidHeaderName> {
        parse(raw).map(|key| upload_header_origins::remember(raw, key))
    }

    /// 传递原始字符串并保留原生解析接口的返回类型。
    pub fn parse_text(
        raw: &str,
        parse: fn(&str) -> Result<HeaderName, InvalidHeaderName>,
    ) -> Result<HeaderName, InvalidHeaderName> {
        parse(raw).map(|key| upload_header_origins::remember(raw.as_bytes(), key))
    }

    /// 将转换前提取的原名与原生成功结果关联。保留自定义转换和恒等转换的错误类型。
    pub fn converted<E>(
        raw: Option<Vec<u8>>,
        result: Result<HeaderName, E>,
    ) -> Result<HeaderName, E> {
        match raw {
            Some(bytes) => result.map(|key| upload_header_origins::remember(&bytes, key)),
            None => result,
        }
    }

    /// 执行原生写入并原样返回结果。只有写入成功且原名验证通过时才更新记录。
    pub fn write<K: UploadHeaderKey + http::header::IntoHeaderName, R>(
        headers: &mut HeaderMap,
        input: (K, Option<&[u8]>),
        value: HeaderValue,
        _append: bool,
        apply: impl FnOnce(&mut HeaderMap, K, HeaderValue) -> (bool, R),
    ) -> R {
        let (key, raw) = input;
        if !owns(headers) {
            return apply(headers, key, value).1;
        }
        if let Some((normalized, Some(name))) = key.original(raw) {
            write_known(headers, &normalized, &name, value, |map, value| {
                apply(map, key, value)
            })
        } else {
            apply(headers, key, untracked(value)).1
        }
    }

    /// 执行原生筛选一次。收集结束后按实际存活的键值匹配，无需按旧位置推断。
    pub fn retain(
        headers: &mut HeaderMap,
        mut keep: impl FnMut(&HeaderName, &mut HeaderValue) -> bool,
        apply: impl FnOnce(&mut HeaderMap, &mut dyn FnMut(&HeaderName, &mut HeaderValue) -> bool),
    ) {
        if owns(headers) {
            before_retain(headers);
            apply(headers, &mut |key, value| {
                retain_value(key, value, &mut keep)
            });
        } else {
            apply(headers, &mut keep);
        }
    }
}
