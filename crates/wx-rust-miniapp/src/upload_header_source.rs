//! 原版 HeaderName::try_from 的输入可能在转换中被消耗。
/// 只为 http 支持的文本和字节输入保留转换前的名称。对应 Java: BasicHeader#getName。
#[doc(hidden)]
pub trait UploadHeaderSource {
    /// 借用单元素元组，返回原始字节或无可验证来源。
    fn __wxrust_header_bytes(self) -> Option<Vec<u8>>;
}

// 宏在具体调用点借用元组一次。未匹配的类型再自动借用一次，保持原始转换行为。
// 不调用任意类型的 AsRef，尤其不能把已有 HeaderName 的小写表示重新当作原名。
impl<T> UploadHeaderSource for &&(T,) {
    fn __wxrust_header_bytes(self) -> Option<Vec<u8>> {
        None
    }
}

macro_rules! header_sources {
    ($($source:ty),+) => {
        $(
            impl UploadHeaderSource for &($source,) {
                fn __wxrust_header_bytes(self) -> Option<Vec<u8>> {
                    let raw: &[u8] = self.0.as_ref();
                    // 原版 http 的头名长度上限。无效的大输入交由原生转换直接报错。
                    (raw.len() <= u16::MAX as usize).then(|| raw.to_vec())
                }
            }
        )+
    };
}

header_sources!(&str, &&str, &String, &&String, String, &[u8], Vec<u8>);
