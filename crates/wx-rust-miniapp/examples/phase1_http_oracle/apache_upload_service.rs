use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use async_trait::async_trait;
use wx_rust_common::bean::CommonUploadParam;
use wx_rust_common::enums::WxType;
use wx_rust_common::error::WxErrorException;
use wx_rust_common::http::HttpRequestInterceptor;
use wx_rust_common::util::http::{ApacheUploadBody, MediaUploadRequestExecutor, RequestExecutor};
use wx_rust_miniapp::api::r#impl::WxMaMediaServiceImpl;
use wx_rust_miniapp::api::r#impl::base_wx_ma_service_impl::execute_with_retry;
use wx_rust_miniapp::api::{WxMaMediaService, WxMaService};
use wx_rust_miniapp::config::WxMaConfig;

/// 仅供回环差分使用，复用小程序的媒体服务、令牌刷新、重试与拦截器。
/// 对应 Java: cn.binarywang.wx.miniapp.api.impl.WxMaServiceImpl
pub(super) struct ApacheUploadService {
    inner: Arc<dyn WxMaService>,
    disk: bool,
    direct_media: bool,
    attempts: Arc<AtomicUsize>,
    media: Arc<WxMaMediaServiceImpl>,
}

impl ApacheUploadService {
    /// 返回已经核对数据来源的发送次数，包括令牌刷新后的重放。
    pub(super) fn attempts(&self) -> usize {
        self.attempts.load(Ordering::Relaxed)
    }

    /// 接收原服务，返回只在上传执行阶段选择实验序列化器的服务实例。
    pub(super) fn wrap(inner: Arc<dyn WxMaService>, disk: bool, direct_media: bool) -> Arc<Self> {
        // 让媒体服务的弱引用指回当前包装，避免文件上传绕过实验执行器。
        Arc::new_cyclic(|weak: &Weak<Self>| Self {
            inner,
            disk,
            direct_media,
            attempts: Arc::new(AtomicUsize::new(0)),
            media: Arc::new(if direct_media {
                WxMaMediaServiceImpl::new_with_apache_file_upload_experimental(weak.clone())
            } else {
                WxMaMediaServiceImpl::new(weak.clone())
            }),
        })
    }
}

#[async_trait]
impl WxMaService for ApacheUploadService {
    fn wx_ma_config(&self) -> Arc<dyn WxMaConfig> {
        self.inner.wx_ma_config()
    }

    fn http_client(&self) -> &reqwest::Client {
        self.inner.http_client()
    }

    fn http_request_interceptors(&self) -> Vec<HttpRequestInterceptor> {
        let mut hooks = self.inner.http_request_interceptors();
        if self.direct_media {
            let attempts = self.attempts.clone();
            hooks.push(Arc::new(move |req| {
                if req.method() == reqwest::Method::POST {
                    if req.body().is_none_or(|body| body.as_bytes().is_some()) {
                        return Err(WxErrorException::Http(
                            "expected streaming media body".into(),
                        ));
                    }
                    attempts.fetch_add(1, Ordering::Relaxed);
                }
                Ok(())
            }));
        }
        hooks
    }

    fn media_service(&self) -> Option<Arc<dyn WxMaMediaService>> {
        Some(self.media.clone())
    }

    async fn upload(
        &self,
        uri: &str,
        param: CommonUploadParam,
    ) -> Result<String, WxErrorException> {
        if self.direct_media {
            return Err(WxErrorException::Http(
                "media file fell back to buffered upload".into(),
            ));
        }
        // 样本本身已在内存中，文件模式先落盘并释放样本字节，再进入重试层。
        let body = if self.disk {
            use std::io::Write;
            let mut file =
                tempfile::tempfile().map_err(|e| WxErrorException::Http(e.to_string()))?;
            file.write_all(&param.data.content)
                .map_err(|e| WxErrorException::Http(e.to_string()))?;
            drop(param.data.content);
            ApacheUploadBody::from_file(
                param.name,
                param.data.file_name.unwrap_or_else(|| "file".into()),
                file,
                param.form_fields.unwrap_or_default(),
            )
            .map_err(|e| WxErrorException::Http(e.to_string()))?
        } else {
            ApacheUploadBody::from(param)
        };
        execute_with_retry(self, self, uri, body).await
    }
}

// 实验执行器只在适配器上实现，保留公共 MediaUploadRequestExecutor 原有的参数推导。
#[async_trait]
impl RequestExecutor<String, ApacheUploadBody> for ApacheUploadService {
    async fn execute(
        &self,
        uri: &str,
        data: ApacheUploadBody,
        wx_type: WxType,
    ) -> Result<String, WxErrorException> {
        if data.is_file_backed() != self.disk {
            return Err(WxErrorException::Http("unexpected upload source".into()));
        }
        self.attempts.fetch_add(1, Ordering::Relaxed);
        MediaUploadRequestExecutor::new_with_interceptors(
            self.http_client().clone(),
            self.http_request_interceptors(),
        )
        .upload_prepared_apache_multipart_experimental(uri, data, wx_type)
        .await
    }
}
