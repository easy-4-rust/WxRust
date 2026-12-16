use std::sync::Arc;

use super::apache_upload_source::ApacheUploadSource;
use bytes::Bytes;
use futures_util::stream::{self, Stream};

use super::apache_multipart_serializer::{validate_boundary, write_end, write_part_header};
use super::media_upload_request_executor::java_hashmap_iteration_order;
use crate::bean::CommonUploadParam;

const FILE_CHUNK_SIZE: usize = 64 * 1024;

/// 可重放的分段上传数据。令牌刷新时仅复制共享引用。
/// 对应 Java: me.chanjar.weixin.common.executor.CommonUploadRequestExecutorHttpComponentsImpl.InnerStreamBody
#[derive(Clone)]
pub struct ApacheUploadBody {
    name: String,
    filename: String,
    content: ApacheUploadSource,
    fields: Arc<[(String, String)]>,
}

impl From<CommonUploadParam> for ApacheUploadBody {
    fn from(param: CommonUploadParam) -> Self {
        Self {
            name: param.name,
            filename: param.data.file_name.unwrap_or_else(|| "file".to_owned()),
            content: ApacheUploadSource::Memory(param.data.content.into()),
            fields: param
                .form_fields
                .map(java_hashmap_iteration_order)
                .unwrap_or_default()
                .into(),
        }
    }
}

impl ApacheUploadBody {
    /// 接收文件字段名、展示文件名、已打开的普通文件及文本字段，返回可重放的上传体或文件错误。
    /// 从文件开头读取，调用方须保证发送及重试期间不修改文件或通过副本操作游标。
    /// 对应 Java: CommonUploadRequestExecutorHttpComponentsImpl.InnerStreamBody
    #[cfg(any(test, feature = "apache-multipart-experimental"))]
    pub fn from_file(
        name: impl Into<String>,
        filename: impl Into<String>,
        file: std::fs::File,
        fields: std::collections::HashMap<String, String>,
    ) -> std::io::Result<Self> {
        Ok(Self {
            name: name.into(),
            filename: filename.into(),
            content: ApacheUploadSource::file(file)?,
            fields: java_hashmap_iteration_order(fields).into(),
        })
    }

    /// 返回本次上传是否从已打开的文件句柄读取，用于核对重放时的数据来源。
    #[cfg(any(test, feature = "apache-multipart-experimental"))]
    pub fn is_file_backed(&self) -> bool {
        matches!(self.content, ApacheUploadSource::File { .. })
    }

    /// 按本次请求的边界构造前后缀，返回实体总长度和按需读取的分块流。
    pub(super) async fn into_segments(
        self,
        boundary: &str,
        preserve_names: bool,
    ) -> Result<(u64, impl Stream<Item = std::io::Result<Bytes>> + use<>), String> {
        validate_boundary(boundary)?;
        let mut prefix = Vec::new();
        write_part_header(
            &mut prefix,
            boundary,
            &self.name,
            Some(&self.filename),
            "application/octet-stream",
            preserve_names,
        )?;
        let mut suffix = Vec::from(&b"\r\n"[..]);
        for (name, value) in self.fields.iter() {
            write_part_header(
                &mut suffix,
                boundary,
                name,
                None,
                "text/plain; charset=UTF-8",
                preserve_names,
            )?;
            suffix.extend_from_slice(value.as_bytes());
            suffix.extend_from_slice(b"\r\n");
        }
        write_end(&mut suffix, boundary);

        // 忽略可能过期的 length 元数据，只根据前后缀和文件实际字节数计算 Content-Length。
        let file = self.content;
        let length = file
            .len()
            .checked_add(prefix.len() as u64)
            .and_then(|n| n.checked_add(suffix.len() as u64))
            .ok_or("multipart content length overflow")?;
        file.read(0, 0).await.map_err(|e| e.to_string())?;
        // 不预读下一块。失败后 try_unfold 终止，禁止再输出结束边界。
        let state = (
            file,
            0u64,
            Some(Bytes::from(prefix)),
            Some(Bytes::from(suffix)),
        );
        let segments = stream::try_unfold(
            state,
            |(file, mut offset, mut prefix, mut suffix)| async move {
                let chunk = if let Some(header) = prefix.take() {
                    header
                } else if offset < file.len() {
                    let size = (file.len() - offset).min(FILE_CHUNK_SIZE as u64) as usize;
                    let data = file.read(offset, size).await?;
                    offset += size as u64;
                    data
                } else if let Some(end) = suffix.take() {
                    file.read(offset, 0).await?;
                    end
                } else {
                    return Ok(None);
                };
                Ok(Some((chunk, (file, offset, prefix, suffix))))
            },
        );
        Ok((length, segments))
    }
}

#[cfg(test)]
mod tests {
    use super::{ApacheUploadBody, ApacheUploadSource};
    use crate::bean::{CommonUploadData, CommonUploadParam};
    use futures_util::StreamExt;
    use serde_json::Value;

