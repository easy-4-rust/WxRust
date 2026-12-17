# 默认 Multipart 上传的原生 HeaderMap 验收

2026-12-17 · OpenSpec wxjava-1to1-migration-closure T034

## 拦截器

SDK 自建客户端仍接收原来的 Reqwest 请求。以下写法直接保留两个值各自的头名，无需登记或引入扩展。

~~~rust
let headers: &mut reqwest::header::HeaderMap = request.headers_mut();
headers.insert("X-API-ID", reqwest::header::HeaderValue::from_static("a"));
headers.append("x-Api-id", reqwest::header::HeaderValue::from_static("b"));
~~~

原生 insert、append、try_insert、try_append、entry 和 try_entry 在写入时保留可用的拼写。HeaderName::from_bytes 在进入拦截器前构造也能保留自定义名。覆盖会替换拼写，删除会清除记录。显式登记优先，传输层保留头仍由 SDK 管理。外部注入客户端走 Reqwest，线上头名由该客户端决定。

## 适用范围

根工作区通过 Cargo 补丁统一使用 [http 1.5.0](../../../vendor/http/WXRUST.md)。构造混合大小写自定义 HeaderName 时增加一份共享原名，仅开启收集的请求分配逐值拼写表。HeaderName 的比较、哈希和 as_str 保持原语义。

Cargo 不会将依赖项目的根补丁自动传给独立应用。独立应用要使用相同能力，需在其根清单的 patch.crates-io 表中指向同一份 vendor/http，并确认 cargo tree -i http 已解析该路径。未使用补丁时仍可编译，原有 UploadRequestExt 和显式登记继续生效。已经转为小写的普通字符串无法恢复历史拼写。整张替换请求头表、批量搬运时被合并成单一键的重复值，以及 http 内置标准头不保证逐值保留原名。

## 回环证据

固定 WxJava 4.8.4.B（a49d6e1461752c06b752d2afd8aeeb7e6e78cefe），使用合成数据。Rust 通过原生 HeaderMap 写入动态头和静态头。rust_head 为修改前基线，rust_dirty 为真，source_sha256 含本地 http 补丁源码和清单。

| 文件 | 输入 | Java POST | Rust POST |
| --- | --- | ---: | ---: |
| [order.jsonc](order.jsonc) | [默认](../default-multipart-2026-12-16/fixtures.jsonl) | 10 | 12 |
| [explicit.jsonc](explicit.jsonc) | [显式 Accept 和 User-Agent](../multipart-headers-2026-12-17/explicit.jsonl) | 3 | 3 |

13 组首发头名大小写及顺序一致，Rust 两次额外重放也保持对应顺序。28 次上传使用互不重复的 UUID v4。默认不附加 Accept，保留 WxRust/0.1.5 和中文字段名“描述”。完整报文比较仍为 13 项 DIFFERENT，差异包含独立随机边界、默认客户端标识和中文字段比 Java 问号替换多出的 22 字节。真实微信业务为 UNVERIFIED。

## 复验

分别使用上表两份样本和独立输出目录。严格比较预期退出码为 1，报告中不得出现执行错误。

~~~sh
python tools/compat/run_http_diff.py --java-root "$JAVA_ROOT" --fixtures "$FIXTURES" --out "$OUT"
python -m unittest discover -s tools/compat
cargo test -p wx-rust-common --features apache-multipart-experimental --lib util::http
cargo test -p wx-rust-miniapp --example phase1_http_oracle
cargo test -p wx-rust-miniapp --example phase1_http_oracle --features apache-multipart-experimental
~~~
