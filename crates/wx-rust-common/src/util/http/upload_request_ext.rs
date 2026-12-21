//! 对应 Java HttpRequest#setHeader / addHeader 的字符串头名写入。
use crate::error::WxErrorException;
use crate::http::HttpRequestInterceptor;
use http::header::{HeaderMap, HeaderName, HeaderValue};
use std::cell::RefCell;

tokio::task_local! {
    // 仅在同步拦截器链运行期间存在，离开作用域（包括出错）即恢复外层状态。
    static SPELLINGS: (usize, RefCell<HeaderMap<String>>);
}

/// 在写入请求头时保留字符串原名。对应 Java: org.apache.hc.core5.http.HttpRequest。
pub trait UploadRequestExt {
    /// 用 name 和 value 替换所有同名值。非法名称返回错误，不修改请求。
    fn set_upload_header(&mut self, name: &str, value: HeaderValue)
    -> Result<(), WxErrorException>;
    /// 按顺序追加 name 和 value。非法名称返回错误，不修改请求。
    fn append_upload_header(
        &mut self,
        name: &str,
        value: HeaderValue,
    ) -> Result<(), WxErrorException>;
}

impl UploadRequestExt for reqwest::Request {
    fn set_upload_header(
        &mut self,
        name: &str,
        value: HeaderValue,
    ) -> Result<(), WxErrorException> {
        write_header(self, name, value, false)
    }

    fn append_upload_header(
        &mut self,
        name: &str,
        value: HeaderValue,
    ) -> Result<(), WxErrorException> {
        write_header(self, name, value, true)
    }
}

fn write_header(
    request: &mut reqwest::Request,
    name: &str,
    value: HeaderValue,
    append: bool,
) -> Result<(), WxErrorException> {
    let key = HeaderName::from_bytes(name.as_bytes())
        .map_err(|_| WxErrorException::Http("invalid upload header name".into()))?;
    let headers = request.headers_mut();
    let invalid = |_| WxErrorException::Http("too many upload headers".into());
    // 当前上传已有逐值收集。仅为作用域外准备的请求模板保留可随克隆传递的来源。
    let value = if owns(headers) {
        value
    } else {
        super::upload_template_value::bind(headers, &key, name, value)
    };
    if append {
        headers.try_append(key.clone(), value).map_err(invalid)?;
    } else {
        headers.try_insert(key.clone(), value).map_err(invalid)?;
    }
    record(headers, key, name, append)
}

pub(super) fn owns(headers: &HeaderMap) -> bool {
    SPELLINGS
        .try_with(|(current, _)| *current == std::ptr::from_ref(headers).addr())
        .unwrap_or(false)
}

pub(super) fn with_names(headers: &HeaderMap, edit: impl FnOnce(&mut HeaderMap<String>)) {
    if owns(headers) {
        SPELLINGS.with(|(_, state)| edit(&mut state.borrow_mut()));
    }
}

pub(super) fn record(
    headers: &HeaderMap,
    key: HeaderName,
    name: &str,
    append: bool,
) -> Result<(), WxErrorException> {
    let invalid = |_| WxErrorException::Http("too many upload headers".into());
    let owner = std::ptr::from_ref(headers).addr();
    // 普通 Reqwest 请求不在收集作用域内，只执行标准写入。
    SPELLINGS
        .try_with(|(current, state)| {
            // 拦截器可能同时构建其他请求。地址只用于本次同步调用内比较，不保存或解引用。
            if *current != owner {
                return Ok(());
            }
            let mut names = state.borrow_mut();
            if append {
                let previous = headers.get_all(&key).iter().count() - 1;
                let recorded = names.get_all(&key).iter().count();
                if previous < recorded {
                    names.remove(&key);
                }
                // 与直接 HeaderMap 操作混用时，未知位置保留默认标题式拼写。
                let start = if previous < recorded { 0 } else { recorded };
                for _ in start..previous {
                    names
                        .try_append(key.clone(), title_case(&key))
                        .map_err(invalid)?;
                }
                names.try_append(key, name.to_owned()).map_err(invalid)?;
            } else {
                names.try_insert(key, name.to_owned()).map_err(invalid)?;
            }
            Ok(())
        })
        .unwrap_or(Ok(()))
}

fn title_case(key: &HeaderName) -> String {
    let mut upper = true;
    key.as_str()
        .chars()
        .map(|ch| {
            let output = if upper { ch.to_ascii_uppercase() } else { ch };
            upper = ch == '-';
            output
        })
        .collect()
}

// 独立下游未采用根工作区补丁时，继续使用扩展方法记录的拼写。
// 使用补丁时 Rust 优先调用 HeaderMap 的同名固有方法。
/// 标准 http 依赖缺少原名信息时的回退。对应 Java: HttpRequest#getHeaders。
#[doc(hidden)]
pub trait NativeCapture {
    /// 为当前头表开始收集；标准头表只能沿用扩展方法。
    fn wxrust_begin_capture(&mut self) {}
    /// 取回各个头值的原始拼写；标准头表返回空选项。
    fn wxrust_take_capture(
        &mut self,
    ) -> Option<std::collections::HashMap<HeaderName, Vec<String>>> {
        None
    }
}

