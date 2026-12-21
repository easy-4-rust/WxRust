# Tasks

2026-12-16 [共享随机输入的逐字节复测](../../../docs/verification/wire-replay-2026-12-16.md)。以下四项仅对明确列出的离线测试条件验收，历史独立随机结果保留。

2026-12-16 [离线验收、分母与边界](../../../docs/verification/migration-closure-2026-12-16.md)。勾选代表所述契约有验证证据，ADAPTED、UNSUPPORTED、候选映射不计入方法级 VERIFIED。

## WP-01 完整迁移分母

- [x] T001 固定 WxJava 4.8.4.B Oracle SHA，并记录源码 worktree。
- [x] T002 枚举九个核心模块全部 `src/main/java/**/*.java` 文件。
- [x] T003 纳入包外 `com.tencent.wework.Finance.java`。
- [x] T004 将 package-info、module-info、无法解析类型单独分类，不静默丢弃。
- [x] T005 生成完整对象 CSV，包含 FQN、源路径、类型、crate、预期 Rust 路径和 Oracle SHA。
- [x] T006 修正对象审计状态和模块汇总，状态总数机器校验闭合。
- [x] T007 生成 WP-01 验证报告和固定基线摘要。

## WP-02 方法级兼容矩阵

- [x] T008 在 Oracle worktree 编译九个核心 Maven 模块。
- [x] T009 改进 javap 清单：返回类型、修饰符、参数、throws、descriptor、泛型签名、声明类和重载 ID。
- [x] T010 纳入包外 Finance Native 方法，单独记录构造器和继承关系。
- [x] T011 生成 METHOD_COMPATIBILITY_MATRIX.csv。
- [x] T012 自动映射仅标记 CANDIDATE_MAPPED、CANDIDATE_FILE_ONLY、NEEDS_REVIEW；不自动标记 VERIFIED。
- [x] T013 对 Finance Native 方法建立 UNSUPPORTED/ADAPTED 显式处置。
- [x] T014 校验方法分母、唯一 ID、矩阵行数和状态总数。
- [x] T015 生成 WP-02 验证报告。

## WP-03 P0 差分框架

- [x] T016 定义 Java/Rust Adapter 输入输出协议和 fixture 格式。首批协议与可运行入口见 `tools/compat/README.md`。
- [x] T017 先选 common HTTP/错误处理、pay 签名/序列化、cp 会话存档三个可控场景。
  - [x] 2026-11-11 首批 27 个真实双运行时样本：21 一致、6 差异（历史快照）。
  - [x] 2026-11-12 扩展为 30 个样本：24 个 JSON 值一致、3 个仅异常类别一致、3 个旧非 fallible API 差异。整体命令仍以 1 退出；详见 `docs/verification/wp03-common-error-2026-11-12.md`。
  - [x] 2026-11-13 增加独立真实 HTTP Runner：WxJava/WxRust MiniApp POST + 40001 Token 刷新/单次重放；修复 Content-Type 后请求轨迹严格一致 1/1。详见 `docs/verification/wp03-common-http-2026-11-13.md`。
  - [x] 2026-11-13 第二轮真实 HTTP 差分：GET Query 顺序（含 40001 刷新重放）、HTTP 503、HTTP 200 空 Body；修复后四场景 4/4 等价（2 个严格 JSON+轨迹，2 个错误类别+轨迹）。详见 `docs/verification/wp03-common-http-get-status-2026-11-13.md`。
  - [x] 2026-11-13 第三轮真实 HTTP 差分：Client 级 default Headers（Java requestInterceptors / Rust 注入 reqwest::Client）、SimplePost XML 原文返回、SimplePost 空 Body -99；三项新增场景 RED 3/3 → GREEN 后总计 7/7 EQUIVALENT。详见 `docs/verification/wp03-common-http-client-xml-2026-11-13.md`。
  - [x] 2026-11-14~15 执行动态 Request Interceptor 真实 Loopback：Java/Rust 分别向 Token GET 注入 `token-hook-v1`，API GET 注入 `api-hook-v1`；RED 1 DIFFERENT → GREEN 1 EQUIVALENT。
  - [x] Multipart 两类请求在共享 UUID 和中性客户端配置下完成逐字节比较。独立随机边界的历史严格结果仍为 DIFFERENT，见 docs/verification/wp03-dynamic-interceptor-multipart-binary-2026-11-15.md。
  - [x] Pay 订单查询序列化与 CP 存档 JSON 使用 Java 固定样本；Native 拉取、媒体验收明确返回未支持，解密按 ADAPTED 记录。
