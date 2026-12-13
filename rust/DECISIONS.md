# ADR-001：独立替换 Go 控制台

2026-12-13 已确认。`main` 构建 Rust 单二进制，旧分支只读。优先密码兼容、官方客户端接入与内置中继，保留自托管专业功能，排除商业计费和工单。React 使用两套 Web 的交互设计和根目录图标，不依赖 Vue 运行时。

## ADR-002：控制和数据使用官方同版本库

`easytier-web` 不是库入口。复用 `BidirectRpcManager`、加密隧道和 `create_native_instance`，由 MingHub 持有控制会话及每个私有网络的独立中继。Buf 从同一提交生成消息描述符，Prost 编译后在边界与官方消息类型互转，不把自定义 RPC 当成 gRPC。
