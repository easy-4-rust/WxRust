use bytes::Bytes;
#[cfg(any(test, feature = "apache-multipart-experimental"))]
use std::fs::File;
use std::io;
#[cfg(any(test, feature = "apache-multipart-experimental"))]
use std::io::{Read, Seek, SeekFrom};
#[cfg(any(test, feature = "apache-multipart-experimental"))]
use std::sync::{Arc, Mutex};
#[cfg(any(test, feature = "apache-multipart-experimental"))]
use std::time::SystemTime;

/// 共享文件句柄或内存，逻辑偏移由每次上传单独保存。
/// 对应 Java: me.chanjar.weixin.common.executor.CommonUploadRequestExecutorHttpComponentsImpl.InnerStreamBody
#[derive(Clone)]
pub(super) enum ApacheUploadSource {
    Memory(Bytes),
    #[cfg(any(test, feature = "apache-multipart-experimental"))]
    File {
        handle: Arc<Mutex<File>>,
        length: u64,
        modified: Option<SystemTime>,
    },
}

impl ApacheUploadSource {
    /// 接收普通文件，记录重放时校验的长度和可用的修改时间。
    #[cfg(any(test, feature = "apache-multipart-experimental"))]
    pub(super) fn file(file: File) -> io::Result<Self> {
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a regular upload file",
            ));
        }
        Ok(Self::File {
            handle: Arc::new(Mutex::new(file)),
            length: meta.len(),
            modified: meta.modified().ok(),
        })
    }

    /// 返回初始有效载荷长度，不含 multipart 包装。
    pub(super) fn len(&self) -> u64 {
        match self {
            Self::Memory(bytes) => bytes.len() as u64,
            #[cfg(any(test, feature = "apache-multipart-experimental"))]
            Self::File { length, .. } => *length,
        }
    }

    /// 从逻辑偏移读取一个分块，长度为零时只校验文件元数据。
    pub(super) async fn read(&self, offset: u64, size: usize) -> io::Result<Bytes> {
        match self {
            Self::Memory(bytes) => Ok(bytes.slice(offset as usize..offset as usize + size)),
            #[cfg(any(test, feature = "apache-multipart-experimental"))]
            Self::File { .. } => {
                let source = self.clone();
                tokio::task::spawn_blocking(move || source.read_file(offset, size))
                    .await
                    .map_err(io::Error::other)?
            }
        }
    }

    #[cfg(any(test, feature = "apache-multipart-experimental"))]
    fn read_file(&self, offset: u64, size: usize) -> io::Result<Bytes> {
        let Self::File {
            handle,
            length,
            modified,
        } = self
        else {
            return Err(io::Error::other("expected file source"));
        };
        // 定位与读取必须在同一临界区，防止并发发送共享系统文件游标。
        let mut file = handle
            .lock()
            .map_err(|_| io::Error::other("upload file lock poisoned"))?;
        let meta = file.metadata()?;
        if meta.len() != *length || meta.modified().ok() != *modified {
            return Err(io::Error::other("upload file changed"));
        }
        if size == 0 {
            return Ok(Bytes::new());
        }
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = vec![0; size];
        file.read_exact(&mut bytes)?;
        Ok(bytes.into())
    }
}
