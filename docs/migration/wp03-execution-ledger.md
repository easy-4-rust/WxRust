# SDD ledger — plan: docs/superpowers/plans/2026-11-11-wp03-differential-harness.md

## 2026-11-11 首批执行

- 执行位置：既有 feature/wxjava-1to1-phase1；HEAD bc5dbb7ab7bfa7f4e236e9907411edde42e5f0bc。保护先前未提交改动，不切换到缺少这些改动的新 worktree。
- Pre-flight: T016协议→Java/Rust Adapter→T018比较器，三者共用 id/operation/result.kind。输出缺失/重复/非法字段视为INFRA_ERROR，不能作为SDK行为一致。
- Ruling: 原计划范围大，本轮只完成 Common错误解析和Pay Map签名的可运行闭环；HTTP/CP Native真实差分仍留待验证，不以模拟实现凑完成数。
- Task A complete: comparator 12项初始RED（未实现）→12项GREEN；协议/来源审查再增加测试，观察3项RED后修复，最终18项GREEN。
- Task B complete: Java固定SHA clean package成功（Surefire跳过），两侧SDK实际执行27条共享输入；基线19一致/8差异。
- Task C complete (bounded): Pay UTF-16排序回归2失败→2通过；重新运行两侧SDK后21一致/6差异。Common未更改，6失败样本保留。
- Task D complete: cargo test --workspace --offline --locked从完整日志统计5007通过、0失败、1忽略；fmt/check/all-feature Clippy通过。源集合前后哈希一致。
- Task E complete: 协议README、机器证据JSON、四份原始输出JSONL、样本快照与验证报告已保存；方法矩阵未升级VERIFIED。
- Ruling: 历史1298测试数是截断摘要，不当作全量总数；README/P0报告已注明更正。
- No commit / push / publish performed.

## 2026-11-11 待办快照（历史）

当时的 Common WxError 差异已在 2026-11-12 第二轮分阶段处理；HTTP POST / Token Replay 已在 2026-11-13 第三轮完成一个真实差分场景。后续未完成项以最新技术报告为准。
## 2026-11-12 第二轮：Common WxError 行为差分与错误模型

- Oracle 仍固定 WxJava 4.8.4.B `a49d6e1`，测试工作区仍为 `feature/wxjava-1to1-phase1`；保留全部既有未提交改动。
- 直接对照 Java `WxErrorAdapter` 与 `GsonHelper`，新增 Rust serde `errcode`/`errmsg` 基本类型转换；3 个 Rust 测试实际 RED → GREEN，真实 Java/Rust 原始 27 fixtures 从 21/6 提升为 24 一致/3 差异。
- 对于 malformed JSON、root null、root array 的 Java 抛异常与 Rust 老入口返回 -99 不等价，决定保留现有 `Self` 返回接口，新增 `try_from_json*` 返回 `Result<WxError, WxErrorParseError>`。6 个 Rust fallible 测试先编译 RED 后 6/6 GREEN。
- 扩展 Fixture 至 30 条，其中额外三个显式 `error_category` 比较样本验证新 fallible API 与真实 Java 异常的类别一致，不冒充异常类型/消息相同；最终双运行时结果 24 个 JSON 值严格一致、3 个错误类别一致、3 个旧 API 行为 DIFFERENT，整体退出码 1 正常保留。
- 比较器/Runner 自测从 18 增加到 21 项，拒绝缺失的错误类别以及 exception 对 value 的伪等价；运行结果 21/21 passed。
- 全量回归第一次发现小程序投诉查询 Mock 未接管 Token 刷新 URL，导致本应保留的 40001 被 HTTP 失败掩盖。修复测试 Mock 而非放松生产代码：本地 Token endpoint、2 次 Token + 2 次业务请求断言；定向测试 PASS。
- 全 Workspace 第二次验证 PASS：`cargo test --workspace --offline --locked` 5018 passed / 0 failed / 1 ignored，214 summary groups；`cargo fmt`、all-targets `cargo check`、all-features 严格 Clippy 均 exit 0；源集合哈希与最终双运行时结果一致。
- `cargo llvm-cov --package wx-rust-common --summary-only --offline --locked` PASS。仅 Common 包 Regions 91.08%、Functions 72.30%、Lines 93.20%，不可推广到 Workspace。
- 机器审计 `docs/verification/wp03-common-error-2026-11-12.json`，原始双方输出 `docs/verification/wp03-evidence-2026-11-12/`，完整日志 `artifacts/phase1-diff/common-validation-20261112-02/`，技术总结 `docs/verification/wp03-common-error-2026-11-12.md`。
- 不更新 `METHOD_COMPATIBILITY_MATRIX.csv` 的 `VERIFIED=0`；下一个任务仍是 Common HTTP/Token 错误传播、重试行为和副作用的真实双运行时差分，以及 Pay V3 / CP Native 专项。
- No commit / push / publish performed.
## 2026-11-13 第三轮：Common HTTP POST / Token Replay 真实差分

