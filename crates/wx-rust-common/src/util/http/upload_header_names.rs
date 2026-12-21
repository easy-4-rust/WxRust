use super::upload_template_value;
use crate::error::WxErrorException;
use hyper::http::Extensions;
use reqwest::header::{HeaderMap, HeaderName};
use tokio::sync::OnceCell;

/// 上传自定义头的原始拼写。对应 Java: org.apache.hc.core5.http.message.BasicHeader#getName。
#[derive(Default)]
pub struct UploadHeaderNames {
    names: HeaderMap<String>,
    cached: OnceCell<(Vec<String>, Extensions)>,
}

impl UploadHeaderNames {
    /// 按注册顺序校验头名，返回仅包含原始拼写的配置，非法头名直接报错。
    pub fn new(names: Vec<String>) -> Result<Self, WxErrorException> {
        let mut result = Self::default();
        for name in names {
            let key = HeaderName::from_bytes(name.as_bytes())
                .map_err(|_| WxErrorException::Http("invalid upload header name".into()))?;
            // 实体和连接头由传输层控制，不允许通过拼写配置改变它们。
            if Self::custom(&key) {
                result
                    .names
                    .try_append(key, name)
                    .map_err(|_| WxErrorException::Http("too many upload header names".into()))?;
            }
        }
        Ok(result)
    }

