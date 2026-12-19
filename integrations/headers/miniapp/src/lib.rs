//! 保留小程序服务构造器和导入路径，上传发送仍由原 SDK 负责。
#![forbid(unsafe_code)]

pub use wx_rust_miniapp as upstream;

#[cfg(feature = "sync")]
pub use wx_rust_miniapp::blocking;
pub use wx_rust_miniapp::{bean, builder, config, constant, enums, message, native, util};

pub mod api;
