# Design: WxJava 1:1 Migration Closure

## 基线

- 原始迁移 Oracle：WxJava 4.8.4.B / `a49d6e1461752c06b752d2afd8aeeb7e6e78cefe`
- 当前 WxRust 实现：启动时核实的 Git HEAD，后续报告必须记录确切 SHA。
- 上游增量参考：WxJava develop / `b650e5d2b80496816adb76b05dcc64865bff4feb`；若本地无法取得该对象，记录阻塞，不得用其他 HEAD 替代。

## 数据分层

1. Source inventory：Java 源文件/顶层类型清单，包含源文件路径、包名、FQN、类型、模块和 Oracle SHA。
2. Method inventory：Java 声明方法清单，以 JVM descriptor 识别重载，包含声明类、修饰符、返回类型、参数、throws、泛型声明、super types。
3. Compatibility matrix：每条 Java 方法关联 Rust crate/type/file/method 候选、迁移状态、语义状态、测试证据和差异。
4. Evidence ledger：差分测试、构建、覆盖率、安全和真实环境证据。

## 状态语义

- MAPPED：建立映射关系。
- CANDIDATE_MAPPED：自动工具找到 Rust 候选，尚未人工确认。
- IMPLEMENTED：Rust 侧实现已确认存在。
- ADAPTED：实现机制不同，需要行为证据。
- VERIFIED：指定场景的 Java/Rust 可观察行为差分通过。
- DEPENDENCY_REUSED：由 Rust 依赖或共享基础设施承载，需逐项证据。
- PLATFORM_NA：Java 平台专属能力，有明确不迁移理由。
- UNSUPPORTED：接口/行为明确未支持。
- PARTIAL：一个 Java 类型中部分能力迁移、部分不支持。
- MISSING：没有实现也没有合理处置。
- NEEDS_REVIEW：自动化无法可靠判定。

只有经人工审查并附测试证据后才允许 VERIFIED。文件名/方法名匹配不得自动升级状态。

## Finance 特殊处理

`com.tencent.wework.Finance` 不在 CP 普通包根下，必须单独纳入源文件分母。Native 拉取、媒体、SDK 句柄和内存 Slice 管理能力不等同于普通 HTTP API。已知 Rust 会话存档服务对拉取/媒体方法返回 -99；纯 Rust RSA/AES 解密路径是 ADAPTED，不能宣称完整等价。

## 方法清单生成

优先在固定 Oracle worktree 中编译九个 Maven 模块，然后使用 `javap -protected -s` 读取编译后 class。descriptor 是重载身份的稳定基础；Java 源码泛型/参数/throws 文本作为辅助语义。构造器单独统计，不混入业务方法分母。类继承关系单独记录，避免把继承方法重复计入声明方法分母。

## 差分测试

Java Adapter 与 Rust Adapter 使用相同输入和 Mock HTTP/固定时钟/固定随机源。比较请求 URL、HTTP method、headers、JSON/XML、字段缺省/null/空串、响应、错误码、异常传播、重试和副作用。比较器必须按协议语义规范化，不得仅做字符串比较。

## 不变量

- 对象分母 = 九个核心模块 `src/main/java` 下全部 Java 源文件数。
- 方法分母 = 固定范围内所有 public/protected 声明方法记录数（含 Native，不含构造器；构造器另表）。
- 每条方法记录具有唯一 method_id。
- 方法矩阵行数 = 方法清单行数。
- 每个对象/方法恰好一个主迁移状态。
- 状态分项之和必须等于总数。
- 未经证据不得将候选状态标为 VERIFIED。

## T034 原生上传头名

Reqwest 请求类型保持不变。工作区统一采用带原名元数据的 http 1.5.0，仅 SDK 自建 Hyper 默认上传在同步拦截器运行期间为当前 HeaderMap 开启逐值记录。校验和大小写无关的键仍由 http 处理。收集结束后按最终请求头及值序列应用原名，显式配置优先，不记录值。独立下游没有启用根补丁时保留 T033 扩展路径。详见[适用范围和回环证据](../../../docs/verification/multipart-native-case-2026-12-17/README.md)。

## T035 独立下游接入

