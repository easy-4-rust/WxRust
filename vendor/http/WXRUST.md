# WxRust 本地补丁

来自 crates.io hyperium/http 1.6.0，压缩包 SHA-256 为 a07dc2d082802d1782faa5b3c8ac252f3a4fc89f51e76c3f37dc2d1a5b857c05。保留上游 src、原始清单、README 和双许可证。原名收集仅修改 src/header/name.rs 和 map.rs。

自定义 HeaderName 在原始大小写与规范名不同时共享保存原名，哈希、比较、as_str 和普通序列化仍使用小写。仅显式开启收集的 HeaderMap 为重复值记录拼写，不保存值。升级时对照上游这两个文件重新验证，执行小程序 phase1_http_oracle 和 common 的 util::http 测试。
