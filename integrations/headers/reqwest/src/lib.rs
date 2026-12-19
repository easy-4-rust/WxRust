//! 上传回调的源码兼容入口。Request 是 SDK 请求视图，Client 始终是原版 Reqwest。
#![forbid(unsafe_code)]

pub use reqwest::{
    Body, Client, ClientBuilder, Error, IntoUrl, Method, Proxy, RequestBuilder, Response, Result,
    StatusCode, Url, Version, get, multipart, redirect, retry,
};
pub use wx_rust_miniapp::native::{Request, header};

/// 显式访问上游类型。对应 Java: org.apache.hc.client5.http.classic.HttpClient。
pub use reqwest as upstream;