- Oracle：WxJava 4.8.4.B `a49d6e1461752c06b752d2afd8aeeb7e6e78cefe`；Rust 仍在 `feature/wxjava-1to1-phase1`，HEAD `bc5dbb7`，保护所有先前 dirty changes。
- 新增独立 Runner `tools/compat/run_http_diff.py`，不修改既有 Common Error / Pay Runner。Java Adapter 调用真实 `WxMaServiceImpl.post()`；Rust Adapter 调用真实 `WxMaService::post()`，两端都只访问 loopback server。
- 源码核实：Java `WxMaServiceImpl` extends `WxMaServiceHttpComponentsImpl`；`HttpComponentsSimplePostRequestExecutor` 以 `ContentType.APPLICATION_JSON.withCharset(StandardCharsets.UTF_8)` 创建 StringEntity。Java 实际 wire header 为 `application/json; charset=UTF-8`。
- RED：两端均真实执行 4 次请求（GET T1、POST T1→40001、GET T2、POST T2→成功），Method、Raw Target、Body、结果、Token/API 次数都一致；唯独 Rust API POST 缺少 Content-Type，真实差分 1/1 DIFFERENT。
- 先在 `execute_pipeline_test.rs` 增加 header assertion，实际 RED（headers=[]）；随后最小修改 Common `execute_pipeline_inner()`：Text body 增加 JSON UTF-8 Content-Type；None 继续 GET；Bytes 不推断文本 Content-Type。
- GREEN：定向 Pipeline 测试 8/8 passed；真实双运行时 HTTP 请求轨迹严格相等 1/1 EQUIVALENT，Token GET 2 次、API POST 2 次，返回体相同。
- Runner/fixture 测试 26/26 passed。Java class provenance 检查实际 Common `WxError` 与 MiniApp `WxMaServiceImpl` class 目录；固定 Oracle class SHA、Rust binary SHA、source/fixture SHA 均记录。
- 完整验证：fmt/check/strict all-feature Clippy 均 exit 0；`cargo test --workspace --offline --locked` 5018 passed、0 failed、1 ignored（214 summary groups）；`cargo llvm-cov --package wx-rust-common --summary-only --offline --locked` 行 93.11%、函数 72.30%、Region 91.01%。
- 最终 source SHA256：`682a43bb309cec21e25c51f2f70eca5b034b82e13c16d5403386dcdd9d5ab5c0`，HTTP GREEN 差分报告与完整验证前后 hash 相同。
- 机器报告 `docs/verification/wp03-common-http-2026-11-13.json`；技术报告 `docs/verification/wp03-common-http-2026-11-13.md`；可携带原始证据 `docs/verification/wp03-http-evidence-2026-11-13/`；本地完整日志 `artifacts/phase1-diff/http-validation-20261113-01/`。
- 范围限制：只证明 MiniApp POST + Token 40001 单次刷新/重放这一条路径；普通 API GET、任意自定义 Headers、非 2xx、空响应/XML、multipart/binary、并发/取消/超时/跨实例一致性、CP Native、Pay V3 仍未验证。方法矩阵继续 `VERIFIED=0`。
- No commit / push / merge / publish performed.
## 2026-11-13 第四轮：Common HTTP GET / 非 2xx / 空响应真实差分

