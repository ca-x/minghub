# 行为对照

参考 easytier-pro-app 的 fc61a5c 版本。图形版由 NSH、nsh-longbridge 和 Rust 实现，CLI 使用 Ratatui，共享嵌入式 EasyTier 与 MingHub 接口。

| 参考源码 | 鸣台的实现 |
| --- | --- |
| auth/console_auth_http_service.dart | 浏览器设备码授权、待批准状态、刷新凭据、网络及受管设备操作。MingHub 只提供 local 区域，可自动分配或指定私有 IPv4 /24 |
| auth/token_connection_profile_store.dart | 导入 tcp 地址和 ming 协议。用户选择记住后，图形版使用系统密钥库。短期授权码及访问令牌排除在序列化之外 |
| core/core_lifecycle_service.dart | 共享 Rust 核心，区分控制通道、等待审批、实例启动与故障。随应用发布固定版本的 EasyTier |
| home/workspace_home_* | 网络切换、创建与删除、设备加入与移除、查看节点生效配置与子网路由。连接页统计最近 24 个采样点的收发总速率 |
| core/android_core_runtime.dart | 使用 Android VpnService 授权和前台服务。另有独立的 iOS PacketTunnelProvider，两个平台均使用 EasyTier 共享移动 TUN 接口 |
| desktop/app_update_service.dart | 仅检查本项目公开的稳定客户端版本。签名清单使用 NSH updater 校验，安装延后至退出 |
| telemetry/app_client_reporter.dart | 可选的每日平台统计，仅发到当前 MingHub。省略参考实现中的安装标识和设备 ID |

与官方服务不同，鸣枢按账号所在工作区授权。客户端固定使用随包构建的核心，未提供独立核心下载或多区域云服务。真机验证进展见 [体验审查](REVIEW.md)。
