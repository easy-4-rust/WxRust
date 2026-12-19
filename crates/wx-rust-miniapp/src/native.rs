//! 独立应用使用的原生头表。对应 Java: org.apache.hc.core5.http.HttpRequestInterceptor。
//! Git 或路径依赖自带头名记录能力，不改变调用方的 Reqwest 客户端。
use std::sync::Arc;
use std::time::Duration;

pub use ::reqwest::{Body, Client, Method, Url, Version};
pub use sdk_http::header;
pub use wx_rust_common::bean::{CommonUploadData, CommonUploadParam};
pub use wx_rust_common::error::WxErrorException;
// 发布到注册表时 Cargo 会去掉路径依赖。标准 http 类型仍可编译，沿用普通头名规则。
#[allow(unused_imports)]
use wx_rust_common::util::http::NativeCapture as _;
use wx_rust_common::util::http::UploadRequestExt;

/// 原有拦截器可在其模块内用此别名解析 Request 和 header 类型。
pub mod reqwest {
    pub use super::{Body, Client, Method, Request, Url, Version, header};
}

/// 按注册顺序执行的同步请求拦截器。对应 Java: org.apache.hc.core5.http.HttpRequestInterceptor。
pub type HttpRequestInterceptor =
    Arc<dyn Fn(&mut Request<'_>) -> Result<(), WxErrorException> + Send + Sync>;

/// 拦截期间共用的请求视图。对应 Java: org.apache.hc.core5.http.HttpRequest。
/// 仅头表在两个 http 来源之间转换，URL、超时及流式正文均直接借用原请求。
pub struct Request<'a> {
    inner: &'a mut ::reqwest::Request,
    headers: header::HeaderMap,
}

impl Request<'_> {
    /// 返回当前请求的原生头表。
    pub fn headers(&self) -> &header::HeaderMap {
        &self.headers
    }

    /// 返回可替换、追加或删除头值的原生头表。
    pub fn headers_mut(&mut self) -> &mut header::HeaderMap {
        &mut self.headers
    }

    /// 返回当前目标地址。
    pub fn url(&self) -> &Url {
        self.inner.url()
    }

    /// 返回可改写的目标地址。
    pub fn url_mut(&mut self) -> &mut Url {
        self.inner.url_mut()
    }

    /// 返回当前请求方法。
    pub fn method(&self) -> &Method {
        self.inner.method()
    }

    /// 返回可修改的请求方法。
    pub fn method_mut(&mut self) -> &mut Method {
        self.inner.method_mut()
    }

    /// 返回请求超时，未设置时为空。
    pub fn timeout(&self) -> Option<&Duration> {
        self.inner.timeout()
    }

    /// 返回可修改的请求超时。
    pub fn timeout_mut(&mut self) -> &mut Option<Duration> {
        self.inner.timeout_mut()
    }

    /// 返回当前请求正文。
    pub fn body(&self) -> Option<&Body> {
        self.inner.body()
    }

    /// 返回可替换的请求正文。
    pub fn body_mut(&mut self) -> &mut Option<Body> {
        self.inner.body_mut()
    }

    /// 返回当前 HTTP 版本。
    pub fn version(&self) -> Version {
        self.inner.version()
    }

    /// 返回可修改的 HTTP 版本。
    pub fn version_mut(&mut self) -> &mut Version {
        self.inner.version_mut()
    }
}

fn invalid() -> WxErrorException {
    WxErrorException::Http("invalid interceptor headers".into())
}

/// 将有序请求视图回调转换为原版 Reqwest 的拦截器链，空链保持为空。
/// 对应 Java: org.apache.hc.core5.http.HttpRequestInterceptor#process。
pub fn adapt_chain(
    hooks: Vec<HttpRequestInterceptor>,
) -> Vec<wx_rust_common::http::HttpRequestInterceptor> {
    if hooks.is_empty() {
        Vec::new()
    } else {
        vec![adapt(hooks)]
    }
}

fn adapt(hooks: Vec<HttpRequestInterceptor>) -> wx_rust_common::http::HttpRequestInterceptor {
    Arc::new(move |inner| {
        let mut headers = header::HeaderMap::new();
        for (key, value) in inner.headers() {
            let name =
                header::HeaderName::from_bytes(key.as_str().as_bytes()).map_err(|_| invalid())?;
            let mut copy =
                header::HeaderValue::from_bytes(value.as_bytes()).map_err(|_| invalid())?;
            copy.set_sensitive(value.is_sensitive());
            headers.try_append(name, copy).map_err(|_| invalid())?;
        }
        headers.wxrust_begin_capture();
        let mut request = Request { inner, headers };
        for hook in &hooks {
            hook(&mut request)?;
        }
        let mut headers = request.headers;
        let names = headers.wxrust_take_capture().unwrap_or_default();
        // 只转回最终存在的值。扩展方法在默认上传作用域中逐值记录原名。
        inner.headers_mut().clear();
        for key in headers.keys() {
            let mut spellings = names.get(key).into_iter().flatten();
            for value in headers.get_all(key) {
                let mut copy = ::reqwest::header::HeaderValue::from_bytes(value.as_bytes())
                    .map_err(|_| invalid())?;
                copy.set_sensitive(value.is_sensitive());
                if let Some(raw) = spellings.next() {
                    inner.append_upload_header(raw, copy)?;
                } else {
                    let name = ::reqwest::header::HeaderName::from_bytes(key.as_str().as_bytes())
                        .map_err(|_| invalid())?;
                    inner
                        .headers_mut()
                        .try_append(name, copy)
                        .map_err(|_| invalid())?;
                }
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::{Client, WxErrorException, adapt, header::HeaderValue};
    use std::sync::Arc;

    #[test]
    fn forwards_request_and_preserves_sensitive_bytes() {
        let mut request = Client::new()
            .post("http://localhost")
            .body("file")
            .build()
            .unwrap();
        let mut original = ::reqwest::header::HeaderValue::from_bytes(&[0x81]).unwrap();
        original.set_sensitive(true);
        request.headers_mut().insert("x-in", original);
        adapt(vec![Arc::new(|req| {
            assert!(req.headers()["x-in"].is_sensitive());
            req.url_mut().set_path("/changed");
            let mut other = HeaderValue::from_bytes(&[0x82]).unwrap();
            other.set_sensitive(true);
            req.headers_mut().insert("X-OUT", other);
            Ok(())
        })])(&mut request)
        .unwrap();
        assert_eq!(request.url().path(), "/changed");
        assert_eq!(request.body().unwrap().as_bytes(), Some(&b"file"[..]));
        for (key, byte) in [("x-in", 0x81), ("x-out", 0x82)] {
            assert!(request.headers()[key].is_sensitive());
            assert_eq!(request.headers()[key].as_bytes(), &[byte]);
        }
    }

    #[test]
    fn first_error_stops_the_chain() {
        let mut request = Client::new().post("http://localhost").build().unwrap();
        let chain = adapt(vec![
            Arc::new(|_| Err(WxErrorException::Http("stop".into()))),
            Arc::new(|_| panic!("unexpected interceptor")),
        ]);
        assert!(
            matches!(chain(&mut request), Err(WxErrorException::Http(reason)) if reason == "stop")
        );
    }
}