- 保持既有 dirty checkout：`feature/wxjava-1to1-phase1` / `bc5dbb7`；固定 WxJava Oracle `a49d6e1461752c06b752d2afd8aeeb7e6e78cefe`；所有流量只到 127.0.0.1。
- Runner 扩展为 4 个共享真实场景，trace 记录 request method/raw target/headers/body + response status/body + 顺序和调用次数；支持字符串响应与 `{status, body}` 响应 fixture。`http_error` 比较类别+完整轨迹/次数，原始异常类型和消息保留。
- GET Query RED：Java `BaseWxMaServiceImpl.executeInternal` 先注入 access_token，`SimpleGetRequestExecutor` 后追加 queryParam；旧 Rust 顺序相反。保留 RED 真实请求轨迹，新增 Common `execute_pipeline_with_refresh_and_query`，MiniApp GET 通过该入口构造 URL；T1 40001 刷新 T2 后重放仍保持同一顺序，GREEN。
- HTTP 503 RED：Java `HttpResponseException` 被 WxRuntimeException 包装；旧 Rust 忽略 `TransportResponse.status`，将 Body 中 `errcode=0` 作为成功。Common Pipeline 在 JSON parse 前拒绝 status >=300，GREEN 错误类别 http_status + 轨迹一致。
- 空 Body RED：Java 实际 NullPointerException（Gson 返回 null 后访问 WxError），旧 Rust 返回 WxError(-99)。Common Pipeline 在 JSON parse 前拒绝 empty body，返回 Runtime response failure，GREEN 类别 empty_response_runtime + 轨迹一致。
- 最终 4 场景 4/4 EQUIVALENT：POST + GET 两个完整 JSON/trace；503 + empty 两个显式错误类别/完整 trace。跨语言异常 class/message 不宣称相同。
- RED 证据：`http-get-query-replay-red-20261113-01`（1 EQUIVALENT / 1 DIFFERENT）；`http-status-empty-red-20261113-01`（2 EQUIVALENT / 2 DIFFERENT）。GREEN：`http-status-empty-green-20261113-01`（4/4 EQUIVALENT）。
- Harness 32 passed；Common Pipeline 11 passed；fmt/check/strict all-feature Clippy exit 0；Workspace 5021 passed / 0 failed / 1 ignored（214 summary groups）。
- `cargo llvm-cov --package wx-rust-common --summary-only --offline --locked`：仅 Common 单包 lines 93.03%、functions 72.81%、regions 91.02%。
- 源集合 SHA256（双运行时 GREEN 与全量验证前后相同）：`446c15e11cfb4b23295d8b51855c2700bdae9dfe33c247c0bc212871285e791b`。
- 机器摘要 `docs/verification/wp03-common-http-get-status-2026-11-13.json`；技术报告 `docs/verification/wp03-common-http-get-status-2026-11-13.md`；可携带 33 份原始证据 `docs/verification/wp03-http-get-status-evidence-2026-11-13/`；完整本地日志 `artifacts/phase1-diff/http-get-status-validation-20261113-01/`。
- 未覆盖：任意自定义 Header、3xx/1xx、Token endpoint 非 2xx、XML、multipart/binary/streaming、并发/取消/超时/跨实例 single-flight、CP Native、Pay V3、完整模块/方法一比一。方法矩阵仍 `VERIFIED=0`。
## 2026-11-13 第五轮：Client default Headers / SimplePost XML 真实差分