    /// 只在自建上传连接池初始化时读取。部署配置不包含值，不修改应用的原始头表。
    pub(super) fn environment() -> Result<HeaderMap<String>, &'static str> {
        match std::env::var("WXRUST_MINIAPP_UPLOAD_HEADER_NAMES") {
            Ok(names) => Self::parse_environment(&names),
            Err(std::env::VarError::NotPresent) => Ok(HeaderMap::default()),
            Err(std::env::VarError::NotUnicode(_)) => {
                Err("invalid WXRUST_MINIAPP_UPLOAD_HEADER_NAMES")
            }
        }
    }

    fn parse_environment(names: &str) -> Result<HeaderMap<String>, &'static str> {
        // 仅忽略逗号两侧的水平空白。换行、冒号及空项必须由 HeaderName 拒绝。
        let names = names.trim_matches([' ', '\t']);
        if names.is_empty() {
            return Ok(HeaderMap::default());
        }
        let entries = names
            .split(',')
            .map(|s| s.trim_matches([' ', '\t']).to_owned())
            .collect();
        Self::new(entries)
            .map(|config| config.names)
            .map_err(|_| "invalid WXRUST_MINIAPP_UPLOAD_HEADER_NAMES")
    }

    fn custom(key: &HeaderName) -> bool {
        !matches!(
            key.as_str(),
            "host"
                | "connection"
                | "content-length"
                | "content-type"
                | "transfer-encoding"
                | "accept-encoding"
                | "accept"
                | "user-agent"
        )
    }

    fn spellings(
        &self,
        headers: &HeaderMap,
        automatic: &HeaderMap<String>,
        fallback: &HeaderMap<String>,
    ) -> Vec<String> {
        let mut names = Vec::new();
        for key in headers.keys() {
            // 已登记的拼写优先；仅按最终实际发送的值匹配，避免引入已删除的头。
            if let Some(first) = self.names.get(key) {
                let mut spellings = self.names.get_all(key).iter();
                for _ in headers.get_all(key) {
                    names.push(spellings.next().unwrap_or(first).clone());
                }
            } else if Self::custom(key) && automatic.contains_key(key) {
                // 没有记录的尾部重复值由 Hyper 自行按标题式写入。
                names.extend(
                    automatic
                        .get_all(key)
                        .iter()
                        .take(headers.get_all(key).iter().count())
                        .cloned(),
                );
            } else if let Some(first) = fallback.get(key) {
                // 单个名称可复用于全部值。多个名称仅按最终数量完全匹配，删除后不猜测位置。
                let values = headers.get_all(key).iter().count();
                let spellings = fallback.get_all(key);
                match spellings.iter().count() {
                    1 => names.extend(std::iter::repeat_n(first.clone(), values)),
                    n if n == values => names.extend(spellings.iter().cloned()),
                    _ => {}
                }
            } else if Self::custom(key) {
                // 同名值必须全部能验证，部分记录不能移位或复用于其他值。
                upload_template_value::extend(&mut names, headers, key);
            }
        }
        names
    }

    pub(super) async fn apply(
        &self,
        request: &mut hyper::Request<reqwest::Body>,
        automatic: &HeaderMap<String>,
        fallback: &HeaderMap<String>,
    ) -> Result<(), WxErrorException> {
        if self.names.is_empty()
            && automatic.is_empty()
            && fallback.is_empty()
            && !upload_template_value::initialized()
        {
            return Ok(());
        }
        let names = self.spellings(request.headers(), automatic, fallback);
        if names.is_empty() {
            return Ok(());
        }
        // 缓存仅属于当前客户端。重复值个数或头集合发生变化时不能复用旧映射。
        let (keys, extensions) = self
            .cached
            .get_or_try_init(|| async {
                Ok::<_, WxErrorException>((names.clone(), Self::case_extensions(&names).await?))
            })
            .await?;
        let case = if keys == &names {
            extensions.clone()
        } else {
            Self::case_extensions(&names).await?
        };
        request.extensions_mut().extend(case);
        Ok(())
    }

    async fn case_extensions(names: &[String]) -> Result<Extensions, WxErrorException> {
        // Hyper 的原始大小写映射为私有类型，只能通过公开的 HTTP/1 解析器生成。
        // 在内存中解析已校验的空值头名，绝不读取真实值、正文或连接网络。
        let mut template = String::from("GET / HTTP/1.1\r\n");
        for name in names {
            template.push_str(name);
            template.push_str(":\r\n");
        }
        template.push_str("\r\n");
        let io = tokio::io::join(
            std::io::Cursor::new(template.into_bytes()),
            tokio::io::sink(),
        );
        let parsed = std::sync::OnceLock::new();
        let capture =
            hyper::service::service_fn(|request: hyper::Request<hyper::body::Incoming>| {
                let _ = parsed.set(request.into_parts().0.extensions);
                std::future::ready(Ok::<_, std::convert::Infallible>(hyper::Response::new(
                    reqwest::Body::from(""),
                )))
            });
        let failed = || WxErrorException::Http("invalid upload header case template".into());
        hyper::server::conn::http1::Builder::new()
            .keep_alive(false)
            // 内存输入在头块后立即到达 EOF，允许读取端关闭后再完成解析。
            .half_close(true)
            .preserve_header_case(true)
            .max_headers(names.len())
            .serve_connection(hyper_util::rt::TokioIo::new(io), capture)
            .await
            .map_err(|_| failed())?;
        parsed.into_inner().ok_or_else(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::UploadHeaderNames;

    #[test]
    fn environment_validates_names_without_echoing_input() {
        for raw in ["\t", "  ", ""] {
            assert!(
                UploadHeaderNames::parse_environment(raw)
                    .unwrap()
                    .is_empty()
            );
        }
        for raw in ["X-Bad: secret", ",X-OK", "X-A,,X-B", "X-A,\r\nX-B", "中文"] {
            assert_eq!(
                UploadHeaderNames::parse_environment(raw).unwrap_err(),
                "invalid WXRUST_MINIAPP_UPLOAD_HEADER_NAMES"
            );
        }
        let reserved = UploadHeaderNames::parse_environment(
            "host,Accept, User-Agent,Content-Type, TRANSFER-ENCODING,Content-Length,Connection,accept-encoding",
        ).unwrap();
        assert!(reserved.is_empty());
    }

    #[test]
    fn only_unrecorded_names_with_matching_counts_use_fallback() {
        use reqwest::header::{HeaderMap, HeaderValue};
        let config = UploadHeaderNames::new(vec!["X-EXPLICIT".into()]).unwrap();
        let fallback = UploadHeaderNames::parse_environment(
            "x-Explicit,x-captured,x-App-ID, X-APP-ID,\tx-Other-ID, X-Not-Sent",
        )
        .unwrap();
        let mut automatic = HeaderMap::default();
        automatic.insert("x-captured", "X-CAPTURED".to_owned());
        automatic.insert("x-explicit", "X-explicit".to_owned());
        let mut headers = HeaderMap::new();
        let value = HeaderValue::from_static("a");
        headers.insert("x-explicit", value.clone());
        headers.insert("x-captured", value.clone());
        headers.insert("x-app-id", value.clone());
        headers.insert("x-other-id", value.clone());
        headers.append("x-other-id", value.clone());
        assert_eq!(
            config.spellings(&headers, &automatic, &fallback),
            ["X-EXPLICIT", "X-CAPTURED", "x-Other-ID", "x-Other-ID"]
        );
        headers.append("x-app-id", value);
        assert_eq!(
            config.spellings(&headers, &automatic, &fallback),
            [
                "X-EXPLICIT",
                "X-CAPTURED",
                "x-App-ID",
                "X-APP-ID",
                "x-Other-ID",
                "x-Other-ID"
            ]
        );
    }

    #[test]
    fn template_names_respect_existing_configuration_and_captures() {
        use super::super::UploadRequestExt;
        use reqwest::header::{HeaderMap, HeaderValue};
        let mut template =
            reqwest::Request::new(reqwest::Method::GET, "http://localhost".parse().unwrap());
        template
            .set_upload_header("x-Pre-ID", HeaderValue::from_static("old"))
            .unwrap();
        template
            .set_upload_header("X-PRE-id", HeaderValue::from_static("new"))
            .unwrap();
        let headers = template.headers().clone();
        drop(template);
        let config = UploadHeaderNames::default();
        let empty = HeaderMap::default();
        let fallback = UploadHeaderNames::parse_environment("x-PRE-Id").unwrap();
        let mut automatic = HeaderMap::default();
        automatic.insert("x-pre-id", "X-pre-ID".into());
        assert_eq!(config.spellings(&headers, &empty, &empty), ["X-PRE-id"]);
        assert_eq!(config.spellings(&headers, &empty, &fallback), ["x-PRE-Id"]);
        assert_eq!(
            config.spellings(&headers, &automatic, &fallback),
            ["X-pre-ID"]
        );
        let explicit = UploadHeaderNames::new(vec!["x-Pre-id".into()]).unwrap();
        assert_eq!(
            explicit.spellings(&headers, &automatic, &fallback),
            ["x-Pre-id"]
        );
    }

    #[test]
    fn rejects_invalid_names_before_parsing() {
        for name in ["", "X-Bad: value", "X-Bad\r\nOther", "含空格 key"] {
            assert!(UploadHeaderNames::new(vec![name.to_owned()]).is_err());
        }
    }

    #[tokio::test]
    async fn parse_name_only_template() {
        let case = UploadHeaderNames::case_extensions(&["X-API-Key".into(), "X-API-Key".into()])
            .await
            .unwrap();
        assert!(!case.is_empty());
    }
}
