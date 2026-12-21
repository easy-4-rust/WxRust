//! 对应 Java HttpRequest#setHeader / addHeader 的字符串头名写入。
use super::captured_value::CapturedValue;
use crate::error::WxErrorException;
use crate::http::HttpRequestInterceptor;
use http::header::{HeaderMap, HeaderName, HeaderValue};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Weak;

/// 请求内的存储身份索引。只保留键、原名和存活标识的弱引用，不持有头值。Rust 专用。
type Records = HashMap<(usize, usize), (HeaderName, String, Weak<()>)>;
const MAX_RECORDS: usize = 32768;

/// 记录已观察到创建的实际键。值被原生覆盖不改变此前核验过的键身份。
#[derive(Default)]
struct CaptureState {
    keys: HashMap<usize, HeaderName>,
    values: Records,
}

tokio::task_local! {
    // 仅在同步拦截器链运行期间存在，离开作用域（包括出错）即恢复外层状态。
    static SPELLINGS: (usize, RefCell<CaptureState>);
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
    let active = owns(headers);
    let value = if active {
        value
    } else {
        super::upload_template_value::bind(headers, &key, name, value)
    };
    let apply = |headers: &mut HeaderMap, value| {
        let result = if append {
            headers.try_append(key.clone(), value).map(|_| ())
        } else {
            headers.try_insert(key.clone(), value).map(|_| ())
        };
        (result.is_ok(), result.map_err(invalid))
    };
    if active {
        write_known(headers, &key, name, value, apply)
    } else {
        apply(headers, value).1
    }
}

pub(super) fn owns(headers: &HeaderMap) -> bool {
    SPELLINGS
        .try_with(|(current, _)| *current == std::ptr::from_ref(headers).addr())
        .unwrap_or(false)
}

fn identity(bytes: &[u8]) -> (usize, usize) {
    (bytes.as_ptr().addr(), bytes.len())
}

/// 对当前上传执行一次已知来源的原生写入。成功后关联实际存活的键和完整值存储。
pub(super) fn write_known<R>(
    headers: &mut HeaderMap,
    key: &HeaderName,
    name: &str,
    value: HeaderValue,
    apply: impl FnOnce(&mut HeaderMap, HeaderValue) -> (bool, R),
) -> R {
    // 标准头共享静态名称。不能依据其他键的值或相同文本认领预先存在的键。
    if HeaderName::from_bytes(name.as_bytes())
        .is_ok_and(|other| std::ptr::eq(other.as_str(), key.as_str()))
    {
        return apply(headers, untracked(value)).1;
    }
    let Some((marked, weak)) = CapturedValue::mark(&value) else {
        return apply(headers, untracked(value)).1;
    };
    let id = identity(marked.as_bytes());
    let existing = headers.contains_key(key);
    let (ok, result) = apply(headers, marked);
    if ok {
        // 覆盖已占用条目时 http 可能沿用第一次的键；按头表中的实际键验证。
        let stored = headers
            .try_entry(key)
            .ok()
            .map(|e| e.key().clone())
            .or_else(|| headers.keys().find(|k| *k == key).cloned());
        if let Some(stored) = stored {
            let trusted = SPELLINGS.with(|(_, state)| {
                let keys = &mut state.borrow_mut().keys;
                let address = stored.as_str().as_ptr().addr();
                if !existing && keys.len() < MAX_RECORDS {
                    keys.insert(address, stored.clone());
                }
                keys.get(&address)
                    .is_some_and(|known| std::ptr::eq(known.as_str(), stored.as_str()))
            });
            if trusted {
                remember(id, stored, name.to_owned(), weak);
            }
        }
    }
    result
}

fn remember(id: (usize, usize), key: HeaderName, name: String, weak: Weak<()>) {
    SPELLINGS.with(|(_, state)| {
        let records = &mut state.borrow_mut().values;
        // 清理已释放的存储，暂时移出当前头表的克隆仍有机会被恢复。
        if records.len() >= 32 && records.len() == records.capacity() {
            records.retain(|_, (_, _, life)| life.strong_count() > 0);
        }
        if records.len() < MAX_RECORDS {
            records.insert(id, (key, name, weak));
        }
    });
}

