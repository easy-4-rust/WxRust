//! 对应 Java: cn.binarywang.wx.miniapp.api.impl。
pub use wx_rust_miniapp::api::r#impl::{
    WxMaMediaServiceImpl, base_wx_ma_service_impl, g1_impls, g2_impls, g3_impls, g4_impls,
};

pub mod wx_ma_service_impl;
pub use wx_ma_service_impl::WxMaServiceImpl;
