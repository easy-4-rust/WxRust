//! 这些文件中的构造及写入函数均未添加属性。
mod factory;
pub(super) use factory::keys;

#[cfg(any())]
mod disabled_file;

#[cfg_attr(all(), cfg(any()))]
mod also_disabled;

pub(super) mod writer {
    use reqwest::header::{HeaderMap, HeaderName, HeaderValue};

    pub fn write(map: &mut HeaderMap, keys: &[HeaderName; 2]) {
        map.insert(&keys[1], HeaderValue::from_static("one"));
        map.append(keys[0].clone(), HeaderValue::from_static("two"));
    }
}
