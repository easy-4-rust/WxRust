# P0-17：WxJava / WxRust Multipart 原始请求差分

验证日期：2026-11-17。固定 Oracle 为 WxJava 4.8.4.B，commit `a49d6e1461752c06b752d2afd8aeeb7e6e78cefe`；Rust 分支 `feature/wxjava-1to1-phase1`。本报告只覆盖 MiniApp Media Upload 与 CommonUpload 的 Multipart 请求构造，不代表微信服务端业务处理已验证。

## 1. 验收口径：三个层次不得混用

| 层次 | 证据与判定 | 本轮结果 |
|---|---|---|
| 原始 HTTP / Multipart 字节 | 原始 HTTP header block、Content-Type 行、Multipart body 分别逐字节比较；所有字节必须一致才可称 Raw Wire equal | 4/4 DIFFERENT |
| MIME 语义 | 解析 Content-Disposition、字段名/文件名、Content-Type 参数、Part 顺序和 payload；不把 Boundary 随机值、Header 名大小写或 charset 大小写自动当作业务相同 | 3/4 EQUAL；Unicode case DIFFERENT |
| 业务行为 | 必须有真实服务端或可信契约/集成环境证据，证明服务端对请求的接受、字段解释、文件处理和业务结果一致 | UNVERIFIED |

比较器的 `forensic_only_boundary_substitution_equal` 仅用于定位差异来源，不参与 EQUIVALENT 判定。Loopback canned response 不会被当成业务行为证明。

## 2. 固定版本源码与 Boundary 算法

WxJava Oracle 固定在 4.8.4.B / `a49d6e1461752c06b752d2afd8aeeb7e6e78cefe`。该提交的 Maven dependency management 使用 Apache HttpClient 5.5.2。对该版本 `httpclient5-5.5.2.jar` 的 `MultipartEntityBuilder` 字节码检查确认：

- 默认 boundary 生成函数拼接 `httpclient_boundary_` 与 `UUID.randomUUID()`。
- `setMode(EXTENDED)` 对 `multipart/form-data` 选择 `HttpRFC7578Multipart`。
- 上传请求外层 Content-Type 带 `charset=ISO-8859-1`，并在 EXTENDED 模式下影响 filename / 字段参数的序列化。
- Boundary 示例形态：`httpclient_boundary_<UUID>`。

Reqwest 0.13.5 的 `FormParts::new()` 调用 `gen_boundary()`，使用四个 `fast_random()` 的 u64，格式为 `{a:016x}-{b:016x}-{c:016x}-{d:016x}`。其形态是四组 16 位十六进制数，不带 Apache 前缀，也不是 UUID 格式。

结论：两端都使用随机 boundary，单次独立请求不可能预期得到同一 boundary；同时两者生成算法/格式也不同。随机 boundary 不同本身不会导致 MIME 语义不同，但会导致 Content-Type 与 body 的原始字节不同。不得把替换 boundary 后的比较结果写成 Raw Wire 一致。

## 3. Header 序列化差异

### 3.1 外层 HTTP Header block

Java Adapter 增加 loopback TCP 前置代理，在请求进入 `HttpServer` 解析前捕获完整原始 Header block（CRLF CRLF 终止），保存为 `raw_header_block_hex`。比较器校验请求行 Method/Target、Content-Type 与 trace 对应、Content-Length 与 body 长度一致；不再使用 `HttpServer.getRequestHeaders()` 的规范化结果冒充原始 Header。

典型 Java Header（顺序/大小写按本轮真实抓包）：
- `Accept-Encoding: gzip, x-gzip, deflate`
- `X-WxRust-Dynamic: api-hook-v1`
- `X-WxRust-Probe: phase1`
- `X-WxRust-Trace: wp03`
- `Host: ...`
- `Content-Length: ...`
- `Content-Type: multipart/form-data; charset=ISO-8859-1; boundary=httpclient_boundary_<UUID>`
- `Connection: keep-alive`
- `User-Agent: Apache-HttpClient/5.5.2 (Java/17.0.12)`

典型 Reqwest Header：
- `content-type: multipart/form-data; charset=ISO-8859-1; boundary=<four-random-u64-groups>`
- `content-length: ...`
- 自定义动态/默认 Header（名称小写）
- `accept: */*`
- `host: ...`

因此 Raw Header block 不只是 Header 名大小写差异：Header 集合、默认值、顺序、User-Agent、Accept-Encoding、Connection、Content-Length 和 boundary 值均存在差异。HTTP Header 名大小写在 HTTP 语义层通常不敏感，但原始 Header block 仍然不同；Header 顺序和默认 Header 也保留为实际证据，不能从比较器中删除。

### 3.2 Multipart Part Header

