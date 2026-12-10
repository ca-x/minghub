# EasyTier Pro Console 自托管兼容性

开源 EasyTier 提供组网数据面、路由、中继和独立的 Web 配置能力。Pro App 提供账号登录、工作区和网络操作，本机隧道由 EasyTier runtime 提供。Pro installer 负责设备注册及本机服务生命周期。Pro Console 是独立后端，公开仓库中的 App 和 installer 源码可用于核对客户端契约。Console 的正式后端和自托管发行方式尚未从公开资料确认。

## 客户端接入

| 客户端 | 自建服务配置 |
| --- | --- |
| Pro App v1.0.8 账号模式 | 构建时传入 `--dart-define=EASYTIER_CONSOLE_URL=https://api.example.com`。源码中默认值为 `https://api.console.easytier.net`。 |
| Pro App v1.0.8 设备令牌模式 | 在「使用设备令牌连接」的高级设置填自建配置服务器地址，如 `tcp://config.example.com:22020`，并单独填入设备令牌。启动仍会请求构建时 API 的版本接口。 |
| Pro installer | 使用 `--server` 配置 HTTPS API，使用 `--config-server` 覆盖配置服务器。参考安装器 README 的完整参数。 |

## 控制面接口与准入

- HTTPS API 需按客户端实际请求兼容设备码登录、令牌刷新、身份与工作区、接入密钥、网络及节点接口。版本接口 `GET /api/v1/releases/latest` 提供 core 版本及 `web_config_server_url`。
- 配置服务器与 EasyTier core 交互。客户端使用形如 `tcp://config.example.com:22020/<bootstrap_token>` 的配置地址。实现时要核对设备身份、心跳和配置下发，以及设备重新连接后的权限。
- 验收应覆盖待审批设备无法通信、批准后可加入指定网络、撤权后现有流量中断和旧凭据无法重新加入。涉及已下发的数据面凭据时，配置删除与凭据撤销需要分别验证。
- 若目标是先验证管理员登记设备，可以先覆盖版本接口和令牌接入路径，再加入账号登录和工作区操作。官方 App 仍可能使用其内置的更新源，完全离线前需单独验证更新和 core 下载路径。

源码入口见 [App 认证服务](../references/pro-app/lib/src/auth/console_auth_service.dart)、[HTTP 接口](../references/pro-app/lib/src/auth/console_auth_http_service.dart)、[运行时启动流程](../references/pro-app/lib/src/core/core_lifecycle_service.dart)及 [installer README](../references/installer/README.md)。

## 官方托管额度

2026-12-10 核对官网公开套餐，免费版与 ¥10/月专业版分别为 2/5 个网络、20/50 个节点、512 Kbps/12 Mbps 中继带宽、1/100 GB 月中继流量。P2P 直连流量不计入平台中继流量。价格和完整额度以控制台显示为准。https://easytier.net/#pricing