- Oracle 仍固定 WxJava 4.8.4.B `a49d6e1461752c06b752d2afd8aeeb7e6e78cefe`；分支 `feature/wxjava-1to1-phase1`，HEAD `bc5dbb7`；保留所有既有 dirty changes，所有流量仅限 loopback。
- 源码核对：WxJava 默认 HttpComponents Client 的共享 requestInterceptors 同时作用于 Token/API 请求；WxMaService.get/post 没有 per-call Header map。本轮只覆盖静态 Client default headers，不声称动态 interceptor 或 per-call override 兼容。
- Java SimplePost 源码核实：空 Body 返回 `WxErrorException(-99, 无响应内容)`；精确 `<xml>` 前缀原文返回；其他非空 Body 继续 JSON WxError 解析；GET 不走 XML 快速路径。
- RED 新增 3/3 DIFFERENT：静态 Client Headers 未从 Rust 默认 Client 发出；XML POST 在 Rust 侧被当 JSON 解析；POST 空响应错误路径与 Java 不同。
- Rust 新增可注入预配置 Reqwest Client 的 `new_arc_with_http_client`，保留原 `new_arc`；MiniApp SimplePost Text Body 按 Java 分支处理空 Body -99 与 `<xml>` 原文；GET 空 Body Runtime 语义保持不变。
- GREEN 合并七场景 7/7 EQUIVALENT：四个成功场景严格 JSON+wire trace；三个错误场景比较类别、可用 error_code、完整请求/响应轨迹与调用次数，保留原始异常类名/消息。
- Harness 36 passed；Common Pipeline 13 passed；Workspace 5023 passed / 0 failed / 1 ignored（214 groups）；fmt/check/strict Clippy/git diff --check 全通过。
- Common 单包 llvm-cov：lines 92.94%、functions 72.81%、regions 90.93%，不代表 Workspace 覆盖率。
- 全量验证前后源集合 SHA256：`eddd877c5b6428ddd84db84c830035f8169dd6b093292f15d9fac394c709f2de`。
- 机器摘要 `docs/verification/wp03-common-http-client-xml-2026-11-13.json`；技术报告 `docs/verification/wp03-common-http-client-xml-2026-11-13.md`；26 份原始证据 `docs/verification/wp03-http-client-xml-evidence-2026-11-13/`；完整日志 `artifacts/phase1-diff/http-client-xml-validation-20261113-01/`。
- 未覆盖：动态 interceptor/per-call headers、GET XML、XML 声明/前导空白/schema、重复 Header 顺序/签名刷新、3xx/1xx、Token endpoint 非 2xx、multipart/binary/streaming、并发/取消/超时/跨实例 single-flight、CP Native、Pay V3、完整方法/模块兼容。方法矩阵仍 `VERIFIED=0`。
- No commit / push / merge / publish performed.
- No commit / push / merge / publish performed.

## 2026-11-15 第六轮：动态 Interceptor / Multipart / Binary 差分与 D 盘全量回归

- 在 `feature/wxjava-1to1-phase1` 原工作区继续；固定 WxJava 4.8.4.B Oracle，保留已有 dirty changes，不 reset/clean/switch/commit/push。
- 动态 HTTP Request Interceptor：真实 Token 请求和 API 请求分别添加 `token-hook-v1` / `api-hook-v1`；RED 1/1 DIFFERENT，GREEN 1/1 EQUIVALENT。
- 两类 Multipart：真实请求 Method/URL、返回值相同；按 MIME 独立解析，媒体二进制 14 bytes 和可选文本字段 22 bytes 的内容 SHA256 均一致；**原始 Wire 仍是 DIFFERENT**（Apache/Reqwest 随机 boundary、字段 Header 大小写）。不将语义一致当作字节级一比一。
- Binary 下载：已修复自定义 API Host；双方下载文件字节一致；Java 返回临时 File 和随机文件名，Rust 返回 Vec<u8>，返回模型仍 DIFFERENT。
- `WxMediaUploadResult` 补充可空值、snake_case/camelCase 的 serde 语义；对应修复 CP TP 返回 Option 以保留 Java null、MiniApp/CP 受影响测试断言。其 public Rust API 签名变化需要在后续兼容性评估中明确。
- Python Harness 40/40；受影响定向 Rust 测试 18/18；Cargo Check/fmt、Git diff --check、严格 Clippy 均通过；Cargo.lock 无变化。
- E 盘编译 Rust Workspace 首次失败于 no space on device（非业务断言）；未删除旧缓存。D 盘新 target 完成两次全量测试，最终 `5025 passed / 0 failed / 1 ignored`（215 组），退出码 0。最终日志 `D:\WxRust-Phase1-validation-20261115\workspace-tests-final-02.log`，SHA256 `CD60919E6801F4E067A02EEDEED24E7F7320D6D6DF942C2A56A7908152C9B425`。
- 严格 Clippy 日志 `D:\WxRust-Phase1-validation-20261115\clippy-all-targets-03.log`，SHA256 `7D6CB2B487DFA5AEFB562E48F61D27A3BCF486C78A5C2B6423374C99B2ED497B`；机器摘要及详细边界见 `docs/verification/wp03-dynamic-interceptor-multipart-binary-2026-11-15.{md,json}`。
- 方法矩阵保持 `VERIFIED=0`；不能宣布全部迁移完成。未执行 commit/push/merge/release。