- 文件 Part 的 ASCII 样本：双方 `Content-Disposition` 与 `Content-Type: application/octet-stream` 字段和值一致。
- CommonUpload ASCII 文本 Part：双方 Header 名均为 `Content-Type`，但 Java 输出 `charset=UTF-8`，Reqwest MIME 元数据输出 `charset=utf-8`。MIME charset token 大小写不敏感，因此 MIME 语义相同；原始 Header 字节不同。
- 早期 Rust 自定义 `HeaderMap` 方案会将字段名序列化为小写 `content-type`。已改为 Reqwest Part MIME 元数据，修复 Header 名大小写差异；不代表 charset 参数值已逐字节相同。
- 多字段 CommonUpload：已研究 Java `HashMap` bucket traversal 与 Gson JsonObject entry 顺序；Rust 侧增加 Java bucket-order 适配。三字段样本的 Part 顺序现与固定 Oracle 相同（description、title、scene），但 Header charset 仍有大小写差异，故 raw body 不同。

### 3.3 Unicode 参数序列化

Unicode 样本显示真实的 MIME 参数差异：

- Java EXTENDED / ISO-8859-1 路径将中文字段名按 ISO-8859-1 无法表示的字符替换为 `??`；文件名按 RFC 5987/PercentCodec 规则生成 ASCII percent-encoded filename 参数，并额外写入 filename* 参数。
- Reqwest 将中文字段名编码为 `name*=utf-8''...`，文件名以 UTF-8 字节直接出现在 quoted filename 值中。
- 两侧文件 payload 与文本 payload SHA256 相同，但字段名和文件名的解析结果不同；因此 MIME semantics 与 business payload comparison 均为 DIFFERENT。

不得为了让 Unicode fixture 通过而把 `??`、`name*=` 或 filename 规则强行归一成相同字段名；这会抹掉真实的 Java/Rust 差异。

## 4. 最新双运行时差分证据

报告目录：`artifacts/phase1-diff/http-multipart-p017-20261117-05/`。

| Fixture | Body bytes Java/Rust | MIME | Business payload | Raw capture |
|---|---:|---|---|---|
| Media Upload | 262 / 284 | EQUAL | EQUAL | DIFFERENT |
| Common Upload | 441 / 474 | EQUAL | EQUAL | DIFFERENT |
| Unicode Common Upload | 617 / 487 | DIFFERENT | DIFFERENT | DIFFERENT |
| Multi-field Common Upload | 754 / 809 | EQUAL | EQUAL | DIFFERENT |

- 四个场景 Java 与 Rust Adapter 均真实执行；Oracle build、Java Adapter build、Rust build、两端执行均成功。
- 最新报告 status 为 DIFFERENT，counts 为 4 DIFFERENT；这是预期的严格差分结果，不是测试基础设施失败。
- Boundary substitution diagnostic：Media Upload 为 true，其他 CommonUpload 样本为 false（charset 原始值大小写、Unicode 参数编码或其他 body 字节仍有差异）。此诊断只说明替换 boundary 后的剩余 body 字节是否一致，绝不影响 Raw Wire 判定。
- `business_behavior_status=UNVERIFIED`：Loopback server 返回 fixture 中的 canned response，没有模拟微信上传接口对 Multipart 参数的业务解释，不能据此宣称业务行为相同。

## 5. 代码与验证

- Rust `MediaUploadRequestExecutor`：CommonUpload 文本 Part 使用 MIME 元数据设置 Content-Type；字段顺序通过 Java HashMap bucket-order 适配；外层 Content-Type 继续保留 Apache charset 参数，但 boundary 仍由 Reqwest 生成。
- Java Oracle：增加原始 TCP Header block capture，避免把规范化后的 Header Map 当作原始网络字节。
- Python comparator：分别输出 raw header block、header name sequence、HTTP header semantics、raw Content-Type line、raw Part header fields、raw body、MIME semantics、business payload 与 business behavior status。
- Python Harness：56 项通过（包含 strict raw mismatch、boundary diagnostic 不可作为 pass、Header case、Unicode 参数、字段顺序和业务行为 UNVERIFIED 的回归）。
- Rust Workspace：最近一次完整回归 5042 passed / 0 failed / 1 ignored，215 result groups；`cargo check --workspace --all-targets --offline --locked` 与 `cargo fmt --all -- --check` 通过。
- `git diff --check` 通过。工作区仍 dirty；没有 commit、push、merge 或 release。

## 6. 尚未完成与下一步

1. 保持 P0-17 OPEN。当前不能标记 Raw Wire 一致，也不能标记业务行为一致。
2. 若需要评估更接近 Java 的 raw serializer，先做独立设计/原型：Boundary UUID 形态、外层 HTTP Header 默认项与顺序、Content-Type charset 原样大小写、RFC7578 EXTENDED 的 filename/name 参数、Part Header 与 CRLF。不得直接修改比较器来获得 GREEN。
3. 任何 serializer 方案都必须保留当前四个真实 fixture，并增加 ASCII/Unicode、空字段、多字段/重复字段、引号/反斜杠文件名、CRLF/二进制 payload 等测试；同时分别验证 MIME 和业务契约。
4. 要声称业务行为一致，需要真实微信测试环境或独立可信服务端契约验证，覆盖媒体上传与 CommonUpload 的字段解释、文件名、Content-Type、文件内容和响应。
5. 方法矩阵继续 VERIFIED=0；本轮不代表 WxJava/WxRust 全量迁移完成。
