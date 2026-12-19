//! 独立下游构建用例，按原有路径注册原生头表拦截器。
use std::sync::Arc;
use wx_rust_common::http::HttpRequestInterceptor;
use wx_rust_miniapp::api::r#impl::WxMaServiceImpl;
use wx_rust_miniapp::config::r#impl::WxMaDefaultConfig;

fn main() {
    let hook: HttpRequestInterceptor = Arc::new(|request: &mut reqwest::Request| {
        let headers: &mut reqwest::header::HeaderMap = request.headers_mut();
        headers.insert(
            "x-Tenant-ID",
            reqwest::header::HeaderValue::from_static("demo"),
        );
        Ok(())
    });
    let config = Arc::new(WxMaDefaultConfig::new("app", "secret"));
    let _service = WxMaServiceImpl::new_arc_with_interceptors(config, vec![hook]);
}