## 2026-11-15 第七轮：MiniApp getMedia 文件返回语义差分

- 固定 WxJava 4.8.4.B `a49d6e1` 与 Rust 原分支 `feature/wxjava-1to1-phase1` / `bc5dbb7`，保留既有 dirty changes；只访问 127.0.0.1。
- 对照 Java `WxMaMediaServiceImpl.getMedia`、`HttpComponentsMediaDownloadRequestExecutor`、`HttpResponseProxy` 和 `FileUtils`，新增 Rust `get_media_file()->PathBuf`，原 `get_media()->Vec<u8>` 保留（ADAPTED）。
- TDD：Content-Disposition 中 quoted ASCII、UTF-8 filename* 优先、缺少响应头 3 项先 RED 再 GREEN。
- 真实成功下载 Strict JSON RED（随机文件名/目录名差异）；显式 `file_semantics` 对比文件存在、命名规则、10 字节内容及严格 HTTP 轨迹，GREEN（保留 `raw_value_equal=false`）。
- 缺少 Content-Disposition 双方真实 -99 与错误类别一致；HTTP 503 Body errcode=0 时 Rust 原错误生成文件 RED，改为发送/解析后在创建文件前拒绝，GREEN。最终同一源码三条 Loopback 全部 EQUIVALENT。
- 源集合 SHA256 `ffa7e9f108812c52f737936e395504022f9f25c98f5730bb679f1575c17cf5ea`；Python Harness 44/44，MiniApp 3/3；全 Workspace `5028 passed / 0 failed / 1 ignored`（215 groups）；Fmt/Check/严格 Clippy exit0。
- 技术报告 `docs/verification/wp03-media-file-compat-2026-11-15.md`，机器摘要 `docs/verification/wp03-media-file-compat-2026-11-15.json`，34 份可携带原始输入/日志/报告 `docs/verification/wp03-media-file-evidence-2026-11-15/`。
- 未消除 Java deleteOnExit vs Rust 显式清理和随机文件名不同；外部 trait implementor 新增方法的源码兼容待评审；Multipart Raw Wire 依旧 DIFFERENT，方法矩阵 VERIFIED=0。不 commit/push/merge。

## 2026-11-15 第八轮：托管式媒体文件生命周期与跨平台文件名安全

- 从 HEAD cf8945f 的干净工作区继续；分支 feature/wxjava-1to1-phase1；WxJava Oracle 固定 4.8.4.B。所有临时构建使用 D:\WxRust-Phase1-continued-target-20261115。
- 新增公开 WxMaMediaFile，包含 path()、into_path()、cleanup() 和 Drop；get_media_file_owned() 提供托管式返回，get_media_file()->PathBuf 和 get_media()->Vec<u8> 原签名保持不变。
- Trait 新方法提供默认 unsupported 错误，既有下游实现者不需要新增必需方法；内置 MiniApp 实现覆盖。
- PendingMediaFile 成功持久化时将路径/目录所有权交给 WxMaMediaFile；下载失败、流截断、Future 取消仍由 PendingMediaFile Drop 清理。
- 文件名安全策略：同时剥离 POSIX/Windows 路径前缀；替换控制字符和 Windows 非法字符；修剪尾随点/空格；保护 CON/PRN/AUX/NUL/COM1..9/LPT1..9；prefix <=80 字符、extension <=32 字符；无扩展名不生成尾随点。
- Unix 代码路径请求目录 0700、文件 0600；本轮运行主机是 Windows，因此 Unix 权限分支没有实机验证。
- RED→GREEN：首轮新增类型/sanitizer 测试在缺少实现时编译失败；实现后文件名/下载专项 11/11、托管对象单元 3/3、真实 Token + Media Loopback 生命周期集成 1/1 通过。
- MiniApp package 定向测试 cargo test -p wx-rust-miniapp --offline --locked：491 passed / 0 failed；最终 Workspace cargo test --workspace --offline --locked：5040 passed / 0 failed / 1 ignored（215 result groups），日志 SHA256 EEE702DD8A3767275D2266C1797B49326102DCCFF6D64FF47E03721D2FB9AAED；Workspace check 与 MiniApp strict Clippy 均 exit 0，日志 SHA256 分别 ACED3CB4E7082307AC2BEB511AA62ED3DEA0FCBD46AF997C7932335F77F95BB1、86A3DC9BB12D421A796481736582E5DD18E9521C707FD3524593C7F74D200D35；cargo fmt --all -- --check exit 0。日志位于 D:\WxRust-Phase1-continued-target-20261115\validation-20261115-final。
- 技术报告 docs/verification/wp03-media-owned-lifecycle-2026-11-15.md；机器摘要 docs/verification/wp03-media-owned-lifecycle-2026-11-15.jsonc（仓库 .gitignore 忽略 *.json，故使用 .jsonc 后缀保存无注释 JSON）。
- 不将 RAII 机制误称为 Java deleteOnExit 一比一：Java 在 JVM 退出时删除，Rust Drop 在所有者释放时尽力删除；PathBuf API 保留手动清理；外部文件句柄打开时 Windows 删除可能失败。Multipart Raw Wire 仍 DIFFERENT，方法矩阵 VERIFIED=0。
- 未 commit/push/merge/release。