- [x] T018 实现语义比较器，覆盖 JSON/XML、缺省值、错误和请求副作用。
  - [x] JSON/XML、缺失/null/空串、异常类别与基础设施边界的比较器/Runner 自测 21 项通过。
  - [x] 真实 HTTP 轨迹比较覆盖 Method、Raw Target、Content-Type、Client default Headers、Body、响应 Status/Content-Type/Body、顺序及 Token/API 次数；POST/GET/503/GET 空/Headers/XML POST/POST 空共 7 场景，RED→GREEN。错误场景按显式错误类别、双方均提供时的 error_code、完整轨迹比较，原始异常类名/消息保留。
  - [x] 动态 Interceptor、单次覆盖、重放、3xx、Token 非 2xx、XML 的既有回环与 103 传输测试保留。MP、MiniApp 双运行时签名和分块 gzip 自动解压均通过，Multipart 逐字节结果见 P0-17。
- [x] T019 首批至第五轮失败/通过 fixture、源/执行结果 SHA 与复现命令已固化。Common Error 仍保留 3 项旧 API 差异（差分退出码 1）；独立 HTTP Runner 的 7 个 POST/GET/503/空响应/Headers/XML 场景修复后 7/7 等价。见 `docs/verification/wp03-common-error-2026-11-12.md`、`docs/verification/wp03-common-http-2026-11-13.md`、`docs/verification/wp03-common-http-get-status-2026-11-13.md`、`docs/verification/wp03-common-http-client-xml-2026-11-13.md`。

## WP-04 P0 模块行为收口

