//! 跨函数传递原版 HeaderName 的构造记录，仅存储头名。
use http::header::HeaderName;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};

const MAX_NAMES: usize = 1024;
const MAX_BYTES: usize = 256 * 1024;
static ORIGINS: LazyLock<Mutex<UploadHeaderOrigins>> = LazyLock::new(Mutex::default);

/// 按完整拼写复用原生键。对应 Java: BasicHeader#getName。
#[derive(Default)]
struct UploadHeaderOrigins {
    keys: HashMap<Arc<str>, HeaderName>,
    names: HashMap<usize, Arc<str>>,
    order: VecDeque<usize>,
    bytes: usize,
}

impl UploadHeaderOrigins {
    fn remember(&mut self, name: &str, key: HeaderName) -> HeaderName {
        if let Some(stored) = self.keys.get(name) {
            return stored.clone();
        }
        let normalized = key.as_str();
        // 标准头可能共用静态字符串。克隆不共享或重新解析无法区分时放弃关联。
        let Ok(other) = HeaderName::from_bytes(normalized.as_bytes()) else {
            return key;
        };
        if std::ptr::eq(normalized, other.as_str())
            || !std::ptr::eq(normalized, key.clone().as_str())
            || !normalized.eq_ignore_ascii_case(name)
            || name.len() > MAX_BYTES
        {
            return key;
        }
        // 保留实际键的克隆使存储地址存活。地址只作索引，不从整数还原指针。
        let id = normalized.as_ptr().addr();
        if self.names.contains_key(&id) {
            return key;
        }
        while self.order.len() >= MAX_NAMES || self.bytes + name.len() > MAX_BYTES {
            let oldest = self.order.pop_front().expect("非空记录");
            let old = self.names.remove(&oldest).expect("有效索引");
            self.bytes -= old.len();
            self.keys.remove(&old);
        }
        let name: Arc<str> = name.into();
        self.bytes += name.len();
        self.order.push_back(id);
        self.names.insert(id, name.clone());
        self.keys.insert(name, key.clone());
        key
    }

    fn lookup(&self, key: &HeaderName) -> Option<String> {
        let normalized = key.as_str();
        let name = self.names.get(&normalized.as_ptr().addr())?;
        let stored = self.keys.get(name)?;
        (std::ptr::eq(stored.as_str(), normalized) && normalized.eq_ignore_ascii_case(name))
            .then(|| name.to_string())
    }
}

/// 仅登记已成功解析的头名，锁不可用时保留原生结果。
pub(super) fn remember(raw: &[u8], key: HeaderName) -> HeaderName {
    if let Ok(name) = std::str::from_utf8(raw)
        && name.eq_ignore_ascii_case(key.as_str())
        && let Ok(mut origins) = ORIGINS.lock()
    {
        return origins.remember(name, key);
    }
    key
}

/// 只接受同一份名称存储，不能借用其他同名键的记录。
pub(super) fn lookup(key: &HeaderName) -> Option<String> {
    ORIGINS.lock().ok()?.lookup(key)
}

#[cfg(test)]
mod tests {
    use super::{MAX_BYTES, MAX_NAMES, UploadHeaderOrigins};
    use http::header::HeaderName;

    fn key(name: &str) -> HeaderName {
        HeaderName::from_bytes(name.as_bytes()).unwrap()
    }

    #[test]
    fn only_clones_share_custom_spelling() {
        let mut pool = UploadHeaderOrigins::default();
        let a = pool.remember("x-App-ID", key("x-App-ID"));
        let b = pool.remember("X-APP-id", key("X-APP-id"));
        assert_eq!(a, b);
        assert_eq!(pool.lookup(&a.clone()).as_deref(), Some("x-App-ID"));
        assert_eq!(pool.lookup(&b).as_deref(), Some("X-APP-id"));
        assert_eq!(pool.lookup(&key("x-App-ID")), None);
        let shared = pool.remember("x-App-ID", key("x-App-ID"));
        assert_eq!(pool.lookup(&shared).as_deref(), Some("x-App-ID"));
        let standard = pool.remember("UsEr-Agent", key("UsEr-Agent"));
        assert_eq!(pool.lookup(&standard), None);
        assert_eq!(pool.order.len(), 2);
    }

    #[test]
    fn eviction_forgets_live_instances_instead_of_guessing() {
        let mut pool = UploadHeaderOrigins::default();
        let first = pool.remember("X-First", key("X-First"));
        for i in 0..MAX_NAMES {
            let name = format!("x-Key-{i}");
            pool.remember(&name, key(&name));
        }
        assert_eq!(pool.order.len(), MAX_NAMES);
        assert_eq!(pool.lookup(&first), None);
        let long = "A".repeat(4096);
        for i in 0..=MAX_BYTES / long.len() {
            let name = format!("X-{long}-{i}");
            pool.remember(&name, key(&name));
        }
        assert!(pool.bytes <= MAX_BYTES);
        assert!(pool.order.len() < MAX_NAMES);
        assert_eq!(pool.names.len(), pool.keys.len());
        assert_eq!(pool.names.len(), pool.order.len());
    }
}