## 2026-11-17 第九轮：P0-17 Multipart Boundary / Header 原始请求差分

- 固定 WxJava 4.8.4.B Oracle `a49d6e1461752c06b752d2afd8aeeb7e6e78cefe`，Apache HttpClient 5.5.2；Rust 继续使用既有 dirty worktree，不 reset/clean/commit/push。
- 深入检查 Apache `MultipartEntityBuilder` 字节码：Boundary 为 `httpclient_boundary_` + `UUID.randomUUID()`；EXTENDED + form-data 选择 `HttpRFC7578Multipart`。Reqwest 0.13.5 使用四个 `fast_random()` u64 组成的 4 段十六进制 boundary。随机值不同及生成格式不同均有证据。
- Java Oracle 新增 TCP 前置代理，在 HttpServer 解析前捕获原始 HTTP Header block；比较器分别校验原始 Header block、Header 名序列、Header 语义、Content-Type 行、Content-Length、Part 原始 Header 字节和 body。不得用规范化 Header Map 代替 wire bytes。
- CommonUpload ASCII Part Header：从 Rust HeaderMap 小写字段名修复为 Reqwest MIME metadata 的标准 `Content-Type` 字段名；仍存在 Java `charset=UTF-8` 与 Reqwest `charset=utf-8` 原始值大小写差异（MIME charset 语义相同）。
- 多字段顺序：根据固定 Java HashMap bucket traversal 增加 Rust 顺序适配；三字段样本的顺序对齐，但 raw body 仍因 charset 原始值不同而不一致。
- Unicode：Java EXTENDED/ISO-8859-1 对中文字段名得到 `??`，文件名采用 RFC5987 percent-encoded 参数；Reqwest 使用 UTF-8 `name*=` 与 quoted UTF-8 filename。字段名/文件名语义不同，不能归一化成相同。
- 最新报告 `artifacts/phase1-diff/http-multipart-p017-20261117-05/report.json`：4 个场景全部严格 DIFFERENT；Media Upload / CommonUpload / Multi-field 的 MIME 语义 3/3 EQUAL，Unicode 1/1 DIFFERENT；四个场景的真实业务行为均 UNVERIFIED（Loopback response 是 canned response）。
- Boundary substitution 仅为 forensic diagnostic，绝不进入 EQUIVALENT 条件；最新报告 Media Upload diagnostic true，其余 false，Raw Wire 仍 4/4 DIFFERENT。
- Python Harness 56 passed；Workspace 5042 passed / 0 failed / 1 ignored（215 groups）；Workspace check、fmt check、git diff --check 均通过。报告与范围见 `docs/verification/wp03-multipart-raw-wire-2026-11-17.md` 和同名 `.jsonc`。
- P0-17 继续 OPEN；方法矩阵 VERIFIED 仍为 0。未 commit/push/merge/release。

## 2026-11-18 第十轮：Apache HC5 Multipart Serializer 独立原型