- [x] T020 Common：HTTP、Token 并发刷新、错误传播、Session。 仅限已验证的公共管线与并发契约，原始上传差异单列。
  - [x] P0-01 修复六个业务 crate 的统一管线与通用 RequestExecutor 路径：Token 失效后重新获取 Token、重建 URL、单次重放。Common/Channel/Store 定向回归通过。详见 `docs/verification/P0-01-token-refresh-replay-2026-11-09.md`。
  - [x] P0-02：WxError 三项 Gson 字段类型转换由真实差分 RED→GREEN；新增不破坏旧 API 的 `try_from_json`/`try_from_json_with_type` 和结构化错误类别。原 `Self` API 对非法 JSON/null/array 的三项差异保留为 DIFFERENT，方法矩阵 VERIFIED=0。
  - [x] 小程序投诉查询 Mock Token endpoint 回归固定为本地，避免真实 Token 刷新时错误访问外网；保留业务错误码断言。
  - [x] P0-03：Common Pipeline Text POST 按 Java HttpComponents 设置 `Content-Type: application/json; charset=UTF-8`；Bytes 不推断文本 Content-Type。真实 MiniApp loopback 双运行时重放轨迹 1/1 等价。全 Workspace 5018 passed、0 failed、1 ignored；Common 单包行覆盖率 93.11%。
  - [x] P0-04：MiniApp GET Query 顺序对齐 Java（先 access_token，后 queryParam）；包含 40001 刷新与 T2 单次重放，真实请求轨迹严格一致。
  - [x] P0-05：Common Pipeline 在 JSON 解析前拒绝 HTTP status >= 300，避免 503 + errcode=0 被误判成功；与 Java HttpResponseException 包装后的 Runtime 错误类别及请求轨迹一致。
  - [x] P0-06：HTTP 200 空 Body 不再转换成 WxError(-99)，改为 Runtime response failure；与 Java NullPointerException 的错误类别和请求轨迹一致。
  - [x] P0-04~06 完整验证：32 Python Harness、11 Common Pipeline、5021 Workspace passed / 0 failed / 1 ignored；Common 单包行覆盖率 93.03%、函数 72.81%、Region 91.02%。详见 `docs/verification/wp03-common-http-get-status-2026-11-13.md`。
  - [x] P0-07：对齐 Java HttpClient requestInterceptors 的静态默认 Header 能力；Rust 新增可注入 reqwest::Client 的 new_arc_with_http_client，原 new_arc 保持兼容。真实 Token GET 与 API GET 均验证两个自定义 Header 的值。
  - [x] P0-08：对齐 SimplePostRequestExecutor 的精确 XML 快速路径与空 Body 行为；Text POST Body 以 `<xml>` 开头时原文返回，空响应返回 -99 /「无响应内容」。GET 空 Body 继续为 Runtime failure。
  - [x] P0-07~08 三个新增真实 HTTP 场景 RED 3/3、GREEN 后七场景 7/7 等价；最终完整验证与覆盖率见 `docs/verification/wp03-common-http-client-xml-2026-11-13.md`。
  - [x] P0-09 单条动态 HTTP Request Interceptor Token/API 双路径 RED→GREEN，1/1 严格轨迹一致；不扩展宣称为所有拦截器语义完成。
  - [x] P0-10 Multipart Media/CommonUpload：真实 Java 媒体上传和通用上传与 Rust 实验执行器在同一随机输入下逐字节一致，含中文和多字段。原始头、边界和正文已留存，不提升方法级 VERIFIED。
  - [x] P0-11 Binary 文件接口按 ADAPTED 验收。成功、缺少 Content-Disposition、503 三项文件语义与错误类别一致。P0-13 已补旧 trait 实现兼容测试，P0-14 补托管下载。随机文件名和清理时点仍不同。见 docs/verification/wp03-media-file-compat-2026-11-15.md。
  - [x] 2026-11-15 修复 `WxMediaUploadResult` nullable/蛇形或驼峰字段映射引起的 MiniApp/CP 调用和测试编译错误：`cargo check --workspace --all-targets --offline --locked` 通过；40 项 Python Harness 与 18 项受影响定向 Rust 测试通过。完整 Workspace 首轮因 E 盘空间不足失败，但 D 盘独立 Target 的全量回归已实际执行并通过 `5025 passed / 0 failed / 1 ignored`（215 组，日志位于 `D:\\WxRust-Phase1-validation-20261115\\workspace-tests.log`），严格 Clippy `--all-targets --all-features -- -D warnings` 也已实际通过；最后整理示例类型别名后再次全量回归仍为 `5025 passed / 0 failed / 1 ignored`，具体 SHA256/日志见 `docs/verification/wp03-dynamic-interceptor-multipart-binary-2026-11-15.md`。
  - [x] 并发刷新、取消、超时和共享配置双服务单次取 Token 已回归；Java/Rust 40001 重放轨迹与次数对照通过，原始头差异另列。跨进程 Redis 去重另由 CI 测试。
  - [x] 2026-11-15 文件式下载 TDD 与真实差分 RED→GREEN：Python Harness 44/44、文件名解析 3/3、Workspace 5028 passed / 0 failed / 1 ignored（215 groups），fmt/check/严格 Clippy 通过；详见 docs/verification/wp03-media-file-compat-2026-11-15.md。
  - [x] P0-12 MiniApp 文件式下载取消安全：下载成功返回前由 PendingMediaFile 独占资源；下载失败、流截断或 Future 取消均关闭句柄并删除部分文件及专属目录；成功返回 PathBuf 后由调用方负责清理。
  - [x] P0-13 get_media_file 为兼容性可选 Trait 方法，默认返回明确 unsupported 错误；旧版下游 WxMaMediaService 实现无需新增必需方法。
  - [x] P0-14 新增 WxMaMediaFile 所有权托管 API：get_media_file_owned 返回托管对象，Drop best-effort 删除文件和专属目录；cleanup 返回显式 I/O 错误，into_path 转移清理责任。单元 3/3、真实 Loopback 生命周期集成 1/1 通过。
  - [x] P0-15 下载文件名跨平台安全：路径前缀剥离、Windows 非法字符/控制字符替换、设备名保护、尾随点/空格处理、长度限制；Unix 临时目录/文件权限请求 0700/0600（本轮 Windows 未运行 Unix 权限验证）。
  - [x] 2026-11-15 最终回归：fmt check 通过；Workspace 5040 passed / 0 failed / 1 ignored（215 result groups）；Workspace check 与 MiniApp strict Clippy 均通过。证据见 docs/verification/wp03-media-owned-lifecycle-2026-11-15.md。
  - [x] P0-16 Java deleteOnExit 与 Rust Drop 清理时点仍为 ADAPTED；PathBuf 便利接口仍需调用方清理，Windows 外部句柄打开时 Drop 删除可能失败。
  - [x] P0-17 Multipart Media/CommonUpload：新增显式 HC5 边界 UUID 入口及两轮原始 Wire 验收，8 对上传请求完全一致。独立随机默认路径仍 DIFFERENT，Java 文件流重放仍 ADAPTED。
    - [x] 2026-11-17 深入核对 Apache HttpClient 5.5.2 / Reqwest 0.13.5 Boundary 生成、原始 HTTP Header block、Part Header、CRLF、Unicode 参数与多字段顺序；新增原始 TCP Header capture 和分层比较器。四场景 Raw Wire 4/4 DIFFERENT；MIME 3/4 EQUAL；业务行为 UNVERIFIED。比较器不使用 boundary substitution 作为通过条件。详见 `docs/verification/wp03-multipart-raw-wire-2026-11-17.md`。
    - [x] 2026-11-18 建立 Apache HC5 deterministic serializer Oracle 与 Rust serializer；Java Oracle 重放 10/10 golden 记录，Rust 固定 boundary entity bytes 10/10 EXACT；真实 CommonUploadParam 映射命中多字段 golden；新增非默认 `apache-multipart-experimental` feature 和 opt-in 上传方法，Loopback 验证 UUID boundary 形态、body、Content-Length、interceptor 与成功响应。默认 Common crate 315 passed，feature-enabled Common crate 316 passed，Python Harness 57 passed；Workspace check / all-feature strict Clippy / fmt / diff check 通过。默认 upload 未切换；真实 Raw Wire 仍 4/4 DIFFERENT，业务行为 UNVERIFIED；大文件流式与外层 Header block 仍待验证。详见 `docs/verification/wp03-multipart-serializer-prototype-2026-11-18.md`。P0-17 仍未完成。
    - [x] 2026-12-14 P0-17 实验上传双运行时差分：显式选择执行器，核实默认路径隔离、四组上传、错误响应及原始请求分层证据。详见 docs/verification/wp03-multipart-dual-runtime-2026-12-14.md。
    - [x] 2026-12-14 P0-17 第四阶段：实验执行器优先处理 HTTP 状态，验证有界重放、分段发送及取消行为。详见 docs/verification/wp03-multipart-status-replay-2026-12-14.md。
    - [x] 2026-12-15 P0-17 第五阶段：实验文件句柄分块读取、取消、重放与外层头差异实测。详见 docs/verification/wp03-multipart-disk-stream-2026-12-15.md。
    - [x] 2026-12-16 P0-17 第六阶段：媒体服务直接打开文件，验证重放、错误、回环报文和客户端内存。详见 docs/verification/wp03-multipart-direct-media-2026-12-16.md。
    - [x] 2026-12-16 P0-17 第七阶段：逐次核对外层请求头差异并记录默认路径选择依据。详见 docs/verification/wp03-multipart-headers-2026-12-16.md。
    - [ ] P0-17 后续：使用独立测试小程序验证真实微信业务行为。默认编码后续变更见 T028，Java 文件流重放差异保留为 ADAPTED。 按用户要求跳过，状态 UNVERIFIED。
