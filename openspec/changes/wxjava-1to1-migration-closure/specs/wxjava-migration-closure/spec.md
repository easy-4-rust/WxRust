# WxJava Migration Closure Specification

## ADDED Requirements

### Requirement: Complete Source Inventory

The migration audit MUST enumerate every Java source file under the nine selected WxJava core Maven modules' `src/main/java` trees at the pinned Oracle commit. It MUST include package-root outliers such as `com.tencent.wework.Finance` and MUST classify package-info or unparsed files explicitly.

#### Scenario: Package-root outlier

- GIVEN a Java source file exists under a selected core module but outside its conventional package root
- WHEN the source inventory is generated
- THEN the file MUST appear exactly once with its actual package and FQN
- AND it MUST NOT be silently omitted.

### Requirement: Method Signature Inventory

The method inventory MUST identify each public/protected declared Java method using its JVM descriptor and MUST include return type, modifiers, parameter declaration, throws declaration, declaring class, overload identity, and Native status where applicable.

#### Scenario: Overloaded methods

- GIVEN one Java class declares multiple methods with the same name and different JVM descriptors
- WHEN the method inventory is generated
- THEN each overload MUST have a unique stable method_id and descriptor.

### Requirement: Explicit Migration Status

Every Java object and method MUST have exactly one primary migration status. Automatic name/path matching MUST NOT mark a method VERIFIED.

#### Scenario: Candidate mapping

- GIVEN a Java method name matches a Rust method candidate
- WHEN the compatibility matrix is generated
- THEN the row MUST remain CANDIDATE_MAPPED or NEEDS_REVIEW until behavior evidence is attached.

### Requirement: Unsupported Native SDK Surface

The Finance Native SDK surface MUST be explicitly represented. Unsupported native fetch/media/handle operations MUST be marked UNSUPPORTED, while pure Rust cryptographic substitutions MUST be marked ADAPTED until differential verification passes.

#### Scenario: Native media retrieval

- GIVEN a Finance media retrieval method is not implemented in Rust
- WHEN the matrix is generated
- THEN it MUST be marked UNSUPPORTED and MUST NOT contribute to verified parity.

### Requirement: Arithmetic Closure

Object and method summary reports MUST verify that status counts sum exactly to their denominators and that compatibility matrix rows equal method inventory rows.

#### Scenario: Inconsistent summary

- GIVEN a generated summary has status totals that do not equal the source denominator
- WHEN the audit runs
- THEN the audit MUST fail with a non-zero exit code and identify the inconsistent total.

### Requirement: Cancellation-safe Temporary Media File Ownership

The Rust MiniApp file-returning media download MUST own the temporary file and its per-download directory until the operation returns successfully. If the download fails or its future is cancelled before successful return, the implementation MUST close the file handle and remove both the partial file and its dedicated directory. Once a `PathBuf` is returned, cleanup ownership transfers to the caller, which MUST be able to read the complete file and explicitly remove the file and parent directory. This is an intentional Rust lifecycle adaptation of Java `FileUtils.createTmpFile/deleteOnExit`; it MUST NOT claim JVM-equivalent deletion timing.

#### Scenario: Cancel after a partial response chunk

- GIVEN the response has created a temporary file and at least one chunk has been written
- WHEN the download future is cancelled before returning
- THEN the file handle MUST be closed
- AND the partial file MUST be removed
- AND its dedicated temporary directory MUST be removed
- AND unrelated temporary files MUST remain untouched.

#### Scenario: Successful download transfers cleanup ownership

- GIVEN a valid Content-Disposition and a successful media response
- WHEN the download completes
- THEN the returned `PathBuf` MUST refer to a file containing the exact response bytes
- AND the file and directory MUST remain available until the caller removes them.

### Requirement: Backward-compatible Optional Rust File Download API

Adding the Rust file-returning media download method MUST NOT force existing downstream implementations of `WxMaMediaService` to implement a new method. The trait MUST provide an explicit default unsupported result, while the built-in MiniApp implementation MAY override it with the file-returning implementation.

#### Scenario: Existing downstream implementation

- GIVEN a downstream type implements the pre-existing upload and byte-returning media methods
- WHEN it is compiled against the updated `WxMaMediaService` trait
- THEN it MUST remain source-compatible without adding a file-returning method
- AND calling the default file-returning method MUST return an explicit unsupported error rather than fabricate a file.

