# P0-17 第五阶段 · 文件句柄上传与外层请求头

2026-12-15 · OpenSpec 变更 `wxjava-1to1-migration-closure`，P0-17 保持 **OPEN**。默认上传继续使用 Reqwest Form。实验功能需要同时启用 `apache-multipart-experimental` 和显式的实验上传入口。

## 已验证的范围

`ApacheUploadBody::from_file` 接收已打开的普通文件、文件字段名、展示文件名和表单字段。将返回的上传体传给 `upload_prepared_apache_multipart_experimental`。重试时克隆上传体，复用同一文件句柄，逻辑偏移各自从零开始。定位和读取共用一把锁，文件操作交给 Tokio 阻塞线程池，按需读取，每块最多 64 KiB。请求长度按前缀、初始文件长度、后缀计算。

- 重放前、分块读取时和发送结束边界前校验文件长度及可用的修改时间。交替消费两个流时读到相同内容。截短文件后，未读完的流报错并终止，再次重放在发出请求前失败。
- 调用方须保持文件内容不变，避免通过其他句柄副本移动游标。元数据校验无法发现所有同长度改写。取消后已经调度的阻塞读取仍可能完成。32 MiB 回环用例在接收文件数据后取消，内存与磁盘来源均观察到连接关闭且文件未传完。
- 差分工具从 JSONL 解码字节，媒体服务仍会完整读取样本，适配器将样本写到临时文件后释放输入字节。每次实验执行都核对实际上传体来源，计数须与回环捕获的 API 请求数相同。以下工作集测量独立于该样本准备流程。

## 独立客户端工作集

Windows 上由父进程准备文件，子进程直接打开文件并重用同一上传体连续发送两次。回环端检查长度、文件逐字节内容、结束边界、两次摘要相等及不同的随机边界。每次采样启动新客户端，读取进程峰值工作集。14 次上传全部通过。

| 文件大小 | 进程数 | 峰值工作集中位数 |
|---|---:|---:|
| 0 MiB | 1 | 8.30 MiB |
| 8 MiB | 3 | 8.03 MiB |
| 64 MiB | 3 | 8.09 MiB |

[第四阶段](wp03-multipart-status-replay-2026-12-14.md)同机内存来源的 64 MiB 样本为 71.76 MiB。测量只覆盖单路发送、小型表单元数据和指定尺寸，不代表默认媒体入口、并发负载或系统文件缓存的内存上限。

## 双运行时差分

在固定的 WxJava 4.8.4.B 基线上分别运行默认、实验内存、实验磁盘三组。每组四个正常上传、两个错误和一次令牌刷新。严格结果均为 7 个 DIFFERENT，三组共 21 个，基础设施错误为 0。以保存的 stdout 重新运行比较器，逐例结果及源码摘要均与最终报告一致。

| 场景 | 实验内存及实验磁盘与 Java 的比较 |
|---|---|
| 媒体、普通表单、Unicode、多字段 | 每组 MIME 及业务载荷各 4/4 一致，原始请求 0/4 一致 |
| 40013 | 均返回业务错误 40013 |
| 503 携带业务错误 | 均归类为 `http_status` |
| 40001 后成功响应 | 双方各取令牌两次。Java 只发送一次 POST，之后抛出 `ClosedChannelException`。Rust 发送两次 POST 并成功，保留 ADAPTED |

默认路径正常样本 MIME 为 3/4，Unicode 样本存在差异，503 仍返回业务错误 40013。

磁盘模式 7 组外层头对照中，Java 独有 `Accept-Encoding`、`Connection`、`User-Agent`，Rust 独有 `Accept`，公共头还存在大小写和顺序差异。两端独立生成随机 boundary。前六组仅在取证副本中替换 boundary 后实体相同。未改写原始请求、伪装客户端标识或放宽比较器。真实微信业务行为保持 UNVERIFIED。

## 证据与复跑

- [机器证据](wp03-multipart-disk-stream-2026-12-15.jsonc)记录各场景、采样值及哈希。最终原始报告位于 `artifacts/phase1-diff/http-multipart-p017-20261215-{file,hc5,default}-02/`。文件模式首轮在修改测试代码时触发源码变化检查，已排除。
- 复用[第三阶段环境](wp03-multipart-dual-runtime-2026-12-14.md#如何复跑)，按顺序合并 `multipart-phase1-fixtures.jsonl` 和 `multipart-error-fixture.jsonl`，使用 `tools/compat/run_http_diff.py`。磁盘模式传 `--apache-multipart-file`，内存模式传 `--apache-multipart-experimental`，默认不传这两个参数。每次使用独立的空输出目录。
- 独立客户端与 Windows 采样程序保留于本机 `D:\build\wxrust-p017-20261214\disk_probe.rs` 和 `disk_probe.py`，使用最终磁盘模式构建的依赖。常规测试不依赖这些本机探针。

## 回归结果

默认工作区 5052 项通过，0 失败，忽略 1 项 CP attachment_builder 文档测试。单独启用实验功能后，Common 322 项、小程序示例 5 项通过。默认示例 1 项及 Python 65 项通过。实验 Common 全目标与实验示例的 Clippy 严格检查、工作区格式、OpenSpec 严格校验及 Git 差异检查均通过。