- [x] T021 Pay：V2/V3 签名、证书、AES-GCM 回调验签、幂等。
  - [x] PAY-SIGN-UTF16：Map key 的 UTF-16 顺序修复；两项 golden 回归 RED→GREEN，11 个签名场景双运行时一致。
  - [x] V3 密码学与证书 18 项测试，通知验签、解密、商户匹配、业务失败重试、容量与异常展开回归。幂等仅覆盖共享实例有效期。
- [x] T022 CP：授权隔离、消息路由、会话存档；Finance 未支持能力保持明确标记。

## WP-05 P1/P2 与上游同步

- [x] T023 P1：MP、MiniApp、Open、Channel、Store。 固定 Java 样本逐模块回放，每模块 2 条，Store 使用 4.8.6.B。
- [x] T024 P2：AISpeech、Qidian。 对话与外呼响应各 2 条 Java 固定样本。
- [x] T025 对照 WxJava 4.8.6.B 建立独立增量账本。
- [x] T026 对所有新增/修改/删除 API 与行为修复建立同步状态。 1,384 条源文件及 14,752 条声明或字节码变更逐项建账，保留待审状态。
- [x] T027 更新总体验收报告；未验证项不得标记完成。

- [x] T028 生产默认上传共用 HC5 分段编码和独立随机边界，保留中文键、默认响应处理和重放策略。10 个场景首发分段头 9 项一致，中文键保留可逆编码。完整请求差异见 [默认上传验收](../../../docs/verification/default-multipart-2026-12-16/README.md)。

- [x] T029 小程序默认上传对齐外层请求头、验证压缩响应与独立随机边界，保留中文键与严格差异。见[外层请求头验收](../../../docs/verification/default-multipart-2026-12-17/README.md)。

- [x] T030 核验默认上传 Accept、User-Agent、请求头顺序与显式覆盖，保留独立边界和中文字段名。Reqwest 自动补 Accept 的限制见[双端报文验收](../../../docs/verification/multipart-headers-2026-12-17/README.md)。

