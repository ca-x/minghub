# MingHub 迁移验证

Go 版归档标签 [`go-console-archive`](https://github.com/ca-x/minghub/tree/go-console-archive) 指向 `b9abb2d:console/server` 所在提交，使用 Go 1.27.3。Go `netcfg`、`nodeauth`、`store` 测试通过；`cmd/console` 缺少预构建的 `webdist`，`api.TestCheckWebSocketTLSSuccess` 返回证书校验警告，原工程全量测试未通过。

## hashutil

| Go | Rust | 验证 |
| --- | --- | --- |
| `Hash` | `password::hash` | `random_salts_and_unicode_round_trip`；用原 Go `Check` 对 Rust 生成的含 NUL 和长 Unicode 密码记录验证正例与错密 |
| `Check` | 私有 `password::port::check` | `replay_go_check` 重放 `rust/app/tests/fixtures/hashutil/cases.jsonl`；原包没有测试 |
| 登录调用方 | `password::verify` | `reads_go_records_without_normalizing_passwords`、`rejects_corrupt_records_before_derivation` |

双方使用 PBKDF2-HMAC-SHA256、120000 轮、16 字节盐和 32 字节摘要。密码按 UTF-8 原样处理，保留空格和 NUL；不支持 Go 任意非 UTF-8 字节字符串。随机源失败时 Rust 返回错误。公开校验接口只兼容 `Hash` 写出的固定参数，不接受自定义轮数、截短摘要或换行。私有差分入口保留 Go 非严格解析语义，但不支持大于 `u32::MAX` 的迭代数。Go 1.27 空摘要会 panic，差分入口返回相同错误文本，公开入口直接拒绝。认证接入时应在阻塞线程池执行派生。

2026-12-13：在临时 Go 源码副本用 `rust-anything` 5.3.1 为 `Check` 生成 `replace` 桥，随机 `Hash` 不做字节比较。`diff`、`gate` 精确匹配 246/246，包括 14 个额外输入；Go 桥不支持 held-out。`bench` 在此样本集平均 Go 370165 ns、Rust 含桥 242283 ns，绝大多数是无效输入，不代表真实登录吞吐量。生产库不链接桥接代码。

## 控制面与中继

| Go / 官方参考 | Rust | 行为验收 |
| --- | --- | --- |
| `consolecfg.Load`、`cmd/console` | `main.rs`、`api::Hub` | 通过环境变量初始化，管理员无默认口令，SQLite 与 UI 内嵌构建见 README |
| `configsrv.New`、`nodeauth`、官方 `client_manager/session.rs` | `control.rs`、`store::heartbeat` | `official_client_lifecycle` 使用上游 `WebClient` 进行真实 TCP 能力协商、加密重连、待审批、下发与撤销；不用 webhook 或外部配置进程 |
| `store`、工作区、密钥 | `store.rs`、`api.rs` | `authorization_rotation_and_workspace_isolation` 检查固定地址、未登录拒绝、只读权限、跨区隔离、密钥轮换及登出 |
| `netcfg.Apply`、`ApplyNodeOverrides`、`PortForwards`、`BuildACL` | `policy.rs` | 直接使用官方 NetworkConfig JSON 字段，不接收旧 UI 的布尔取反别名。测试托管字段保护和端口边界 |
| 官方 `central_network/gateway.rs` | `relay.rs` | `official_client_lifecycle` 在禁用 P2P 时连接两个真实上游客户端实例，确认二者无直接连接，并通过虚拟 TCP 读回发送的 7 字节 |
| Vue 两套管理页 | `web/src/main.tsx` | React 操作新 REST 路由。浏览器验证登录、网络创建及移动端布局 |

本仓库验证：`cargo fmt --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test --locked`、`cargo build --release --locked`、`cargo doc --no-deps`。上游库和构建依赖有自身的编译警告。`.github/workflows` 运行 `actionlint`，Compose 文件按 Compose Spec JSON Schema 校验。当前环境没有 Docker daemon，不代表镜像、实际 NAT 或远程 Actions 已验证。

## 非等价范围

- 承诺兼容的是上述官方客户端链路，不是旧 REST、旧 SQLite 表、Go 的环境变量或每个 Go 导出函数。`rust-anything obligations --check` 在临时 Go 树报告 24 个阻塞项；未执行全应用 `app lift`，不宣称专业版完整等价。
- 登录使用短期 Bearer 会话；设备接入使用网络密钥地址和手工审批。无效接入密钥直接拒绝 RPC，不复用 `TestInvalidEnrollmentKeyReturnsEmptyNetworkConfigList` 的 webhook 响应结构。已知设备离线时无法强制清空其缓存。
- 内置中继只启 TCP、UDP，不套用旧版 `TestApplyRewritesPeerURLsByRelayProtocol` 的 WSS 端口推算。外部共享节点原样传给客户端。支持实例级实时连接和路由诊断、按网络或设备恢复策略历史，未实现旧的 WSS 证书预检、SSH 终端、HTTP/RDP 服务代理、WireGuard 门户、全量拓扑及逐字段历史回滚。旧库迁移、商业计费和工单不在本次范围内。
