# P0-17 第二阶段：Apache HC5 Multipart Serializer 独立原型

验证日期：2026-11-18

固定 Oracle：WxJava 4.8.4.B，commit a49d6e1461752c06b752d2afd8aeeb7e6e78cefe；Apache HttpClient 5.5.2。Rust：feature/wxjava-1to1-phase1。

本轮建立确定性 Multipart entity serializer，并新增显式 opt-in 的实验上传方法；默认上传执行器仍不切换。没有将 Raw Wire 或微信业务行为标记为一致。

## 1. 为什么需要独立 Serializer

Reqwest 0.13.5 的公开 reqwest::multipart::Form API：

- 有 boundary() -> &str getter；
- 没有公开 boundary setter；
- 内部 FormParts::new() 和 gen_boundary() 是私有实现；
- FormParts::new() 自动调用 gen_boundary()，生成四段随机 u64 十六进制 boundary。

因此不能通过公开 Reqwest Multipart API 将 boundary 设置为 Apache HttpClient 5.5.2 的 httpclient_boundary_<UUID>。如果要复现 Apache entity body，需要自己序列化 body，再用 Reqwest 的普通 RequestBuilder.body(bytes) 发送，而不是继续使用 RequestBuilder.multipart(form)。

Reqwest 另有 ClientBuilder.http1_title_case_headers()，但它只提供通用 Title-Case 序列化，不提供任意 Header 原始大小写和完整 Header 顺序控制。外层 HTTP Header block 仍不能据此宣称与 Apache 原始字节一致。

## 2. Java 确定性 Oracle

新增 tools/compat/http/java/MultipartSerializerOracle.java：

- 使用固定 Apache HttpClient 5.5.2 的 MultipartEntityBuilder；
- setMode(HttpMultipartMode.EXTENDED)；
- 使用 setBoundary(fixedBoundary)；
- 对文件 Part 使用 InputStreamBody + ContentType.DEFAULT_BINARY；
- 对文本 Part 使用 addTextBody(..., ContentType.TEXT_PLAIN.withCharset("UTF-8"))；
- 调用真实 HttpEntity.writeTo(ByteArrayOutputStream) 捕获完整 entity bytes。

重要边界：setBoundary(fixedBoundary) 是仅供 serializer probe 的测试注入。WxJava 生产上传路径不设置 boundary，而由 Apache 随机生成。这个 Oracle 用于验证 serializer 对固定 boundary 的逐字节编码，不伪称生产请求使用固定 boundary。

输入：tools/compat/http/multipart-serializer-fixtures.jsonl

Oracle 输出：tools/compat/http/multipart-serializer-golden.jsonl

Golden SHA256：

FF7D0C3ECCD00763DC3A1DB82AA47DB6BAFAB34CACA425BC1F02C3F60D6A6EE5

已重新编译并执行 Java Oracle：10 条 JSON 记录与仓库 golden 逐条结构化比较完全相同，包含 content_type、content_length、body_length、body_hex。Java 输出文件由 PowerShell UTF-8 BOM/换行包装后 SHA256 不同，因此不把输出文件哈希当作实体字节证据；真正的逐字节证据是每条记录的 body_hex 与 content_length。仓库 golden SHA256 为 `ff7d0c3eccd00763dc3a1db82aa47db6bafab34caca425bc1f02c3f60d6a6ee5`，工具目录与 Rust include_str! fixture 两份输入/Golden 文件哈希完全相同。

## 3. Rust Serializer 原型

新增 crates/wx-rust-common/src/util/http/apache_multipart_serializer.rs，通过 `#[cfg(any(test, feature = "apache-multipart-experimental"))]` 挂载到 HTTP 模块：

- 默认构建不编译该 serializer；单元测试构建会编译；
- 非测试构建只有显式启用 `apache-multipart-experimental` feature 才会编译；
- 不改变 MediaUploadRequestExecutor 的默认 `upload()` 实现；
- boundary 由调用方显式传入，便于固定边界 golden 比较；
- 分别生成 delimiter、Content-Disposition、Part Content-Type、payload、CRLF 和结束 boundary；
- 外层 Content-Type 按 Apache entity 输出：multipart/form-data; charset=ISO-8859-1; boundary=...

已复现的 Apache EXTENDED 参数规则：