### Requirement: Explicit Multipart Differential Transport

The default MiniApp and experimental upload paths MUST share HC5 framing with fresh UUID v4 boundaries. Only an explicit experimental run MAY select the experimental status policy or direct file reader, and only for multipart upload comparisons. It MUST identify the selected Rust transport and reject missing or inconsistent transport evidence. Both modes MUST use the pinned Java implementation, the same fixture inputs and the existing strict comparison.

#### Scenario: Experimental upload evidence

- GIVEN media, CommonUpload, Unicode and multi-field upload fixtures
- WHEN the experimental adapter sends real loopback requests
- THEN preserve the raw HTTP header blocks, actual random boundaries, body bytes, Content-Length, interceptor headers and results, including error responses with captured uploads
- AND report MIME and payload equality separately from raw equality
- AND never infer WeChat business behavior or VERIFIED from a canned response, boundary substitution or matching payloads.

#### Scenario: Opt-in isolation

- GIVEN no explicit experimental selection, even with the Cargo feature enabled
- WHEN the adapter runs
- THEN it MUST use the default upload path (Hyper for SDK-owned MiniApp uploads, Reqwest for injected clients)
- AND an experimental request without the corresponding feature or with non-multipart cases MUST fail without falling back.

### Requirement: Experimental multipart status and replay

The opt-in HC5 upload executor MUST check the final HTTP status before decoding the WeChat error body. The default upload executor MUST retain its existing response and retry behavior.

#### Scenario: HTTP failure takes precedence

- GIVEN a final HTTP status of 300 or greater, including 503 with errcode 40013 or 40001
- WHEN the experimental executor handles the response
- THEN return a runtime HTTP status error without exposing a token or treating the body as a refresh instruction
- AND continue to surface WeChat errors from successful HTTP responses.

#### Scenario: Bounded replay of owned bytes

- GIVEN a replayable in-memory upload and a successful HTTP response with an expired token
- WHEN automatic refresh is enabled
- THEN use the existing single refresh and replay path with a new boundary, the same file and form fields and the refreshed token
- AND propagate a consecutive second token error without a third upload in that cycle
- AND keep the existing outer system-busy retry policy, where a new attempt starts a separate refresh cycle
- AND record any mismatch with Java's closed file stream as an adaptation, never as verified equality.

#### Scenario: Multipart memory usage

- GIVEN a file already held as a Rust byte vector
- WHEN preparing and replaying the experimental upload
- THEN share its backing allocation across retries and send fixed-length multipart segments without building a second whole-file entity
- AND preserve exact HC5 bytes for a fixed boundary, ordered interceptors and cancellation behavior.

### Requirement: P0-17 实验上传支持文件句柄重放
实验上传 MUST 在显式启用时接受已打开的普通文件，按需分块读取，保留默认上传行为及严格差分判定。

#### Scenario: 文件重放和取消
- **WHEN** 上传空文件或大文件，发生重试、并发读取或取消
- **THEN** 每次从独立偏移零开始，单次只读取至多 64 KiB，声明准确的实体长度，取消后不再安排后续读取

#### Scenario: 文件长度变化
- **WHEN** 发现文件长度与创建时不符或读取失败
- **THEN** 返回错误，禁止截短后继续发送正常结束分隔符

### Requirement: P0-17 小程序媒体服务直接上传文件
小程序媒体服务 MUST 仅在启用实验特性并显式选择文件上传构造器后，从原路径打开普通文件，将同一文件句柄交给重试层，不完整读取或再次落盘。原构造器、字节流入口与既有 trait 契约保持不变。

#### Scenario: 媒体文件令牌刷新
- **WHEN** 实验媒体文件上传收到 40001 后刷新令牌
- **THEN** 从同一文件开头重新发送，保留文件名、媒体类型、请求拦截器和响应解析，并限制为一次令牌刷新

#### Scenario: 文件打开失败
- **WHEN** 实验媒体上传路径缺失或指向目录
- **THEN** 返回本地 I/O 错误，不请求令牌或发送媒体

### Requirement: P0-17 外层请求头差异归因
比较器 MUST 逐次列出双方独有和同名值不同的请求头，保留重复值顺序与原始报文。差异定位不得改变严格判定或真实微信业务状态。