- [x] T031 SDK 自建小程序默认上传使用 Hyper，核验默认无 Accept、显式头和注入客户端隔离。见[Hyper 上传验收](../../../docs/verification/multipart-hyper-2026-12-17/README.md)。

- [x] T032 小程序默认上传保留登记的自定义头拼写，验证首发、重复值、代理路径和刷新重放的原始报文。见[自定义头验收](../../../docs/verification/multipart-case-2026-12-17/README.md)。

- [x] T033 默认上传在写入字符串头名时自动保留拼写，验证无登记的首发、重放及显式覆盖。见[自动拼写验收](../../../docs/verification/multipart-auto-case-2026-12-17/README.md)。

- [x] T034 验证原生 HeaderMap 写入时的上传头名、覆盖和重复值，保留外部客户端行为。见[原生写入验收](../../../docs/verification/multipart-native-case-2026-12-17/README.md)。

- [x] T035 独立 Cargo 工作区免手写补丁启用原生上传头名，验证接入、冲突保护及独立回环。见[下游验收](../../../docs/verification/downstream-headers-2026-12-18.md)。

- [x] T036 独立项目只依赖小程序 SDK，通过自带头名类型保留原生 HeaderMap 拼写，无脚本、无应用补丁；兼容原 Reqwest 入口。见[免脚本验收](../../../docs/verification/sdk-only-headers-2026-12-18.md)。

- [x] T037 原版 Reqwest 拦截器和构造器不改源码，使用随附 Cargo 构建配置，独立验证头名、边界和注入客户端。见[原版回调验收](../../../docs/verification/original-reqwest-2026-12-18.md)。

- [x] T038 原版 Reqwest 回调使用可移植的项目配置，独立应用普通 cargo build 无本地 SDK 路径、无脚本或额外参数。见[普通构建验收](../../../docs/verification/portable-reqwest-2026-12-18.md)。

- [x] T039 独立应用用一次显式添加 SDK 的操作自动接入原版 Reqwest 头名保留，无需创建 .cargo/config.toml 或手写补丁。见[添加 SDK 验收](../../../docs/verification/add-miniapp-2026-12-18.md)。

- [x] T040 提供仅依赖声明的上传拦截器源码兼容入口，验证原回调、头名、中文字段和原版客户端，说明类型边界。见[免工具接入验收](../../../docs/verification/dependency-headers-2026-12-19.md)。

- [x] T041 验证原版 Reqwest 的信息丢失边界，提供不改源码的可选头名回退并验证原版客户端隔离。见[原版回调部署验收](../../../docs/verification/stock-headers-2026-12-19.md)。

- [x] T042 通过一行函数属性自动捕获原版 HeaderMap 的头名，验证逐值拼写及客户端隔离。见[原版请求的函数属性验收](../../../docs/verification/attribute-headers-2026-12-20.md)。

- [x] T043 验证原版 HeaderName 的跨函数和跨线程捕获、同名键隔离、有界回退及客户端兼容性。见[跨函数拼写验收](../../../docs/verification/cross-function-headers-2026-12-20.md)。

- [x] T044 集中声明上传模块，验证跨文件未标注工厂与写入、条件编译、文件边界和增量构建。见[跨文件捕获验收](../../../docs/verification/upload-modules-2026-12-20.md)。

- [x] T045 自动发现上传模块，验证无清单跨文件捕获、增量重建、目录隔离与冲突诊断。见[自动发现验收](../../../docs/verification/auto-upload-modules-2026-12-21.md)。

- [x] T046 在原版 Reqwest 下免入口宏复用可核验的模板头名，验证克隆、覆盖、逐值隔离与不可恢复边界。见[模板拼写复用验收](../../../docs/verification/upload-template-headers-2026-12-21.md)。

- [x] T047 验证独立构造原版 HeaderName 的信息边界，隔离原生覆盖、删除及筛选后的同名旧记录。见[无来源对照与限制](../../../docs/verification/independent-header-names-2026-12-21.md)。任意无来源拼写恢复仍不受支持。

- [x] T048 在已有捕获作用域内补齐原版 HeaderName 转换前捕获，验证原生错误、单次求值及独立无宏边界。见[归一化前捕获验收](../../../docs/verification/header-conversions-2026-12-21.md)。

## 执行约束

- 每个 WP 独立验证、独立记录。
- 不覆盖既有工作区改动。
- 不推送、不发布，除非用户另行明确要求。
