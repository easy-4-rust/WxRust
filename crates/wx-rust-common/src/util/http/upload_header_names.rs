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

    pub(super) async fn apply(
        &self,
        request: &mut hyper::Request<reqwest::Body>,
        automatic: &HeaderMap<String>,
    ) -> Result<(), WxErrorException> {
        if self.names.is_empty() && automatic.is_empty() {
            return Ok(());
        }
        let mut names = Vec::new();
        for key in request.headers().keys() {
            // 已登记的拼写优先；仅按最终实际发送的值匹配，避免引入已删除的头。
            if let Some(first) = self.names.get(key) {
                let mut spellings = self.names.get_all(key).iter();
                for _ in request.headers().get_all(key) {
                    names.push(spellings.next().unwrap_or(first).clone());
                }
            } else if Self::custom(key) {
                // 没有记录的尾部重复值由 Hyper 自行按标题式写入。
                names.extend(
                    automatic
                        .get_all(key)
                        .iter()
                        .take(request.headers().get_all(key).iter().count())
                        .cloned(),
                );
            }
        }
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
