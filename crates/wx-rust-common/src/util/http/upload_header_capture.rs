//! 函数属性展开时使用的原生头表操作。仅在当前自建上传的同步回调内记录。
use super::upload_header_origins;
use super::upload_request_ext::{owns, record, with_names};
use http::header::{HeaderMap, HeaderName, HeaderValue, InvalidHeaderName};
use std::collections::HashMap;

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

    /// 执行原生写入并原样返回结果。只有写入成功且原名验证通过时才更新记录。
    pub fn write<K: UploadHeaderKey + http::header::IntoHeaderName, R>(
        headers: &mut HeaderMap,
        input: (K, Option<&[u8]>),
        value: HeaderValue,
        append: bool,
        apply: impl FnOnce(&mut HeaderMap, K, HeaderValue) -> (bool, R),
    ) -> R {
        let (key, raw) = input;
        if !owns(headers) {
            return apply(headers, key, value).1;
        }
        let original = key.original(raw);
        let (ok, result) = apply(headers, key, value);
        if ok && let Some((normalized, spelling)) = original {
            // 未知来源的覆盖写入使旧记录失效，追加则保留已有值的位置。
            let reset = match spelling {
                Some(name) => record(headers, normalized.clone(), &name, append).is_err(),
                // remove/clear 可由未标注代码执行；追加后只有一个值表示旧记录已失效。
                None => !append || headers.get_all(&normalized).iter().nth(1).is_none(),
            };
            if reset {
                with_names(headers, |names| {
                    names.remove(normalized);
                });
            }
        }
        result
    }

    /// 让调用方的原生 retain 执行一次谓词。只记录位置，不复制或比较头值。
    pub fn retain(
        headers: &mut HeaderMap,
        mut keep: impl FnMut(&HeaderName, &mut HeaderValue) -> bool,
        apply: impl FnOnce(&mut HeaderMap, &mut dyn FnMut(&HeaderName, &mut HeaderValue) -> bool),
    ) {
        if !owns(headers) {
            return apply(headers, &mut keep);
        }
        // 用户谓词可能嵌套调用其他拦截器，执行期间不借用任务局部的记录表。
        let mut decisions = HashMap::<HeaderName, Vec<bool>>::new();
        apply(headers, &mut |key, value| {
            let retained = keep(key, value);
            decisions.entry(key.clone()).or_default().push(retained);
            retained
        });
        with_names(headers, |names| {
            for (key, mask) in decisions {
                if mask.iter().all(|keep| *keep) || !names.contains_key(&key) {
                    continue;
                }
                let surviving: Vec<_> = names
                    .get_all(&key)
                    .iter()
                    .zip(mask)
                    .filter(|(_, keep)| *keep)
                    .map(|(name, _)| name.clone())
                    .collect();
                names.remove(&key);
                for name in surviving {
                    names.append(key.clone(), name);
                }
            }
        });
    }
}
