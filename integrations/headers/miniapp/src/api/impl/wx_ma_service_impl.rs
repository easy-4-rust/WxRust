//! 原有构造入口只适配回调。返回对象、子服务、重试和上传都使用原 SDK。
use std::sync::Arc;
use wx_rust_common::error::WxErrorException;
use wx_rust_miniapp::api::r#impl::WxMaServiceImpl as Service;
use wx_rust_miniapp::config::WxMaConfig;
use wx_rust_miniapp::native::{HttpRequestInterceptor, adapt_chain};

/// 小程序服务构造入口。对应 Java: cn.binarywang.wx.miniapp.api.impl.WxMaServiceImpl。
pub struct WxMaServiceImpl;

impl WxMaServiceImpl {
    /// 使用初始配置创建共享小程序服务。
    pub fn new_arc(config: Arc<dyn WxMaConfig>) -> Arc<Service> {
        Service::new_arc(config)
    }

    /// 使用初始配置与有序回调创建服务，同一条链共享头表。
    pub fn new_arc_with_interceptors(
        config: Arc<dyn WxMaConfig>,
        interceptors: Vec<HttpRequestInterceptor>,
    ) -> Arc<Service> {
        Service::new_arc_with_native_interceptors(config, interceptors)
    }

    /// 使用初始配置与原生头表回调创建服务，兼容已有 SDK 请求视图。
    pub fn new_arc_with_native_interceptors(
        config: Arc<dyn WxMaConfig>,
        interceptors: Vec<HttpRequestInterceptor>,
    ) -> Arc<Service> {
        Self::new_arc_with_interceptors(config, interceptors)
    }

    /// 使用配置、回调和显式头名构建服务，非法头名返回错误。
    pub fn new_arc_with_upload_header_names(
        config: Arc<dyn WxMaConfig>,
        interceptors: Vec<HttpRequestInterceptor>,
        names: Vec<String>,
    ) -> Result<Arc<Service>, WxErrorException> {
        Service::new_arc_with_upload_header_names(config, adapt_chain(interceptors), names)
    }

    /// 使用配置和调用方提供的 Reqwest 客户端构建服务。
    pub fn new_arc_with_http_client(
        config: Arc<dyn WxMaConfig>,
        client: reqwest::Client,
    ) -> Arc<Service> {
        Service::new_arc_with_http_client(config, client)
    }

    /// 使用配置、外部客户端和有序回调构建服务，保留原客户端的发送行为。
    pub fn new_arc_with_http_client_and_interceptors(
        config: Arc<dyn WxMaConfig>,
        client: reqwest::Client,
        interceptors: Vec<HttpRequestInterceptor>,
    ) -> Arc<Service> {
        Service::new_arc_with_http_client_and_interceptors(
            config,
            client,
            adapt_chain(interceptors),
        )
    }
}
