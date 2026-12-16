# P0-17 第三阶段 · Multipart 双运行时差分

2026-12-14 · **OPEN** · 仅限本地回环。默认路径保持 Reqwest Form，未启用生产切换。

## 核心结论

对同一批输入分别运行 WxJava 与 WxRust。四个正常场景中，实验路径将 MIME 和表单载荷相符数从 3/4 提高到 4/4。两个模式均为 0/4 完整请求字节相同。测试端点使用预设响应，微信实际业务行为为 `UNVERIFIED`。

| 场景 | Java 实体字节数 | 默认 Rust | 实验 Rust | 默认 MIME / 载荷 | 实验 MIME / 载荷 |
| --- | ---: | ---: | ---: | --- | --- |
| Media 文件 | 262 | 284 | 262 | 均一致 | 均一致 |
| Common 单字段 | 441 | 474 | 441 | 均一致 | 均一致 |
| Unicode 字段与文件名 | 617 | 487 | 617 | 均不同 | 均一致 |
| Common 多字段 | 754 | 809 | 754 | 均一致 | 均一致 |

两端独立生成随机 boundary。实验路径和 Java 都使用 `httpclient_boundary_<UUIDv4>`，值不同。四个实验样本的 Part 头字段一致，按分隔符替换 boundary 后实体相符，此项只用于定位差异。原始请求头中，Java 包含 Accept-Encoding、Connection、User-Agent，Rust 发送 Accept，字段顺序和大小写也不同。完整 Header block 与原始 Body 均不相同。所有 POST 的 Content-Length 与实收字节数相符。全部请求均捕获到预期静态头及各自的 Token/API 动态头，这不能证明任意多拦截器执行顺序一致。

## 错误与重放

两种 Rust 路径在以下三例中的响应行为相同。完整差分每组均为 7 个 DIFFERENT，进程退出码 1，基础设施错误数为 0。

| 回环输入 | WxJava | WxRust | 结论 |
| --- | --- | --- | --- |
| HTTP 200，errcode 40013 | WxErrorException，40013 | WxErrorException::Wx，40013 | 错误码一致，原始请求仍不同 |
| HTTP 503，errcode 40013 | WxRuntimeException，http_status | WxErrorException::Wx，40013 | HTTP 状态与响应体解析优先级不同 |
| 首次 40001，刷新后预设成功 | 2 次 Token、1 次上传，ClosedChannelException | 2 次 Token、2 次上传，第二次成功 | 重放次数和最终结果均不同 |

固定提交的 `CommonUploadRequestExecutorHttpComponentsImpl.execute` 以同一文件输入流构建 InnerStreamBody。对 HttpClient 5.5.2 的 `InputStreamBody.writeTo` 执行 javap 可见读取后关闭输入流。MiniApp 的 `BaseWxMaServiceImpl` 通过同一闭包重试原参数。这与观测到的通道关闭相符。Rust 的 `execute_internal` 克隆参数，可重发文件内容。本轮保留此差异，未人为制造关闭错误。Java 的 `hc.Utf8ResponseHandler` 继承 AbstractHttpClientResponseHandler，后者在 HTTP 状态 ≥ 300 时抛出异常。Rust 上传执行器先读取响应体并解析微信错误。

取消测试在实验上传的完整实体已被服务器读完、响应尚未发回时中止任务，客户端仍存活，服务器观察到连接关闭。该测试未覆盖传输中途取消或大文件峰值内存。实验序列化器仍构造完整缓冲区。

## 如何复跑

基线为 WxJava 4.8.4.B `a49d6e1461752c06b752d2afd8aeeb7e6e78cefe`，WxRust `cf8945fbe23cc0bbd40ec57ed3c963426683b94f` 加本地修改。JDK 17.0.12，Maven 3.9.9。两次运行使用相同源码摘要、Java 关键类摘要和输入摘要。完整报告存放在 `artifacts/phase1-diff/http-multipart-p017-20261214-{default,hc5}-01/report.json`。同名 JSONC 记录摘要、请求体及头部哈希、调用计数和错误分类。回环端口和随机 boundary 每轮变化。

在仓库根目录使用 PowerShell 7。以下命令复用本机已恢复的固定提交、Maven 依赖和 Cargo 离线缓存。每次生成新目录。Runner 会对独立的 Java 验证副本执行 Maven clean。

```powershell
$w = 'D:\build\wxrust-p017-20261214'
$env:TEMP = 'D:\Temp'
$env:TMP = $env:TEMP
$env:JAVA_HOME = 'D:\Java\jdk-17.0.12'
$env:MAVEN_ARGS = "-s $w\settings.xml -gs $w\settings.xml -B -ntp"
$env:CARGO_HOME = "$w\cargo"
$env:CARGO_TARGET_DIR = "$w\target"
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_INCREMENTAL = '0'
$env:PYTHONUTF8 = '1'
$run = Join-Path $w ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $run | Out-Null
Get-Content tools/compat/http/multipart-phase1-fixtures.jsonl,tools/compat/http/multipart-error-fixture.jsonl -Encoding utf8 |
    Set-Content "$run\matrix.jsonl" -Encoding utf8NoBOM
python -B tools/compat/run_http_diff.py --java-root "$w\oracle" --fixtures "$run\matrix.jsonl" --out "$run\default"
python -B tools/compat/run_http_diff.py --java-root "$w\oracle" --fixtures "$run\matrix.jsonl" --out "$run\hc5" --apache-multipart-experimental
```

实验模式要求显式选择且仅支持 multipart 上传。两种模式都校验适配器标记、每次 POST 的 boundary 格式和调用次数。带引号的 boundary 按 MIME 参数解析，保留原始头字节。比较器逐次比较已配对请求，重试次数不同或任一次有差异时，汇总相等标记为 false。多次请求的逐项证据见 `upload_attempts` 和原始轨迹。退出码 0 表示严格等价，1 表示存在行为差异，2 表示输入、构建或证据校验失败。

## 回归及剩余工作

- `python -m unittest discover -s tools/compat` 通过 65 项。覆盖错误轨迹缺失、矛盾调用计数、首次上传不符但重试相符、错误模式标记和带引号的 boundary。
- `cargo test --workspace --offline --locked --no-fail-fast` 通过 5052 项，失败 0，忽略 1 项 CP attachment_builder 文档测试。
- Common 启用实验功能通过 316 项。MiniApp 的 phase1_http_oracle 示例默认通过 1 项，启用实验功能通过 2 项。两种模式的示例 Clippy 严格检查均通过。
- 优先明确 503 状态与微信错误体的处理契约、文件重放的兼容策略。外层请求头、内存和真实微信端点验证仍待处理。未修改方法矩阵，未同步或归档整个变更。