#### Scenario: 不同随机边界和客户端默认头
- **WHEN** 上传包含不同边界、客户端默认头或多值拦截器头
- **THEN** 按大小写不敏感的字段名报告每次配对的值差异，单独标记仅边界不同的 Content-Type，不忽略其他参数、重复值或未配对的重试

### Requirement: 固定 Java 样本和独立增量
离线验收 MUST 把原始九模块与后续 Store 分开标识，增量记录必须保留签名、来源与审查状态，不因文件命中升级为 VERIFIED。

#### Scenario: 重放跨模块样本
- **WHEN** 读取 Java 生成的期望值
- **THEN** 检查输入、输出逐例一一对应、ID 唯一、所有目标模块均参与，并严格比较完整 JSON 值

#### Scenario: 公开声明或行为变更
- **WHEN** 比较两个固定提交的编译产物和源码
- **THEN** 区分重载、增加、删除、声明变化及方法体差异，保留原基线分母不变

### Requirement: 支付通知幂等处理
可选的支付通知处理 MUST 先验签再解密，按商户与通知 ID 隔离。处理失败后应允许重试。

#### Scenario: 同一有效通知重复投递
- **WHEN** 同一商户收到相同的已验签通知
- **THEN** 仅处理一次成功业务操作，验签失败不得占用幂等标识，未开启该入口时保持原解析行为

### Requirement: HTTP 失败与重放边界
小程序 Token 请求 MUST 拒绝最终状态码大于等于 300 的响应，禁止将其中的 Token 写入缓存。

#### Scenario: 错误状态包含合法 Token
- **WHEN** 普通或稳定版 Token 接口返回 503 和有效 JSON
- **THEN** 上报 HTTP 状态错误且不发起业务请求

#### Scenario: JSON 执行器收到 XML
- **WHEN** GET 收到 XML 或文本 POST 收到带前导空白或声明的 XML
- **THEN** 按语法错误处理且不回显正文，保留文本 POST 精确以 <xml> 开头时的原有分支

### Requirement: Shared-input wire replay
A separate loopback probe MUST preserve the original independent-random comparison. It MUST capture an actual WxJava upload first and pass only its random multipart UUID as additional input to Rust. Both clients MUST independently construct the target, ordered headers and entity from the same fixture and neutral client profile. No captured bytes may be rewritten. The ordinary upload path MUST retain fresh random boundaries.

#### Scenario: Raw upload with shared entropy
- **WHEN** the pinned SDK and experimental Rust executor upload media, single-field, Unicode and multi-field data to the same listener
- **THEN** compare complete HTTP/1.1 requests byte for byte including request line, raw headers, lengths and entities. Reject extra calls, missing requests and malformed boundaries. Report scoped replay separately from default wire and live verification.

### Requirement: Signed compressed responses
MiniApp and MP MUST support signing outgoing pipeline requests through injected interceptors and decoding gzip via an explicitly configured client.

#### Scenario: Independent signing and automatic decompression
- **WHEN** Java and Rust services send signed requests for both modules to a server returning chunked gzip
- **THEN** verify the signature against the raw target independently and require both services to return the original uncompressed JSON

#### Scenario: Signed MP query order
- **WHEN** a GET supplies a non-empty query string
- **THEN** append it after access_token on initial send and refresh, preserving existing URL parameters and rejecting a second access_token before fetching credentials

### Requirement: 默认上传分项核验
生产默认路径的回环测试 MUST 使用独立随机边界，分别检查每次上传的字段名、文件名、原始字段头、有效载荷和长度。不得将诊断性边界替换结果作为原始一致结论。

#### Scenario: 字段头与正文的差异分离
- **WHEN** 文件名编码、文本字符集或边界改变
- **THEN** 逐项报告原始字段头和载荷差异，单独记录长度差中由分隔符导致的字节数，保留严格原始判定

### Requirement: 默认上传的 HC5 分段编码
默认上传 MUST 发送 HC5 风格的分段实体。SDK 自建的小程序默认上传使用 Hyper，外部注入客户端继续使用 Reqwest。每次使用新的 httpclient_boundary_ 加 UUID v4，按实际字节计算长度。保留原拦截器、响应处理和重试机制。非 ASCII 字段名使用可逆的 UTF-8 扩展参数，禁止替换为问号。实验入口独立保留 Java 原始字段名编码，默认入口不接受调用方指定边界。

