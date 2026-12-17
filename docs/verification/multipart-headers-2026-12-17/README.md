# 小程序默认上传请求头顺序与客户端标识

2026-12-17 · OpenSpec wxjava-1to1-migration-closure T030

## 结果

使用 WxJava 4.8.4.B（a49d6e1461752c06b752d2afd8aeeb7e6e78cefe）和未启用实验特性的 WxRust，由两个进程分别对同一回环端口发送请求。凭证为合成数据。采集时的 rust_head 是改动前的提交，rust_dirty 为真，source_sha256 记录采集源码。真实微信业务未验收。

| 场景 | 证据 | 结果 |
|---|---|---|
| 未配置 Accept 和 User-Agent | [10 个样本](../default-multipart-2026-12-16/fixtures.jsonl) · [原始记录](order.jsonc) | 10 对首发共有头按不区分大小写的头名逐项比较，顺序全部一致。Rust 的两次额外刷新重放也保持该顺序 |
| 双方显式设置 Accept 和 User-Agent | [3 个样本](explicit.jsonl) · [原始记录](explicit.jsonc) | 3 对头名大小写及顺序完全一致，Accept 均为 application/json，User-Agent 均为 WxCompat/1，各出现一次 |

默认顺序为 Accept-Encoding、拦截器业务头、Host、Content-Length、Content-Type、Connection、User-Agent。显式提供的 User-Agent 保留在业务头的原位置。Host 默认根据拦截器修改后的目标生成，含非默认端口。外部注入的客户端继续控制自己的头策略。

未显式指定时，Reqwest 0.13.5 的 ClientBuilder 默认带 Accept，execute_request 在拦截器之后补齐缺失的默认头，最终会在末尾增加 Accept: */*。Java 未发送此头。默认身份分别为 WxRust/0.1.5 和 Apache-HttpClient/5.5.2 (Java/17.0.12)。部分自定义头拼写仍有大小写差异，如 X-Wxrust-Probe 与 X-WxRust-Probe。参见 [Reqwest 的客户端实现](https://docs.rs/reqwest/0.13.5/src/reqwest/async_impl/client.rs.html)。

所有请求均独立生成 HC5 格式的随机 UUID v4 边界。中文键“描述”保留可逆 UTF-8 编码，比 Java 的问号替代多 22 字节。两组严格判定分别为 10 和 3 项 DIFFERENT，未通过修改报文或替换随机值改变判定。

## 复验

分别将 FIXTURES 设为表中的两个样本文件，使用不同输出目录。差分报告预期退出码为 1 且没有基础设施错误。

~~~sh
python tools/compat/run_http_diff.py --java-root "$JAVA_ROOT" --fixtures "$FIXTURES" --out "$OUT"
python -m unittest discover -s tools/compat
cargo test -p wx-rust-miniapp --example phase1_http_oracle
~~~
