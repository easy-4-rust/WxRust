use http::header::HeaderValue;
use std::sync::{Arc, Weak};

/// 对应 Java: BasicHeader。为一次上传写入提供独立的存活标识。
pub(super) struct CapturedValue {
    // 字段按声明顺序析构，必须先失效标识，再允许复用字节地址。
    _lifetime: Arc<()>,
    bytes: Vec<u8>,
}

impl AsRef<[u8]> for CapturedValue {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

impl CapturedValue {
    /// 为相同文本及空值建立独立存储，返回原生值及其弱标识，保留敏感标志。
    pub(super) fn mark(value: &HeaderValue) -> Option<(HeaderValue, Weak<()>)> {
        let mut bytes = Vec::with_capacity(value.as_bytes().len().max(1));
        bytes.extend_from_slice(value.as_bytes());
        let id = bytes.as_ptr();
        let lifetime = Arc::new(());
        let weak = Arc::downgrade(&lifetime);
        let owner = Self {
            _lifetime: lifetime,
            bytes,
        };
        let mut marked = HeaderValue::from_maybe_shared(bytes::Bytes::from_owner(owner)).ok()?;
        if id != marked.as_bytes().as_ptr() {
            return None;
        }
        marked.set_sensitive(value.is_sensitive());
        Some((marked, weak))
    }
}