#### Scenario: 独立随机上传的字段头
- **WHEN** 上传二进制、中文文件名和包含类似 MIME 头的文本字段
- **THEN** 文件名参数与 HC5 相同，文本头使用 UTF-8，载荷逐字节保留，Content-Length 等于实际长度，重放重新生成边界

### Requirement: 小程序默认上传外层请求头与边界一致性
SDK 自建的小程序上传客户端 MUST 使用 HTTP/1.1 标准首字母大写头名，声明 keep-alive、gzip, x-gzip, deflate 和真实 WxRust 版本，解压后沿用原业务处理。调用方提供的客户端保留其配置。独立 UUID 不得固定或共享，保留中文字段名和严格原始报文差异。

#### Scenario: 拦截器修改实体头
- **WHEN** 默认上传的拦截器修改边界、重复长度或增加冲突的传输编码
- **THEN** 发送前拒绝该请求，合法重放仍使用新的随机边界和准确的字节长度

### Requirement: 小程序 SDK 默认上传头顺序
小程序自建客户端 MUST 在拦截器执行后按 HC5 的顺序发送 Accept-Encoding、业务头、Host、Content-Length、Content-Type、Connection 和自动生成的 User-Agent。显式 Accept、User-Agent 按业务头原位置发送，保留同名业务头的各个值。默认客户端身份保留真实 WxRust 版本。

#### Scenario: 请求地址与头被拦截器改写
- **WHEN** 上传拦截器修改地址并设置自定义客户端身份和重复业务头
- **THEN** 未指定的 Host 取最终目标主机和非默认端口，显式头不被默认值覆盖，重复值顺序不变

### Requirement: 小程序默认上传的 Hyper 发送路径
SDK 自建的小程序默认 Multipart 上传 MUST 使用 Hyper 发送，不自动添加 Accept。保留真实 WxRust 版本、中文字段名、独立 UUID v4 边界、显式请求头、拦截器与原响应解码及重试语义。注入客户端、非上传请求和实验入口继续使用 Reqwest。

#### Scenario: 默认和显式内容协商
- **WHEN** SDK 发送首发或刷新重放请求
- **THEN** 默认报文没有 Accept，显式 Accept 与 User-Agent 沿用拦截器的值和顺序，注入客户端的默认头仍生效

### Requirement: 默认上传自定义头原始拼写
SDK 自建小程序的 Hyper 上传 MUST 保留调用方登记的自定义 HTTP/1.1 头名拼写，包括首发、重复值和令牌重放。未登记时优先保留写入时可用的原始拼写，只有归一化名称时沿用既有标题式拼写。登记不得创建实际字段、改变值和顺序、注入换行或泄漏至其他服务。注入客户端继续由 Reqwest 发送。

#### Scenario: 大小写敏感的自定义头
- **WHEN** 拦截器设置带缩写或混合大小写的自定义头，且调用方在归一化前登记了原名
- **THEN** 原始报文中的自定义头名逐字节匹配，保留真实 WxRust 标识、中文键、独立 UUID 边界及默认无 Accept 的约束

### Requirement: 默认上传无须额外登记头名
SDK 自建的小程序 Multipart 上传 MUST 在拦截器通过 SDK 字符串接口设置或追加自定义请求头时自动保存每个值对应的头名拼写。显式登记优先。仅剩 HeaderName 时不得猜测原始拼写。首发、重放和并发请求之间的临时记录必须隔离。外部注入客户端、非上传和实验入口沿用 Reqwest。

#### Scenario: 无登记的混合大小写
- **WHEN** 默认拦截器写入静态和动态头，或以不同拼写追加同名字段
- **THEN** 线上的头名、值和顺序与原始输入一致，覆盖写清除旧拼写，未发送的字段不创建，保留真实 WxRust 标识、中文键和独立随机边界

### Requirement: 原生 HeaderMap 写入的自定义头拼写
工作区默认小程序 Multipart 上传 MUST 允许现有 Reqwest 拦截器直接写入原生 HeaderMap，保留可取得的自定义头原名，不要求登记或调用扩展。已丢失的信息不得猜测。显式配置优先，外部客户端仍走 Reqwest。