/// 写入无来源的键时，避免值的克隆继续携带同一请求中旧的拼写标识。
pub(super) fn untracked(value: HeaderValue) -> HeaderValue {
    if SPELLINGS.with(|(_, state)| {
        state
            .borrow()
            .values
            .contains_key(&identity(value.as_bytes()))
    }) && let Ok(mut detached) = HeaderValue::from_bytes(value.as_bytes())
    {
        detached.set_sensitive(value.is_sensitive());
        return detached;
    }
    value
}

/// 已观察的 retain 只允许编辑值。保留谓词执行前的键名，不跨用户回调持有借用。
pub(super) fn retain_value(
    key: &HeaderName,
    value: &mut HeaderValue,
    keep: &mut dyn FnMut(&HeaderName, &mut HeaderValue) -> bool,
) -> bool {
    let id = identity(value.as_bytes());
    let previous = SPELLINGS.with(|(_, state)| {
        state
            .borrow()
            .values
            .get(&id)
            .filter(|(stored, _, life)| {
                life.strong_count() > 0 && std::ptr::eq(stored.as_str(), key.as_str())
            })
            .map(|(_, name, life)| (name.clone(), life.clone()))
    });
    let retained = keep(key, value);
    // 未知位置可能被替换为先前移除项的克隆，不能把旧标识转给新位置。
    if retained && previous.is_none() && identity(value.as_bytes()) != id {
        *value = untracked(value.clone());
    }
    if retained
        && let Some((name, life)) = previous
        && (life.strong_count() == 0 || identity(value.as_bytes()) != id)
        && let Some((marked, weak)) = CapturedValue::mark(value)
    {
        remember(identity(marked.as_bytes()), key.clone(), name, weak);
        *value = marked;
    }
    retained
}

/// 原生代码可能重复使用同一值，筛选前先排除无法定位的重复身份。
pub(super) fn before_retain(headers: &HeaderMap) {
    SPELLINGS.with(|(_, state)| discard_duplicates(headers, &mut state.borrow_mut().values));
}

fn discard_duplicates(headers: &HeaderMap, records: &mut Records) {
    // 同一存储被多次追加时无法判断哪个位置仍对应原写入，整组重复身份回退。
    let mut seen = HashSet::new();
    for (key, value) in headers.iter() {
        let id = identity(value.as_bytes());
        if records
            .get(&id)
            .is_some_and(|(stored, _, _)| std::ptr::eq(stored.as_str(), key.as_str()))
            && !seen.insert(id)
        {
            records.remove(&id);
        }
    }
}

fn surviving_names(
    headers: &HeaderMap,
    mut records: Records,
) -> Result<HeaderMap<String>, WxErrorException> {
    let mut names = HeaderMap::default();
    if records.is_empty() {
        return Ok(names);
    }
    discard_duplicates(headers, &mut records);
    let invalid = |_| WxErrorException::Http("too many upload headers".into());
    for key in headers.keys() {
        let mut missing = 0;
        for value in headers.get_all(key) {
            let id = identity(value.as_bytes());
            let spelling = records
                .get(&id)
                .filter(|(stored, _, life)| {
                    life.strong_count() > 0 && std::ptr::eq(stored.as_str(), key.as_str())
                })
                .map(|(_, name, _)| name.clone());
            let Some(name) = spelling else {
                missing += 1;
                continue;
            };
            records.remove(&id);
            // 只补齐已知位置之前的空位。整组未知时保留原有配置及模板回退。
            for _ in 0..missing {
                names.try_append(key, title_case(key)).map_err(invalid)?;
            }
            missing = 0;
            names.try_append(key, name).map_err(invalid)?;
        }
    }
    Ok(names)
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
            RefCell::new(CaptureState::default()),
        ),
        || {
            for interceptor in interceptors {
                interceptor(request)?;
            }
            surviving_names(
                request.headers(),
                SPELLINGS.with(|(_, state)| state.take().values),
            )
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