- 固定 WxJava 4.8.4.B / Apache HttpClient 5.5.2；新增 MultipartSerializerOracle.java，通过 MultipartEntityBuilder.setBoundary(fixedBoundary) 生成 deterministic golden。该 boundary 注入仅用于 serializer probe，生产 WxJava 仍随机生成 boundary。
- 研究 Reqwest 0.13.5 源码：公开 Form 只有 boundary() getter，没有 setter；FormParts::new() / gen_boundary() 为私有，无法通过公开 Multipart API 注入 Apache boundary。新增 Apache RFC7578 EXTENDED serializer，默认测试构建可用，非测试构建仅由非默认 `apache-multipart-experimental` feature 编译；默认上传路径保持不变。
- Rust serializer 逐字节复现 Apache Content-Disposition、ISO-8859-1 name 替代、RFC5987 filename/filename* 双层编码、Content-Type charset 大小写、CRLF、二进制 payload 和结束 boundary。
- 十组固定 boundary golden 10/10 body bytes EXACT。重新编译并执行 Java Oracle，10 条 JSON 记录与 checked-in golden 逐条结构化相等，包含 body_hex、Content-Type 和 Content-Length。两份输入 fixture SHA256 538738591458ec3f01954eb7ade09fa59e4bc7c563c21cb54c219a40d2020e65；两份 golden SHA256 FF7D0C3ECCD00763DC3A1DB82AA47DB6BAFAB34CACA425BC1F02C3F60D6A6EE5。Java 输出文件因 PowerShell UTF-8 BOM/换行包装未比较文件 SHA，逐记录 body_hex 才是字节证据。
- Reqwest .body(bytes) + send_with_interceptors Loopback 测试：body 与 serializer bytes 逐字节一致，Content-Type 和 Content-Length 正确；interceptor Header 在线可见，interceptor 返回错误时网络未发出；HTTP 503 + errcode=40013 响应体仍映射为 WxError；流式上传取消后 TCP peer 观察到 EOF 且无后续 body bytes。另新增真实 CommonUploadParam / CommonUploadData 到 Apache Multipart Part 的 test-only 映射，复用生产 Java HashMap bucket-order 函数并命中多字段 golden。上述单元/Loopback 探针为 test-only，不代表完整 HTTP Header block 与 Apache 相等。
- 新增非默认 Cargo feature `apache-multipart-experimental` 和 optional `uuid` v4 依赖；仅启用该 feature 时提供 `MediaUploadRequestExecutor::upload_with_apache_multipart_experimental`，默认 `upload()` 仍使用 Reqwest Form。该方法生成 `httpclient_boundary_{UUIDv4}`，通过 serializer 生成 body 并继续使用现有 interceptor 链；序列化后先 drop 原 param，降低网络发送期间内存占用，但序列化峰值仍短暂持有原始与实体两份文件字节。Cargo.lock 未变化。
- feature-gated Loopback 测试验证 UUID boundary 形态、body bytes、Content-Type、Content-Length、拦截器 Header 与成功响应；启用 feature 的 Common crate 全量测试 316 passed / 0 failed / 0 ignored，其中包含 1 个实验上传测试；默认 Common crate 全量测试 315 passed / 0 failed / 0 ignored。Common strict Clippy `--all-features`、Workspace 默认 all-targets check、fmt check、git diff check 均通过。
- serializer 会把 Vec 文件字节复制到完整 entity buffer，发送前释放原 param，但序列化峰值期间仍有双份字节；没有实现 Java InputStreamBody 的大文件流式语义。实验方法没有证明完整 HTTP Header block 与 Apache 相等，不能将其视为生产迁移完成。
- 验证：Serializer/transport 专项 10 passed；Python Harness 57/57。
- 详见 docs/verification/wp03-multipart-serializer-prototype-2026-11-18.md 和同名 .jsonc。真实生产 Raw Wire 仍 4/4 DIFFERENT，MIME 仍 3/4 EQUAL，业务行为仍 UNVERIFIED；P0-17 保持 OPEN，方法矩阵 VERIFIED=0。未 commit/push/merge/release。

## 2026-12-14 第十一轮：P0-17 实验上传双运行时差分