#### Scenario: 同名不同拼写
- **WHEN** 拦截器用字符串或由原始字节构建的 HeaderName 覆盖并追加同名头
- **THEN** SDK 自建上传按最终各值的写入拼写发送，删除的值不出现，并保留 WxRust 标识、中文字段名和独立随机 boundary

### Requirement: 独立下游免手写补丁
独立 Cargo 工作区 MUST 能以一条接入命令启用原生自定义头名保留，继续使用原拦截器和普通 Cargo 构建。不得静默修改全局配置、用户已配置的 http 来源或客户端类型。未启用时继续支持原来的扩展和显式登记。

#### Scenario: 独立应用接入
- **WHEN** 使用 WxRust 的应用在自己的工作区运行接入命令，再使用普通 Cargo 启动
- **THEN** 无需手写补丁或改动 Cargo.toml，SDK 自建上传保留原生头名、WxRust 标识、中文字段及独立边界，外部客户端仍走 Reqwest

#### Scenario: 已有配置
- **WHEN** 重复接入或存在冲突配置
- **THEN** 重复执行不重复写入，冲突或未解析到预期来源时明确失败

### Requirement: 独立应用仅依赖小程序 SDK 保留原生头名
SDK MUST 提供 Git 和路径依赖可用的免脚本入口，直接使用带原名的原生 HeaderMap。无需改写 insert、append 等拦截器逻辑、登记头名或配置应用补丁。原版 Reqwest 回调入口及外部客户端必须保持兼容。

#### Scenario: 无根补丁的独立应用
- **WHEN** 独立应用仅添加小程序 SDK，选择 SDK 请求类型，使用多个拦截器覆盖、追加和删除自定义字段
- **THEN** 默认上传按每个值的实际拼写发送，保持 WxRust 标识、中文键和独立随机边界，不自动添加 Accept，不改写应用配置

### Requirement: 原版 Reqwest 拦截器免改代码接入
独立应用 MUST 可以由 Cargo 直接选用 SDK 随附的构建配置，保留原版 reqwest::Request、HeaderMap、HttpRequestInterceptor 和 new_arc_with_interceptors，不运行 Python，不手写补丁，不改写项目或全局配置。不能猜测已丢失的拼写。

#### Scenario: 原构造器与回调不变
- **WHEN** 应用以原始 Reqwest 类型编译并运行相同的上传代码
- **THEN** 选用随附配置时保留自定义头名、重复值及覆盖后的拼写，支持 http 1.6 的 retain 操作，保留真实 WxRust 标识、中文字段名和独立随机边界；外部客户端仍走 Reqwest

### Requirement: 原版 Reqwest 独立应用普通 Cargo 构建
SDK MUST 提供一次放置、可随应用提交的 Cargo 项目配置。已有原版回调、类型导入、构造器及应用依赖声明不变，普通 cargo build 不需脚本、额外构建参数或开发者维护的 SDK 检出目录。不得通过构建脚本修改调用方文件或全局 Cargo 配置。

#### Scenario: 独立应用复用配置
- **WHEN** 原版 Reqwest 应用使用随附的固定 Git 来源配置，从应用根目录执行普通构建和锁定复验
- **THEN** 头名逐值匹配、保持独立随机边界、中文字段和真实 WxRust 标识，注入客户端沿用 Reqwest，构建不依赖工作区路径

### Requirement: 原版回调随添加 SDK 自动接入
SDK MUST 提供显式的一次添加操作，独立应用不用手写补丁、创建 .cargo 配置、修改 Rust 源码或每次传构建参数。普通 cargo build 不触发任何自动改写。必须保留已有来源设置，报告不兼容选择，不能把普通依赖自动继承补丁当作可行行为。

#### Scenario: 原版 Reqwest 独立应用
- **WHEN** 应用添加小程序 SDK 后执行普通构建并离线复测
- **THEN** 保留原版 reqwest::Request、HeaderMap、构造器和逐值拼写，中文字段、WxRust、独立随机 boundary 和外部 Reqwest 客户端的行为保持不变

#### Scenario: 重复、旧锁和冲突
- **WHEN** 已完成接入、使用兼容的旧版锁文件或用户已有其他 http 覆盖
- **THEN** 重复操作幂等，旧锁只定向更新必要依赖，不覆盖用户已有的冲突配置

