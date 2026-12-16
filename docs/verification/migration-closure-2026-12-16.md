# WxJava 迁移离线验收 · 2026-12-16

对应 [wxjava-1to1-migration-closure](../../openspec/changes/wxjava-1to1-migration-closure/tasks.md)。本次按用户要求跳过真实微信业务，状态保持 UNVERIFIED。仅验证限定样本、已有适配契约和清单完整性。样本通过不会批量更新方法矩阵。

## 基线与同步账本

| 版本 | 固定提交 | 口径 |
|---|---|---|
| 4.8.4.B | a49d6e1461752c06b752d2afd8aeeb7e6e78cefe | 9 模块，3,288 个源文件，57,440 条方法和等量矩阵行 |
| 4.8.6.B | b650e5d2b80496816adb76b05dcc64865bff4feb | 10 模块，4,176 个源文件，包含新增 Store |

原矩阵共 5,480 个方法候选、48,714 个文件候选、3,225 个待审、1 个适配、16 个不支持、4 个平台专属，VERIFIED 为 0。原基线审计无错误。Finance 的 21 行含解密适配、原生拉取及媒体不支持、平台能力分组。私有协议不在本变更范围。

- [源码增量](../migration/4.8.6.B/sources.csv) 新增 888 个文件，修改 496 个。1,197 个文件候选，187 个待审。
- [声明与字节码增量](../migration/4.8.6.B/api.csv) 新增 14,425 项，删除 89 项，声明变化 20 项，仅指令变化 218 项。共 12,209 项候选、2,454 项待审、89 项待审删除。删除记录不触发 Rust API 删除。
- 用固定提交的 Git blob 校验来源。在干净目录中以 JDK 17 和 Maven 3.9.9 编译，用 javap -protected -constants -s -c 比较模块、类、成员和 JVM 描述符。包含类型、字段、构造器、生成成员和部分非公开类型，不和原方法分母相加。跳过匿名类，常量池索引归一化。私有实现、注解、依赖和间接行为仍需阅读源码差异。指令变化只能提示复核，不能直接认定为业务修复。两次生成的分类统计一致。

## 离线验证范围

| 任务 | 实测内容 | 边界 |
|---|---|---|
| T017、T018 | HTTP 真实双运行时回环、支付订单查询 JSON、企微存档 JSON、签名与错误样本 | Finance Native 按规格验证不支持结果 |
| T020 | 普通及稳定版 Token 的 503 拒绝、共享配置刷新、取消、超时、错误传播和已有 Session 回归 | 共享配置只覆盖同进程。Redis 去重测试在 CI 独立执行 |
| T021 | 既有 11 个支付签名场景，18 个 V3 测试含证书、RSA、AES-GCM、验签后处理、商户检查、失败重试、重复通知，以及独立的容量和处理中测试 | 新入口 WxPayNotifyGuard 仅适用直连商户，必须共享实例并提供可信验签函数。进程重启、跨实例和事务提交后崩溃仍需业务数据库唯一约束 |
| T022 | 企业与应用、通讯录、存档 Token 交叉过期，既有授权企业隔离、路由去重、存档解密和未支持错误 | 无官方 Native 动态库调用 |
| T023 | MP 标签、小程序打印机、开放平台组件 Token、Channel 与 Store 订单号 | 每模块两条固定样本。Open 对比两个公开值，Store 来自 4.8.6.B |
| T024 | AISpeech 对话响应和 Qidian 外呼响应 | 各两条成功或缺省值样本，未向生产服务发送请求 |

[Java 生成器](../../tools/compat/java/ModuleOracle.java) 和 [Rust 回归](../../crates/wx-rust/tests/migration_golden.rs) 对 9 个模块共 19 条样本逐例检查 ID、数量和 JSON 值。Common 另走 HTTP 回环。P1、P2 的覆盖范围限于所列契约，完整方法级兼容率仍未知。

## HTTP 分层证据

[机器记录](migration-closure-2026-12-16.jsonc) 含原始日志 SHA-256 和修复前后逐例结果。503 携带合法 Token 时，修复前 Rust 多发一次 API 请求，修复后为零。GET XML、带声明或前导空格的 POST XML 按语法错误处理，避免回显正文。精确以 &lt;xml&gt; 起始的文本 POST 保留原分支。另覆盖 302、40001 刷新重放和同名多值头。重复默认头仅在显式回环适配器中追加，不改变生产客户端默认头规则。

诊断工具单独比较返回值或错误类别和错误码、请求次数、顺序、URL、方法、自定义头、正文及响应。仅将 raw_header_block_hex 独立列出。7/7 观察结果一致，7/7 原始请求头不同，严格运行器预期退出 1，零基础设施错误。不得据此认定原始报文一致。

Common 额外以本地 TCP 验证 HMAC-SHA256 在请求头覆盖后计算、103 后读取最终响应、分块 gzip 字节保真。该测试检查压缩字节，未验证与 Java 自动解压一致，也不能替代各业务模块的签名协议验证。

[P0-11、P0-16 文件生命周期](wp03-media-owned-lifecycle-2026-11-15.md) 依原规格按 ADAPTED 处置。已有下游 trait 默认实现兼容性、取消清理、成功后所有权转移测试。PathBuf 由调用方清理，托管文件 Drop 尽力删除，Windows 外部占用可能阻止删除。与 JVM 退出时删除的时点不同。

[P0-10、P0-17 原始上传](wp03-multipart-headers-2026-12-16.md) 仍有随机 boundary、头、长度及文件重放差异。历史 30 对 POST 均未严格相等。保留默认上传行为和实验入口，未固定生产随机值，未伪造客户端身份。真实微信回归按用户要求延后。

## 复现

准备包含两次提交的 Git 仓库 REPO 和两个干净源码目录 BASE、UP。两版分别以 Maven -pl 选择 pay、cp、miniapp、open、channel、mp、qidian、aispeech 对应的 weixin-java-* 模块，UP 另加 weixin-java-store，使用 -am -Dmaven.test.skip=true compile 构建依赖及 Common。将原版九个 target/classes、上游 Store 的 target/classes 和 Maven 依赖按该顺序设置为 CLASSPATH，避免额外的 WxJava jar。OUT 为独立临时目录。

```sh
python scripts/audit_phase1_migration.py --java-root "$BASE" --objects docs/superpowers/data/inventory_java_objects.csv --methods docs/superpowers/data/inventory_java_methods_phase1.csv --matrix docs/migration/METHOD_COMPATIBILITY_MATRIX.csv --report-json "$OUT/audit.json"
python tools/compat/upstream_delta.py --repo "$REPO" --base "$BASE" --upstream "$UP" --out "$OUT/delta"
javac -proc:none -encoding UTF-8 -d "$OUT" tools/compat/java/ModuleOracle.java
java -cp "$OUT:$CLASSPATH" ModuleOracle tools/compat/module-inputs.jsonl "$OUT/golden.jsonl"
diff -u tools/compat/module-golden.jsonl "$OUT/golden.jsonl"
python tools/compat/run_http_diff.py --java-root "$BASE" --fixtures tools/compat/http/closure-fixtures.jsonl --out "$OUT/http"
python tools/compat/closure_observations.py "$OUT/http"
python -m unittest discover -s tools/compat
cargo test --workspace --no-fail-fast
cargo test -p wx-rust-miniapp --example phase1_http_oracle
```

Windows Java 类路径分隔符改用分号。HTTP 严格比较返回 1 后仍需单独运行观察脚本，若出现 INFRA_ERROR 则先排查环境。
