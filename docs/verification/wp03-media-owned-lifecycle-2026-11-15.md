# WxRust Phase 1 / P0-14~15：托管式素材文件生命周期与跨平台文件名安全

验证日期：2026-11-15。机器摘要采用 `.jsonc` 文件名，内容为无注释 JSON；仓库忽略规则屏蔽 `*.json`。WxJava Oracle 固定为 4.8.4.B / a49d6e1461752c06b752d2afd8aeeb7e6e78cefe。Rust 工作区为 feature/wxjava-1to1-phase1，验证开始 HEAD 为 cf8945fbe23cc0bbd40ec57ed3c963426683b94f。

## 结论

本轮在既有 PathBuf 文件接口之外，新增所有权托管的 WxMaMediaFile；不改变既有 get_media_file() -> PathBuf 和 get_media() -> Vec<u8> 的签名。内置服务通过 get_media_file_owned() 返回托管对象，Drop 尝试删除临时文件和专属目录；调用方可用 cleanup() 显式清理并检查 I/O 错误，或用 into_path() 转移清理责任。

文件名处理增加跨平台安全规则，避免 Content-Disposition 文件名成为路径穿越或 Windows 特殊文件名。没有把这些 Rust 安全适配宣称为 Java 原始文件名逐字节一致。

## 1. Java 行为依据与差异边界

固定 WxJava 源码中 FileUtils.createTmpFile(InputStream, name, ext, tmpDirFile)：
- 使用 File.createTempFile(name, "." + ext, tmpDirFile) 创建临时文件；
- 调用 deleteOnExit() 注册 JVM 退出清理；
- 再将输入流复制到文件。

HttpResponseProxy 的文件名解析优先匹配小写 filename*=utf-8''，URLDecoder 按 UTF-8 解码；否则匹配 filename="..."。Java 的临时文件清理时点是 JVM 退出，不是 File 对象释放。

Rust 新增的 RAII 类型不是对 JVM shutdown hook 的逐机制复刻，而是提供更符合 Rust 所有权模型的附加 API：
- WxMaMediaFile::path() 借用路径；
- Drop best-effort 删除文件及其私有目录；
- cleanup() 显式清理并返回 I/O 错误；
- into_path() 关闭自动清理，将文件和父目录的清理责任交给调用方。

原 get_media_file() 保留 PathBuf 返回契约，内部复用托管下载后调用 into_path()；因此该便利接口仍要求调用方清理。原 get_media() 字节接口不变。

## 2. 文件名安全策略

safe_temp_file_components() 现在：
1. 同时剥离 POSIX / 与 Windows \ 路径前缀，仅使用最后一个 leaf；
2. 将控制字符及 Windows 不允许的 < > : " / \ | ? * 替换为下划线；
3. 清除 base 与 extension 末尾的空格和点；
4. 对 CON、PRN、AUX、NUL、COM1..COM9、LPT1..LPT9 设备名加前缀下划线；
5. 空 base 使用安全回退名；base 最多 80 个 Unicode 字符，extension 最多 32 个 Unicode 字符；
6. 没有 extension 时不再生成尾随点；
7. 仍使用独立 wxma 临时目录、create_dir 与 create_new，避免覆盖现有文件。

Unix 平台创建专属目录时请求 0700 权限、文件请求 0600 权限。Windows 使用系统继承的临时目录 ACL；本次执行环境为 Windows，未在 Linux/macOS 上实际运行权限验证。

## 3. RED / GREEN 与测试

- 首先增加 WxMaMediaFile Drop / into_path / cleanup 测试，以及路径穿越、Windows 保留设备名、尾随点/空格、非法字符和长度边界测试；首轮编译 RED，因类型和 sanitizer 尚不存在而失败。
- 实现后文件名与原有下载专项：11 passed / 0 failed。
- WxMaMediaFile 所有权单元测试：3 passed / 0 failed（Drop 删除、into_path 转移、显式 cleanup）。
- 成功下载后的托管生命周期真实 Loopback 集成测试：1 passed / 0 failed；请求先取得 Token，再请求素材；验证字节、文件存在、Drop 后文件与专属目录均消失。
- 原有下载中途取消和截断响应测试继续通过，确保成功交付前由 PendingMediaFile 独占并清理部分产物。
- 既有 Trait 实现者兼容测试同时验证 get_media_file 与 get_media_file_owned 默认返回明确 unsupported 错误，无需新增实现方法。

## 4. 工程验证

执行目标目录：D:\WxRust-Phase1-continued-target-20261115；没有删除既有构建缓存。

- MiniApp package 定向全量测试：cargo test -p wx-rust-miniapp --offline --locked，491 passed / 0 failed。
- 最终 Workspace 全量测试：cargo test --workspace --offline --locked，5040 passed / 0 failed / 1 ignored，汇总 215 个 test-result 组；日志 SHA256 `eee702dd8a3767275d2266c1797b49326102dccff6d64ff47e03721d2fb9aaed`。
- Workspace Check：cargo check --workspace --all-targets --offline --locked，exit 0；日志 SHA256 `aced3cb4e7082307ac2beb511aa62ed3dea0fcbd46af997c7932335f77f95bb1`。
- 严格 Clippy：cargo clippy -p wx-rust-miniapp --all-targets --all-features --offline --locked -- -D warnings，exit 0；日志 SHA256 `86a3dc9bb12d421a796481736582e5dd18e9521c707fd3524593c7f74d200d35`。`cargo fmt --all -- --check` exit 0。
- 验证日志目录：`D:\WxRust-Phase1-continued-target-20261115\validation-20261115-final`。本轮新增/修改源码涉及 4 个文件：wx_ma_media_service.rs、g1_services.rs、wx_ma_media_service_impl.rs、sub_domain_g1_core.rs。

491 项是 MiniApp package 定向测试结果；5040 项是最终源码下独立执行的全 Workspace 汇总，不将两者相加。

## 5. 未完成 / 不宣称

- Java deleteOnExit 与 Rust Drop 触发时点不同；这是刻意提供的 Rust 附加所有权 API，不是机制一比一。
- get_media_file() -> PathBuf 仍保留手动清理语义；get_media() -> Vec<u8> 仍是 ADAPTED。
- Drop 无法报告删除错误；如果调用方在 Windows 仍持有外部文件句柄，Drop 删除可能失败。需要确定性错误反馈时应关闭句柄并调用 cleanup()。
- Windows 文件名规则已在 Windows 执行；Linux/macOS 运行时行为和 Unix 权限模式未在本轮跨平台 CI 中实测。
- Java File.createTempFile 与 Rust sanitizer 对恶意/非法文件名的处理策略不同，属于安全性适配；没有声称文件名完全相同。
- Multipart 原始 Wire boundary / Header 字节差异仍未解决；Token 并发刷新、取消/超时跨场景、Redis 多进程、Pay V3、CP Finance Native 仍未完成。
- 方法矩阵 VERIFIED 仍为 0；本轮只验证指定 API 与资源生命周期，不代表整个 WxJava/WxRust 一比一迁移完成。
- 未 commit、push、merge 或 release。