impl NativeCapture for HeaderMap {}

pub(super) fn capture(
    request: &mut reqwest::Request,
    interceptors: &[HttpRequestInterceptor],
) -> Result<HeaderMap<String>, WxErrorException> {
    request.headers_mut().wxrust_begin_capture();
    let result = SPELLINGS.sync_scope(
        (
            std::ptr::from_ref(request.headers()).addr(),
            RefCell::new(HeaderMap::default()),
        ),
        || {
            for interceptor in interceptors {
                interceptor(request)?;
            }
            Ok::<_, WxErrorException>(SPELLINGS.with(|(_, state)| state.take()))
        },
    );
    // 即使拦截器失败，也要释放当前请求的收集状态。
    let native = request.headers_mut().wxrust_take_capture();
    let mut names = result?;
    if let Some(native) = native {
        for (key, values) in native {
            names.remove(&key);
            for value in values {
                names
                    .try_append(key.clone(), value)
                    .map_err(|_| WxErrorException::Http("too many upload headers".into()))?;
            }
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::{UploadRequestExt, capture};
    use reqwest::header::HeaderValue;
    use std::sync::Arc;

    #[test]
    fn native_entry_and_extend_keep_only_final_spellings() {
        use reqwest::header::{Entry, HeaderMap, HeaderName};
        let mut req = reqwest::Client::new()
            .post("http://localhost")
            .build()
            .unwrap();
        let names = capture(
            &mut req,
            &[Arc::new(|request| {
                let headers = request.headers_mut();
                let value = HeaderValue::from_static("v");
                headers.insert("X-Orig", value.clone());
                let mut extra = HeaderMap::new();
                let name = HeaderName::from_bytes(b"x-ORIG").unwrap();
                assert_eq!(name.as_str(), "x-orig");
                extra.insert(name, value.clone());
                headers.extend(extra);
                headers.entry("x-orig").or_insert(value.clone());
                if let Entry::Occupied(mut entry) = headers.try_entry("X-oRIG").unwrap() {
                    entry.append(value.clone());
                }
                headers.insert("X-Delete", value.clone());
                headers.remove("x-delete");
                headers.try_insert("X-Try-ID", value.clone()).unwrap();
                headers.try_append("x-TRY-id", value).unwrap();
                assert_eq!(headers.get_all("X-ORIG").iter().count(), 2);
                Ok(())
            })],
        )
        .unwrap();
        assert!(!names.contains_key("x-delete"));
        assert_eq!(
            names.get_all("x-orig").iter().collect::<Vec<_>>(),
            ["x-ORIG", "X-oRIG"]
        );
        assert_eq!(
            names.get_all("x-try-id").iter().collect::<Vec<_>>(),
            ["X-Try-ID", "x-TRY-id"]
        );
    }

    #[test]
    fn retain_preserves_surviving_header_spellings() {
        let mut req = reqwest::Client::new()
            .post("http://localhost")
            .build()
            .unwrap();
        let names = capture(
            &mut req,
            &[Arc::new(|request| {
                let headers = request.headers_mut();
                headers.insert("x-Abc", HeaderValue::from_static("drop"));
                headers.append("X-aBc", HeaderValue::from_static("one"));
                headers.append("X-AbC", HeaderValue::from_static("drop"));
                headers.append("X-ABC", HeaderValue::from_static("two"));
                headers.retain(|_, value| value != "drop");
                headers.append("x-abc", HeaderValue::from_static("three"));
                Ok(())
            })],
        )
        .unwrap();
        assert_eq!(
            names.get_all("x-abc").iter().collect::<Vec<_>>(),
            ["X-aBc", "X-ABC", "x-abc"]
        );
    }

    #[test]
    fn captures_only_current_request_and_restores_scope_on_error() {
        let client = reqwest::Client::new();
        let mut req = client.post("http://localhost").build().unwrap();
        let value = HeaderValue::from_static("v");
        let names = capture(
            &mut req,
            &[Arc::new(move |request| {
                request.set_upload_header("X-App-ID", HeaderValue::from_static("a"))?;
                let mut other = client.post("http://localhost").build().unwrap();
                other.set_upload_header("x-APP-id", HeaderValue::from_static("b"))?;
                assert!(
                    request
                        .set_upload_header("X\r\nBad", HeaderValue::from_static("bad"))
                        .is_err()
                );
                Ok(())
            })],
        )
        .unwrap();
        assert_eq!(names["x-app-id"], "X-App-ID");
        assert!(
            capture(
                &mut req,
                &[Arc::new(move |request| {
                    request.set_upload_header("X-Other", value.clone())?;
                    request.set_upload_header("", value.clone())
                })]
            )
            .is_err()
        );
        assert!(capture(&mut req, &[]).unwrap().is_empty());
    }
}