### Requirement: 仅用依赖声明复用上传拦截器源码
SDK MUST 提供可选的依赖别名方案，独立应用无需工具、应用补丁、脚本或额外构建参数即可使用既有的头表写入、类型导入和服务构造器源码。明确说明底层类型和适用边界，保留原版类型接入以及外部 Reqwest 客户端。

#### Scenario: 原拦截器源码不变
- **WHEN** 独立应用只在 dependencies 中选择兼容包并执行普通 cargo build
- **THEN** 复用原回调和服务构造源码，保留重复值各自的自定义头名、中文字段、真实 WxRust 标识和独立随机边界，注入的原版客户端保持自己的发送行为，不创建配置文件或改写清单

### Requirement: 注册表原版请求的可选拼写回退
SDK MUST 支持在没有补丁、依赖别名、请求视图或额外工具的独立应用中使用原版 reqwest::Request 和 HeaderMap。允许部署环境显式给出头名拼写，普通构建不读取应用源码或修改项目文件。未提供拼写时沿用原行为。

#### Scenario: 仅提供名称的部署配置
- **WHEN** 已有回调使用原版 HeaderMap 写入、追加和删除自定义头，部署环境指定最终名称拼写
- **THEN** SDK 自建上传按实际存活值匹配，显式登记和已捕获的拼写优先，未出现的头不新增，保留 WxRust 标识、中文字段及独立随机边界

#### Scenario: 无效设置及客户端隔离
- **WHEN** 配置含非法头名或头值
- **THEN** SDK 自建上传在发送前拒绝且不回显输入，外部注入的 Reqwest 客户端不读取此配置

### Requirement: 原版请求的函数属性捕获
SDK MUST 提供一行可选的函数属性，直接使用 crates.io 的 reqwest::Request 和 HeaderMap，保留原函数体和服务入口。普通 cargo build 无需头名环境变量、依赖别名、额外工具或 Cargo 补丁。未使用属性的调用保持原行为。

#### Scenario: 写入前取得名称
- **WHEN** 标注的函数在原生 headers_mut() 或其直接局部借用上使用 insert、append 和 retain，头名来自字符串或可见的 HeaderName::from_bytes 构造
- **THEN** 自建上传按存活值逐个保留拼写，动态输入只求值一次，不因同名头值相同而错配，未暴露原名的外部 HeaderName 不猜测

#### Scenario: 请求与传输隔离
- **WHEN** 回调还操作其他请求或使用注入客户端
- **THEN** 只采集当前自建上传请求，保留原生方法返回值、中文字段、独立随机边界、真实 WxRust 标识和默认不添加 Accept 的行为，注入客户端仍走 Reqwest

### Requirement: 原版 HeaderName 跨函数保留拼写
SDK MUST 允许用同一属性覆盖构造端与写入端，保留原版 Reqwest、HeaderName 和 HeaderMap 类型以及普通 cargo build，无需头名环境变量、依赖别名、额外工具或补丁。未观测到的来源不能按小写键推断。

#### Scenario: 工厂返回同名不同拼写的键
- **WHEN** 单独标注构造函数和写入函数，或标注共同的内联模块，在不同线程构造同名键，再经移动、克隆和借用写入原生头表
- **THEN** 逐值保留原名，重复上传互不干扰，原生错误和求值次数不变，删除和追加仍按实际位置匹配

#### Scenario: 不可识别来源及兼容性
- **WHEN** 写入未标注构造的同名键、标识无法区分的键或记录已淘汰的键
- **THEN** 沿用既有回退，不借用其他实例的拼写。记录有明确容量限制且不存储头值，保留 WxRust 标识、中文字段及独立随机边界，外部注入客户端继续使用 Reqwest

### Requirement: 集中声明上传模块
SDK MUST 允许在一个入口选择独立源码模块及其子模块，批量覆盖其中的构造函数和写入点，无需逐个函数标注、修改原有函数体、配置头名环境变量、依赖别名、额外工具或 Cargo 补丁。保留原版 Reqwest 类型和普通 cargo build。

#### Scenario: 跨文件构造与写入
- **WHEN** 独立应用集中声明多个模块，未标注的普通函数和工厂方法在独立文件构造不同拼写的同名键，另一文件通过原版 HeaderMap 写入
- **THEN** 自建上传保留各个值的拼写、真实 WxRust 标识、中文字段和独立随机边界，注入客户端继续使用 Reqwest，未选中来源保持既有回退

