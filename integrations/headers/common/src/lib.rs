//! 保留公共库导入路径，使用小程序 SDK 的原生头表回调。
#![forbid(unsafe_code)]

pub use wx_rust_common as upstream;

pub use wx_rust_common::{
    WxError, WxErrorException, WxRuntimeError, annotation, api, bean, circuit, clock, config,
    enums, error, executor, pipeline, redis, service, session, util,
};

/// 对应 Java: org.apache.hc.core5.http.HttpRequestInterceptor。
pub mod http {
    pub mod transport {
        pub use wx_rust_common::http::{
            HttpTransport, MockTransport, ReqwestTransport, TransportBody, TransportMethod,
            TransportRequest, TransportResponse,
        };
        pub use wx_rust_miniapp::native::HttpRequestInterceptor;
    }
    pub use transport::{
        HttpRequestInterceptor, HttpTransport, MockTransport, ReqwestTransport, TransportBody,
        TransportMethod, TransportRequest, TransportResponse,
    };
}
