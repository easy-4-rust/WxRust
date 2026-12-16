use crate::api::WxMaService;
use crate::api::r#impl::base_wx_ma_service_impl::execute_with_retry;
use async_trait::async_trait;
use std::path::PathBuf;
use wx_rust_common::enums::WxType;
use wx_rust_common::error::WxErrorException;
use wx_rust_common::util::http::{ApacheUploadBody, MediaUploadRequestExecutor, RequestExecutor};

/// 从原始文件句柄发送小程序临时素材，保留公共上传执行器原有的类型推导。
/// 对应 Java: me.chanjar.weixin.common.executor.CommonUploadRequestExecutorHttpComponentsImpl
pub(super) struct ApacheMediaFileExecutor(MediaUploadRequestExecutor);

impl ApacheMediaFileExecutor {
    /// 用指定服务和上传地址发送本地文件，返回微信响应正文或读写、请求错误。
    pub(super) async fn upload(
        svc: &dyn WxMaService,
        uri: &str,
        path: &str,
    ) -> Result<String, WxErrorException> {
        let path = PathBuf::from(path);
        // 文件只在重试循环之外打开一次，文件名仅取路径末段。
        let body = tokio::task::spawn_blocking(move || {
            let name = path.file_name().ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, "missing media filename")
            })?;
            // 预先拒绝目录和命名管道，避免等待写端。打开后再由上传体校验实际句柄。
            if !std::fs::metadata(&path)?.is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "expected a regular media file",
                ));
            }
            let file = std::fs::File::open(&path)?;
            ApacheUploadBody::from_file("media", name.to_string_lossy(), file, Default::default())
        })
        .await
        .map_err(|e| WxErrorException::Io(e.to_string()))?
        .map_err(|e| WxErrorException::Io(e.to_string()))?;
        let executor = Self(MediaUploadRequestExecutor::new_with_interceptors(
            svc.http_client().clone(),
            svc.http_request_interceptors(),
        ));
        execute_with_retry(svc, &executor, uri, body).await
    }
}

#[async_trait]
impl RequestExecutor<String, ApacheUploadBody> for ApacheMediaFileExecutor {
    async fn execute(
        &self,
        uri: &str,
        data: ApacheUploadBody,
        wx_type: WxType,
    ) -> Result<String, WxErrorException> {
        if !data.is_file_backed() {
            return Err(WxErrorException::Io(
                "expected a file-backed media upload".into(),
            ));
        }
        self.0
            .upload_prepared_apache_multipart_experimental(uri, data, wx_type)
            .await
    }
}