    #[tokio::test]
    async fn disk_replays_have_independent_offsets_and_detect_truncation() {
        use std::io::Write;
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&vec![1; 65536]).unwrap();
        file.write_all(&[2]).unwrap();
        let writer = file.try_clone().unwrap();
        let upload =
            ApacheUploadBody::from_file("media", "example.bin", file, Default::default()).unwrap();
        assert!(upload.is_file_backed());
        let (length, a) = upload.clone().into_segments("abc", false).await.unwrap();
        let (_, b) = upload.clone().into_segments("abc", false).await.unwrap();
        futures_util::pin_mut!(a, b);
        let header = a.next().await.unwrap().unwrap();
        assert_eq!(b.next().await.unwrap().unwrap(), header);
        for stream in [&mut a, &mut b] {
            assert_eq!(stream.next().await.unwrap().unwrap(), vec![1; 65536]);
        }
        assert_eq!(&a.next().await.unwrap().unwrap()[..], &[2]);
        assert_eq!(
            length,
            (header.len() + 65537 + a.next().await.unwrap().unwrap().len()) as u64
        );
        assert!(a.next().await.is_none());
        writer.set_len(0).unwrap();
        assert!(b.next().await.unwrap().is_err());
        assert!(b.next().await.is_none());
        assert!(upload.into_segments("abc", false).await.is_err());
    }

    #[tokio::test]
    async fn retries_share_original_large_file_and_are_bounded() {
        let file = vec![0x5a; 8 * 1024 * 1024 + 17];
        let start = file.as_ptr();
        let size = file.len();
        let mut data = CommonUploadData::new(Some("large.bin".into()), file);
        data.length = 1;
        let upload = ApacheUploadBody::from(CommonUploadParam::new("media", data));
        assert!(!upload.is_file_backed());
        for boundary in ["first", "second"] {
            let (length, chunks) = upload.clone().into_segments(boundary, false).await.unwrap();
            futures_util::pin_mut!(chunks);
            let prefix = chunks.next().await.unwrap().unwrap();
            let mut offset = 0;
            while offset < size {
                let chunk = chunks.next().await.unwrap().unwrap();
                assert!(!chunk.is_empty() && chunk.len() <= 64 * 1024);
                assert_eq!(chunk.as_ptr(), start.wrapping_add(offset));
                offset += chunk.len();
            }
            assert_eq!(offset, size);
            let suffix = chunks.next().await.unwrap().unwrap();
            assert_eq!(length, (prefix.len() + size + suffix.len()) as u64);
            assert!(chunks.next().await.is_none());
        }
    }

    #[tokio::test]
    async fn default_names_are_distinct_and_cannot_inject_part_headers() {
        let mut fields = std::collections::HashMap::new();
        fields.insert("描述".into(), "one".into());
        fields.insert("标题".into(), "two".into());
        fields.insert("a\"\r\nX-Injected: yes".into(), "".into());
        let body = ApacheUploadBody::from(CommonUploadParam::with_form_fields(
            "媒体",
            CommonUploadData::new(Some("a\r\nb.bin".into()), vec![]),
            fields,
        ));
        let (length, chunks) = body.into_segments("probe", true).await.unwrap();
        futures_util::pin_mut!(chunks);
        let mut entity = Vec::new();
        while let Some(chunk) = chunks.next().await {
            entity.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(length, entity.len() as u64);
        let text = String::from_utf8(entity).unwrap();
        for encoded in [
            "%E5%AA%92%E4%BD%93",
            "%E6%8F%8F%E8%BF%B0",
            "%E6%A0%87%E9%A2%98",
            "a%22%0D%0AX-Injected%3A%20yes",
        ] {
            assert!(
                text.contains(&format!("name*=utf-8''{encoded}\r\n"))
                    || text.contains(&format!("name*=utf-8''{encoded}; filename="))
            );
        }
        assert!(text.contains("filename=\"a%0D%0Ab.bin\""));
        assert!(!text.contains("\r\nX-Injected:"));
    }

    #[tokio::test]
    async fn segmented_entity_matches_all_ordered_java_golden_records() {
        let inputs = include_str!("../../../tests/fixtures/hc5-multipart-serializer-inputs.jsonl");
        let goldens = include_str!("../../../tests/fixtures/hc5-multipart-serializer-golden.jsonl");
        assert_eq!(inputs.lines().count(), 10);
        assert_eq!(goldens.lines().count(), 10);
        for (row, answer) in inputs.lines().zip(goldens.lines()) {
            let input: Value = serde_json::from_str(row).unwrap();
            let golden: Value = serde_json::from_str(answer).unwrap();
            assert_eq!(input["id"], golden["id"]);
            // 直接保留 Oracle 给定的字段顺序和重复项；CommonUploadParam 的 Map 不支持重名字段。
            let body = ApacheUploadBody {
                name: input["file_field_name"].as_str().unwrap().into(),
                filename: input["file_name"].as_str().unwrap().into(),
                content: ApacheUploadSource::Memory(
                    hex::decode(input["file_bytes_hex"].as_str().unwrap())
                        .unwrap()
                        .into(),
                ),
                fields: serde_json::from_value::<Vec<(String, String)>>(
                    input["form_fields"].clone(),
                )
                .unwrap()
                .into(),
            };
            let (length, segments) = body
                .into_segments(input["boundary"].as_str().unwrap(), false)
                .await
                .unwrap();
            futures_util::pin_mut!(segments);
            let mut entity = Vec::new();
            while let Some(chunk) = segments.next().await {
                entity.extend_from_slice(&chunk.unwrap());
            }
            assert_eq!(length, golden["content_length"].as_u64().unwrap());
            assert_eq!(entity.len() as u64, length);
            assert_eq!(hex::encode(entity), golden["body_hex"], "{}", input["id"]);
        }
    }
}