#### Scenario: 模块边界与重建
- **WHEN** 已选模块使用常规 Rust 文件布局、禁用的条件子模块或源文件发生变化
- **THEN** 仅按显式模块声明加载当前包内的 Rust 源文件，跳过禁用子模块，不扫描目录或写源码，普通 Cargo 增量构建能识别已加载文件的变更

### Requirement: 免清单发现上传模块
SDK MUST 提供独立的可选宏，在调用文件旁的 uploads 目录或显式选择的包内相对目录发现直接模块根，无需逐项列出名称。现有显式宏保持按声明加载。原版 Reqwest 类型、注入客户端路由及 Multipart 约束必须保持。

#### Scenario: 默认目录跨文件捕获
- **WHEN** 下游只调用一次自动发现宏，未标注的工厂和写入模块分别使用 name.rs 和 name/mod.rs
- **THEN** 普通 cargo build 可用，默认上传报文保留同名不同大小写的键，目录外无关文件不编译，既有子模块的改动触发重建

#### Scenario: 限定发现范围
- **WHEN** 目录路径越界或同一模块有两个源文件
- **THEN** 编译给出错误，不遍历包外目录，不擅自选择冲突文件

### Requirement: 免入口宏复用已验证的模板头名
SDK MUST 允许独立应用沿用原版 reqwest::Request 和 HeaderMap，普通 cargo build 无入口宏、环境变量、依赖别名、额外工具或配置补丁。已有 UploadRequestExt 模板写入保留的拼写在原生头表克隆、传递、合并到默认上传时自动复用。只接受仍可验证的来源，不扫描应用源码、不按归一化名称或头值猜测。

#### Scenario: 复用仍可验证的拼写
- **WHEN** 上传回调将已有模板的原生头表克隆到请求中，保留同名不同拼写、相同值或部分删除的条目
- **THEN** 自建上传按最终顺序恢复各自拼写，保留敏感标志、真实 WxRust 标识、中文字段名和独立随机边界，外部注入客户端仍走 Reqwest

#### Scenario: 原始信息不可验证
- **WHEN** 原版 HeaderName 独立构造、模板值被覆盖或同名多值来源不完整
- **THEN** 不借用同名记录，沿用既有回退。显式配置与既有逐值记录保持优先，索引有界且不保留头值

### Requirement: 独立原版头名与同请求已有记录隔离
SDK MUST 在原版 Reqwest 拦截器不提供原始拼写时避免误用同一请求早先的同名记录。保留可验证的逐值拼写、既有配置优先级和注入客户端路由。无来源的对照实验不得作为已恢复拼写的证明。

#### Scenario: 原生写入覆盖与筛选
- **WHEN** 先写入有原名记录的值，再由未标注的回调以独立 HeaderName 覆盖同名头、删除后重建或筛选多值
- **THEN** 仅仍可核验的存活条目沿用原名，无法验证的条目采用已有回退，值顺序及敏感标志保持不变

#### Scenario: 源信息丢失的独立对照
- **WHEN** 无宏、无配置的独立项目交换两个运行时构造的原版键的大小写顺序，保持值顺序一致
- **THEN** 对比原生头表及报文；若 SDK 收到的键已不可区分，不猜测原始大小写，明确记录上游限制

### Requirement: 在原版 HeaderName 转换前捕获可见的输入
SDK MUST 在已有捕获作用域内，自动识别 HeaderName::try_from、HeaderName::from_lowercase 及显式标注为 HeaderName 的局部 parse、try_into 转换。在原版解析前保留支持的原始输入，只有成功且可验证的原版键才能关联。保持原版类型、求值次数、错误和所有权语义。保留无捕获入口时的独立对照，不改写下游源码或配置。

#### Scenario: 现有属性下的拥有与借用输入
- **WHEN** 原版构造接受字符串、字节切片、String、借用 String 或 Vec<u8>，同名键跨线程克隆后交给原生回调
- **THEN** 自建上传按值保留原始拼写，普通构建不需要新增入口宏、头名环境变量、依赖别名、工具或补丁，客户端选择和 Multipart 行为不变

#### Scenario: 输入不可观测或转换失败
- **WHEN** 输入是已经归一化的键、无法验证的自定义转换或非法名称，或应用没有任何捕获作用域
- **THEN** 保留原错误或既有回退，不能把归一化名称当作原名，不扫描下游项目