1. Part 的 Content-Disposition 字段顺序为 name、filename、必要时 filename*。
2. name 参数按 ISO-8859-1 写出；无法表示的字符按 Apache CharsetEncoder 的替代行为写出 ?。
3. EXTENDED 模式的 filename 参数使用 RFC 5987 PercentCodec 编码。
4. filename 无法由 ISO-8859-1 表示时，Apache FormBodyPartBuilder 先生成 filename* 值，RFC7578 writer 再添加 UTF-8'' 前缀并编码该值；该双层编码行为已按真实 golden 复现。
5. 文本 Part 的 Content-Type 保留 charset=UTF-8 原始大小写。
6. 文件与文本 payload 以原始 bytes 写入，CRLF 不被替换或归一化。

安全边界：Rust 原型拒绝包含引号/控制字符的字段名，以及包含 CR/LF/NUL 的 Part Content-Type，避免生成不安全 Header。Apache 对这些无效元数据的行为不作为本轮兼容承诺；不能将安全拒绝说成逐字节一致。

## 4. 十组逐字节 Golden 结果

**10/10 exact entity bytes**

| Fixture | 验证重点 | 结果 |
|---|---|---|
| ascii-media-only | 单文件 Part | EXACT |
| ascii-common-one-field | 文件 + 单文本字段 | EXACT |
| ascii-common-multifield | 多字段顺序 | EXACT |
| unicode-name-and-filename | 中文字段名、filename、filename* | EXACT |
| quoted-backslash-filename | 引号、反斜杠文件名；CRLF 文本值 | EXACT |
| empty-field-value | 空文件 payload、空文本值 | EXACT |
| duplicate-field-names | 重复字段名及其顺序 | EXACT |
| latin1-name-and-filename | Latin-1 可表示的名称与文件名 | EXACT |
| crlf-filename | 文件名含 CRLF 的参数编码 | EXACT |
| supplementary-unicode | 补充平面字符、代理对替代行为 | EXACT |

输入与 golden 同时存放于：

- tools/compat/http/
- crates/wx-rust-common/tests/fixtures/

Python Harness 校验两份副本逐字节相同，防止 Java Oracle 和 Rust include_str! 使用不同的测试数据。

## 5. Reqwest 原始 Body 传输验证

新增 Reqwest 原始 Body / Interceptor 试验，并增加显式 opt-in 的实验上传路径：

- `reqwest_raw_body_path_transmits_hc5_entity_bytes_without_multipart_reencoding`：发送完整 serializer body，TCP 接收端逐字节核对 body 与 Content-Type。
- `reqwest_raw_body_path_runs_ordered_request_interceptors`：通过现有 `send_with_interceptors` 发送，验证自定义 Header 在线上出现、Content-Length 等于 body 字节长度、body 未被重编码。
- `common_upload_param_mapping_matches_hc5_multifield_golden`：从真实 `CommonUploadParam` / `CommonUploadData` 构造文件与表单字段，复用生产 Java HashMap bucket-order 函数，最终序列化结果与 Apache 多字段 golden 逐字节一致。
- `reqwest_interceptor_error_prevents_multipart_request_from_being_sent`：拦截器返回错误时，请求在网络 I/O 前失败，Loopback listener 未收到连接。
- `reqwest_raw_multipart_path_preserves_http_error_body_for_wx_error_mapping`：服务端返回 HTTP 503 + `errcode=40013`，保留响应体并由 `SimpleGetRequestExecutor::handle_response` 映射为 WxError 40013；这是上传执行器响应体解析行为，不代表通用 Pipeline 放弃非 2xx 检查。
- `reqwest_raw_stream_cancellation_closes_the_upload_connection`：发送流式 Body 的首块后取消上传，服务端观察到 EOF 且没有后续字节。
- `MediaUploadRequestExecutor::upload_with_apache_multipart_experimental`：仅启用 `apache-multipart-experimental` feature 时存在；使用 `httpclient_boundary_{UUIDv4}`，将 `CommonUploadParam` 映射为 Apache EXTENDED Parts，调用现有 `send_with_interceptors`。默认 `upload()` 仍走 Reqwest Form。
- `feature_gated_apache_upload_executor_sends_hc5_body_with_java_boundary_shape`：真实 Loopback 验证 boundary 前缀与 UUID 格式、body bytes、Content-Type、Content-Length、拦截器 Header 和成功响应。该测试没有把外层 Header block 与 Apache 判为相等。

