//! 对应 Java HttpRequest#setHeader / addHeader 的字符串头名写入。
use crate::error::WxErrorException;
use crate::http::HttpRequestInterceptor;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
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
    let owner = std::ptr::from_ref(request).addr();
    let headers = request.headers_mut();
    let invalid = |_| WxErrorException::Http("too many upload headers".into());
    if append {
        headers.try_append(key.clone(), value).map_err(invalid)?;
    } else {
        headers.try_insert(key.clone(), value).map_err(invalid)?;
    }
    // 普通 Reqwest 请求不在收集作用域内，只执行上面的标准写入。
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

pub(super) fn capture(
    request: &mut reqwest::Request,
    interceptors: &[HttpRequestInterceptor],
) -> Result<HeaderMap<String>, WxErrorException> {
    SPELLINGS.sync_scope(
        (
            std::ptr::from_ref(request).addr(),
            RefCell::new(HeaderMap::default()),
        ),
        || {
            for interceptor in interceptors {
                interceptor(request)?;
            }
            Ok(SPELLINGS.with(|(_, state)| state.take()))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::{UploadRequestExt, capture};
    use reqwest::header::HeaderValue;
    use std::sync::Arc;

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
