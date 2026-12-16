# P0-17 第六阶段 · 小程序媒体文件直接上传

2026-12-16 · OpenSpec 变更 `wxjava-1to1-migration-closure`。P0-17 保持 **OPEN**。真实微信业务行为为 **UNVERIFIED**。

## 调用方式

在 `wx-rust-miniapp` 上启用 `apache-multipart-experimental` 后，显式构建媒体服务。保留主服务的强引用直到上传结束。现有 `service.media_service()`、`WxMaMediaServiceImpl::new` 和字节上传入口仍沿用原有策略。

```rust
use std::sync::Arc;
use wx_rust_miniapp::api::{WxMaMediaService, WxMaService};
use wx_rust_miniapp::api::r#impl::WxMaMediaServiceImpl;

// service 为调用方持有的 Arc<dyn WxMaService>，path 为本地普通文件路径。
let media = WxMaMediaServiceImpl::new_with_apache_file_upload_experimental(
    Arc::downgrade(&service),
);
let result = media.upload_media("image", path).await?;
```

路径上传在 Tokio 阻塞线程池中预检普通文件并打开一次。后续通过已打开的文件句柄分块读取，每块最多 64 KiB。使用原服务的客户端、拦截器、令牌和重试循环。实验入口直接调用实验执行器，有自定义 `WxMaService::upload` 覆写的应用应单独评估该差异。回环适配器遇到退回内存上传会报错。每次发送均检查上传体的文件来源并核对回环 POST 次数。

## 路径替换与峰值工作集

Windows 父进程在独立目录准备文件，子进程使用真实的 `WxMaServiceImpl` 和上述入口。首次 POST 后，回环服务器将文件改名，在原路径写入不同内容，再返回 40001。客户端刷新一次令牌后重放。七轮中共 14 次 POST，均核对了文件名、媒体类型、令牌、实体长度、文件字节及结束边界。每轮两次文件摘要一致、随机边界不同，最终均解析出预期媒体 ID。

| 文件大小 | 独立客户端进程数 | 峰值工作集中位数 |
|---|---:|---:|
| 0 MiB | 1 | 9.46 MiB |
| 8 MiB | 3 | 9.29 MiB |
| 64 MiB | 3 | 9.38 MiB |

这些数字包含小程序服务、上传及刷新重放，排除父进程生成测试文件的开销。[第五阶段](wp03-multipart-disk-stream-2026-12-15.md)仅测了底层发送器。两组测量范围不同，结果不能外推至多路并发。

原文件的内容在上传及重试期间应保持不变。长度和修改时间校验不能识别所有同长度改写。路径预检能拒绝已有的特殊文件，无法保证预检与打开之间路径不被替换。测试环境为 Windows，未实测 Unix 命名管道。

## 双运行时核对

沿用上一阶段的 7 个样本，另加入媒体服务的 40013、HTTP 503、40001 刷新三种场景。以固定的 WxJava 4.8.4.B 为对照。分别用磁盘、实验内存和默认模式调用 `tools/compat/run_http_diff.py`。磁盘模式下，媒体入口直接打开原始样本，普通表单仍由适配器先将样本写入临时文件。

| 核对项 | 实验文件 | 实验内存 | 默认 |
|---|---:|---:|---:|
| 正常上传 MIME 相符 | 4/4 | 4/4 | 3/4 |
| 媒体 40013 | 40013 | 40013 | 40013 |
| 媒体 503 携带 40013 | http_status | http_status | 40013 |
| 原始请求严格相同 | 0/10 | 0/10 | 0/10 |

两条实验路径的四组正常上传均与 Java 业务载荷相符。外层请求头和随机 boundary 仍有差异。媒体令牌过期时 Java 取得两次令牌，只发送一次 POST，随后抛出 `ClosedChannelException`。Rust 发送两次 POST 并成功，保留 ADAPTED。未放宽原始比较规则，未更改方法矩阵。

## 复核依据

- [逐例结果、附加样本与测量数据](wp03-multipart-direct-media-2026-12-16.jsonc)。复跑时将 `additional_media_fixtures` 的三个对象逐行追加到[第五阶段样本](wp03-multipart-disk-stream-2026-12-15.md)的副本中。每种模式使用独立的空输出目录。
- 原始报告位于 `artifacts/phase1-diff/http-multipart-p017-20261216-{file-01,hc5-01,default-02}/`。默认模式首轮因 Windows 链接器 LNK1104 无法打开示例程序而中止，改用另一构建目录重跑。最终三组源码哈希及逐例结果已从原始日志复核。
- 本机 `D:\build\wxrust-p017-20261214` 中保留 `media_probe.rs`、`media_probe.py` 与 `stage6-matrix.jsonl`。探针独立于常规回归。
- 工作区默认测试 5052 项通过，0 失败，忽略 1 项 CP attachment_builder 文档测试。小程序示例实验模式 7 项、默认模式 1 项和 Python 65 项通过。实验示例 Clippy 严格检查、工作区格式、Git 差异检查和 OpenSpec 严格验证通过。