这些试验证明 Reqwest 普通 Body + 现有 interceptor 链可承载 serializer bytes，Content-Length 正确；拦截器错误、微信错误响应体与取消行为有独立测试。实验上传方法生成 Apache 风格 UUIDv4 boundary，并使用当前 CommonUploadParam 的 Vec 数据。serializer 先把完整文件 payload 复制进 entity Vec，再释放原 param；发送时不再保留第二份，但序列化峰值内存仍暂时存在双份文件字节。**它们不证明外层 HTTP Header block 与 Apache 一致**：本轮没有控制 Reqwest 的完整 Header 顺序、原始大小写和全部默认 Header，也没有将其与 Java 原始 Header block 作相等判定。取消测试使用流式 Body 的人工分块，不等于实验上传方法或默认生产 Vec 上传路径已实现 Java InputStreamBody 的流式/内存语义。

## 6. 验证结果

- Java Oracle：重新编译并执行，10/10 JSON 记录与已保存 golden 结构化相等（包括完整 `body_hex`、Content-Type 与 Content-Length）；两份输入副本 SHA256 均为 `538738591458ec3f01954eb7ade09fa59e4bc7c563c21cb54c219a40d2020e65`，两份 golden 副本 SHA256 均为 `ff7d0c3eccd00763dc3a1db82aa47db6bafab34caca425bc1f02c3f60d6a6ee5`。
- Rust Serializer + Reqwest transport 专项：10 passed / 0 failed（10/10 fixed-boundary golden、CommonUploadParam 实际映射、raw body、Content-Length、Content-Type、interceptor、interceptor failure、503 WxError mapping、stream cancellation、安全拒绝）。
- 默认 Common crate 全量测试：315 passed / 0 failed / 0 ignored；启用 `apache-multipart-experimental` 后全量测试：316 passed / 0 failed / 0 ignored（额外包含 1 个 feature-gated 上传 Loopback 测试）。
- Python Compatibility Harness：57 passed / 0 failed。
- Feature-gated 实验上传 Loopback 测试：1 passed / 0 failed；启用 feature 的 Common crate 全量测试：316 passed / 0 failed / 0 ignored；默认 Common crate 全量测试：315 passed / 0 failed / 0 ignored。
- `cargo check --workspace --all-targets --offline --locked`：默认 feature 组合 exit 0；`cargo clippy -p wx-rust-common --all-targets --all-features --offline --locked -- -D warnings`：exit 0（包含实验 feature）。
- `cargo fmt --all -- --check` 与 `git diff --check` 均 exit 0。
- `crates/wx-rust-common/Cargo.toml` 新增非默认 feature `apache-multipart-experimental` 和 optional `uuid` v4 依赖；Cargo.lock 无变化。默认 `upload()` 行为未改变。

## 7. 结论与剩余工作

本轮证明的是：

- 在固定 boundary 条件下，Rust 独立 serializer 对 Apache HttpClient 5.5.2 的 Multipart entity body 达到 10/10 逐字节一致；从真实 CommonUploadParam 到 Part 列表的映射也命中 Apache 多字段 golden；Java Oracle 已重新编译/执行并复核 10/10 golden；
- Reqwest 普通 Body + `send_with_interceptors` 路径能够无重编码发送该 entity body，Content-Length 正确；拦截器成功/失败、503 微信错误体映射、流式取消均有专项测试；
- 新增的实验上传方法使用 Apache 风格 `httpclient_boundary_{UUIDv4}`，但独立运行生成的 UUID 值不会相同；它也没有复现 Apache 完整 HTTP Header block。默认 Reqwest Multipart 仍使用自己的随机 boundary，默认上传方法保持不变；
- P0-17 原始真实双运行时 Raw Wire 仍是 4/4 DIFFERENT；
- MIME 语义仍按上一轮真实请求结果 3/4 EQUAL，Unicode 场景仍 DIFFERENT；
- 微信真实业务行为仍为 UNVERIFIED；
- 方法矩阵 VERIFIED 仍为 0。

**P0-17 保持 OPEN。** 已有显式 opt-in 的 `apache-multipart-experimental` 上传方法，但默认 `upload()` 未切换，也未把该方法与 Java 的完整原始 Header block 做双运行时比较。下一步应将实验方法接入 Java/Rust 双 Loopback 差分，检查完整 Header block、随机 Boundary 格式、Content-Length、拦截器顺序、错误类别与取消资源清理；并评估 Vec serializer 的峰值内存与 Java InputStreamBody 流式语义。生产默认切换必须单独批准。固定 boundary golden 不能替代真实随机 boundary 的 Raw Wire 差分，MIME 语义也不能替代业务行为验证。

未 commit、push、merge 或 release。