Cargo 忽略依赖工作区的补丁，普通 Reqwest 头名归一化后缺少原始信息。由调用方显式启动一次项目级接入，在 Cargo 定位的工作区配置中引用已验证的固定 Git 修订或同一 SDK 的相对目录，并核对 Cargo 实际选择的 http 来源。提供只读检查，保留其他配置，不在构建脚本中修改应用。独立回环从临时下游根复用上传验收代码。

## T036 SDK 独立头名类型

直接依赖仓库内的 http，实现与下游 Reqwest 依赖隔离。SDK 请求视图让同一链上的拦截器共享原生头表，保留原有 URL、方法、超时和流式正文。按最终值把拼写交给 T033，仍由原上传管线执行校验、排序和发送。原版 Reqwest 回调在写入前即受其依赖来源约束，不能将两种不同来源的 Rust 类型互换，继续支持 T035。

## T037 原版 Reqwest 类型

Cargo 不传递依赖根的补丁。通过调用方在构建命令中选择现成的 Cargo paths 配置，让原版 Reqwest 与 SDK 共享随附的 http。保持应用源码和清单不变，不写全局或应用 .cargo 文件。随附实现跟进 http 1.6.0，保留上游头名校验和 retain 行为。通过独立工作区用同一测试源对照普通构建与指定配置的构建。

## T038 普通构建

Cargo 只接受应用根工作区或构建配置的来源覆盖。以独立应用可直接保存的 .cargo/config.toml 指向经过 T037 验证的 http 1.6.0 Git 修订。由 Cargo 管理缓存和锁文件。保持应用源码与清单不变，无全局配置、构建脚本副作用或原名猜测。对同一份源码做未启用和启用两轮普通构建，验证锁文件可复用及原始报文。

## T039 由添加依赖的操作处理来源

原版 Reqwest 和 http 在应用清单解析时确定，SDK 构建脚本无法改变已解析的类型。提供独立的 Cargo 子命令，仅在用户显式执行添加小程序 SDK 时向独立应用根清单补齐 SDK 依赖和固定的 http 来源，复用已有声明，不覆盖用户设置。保留原始文本，解析后验证依赖树，处理旧锁文件，失败时撤销本次改动。构建与运行阶段不需要该命令。用仓库外独立应用及原回调做回归测试。

## T040 仅依赖声明的源码兼容接入

原版 http 的 HeaderMap 归一化后没有逐值原名，Cargo 不传播依赖的来源覆盖。保留 T037–T039 的原版类型路径。另提供显式选择的 Cargo 包别名，以既有模块路径暴露 T036 的借用请求视图、原生头表、对应的回调类型和小程序服务构造器。原版 Reqwest 客户端、请求底层状态及 SDK 发送逻辑继续复用。不通过构建脚本改写清单、扫描源码或猜测拼写。测试复用原版拦截器源码并独立核验注入客户端。此方式提供源码兼容，不能当作 crates.io 的 Request 类型等价。

## T041 注册表原版请求的头名回退

直接使用 crates.io Reqwest 和 http 时，大小写不同的自定义键在 SDK 接管前即可变成完全相同的头表，无法从最终请求推断任意原名。保留 T034 至 T040 的行为，补充一种无需改应用源码的部署选择。SDK 默认上传客户端初始化时读取 WXRUST_MINIAPP_UPLOAD_HEADER_NAMES，仅用于未登记且未捕获的实际自定义头。只允许头名，按最终值的顺序匹配，不注入头值，不改变外部客户端。独立应用测试同时检查 Cargo 来源和报文，禁止把指定拼写等同于自动恢复。

### T041 无配置对照验证

独立下游只使用 crates.io 的 Reqwest 与其原生 HeaderMap。在同一个请求中用字符串和运行时构造的 HeaderName 写入同名的不同拼写，删除部分重复值，核对剩余值的顺序和报文原名。将未启用捕获时的上游行为与自动保留目标分开记录。若上游开始保留原名，应重新评估接入条件。

## T042 函数属性自动捕获

按确认将接入范围放宽为创建拦截器的函数上添加一行 #[wx_rust_miniapp::preserve_upload_headers]。过程宏仅处理该函数内直接可见的写入和构造，不扫描项目，不修改源文件。原生头表继续执行实际操作。构造时关联的字节必须与实际键校验一致，retain 按位置同步记录，不保存头值。复用 T033 的同步作用域并按头表身份隔离请求。优先级沿用 T041。用未配置的独立应用复验原回调和动态写入，保留纯原生对照组。
