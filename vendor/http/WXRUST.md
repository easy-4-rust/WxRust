# WxRust 本地补丁

来自 crates.io hyperium/http 1.5.0，压缩包 SHA-256 为 918d3568bebf352712bc2ef3d46a8bcf1a75b373be6539de198e9105cbbf9ce0。保留上游 src、原始清单、README 和双许可证。生产变更集中在 src/header/name.rs 和 map.rs。value.rs 仅将上游测试中的旧整数常量写法换成关联常量，避免 Rust 1.99 的弃用错误。

自定义 HeaderName 在原始大小写与规范名不同时共享保存原名，哈希、比较、as_str 和普通序列化仍使用小写。仅显式开启收集的 HeaderMap 为重复值记录拼写，不保存值。升级时对照上游这两个文件重新验证，执行小程序 phase1_http_oracle 和 common 的 util::http 测试。