- 以相同七组输入分别运行默认和实验模式。基础四例的 MIME 与表单载荷从 3/4 提高到 4/4，完整原始请求均为 0/4。Header block 与随机 boundary 值仍不同。
- HTTP 200 + 40013 的错误码一致。HTTP 503 时 Java 抛 HTTP 异常，Rust 解析为 40013。40001 刷新后 Java 的文件通道关闭，Rust 重放成功。两组严格比较均为 7 DIFFERENT、0 基础设施错误。
- Python 65 项通过。Workspace 5052 通过、0 失败、1 忽略。实验 Common 316 项通过。示例覆盖默认路径隔离和等待响应时取消连接。
- [验证报告](../verification/wp03-multipart-dual-runtime-2026-12-14.md) 与 [机器记录](../verification/wp03-multipart-dual-runtime-2026-12-14.jsonc)。P0-17 保持 OPEN，微信业务行为 UNVERIFIED，未切换默认路径。

## 2026-12-14 第十二轮：P0-17 实验上传的错误优先级、重放与内存

- 实验路径先检查最终 HTTP 状态。503 + 40013 已与 Java 同属 http_status，默认路径仍解析为微信错误 40013。连续 40001 仅刷新一次，系统繁忙的外层重试另起一轮。Java 文件通道关闭与 Rust 成功重放的差异仍为 ADAPTED。
- 共享文件存储并按 64 KiB 分段，固定边界 10/10 命中 Java 字节样本。64 MiB 文件连续上传两次，3 个客户端进程的峰值工作集中位数为 71.76 MiB。32 MiB 文件中途取消与等待响应时取消均观察到连接关闭。
- 默认与实验各 7 个场景均 DIFFERENT，基础设施错误 0。四组正常上传的实验 MIME 和表单载荷 4/4 相符，原始请求仍为 0/4，业务行为 UNVERIFIED。
- 本轮 Workspace 5052 通过、0 失败、1 忽略。最后一次实验接口调整后，Common 实验 321 项，MiniApp 实验示例 5 项，默认示例 1 项，默认 Common 库单测 16 项均通过。Python 65 项通过。
- [第四阶段报告](../verification/wp03-multipart-status-replay-2026-12-14.md) 和 [机器证据](../verification/wp03-multipart-status-replay-2026-12-14.jsonc)。P0-17 保持 OPEN，未升级方法矩阵。

### 2026-12-15 · P0-17 第五阶段

- 实验上传体支持已打开的普通文件。按 64 KiB 分块读取，逐次重放从零开始。截断检测与传输中取消通过。64 MiB 文件独立发送客户端的峰值工作集中位数为 8.09 MiB。默认媒体入口仍完整读取文件。
- 默认、实验内存、实验磁盘各 7 个场景均 DIFFERENT，最终三组基础设施错误为 0。四组正常上传的 MIME 分别为 3/4、4/4、4/4。外层头和随机边界仍存在差异，真实微信行为 UNVERIFIED。
- [第五阶段报告](../verification/wp03-multipart-disk-stream-2026-12-15.md) 与 [机器证据](../verification/wp03-multipart-disk-stream-2026-12-15.jsonc)。P0-17 保持 OPEN，未切换默认路径。

### 2026-12-16 · P0-17 第六阶段

- 显式实验构造器让媒体服务直接打开文件，默认服务和字节入口保持原策略。首次 POST 后替换原路径，令牌刷新后仍发送原文件，7 轮共 14 次回环 POST 均符合预期。64 MiB 样本的客户端峰值工作集中位数为 9.38 MiB。
- 三种模式各 10 个场景严格结果均 DIFFERENT。实验模式下四组正常上传 MIME 与业务载荷均相符。Java 文件通道关闭与 Rust 成功重放的差异保留 ADAPTED。真实微信业务行为仍为 UNVERIFIED。
- 默认工作区 5052 项通过、0 失败、1 忽略。[第六阶段报告](../verification/wp03-multipart-direct-media-2026-12-16.md) 与 [机器证据](../verification/wp03-multipart-direct-media-2026-12-16.jsonc)。P0-17 保持 OPEN。

### 2026-12-16 · P0-17 第七阶段

- 复核三组各 10 个回环样本，全部严格判定维持 DIFFERENT。两条实验路径的同名头值只有随机边界不同，客户端独有字段与额外重放独立记录。保持默认上传策略。真实微信仍为 UNVERIFIED。
- [请求头与默认策略](../verification/wp03-multipart-headers-2026-12-16.md) 和 [机器证据](../verification/wp03-multipart-headers-2026-12-16.jsonc)。
