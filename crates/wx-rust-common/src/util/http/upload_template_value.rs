//! 模板只在 SDK 接收过真实名称时保留来源。索引不保存头值，也不解析地址。
use bytes::Bytes;
use http::header::{HeaderMap, HeaderName, HeaderValue};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

const MAX_ENTRIES: usize = 1024;
const MAX_NAME_LEN: usize = 256;
/// 以存活分配的地址关联原生键与拼写。Rust 专用，不拥有值或请求。
type Origins = HashMap<(usize, usize), (HeaderName, String)>;

fn allocation(bytes: &[u8]) -> (usize, usize) {
    (bytes.as_ptr().addr(), bytes.len())
}

static ORIGINS: OnceLock<Mutex<Origins>> = OnceLock::new();

/// 模板头值的实际字节存储，最后一个克隆释放时注销拼写。对应 Java: BasicHeader。
struct UploadTemplateValue(Vec<u8>);

impl AsRef<[u8]> for UploadTemplateValue {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for UploadTemplateValue {
    fn drop(&mut self) {
        // 字节分配仍存活，删除索引后地址才可能分配给下一个值。
        if let Some(index) = ORIGINS.get()
            && let Ok(mut origins) = index.lock()
        {
            origins.remove(&allocation(&self.0));
        }
    }
}

/// 返回是否曾登记过模板，普通上传免去逐键查找。
pub(super) fn initialized() -> bool {
    ORIGINS.get().is_some()
}

/// 将已校验的原名关联到模板实际保存的键和值，无法确认身份时原样返回。
pub(super) fn bind(
    headers: &HeaderMap,
    key: &HeaderName,
    name: &str,
    value: HeaderValue,
) -> HeaderValue {
    bind_with_limit(headers, key, name, value, MAX_ENTRIES)
}

fn bind_with_limit(
    headers: &HeaderMap,
    key: &HeaderName,
    name: &str,
    value: HeaderValue,
    limit: usize,
) -> HeaderValue {
    if name.len() > MAX_NAME_LEN || value.as_bytes().is_empty() {
        return value;
    }
    // 同名覆盖时原生头表可能保留第一个键。标准头共享静态存储，不能验证来源。
    let existing = headers.contains_key(key);
    let stored = if existing {
        headers.keys().find(|k| *k == key).unwrap_or(key)
    } else {
        key
    };
    let Ok(other) = HeaderName::from_bytes(name.as_bytes()) else {
        return value;
    };
    if other != *stored
        || std::ptr::eq(other.as_str(), stored.as_str())
        || !std::ptr::eq(stored.clone().as_str(), stored.as_str())
    {
        return value;
    }

    // 为每次写入提供独立的存储，避免相同静态值或同一值的多个克隆互相串用。
    let owner = UploadTemplateValue(value.as_bytes().to_vec());
    let id = allocation(&owner.0);
    {
        let Ok(mut index) = ORIGINS.get_or_init(Mutex::default).lock() else {
            return value;
        };
        // 外部静态键可能跨请求共用同一字符串。只延续模板自己创建并仍可核验的键。
        let trusted = !existing
            || headers.get_all(stored).iter().any(|previous| {
                index
                    .get(&allocation(previous.as_bytes()))
                    .is_some_and(|(known, _)| std::ptr::eq(known.as_str(), stored.as_str()))
            });
        if trusted && index.len() < limit {
            index.insert(id, (stored.clone(), name.to_owned()));
        }
        // 达到上限时也使用新的存储，避免传入值本身为旧模板的克隆而复用过期拼写。
    }
    let Ok(mut bound) = HeaderValue::from_maybe_shared(Bytes::from_owner(owner)) else {
        return value;
    };
    bound.set_sensitive(value.is_sensitive());
    bound
}

/// 按最终顺序将可验证的同名拼写追加到输出，任一身份不匹配则整组回退。
pub(super) fn extend(names: &mut Vec<String>, headers: &HeaderMap, key: &HeaderName) {
    let Some(index) = ORIGINS.get() else { return };
    let Ok(index) = index.lock() else { return };
    let start = names.len();
    for value in headers.get_all(key) {
        let id = allocation(value.as_bytes());
        if let Some((stored, name)) = index.get(&id)
            && std::ptr::eq(stored.as_str(), key.as_str())
            && name.eq_ignore_ascii_case(key.as_str())
        {
            names.push(name.clone());
        } else {
            names.truncate(start);
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_NAME_LEN, ORIGINS, bind, extend};
    use http::header::{HeaderMap, HeaderName, HeaderValue};

    #[test]
    fn registration_lives_only_as_long_as_the_last_value_clone() {
        let raw = "x-Lifetime-ID";
        let key = HeaderName::from_bytes(raw.as_bytes()).unwrap();
        let mut headers = HeaderMap::new();
        let value = bind(&headers, &key, raw, HeaderValue::from_static("value"));
        let id = super::allocation(value.as_bytes());
        headers.insert(&key, value.clone());
        drop(value);
        let mut names = Vec::new();
        extend(&mut names, &headers, &key);
        assert_eq!(names, [raw]);
        drop(headers);
        let index = ORIGINS.get().unwrap().lock().unwrap();
        assert!(
            !index
                .get(&id)
                .is_some_and(|(stored, _)| std::ptr::eq(stored.as_str(), key.as_str()))
        );
    }

    #[test]
    fn shared_static_key_is_not_proof_of_origin() {
        let name = "x-static-id";
        let old = HeaderName::from_static(name);
        let mut template = HeaderMap::new();
        template.insert(old, HeaderValue::from_static("old"));
        let key = HeaderName::from_bytes(name.as_bytes()).unwrap();
        let value = bind(
            &template,
            &key,
            "x-Static-ID",
            HeaderValue::from_static("new"),
        );
        let other = HeaderName::from_static(name);
        let mut headers = HeaderMap::new();
        headers.insert(&other, value);
        let mut names = Vec::new();
        extend(&mut names, &headers, &other);
        assert!(names.is_empty());
    }

    #[test]
    fn full_index_does_not_reuse_the_previous_name() {
        let key = HeaderName::from_bytes(b"x-Cap-ID").unwrap();
        let mut headers = HeaderMap::new();
        let mut value = HeaderValue::from_static("same");
        value.set_sensitive(true);
        let previous = bind(&headers, &key, "x-Cap-ID", value);
        headers.insert(&key, previous.clone());
        let next = super::bind_with_limit(&headers, &key, "X-CAP-id", previous, 0);
        assert!(next.is_sensitive());
        assert_eq!(next, "same");
        headers.insert(&key, next);
        let mut names = Vec::new();
        extend(&mut names, &headers, &key);
        assert!(names.is_empty());
    }

    #[test]
    fn prefix_of_value_is_not_the_original_allocation_range() {
        let key = HeaderName::from_bytes(b"x-Slice-ID").unwrap();
        let mut headers = HeaderMap::new();
        let value = bind(
            &headers,
            &key,
            "x-Slice-ID",
            HeaderValue::from_static("full"),
        );
        let prefix = bytes::Bytes::from_owner(value).slice(..1);
        headers.insert(&key, HeaderValue::from_maybe_shared(prefix).unwrap());
        let mut names = Vec::new();
        extend(&mut names, &headers, &key);
        assert!(names.is_empty());
    }

    #[test]
    fn unverifiable_entries_do_not_rewrite_or_retain_values() {
        for (raw, input) in [
            ("User-Agent", "client"),
            ("x-Empty-ID", ""),
            (&"a".repeat(MAX_NAME_LEN + 1), "long"),
        ] {
            let key = HeaderName::from_bytes(raw.as_bytes()).unwrap();
            let value = HeaderValue::from_static(input);
            let mut headers = HeaderMap::new();
            let output = bind(&headers, &key, raw, value.clone());
            assert!(std::ptr::eq(value.as_bytes(), output.as_bytes()));
            headers.insert(&key, output);
            let mut names = Vec::new();
            extend(&mut names, &headers, &key);
            assert!(names.is_empty());
        }
    }
}
