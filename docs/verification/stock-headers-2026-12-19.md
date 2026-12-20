# 原版 Reqwest 上传头名的部署设置

OpenSpec wxjava-1to1-migration-closure T041 · 2026-12-19

适用于已有拦截器直接操作 crates.io 的 reqwest::Request 与 reqwest::header::HeaderMap、且自定义头的拼写规则固定的应用。保持正常的 SDK 依赖和原版 reqwest 0.13，使用包含 T041 的 WxRust 修订。无需改 Rust 源码、运行接入工具、使用 SDK 请求视图、重命名依赖或覆盖 http。

## 使用方式

正常执行 cargo build。只在启动应用的进程环境中提供所需的自定义头名，不填写头值。PowerShell 示例适用于同一个终端中启动的应用。

~~~powershell
$env:WXRUST_MINIAPP_UPLOAD_HEADER_NAMES = 'x-App-ID, X-APP-ID, X-Tenant-ID'
~~~

Linux 示例

~~~sh
export WXRUST_MINIAPP_UPLOAD_HEADER_NAMES='x-App-ID, X-APP-ID, X-Tenant-ID'
~~~

SDK 自建上传客户端在初始化时读取一次。修改部署设置后重启应用。注入的 Reqwest 客户端不读取此设置。未设置、空字符串或只有空格和制表符时保留原行为。

## 匹配规则

- 逗号分隔头名，忽略两端的空格与制表符。只改变请求中已经存在的自定义头名拼写，保留所有实际头值和顺序。配置不会创建请求头。
- 同名键只写一次时，所有值共用该拼写。写多次时，按拦截器链完成后剩余的值逐个匹配。上例中如果有两个 x-app-id 值，则分别发送 x-App-ID 和 X-APP-ID。多项拼写与值数不符时，整个键沿用默认标题式拼写，避免猜测已删除值的位置。
- 优先级按键生效。服务构造器明确登记的拼写优先，其次是拦截器已捕获的拼写，最后才使用环境设置。同一键混用扩展方法和原生写入时，已捕获的键不会用环境设置补齐尾部。
- Host、Connection、Content-Length、Content-Type、Transfer-Encoding、Accept-Encoding、Accept 和 User-Agent 不接受此方式改写。包含空项、冒号、换行或其他无效头名字符时，默认上传在发送前返回错误，不回显配置内容。
- 环境设置对进程中使用此路径的客户端共用。需要随请求动态改变大小写的场景可选择[显式写入方法或原生捕获](multipart-native-case-2026-12-17/README.md)。

## 能力边界与复验

[Reqwest 的 headers_mut](https://docs.rs/reqwest/0.13.5/reqwest/struct.Request.html#method.headers_mut) 返回原版头表。[HeaderName](https://docs.rs/http/1.6.0/http/header/struct.HeaderName.html#method.as_str) 暴露小写名称。[Cargo](https://doc.rust-lang.org/cargo/reference/overriding-dependencies.html#the-patch-section) 忽略依赖工作区的补丁。两个输入 x-Custom-ID 和 X-CUSTOM-id 配相同值，在拦截器返回时可得到完全相同的头表。仅凭最终请求无法恢复任意原始拼写。

[独立项目](../../tools/compat/stock_headers/Cargo.toml)直接依赖原版 Reqwest。[隔离测试](../../tools/compat/stock_headers/tests/deployment.rs)在子进程中分别验证纯原生写入、混用扩展且未设置、设置有效、设置非法和外部客户端五种情况。回环报文也覆盖中文字段、独立随机 boundary、WxRust 标识和默认不添加 Accept。

~~~sh
cd tools/compat/stock_headers
cargo build
cargo tree -p stock-headers --depth 1
cargo tree -p reqwest --depth 1
cargo test --locked --offline
~~~

在 CI 中另行复用[原版回调源码](../../tools/compat/reqwest_original/tests/original.rs)。不提供拼写时两行均为 X-App-Id，指定两个拼写后分别为 x-App-ID 和 X-APP-ID。测试只访问回环服务，真实微信业务验收按要求跳过。

### 2026-12-20 无配置对照

独立应用执行普通 `cargo build`，再用 `cargo tree -p reqwest --depth 1` 核实 Reqwest 0.13.5 直接使用注册表 http 1.6.0。SDK 内部另有用于请求视图的 http 副本，仅看到依赖树中存在该副本，不能证明原版请求使用了它。

清除部署设置后，对照测试通过字符串写入 `x-Custom-ID: 42`，再追加一个待删除的值，最后从运行时字节构造 `X-CUSTOM-id: 43`。调用 `retain` 后，回环服务器实际收到以下两行。

~~~http
X-Custom-Id: 42
X-Custom-Id: 43
~~~

这项对照检查值的顺序和当前默认拼写。要单独检验“能否自动保留原名”，可在未设置部署变量、未应用补丁的独立环境中，从仓库根目录执行以下命令。

~~~sh
cargo test --manifest-path tools/compat/reqwest_original/Cargo.toml --test original
~~~

此命令按每个值的原始大小写断言。在上述版本中该断言失败。若上游提供逐值原名，应重新执行此验收并更新对照组。真实微信验收仍未执行。
