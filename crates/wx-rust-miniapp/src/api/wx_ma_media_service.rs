//! 临时素材接口。
//!
//! 对应 Java `cn.binarywang.wx.miniapp.api.WxMaMediaService`。

use async_trait::async_trait;

use wx_rust_common::bean::result::WxMediaUploadResult;
use wx_rust_common::error::WxErrorException;

/// 已下载的小程序素材文件，临时文件及其专属目录由该值托管。
///
/// Drop 时会尝试删除文件和专属目录。调用 into_path 可转移清理责任；
/// cleanup 可显式删除并返回 I/O 错误。Drop 清理属于 best-effort。
///
#[derive(Debug)]
pub struct WxMaMediaFile {
    path: std::path::PathBuf,
    directory: std::path::PathBuf,
    cleanup_on_drop: bool,
}

impl WxMaMediaFile {
    pub(crate) fn from_parts(path: std::path::PathBuf, directory: std::path::PathBuf) -> Self {
        Self {
            path,
            directory,
            cleanup_on_drop: true,
        }
    }

    /// Returns the downloaded file path while retaining cleanup ownership.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Transfers the path to the caller and disables automatic cleanup.
    ///
    /// The caller then owns both the file and its private parent directory.
    pub fn into_path(mut self) -> std::path::PathBuf {
        self.cleanup_on_drop = false;
        self.path.clone()
    }

    /// Removes the downloaded file and its private parent directory immediately.
    pub fn cleanup(mut self) -> std::io::Result<()> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        match std::fs::remove_dir(&self.directory) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        self.cleanup_on_drop = false;
        Ok(())
    }
}

impl Drop for WxMaMediaFile {
    fn drop(&mut self) {
        if self.cleanup_on_drop {
            // Best effort only: Drop cannot report I/O errors.
            let _ = std::fs::remove_file(&self.path);
            let _ = std::fs::remove_dir(&self.directory);
        }
    }
}

/// 临时素材接口。
#[async_trait]
pub trait WxMaMediaService: Send + Sync {
    /// 新增临时素材（对应 Java `uploadMedia(String, File)`）。
    ///
    /// Java 以 `File` 传参；Rust 以文件路径传参（ADAPTED）。
    async fn upload_media(
        &self,
        media_type: &str,
        file_path: &str,
    ) -> Result<WxMediaUploadResult, WxErrorException>;

    /// 新增临时素材（对应 Java `uploadMedia(String, String, InputStream)`）。
    ///
    /// Java 先以 `fileType` 创建临时文件（`FileUtils.createTmpFile`）再上传；
    /// Rust 直接以上传字节表达（ADAPTED：无 InputStream 类型）。
    async fn upload_media_with_stream(
        &self,
        media_type: &str,
        file_type: &str,
        input: Vec<u8>,
    ) -> Result<WxMediaUploadResult, WxErrorException>;

    /// 获取临时素材（对应 Java `getMedia(String)`）。
    ///
    /// Java 将文件保存到本地临时目录并返回 `File`；Rust 返回文件字节
    /// `Vec<u8>`（ADAPTED）。
    async fn get_media(&self, media_id: &str) -> Result<Vec<u8>, WxErrorException>;

    /// 获取与 Java \`getMedia(String)\` 文件返回语义对应的临时文件路径。
    ///
    /// 读取 Content-Disposition、创建独立 wxma 临时目录，并分块保存内容。
    /// 与现有字节接口并存。调用方负责清理返回的文件及其父目录。
    /// 需要托管式清理时使用 get_media_file_owned。
    /// 默认返回明确的不支持错误，避免要求既有下游 Trait 实现者新增方法；
    /// 内置 MiniApp 实现覆盖此方法。
    async fn get_media_file(
        &self,
        _media_id: &str,
    ) -> Result<std::path::PathBuf, WxErrorException> {
        Err(WxErrorException::from_code(
            -99,
            "当前 WxMaMediaService 实现不支持文件式素材下载",
        ))
    }

    /// 下载并返回由 Rust 所有权托管的临时素材文件。
    ///
    /// Drop 时会尝试删除临时文件及其专属目录；调用 into_path 可转移清理责任。
    /// 默认实现返回明确的不支持错误，以保持下游 Trait 实现的源码兼容。
    async fn get_media_file_owned(
        &self,
        _media_id: &str,
    ) -> Result<WxMaMediaFile, WxErrorException> {
        Err(WxErrorException::from_code(
            -99,
            "当前 WxMaMediaService 实现不支持托管式素材下载",
        ))
    }
}

#[cfg(test)]
mod owned_media_file_tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn fixture() -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("wxma-owned-test-{nonce}"));
        let directory = root.join("wxma-owned");
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("media.bin");
        std::fs::write(&path, b"owned-media").unwrap();
        (root, directory, path)
    }

    #[test]
    fn dropping_owned_media_file_removes_file_and_private_directory() {
        let (root, directory, path) = fixture();
        {
            let media = WxMaMediaFile::from_parts(path.clone(), directory.clone());
            assert_eq!(media.path(), path);
            assert_eq!(std::fs::read(media.path()).unwrap(), b"owned-media");
        }
        assert!(!path.exists());
        assert!(!directory.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn into_path_transfers_cleanup_responsibility_to_the_caller() {
        let (root, directory, path) = fixture();
        let transferred = WxMaMediaFile::from_parts(path.clone(), directory.clone()).into_path();
        assert_eq!(transferred, path);
        assert!(path.exists());
        std::fs::remove_file(&transferred).unwrap();
        std::fs::remove_dir(&directory).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn explicit_cleanup_removes_file_and_private_directory() {
        let (root, directory, path) = fixture();
        WxMaMediaFile::from_parts(path.clone(), directory.clone())
            .cleanup()
            .unwrap();
        assert!(!path.exists());
        assert!(!directory.exists());
        std::fs::remove_dir(root).unwrap();
    }
}
