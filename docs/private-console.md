# 私有化 Console 部署与接入

本仓库的 `console/` 是一套可私有化部署的 EasyTier 控制面，界面与交互对齐官方 `console.easytier.net`，并复用上游 `easytier-web` 作为配置服务器，从而兼容官方客户端的接入方式。

## 组成

| 组件 | 路径 | 作用 |
| --- | --- | --- |
| Console 服务 | `console/server`（Go） | REST API、鉴权、工作区、设备准入、网络编排、审计、监控、中继登记；内嵌前端静态资源 |
| Console 前端 | `console/web`（Vue 3 + naive-ui + ECharts） | 总览 / 监控 / 设备 / 网络 / 自建中继 / 成员 / 审计 / 设置 |
| 配置服务器 | 上游 `easytier-web`（22020） | 接收 `easytier-core` 心跳，通过 webhook 向 Console 校验令牌并拉取网络配置 |
| 自建中继 | 上游 `easytier-core`（11010） | 为无法直连的节点转发数据面流量 |

```mermaid
flowchart LR
  UI[浏览器] -->|HTTPS| C[Console 服务 :8080]
  C -->|SQLite| DB[(console.db)]
  C -->|/hook/validate-token| W[easytier-web :22020]
  N1[easytier-core 节点] -->|config-server 心跳| W
  W -->|下发 network_config| N1
  N1 <-->|overlay 数据面| R[easytier-core 中继 :11010]
  N2[easytier-core 节点] <--> R
```

## 关键设计

- **令牌即接入密钥**：客户端使用 `tcp://<host>:22020/<key_code>` 接入。`key_code` 中的 `dek_xxx` 即 Console 的接入密钥。
- **准入闭环**：未批准设备心跳返回 `valid=true` 但 `managed_network_configs` 为空，因此无法通信；批准后下发配置；撤销密钥后心跳直接被拒绝。
- **配置由控制面生成**：网络名 `nt_<tenant>_<rand>`、网络密钥、虚拟 IP、中继地址均由 Console 分配，`networking_method` 必须为整型 `1`（Manual）。
- **自建中继**：中继需使用与控制面网络一致的 `network_name` 与 `network_secret`，否则握手超时。

## 构建

```bash
# 前端
cd console/web && npm install && npm run build   # 产物写入 console/server/cmd/console/webdist

# 服务端（纯 Go，无 CGO）
cd console/server && CGO_ENABLED=0 go build -ldflags '-s -w' -o console-bin ./cmd/console
```

## 部署

```bash
# 需要先准备 /opt/easytier/{easytier-web,easytier-core}
sudo bash console/deploy/install.sh ./console-bin /opt/easytier
```

首次启动会在数据库中创建平台管理员（见 `console.env` 的 `CONSOLE_BOOTSTRAP_*`），并为其创建个人工作区和默认接入密钥。

中继可由 Console 的「自建中继」页一键生成接入材料（TOML / systemd / 安装脚本），也可参考
`console/deploy/systemd/easytier-relay.service` 与 `console/deploy/relay/relay.env.example` 手工部署。

### 端口与安全组

以下端口必须对客户端放行，云主机还需在控制台安全组中放行（本机 `ufw` 之外的一层）：

| 端口 | 协议 | 用途 |
| --- | --- | --- |
| 22020 | TCP | 配置服务器，客户端心跳与配置下发 |
| 11010 | TCP + UDP | 自建中继数据面 |
| 43131 | TCP/WS | 可选：WebSocket 中继（经反代 `/relay`） |
| 443 / 80 | TCP | Console 与管理 API（经反向代理） |

`11010` 若只在云主机 `ufw` 放行而安全组未放行，外部探测会一直超时；可用
`https://check-host.net/check-tcp?host=<ip>:11010` 从公网多节点验证，与已放行端口（如 443）对照判断。

### 反向代理

两种挂载方式：

- 独立域名：见 `console/deploy/nginx-console-domain.conf.example`。
- 已有站点子路径（如 `https://example.com/console/`）：见 `console/deploy/nginx-console-subpath.conf.example`。此时需 `CONSOLE_PATH_PREFIX=/console`，并用 `VITE_BASE=/console/ npm run build` 构建前端。后端同时接受带前缀与不带前缀的路径，反代保留前缀转发即可。

## 客户端接入

```bash
easytier-core --config-server tcp://<console-host>:22020/dek_xxxxxxxx \
  --secure-mode=true --machine-id <uuid>
```

Windows / 移动端使用 Pro 客户端时，将 `EASYTIER_CONSOLE_URL` 指向本控制台 API 地址即可。

## 终端状态与节点运行时

> 本控制台面向自有部署，**不区分免费版 / 收费版，也不做任何网络、节点、成员、子网路由数量配额**。
> 数据库中的 `plan` 统一为 `personal`，`max_*` 字段仅保留兼容用途（启动时会自动放大到 1000000），
> 新建网络与挂载节点不再有任何 403 配额校验。

Console 通过 `easytier-web` 的 internal REST API 读取在线会话，并经由 `proxy-rpc` 通道向节点
实时代理 RPC，用于「终端状态」「节点运行时（对端 / 路由 / TCP 代理 / ACL）」等视图。

- 配置服务器需以 `--internal-auth-token <token>` 启动；Console 侧设置同名环境变量
  `CONSOLE_INTERNAL_AUTH_TOKEN` 与 `CONSOLE_CONFIG_SERVER_API`（默认 `http://127.0.0.1:11211`）。
- 未配置时相关接口返回 `available=false`，前端显示降级提示，其余功能不受影响。
- 该通道还支持「强制下线」（`/tenants/:tid/devices/:id/kick`）。
- 「设备」页点击任意设备行会打开右侧详情抽屉（`GET /tenants/:tid/devices/:id`），
  汇总基础信息、配置通道在线状态、审批状态与 24h 流量，并列出该设备在各网络中的实例；
  点击实例行可直接跳到对应网络的运行状态页。行内操作按钮已阻止事件冒泡，不会误触发行点击。

## 流量采集与总览页

总览页照搬官方 `console.easytier.net` 的布局：顶部三格资源概览（虚拟网络 / 在线·已批准设备 /
网络节点）、左侧「网络概况」卡片网格、右侧「待处理事项」按优先级排序的行动队列。

- **采集器**：Console 每 2 分钟经配置服务器的 `proxy-rpc` 调用各节点
  `PeerManageRpcService/ListPeer`，读取对端连接上的累计 `tx_bytes`/`rx_bytes`，
  与上一轮游标（`traffic_cursors` 表）差分后写入 `traffic_samples`。
  首轮只建游标不写样本，节点重启导致累计值回退时同样只重置游标。
- **口径**：与官方一致按节点采样，单个设备/节点的 24h 流量准确；工作区与网络汇总
  是各端计数器之和，P2P 链路的字节会在两端各计一次。
- **采集状态**：每轮记录到 `collector_runs`（`success` / `partial` / `failed`），
  超过 3 个采集周期没有新样本的网络标记为 `stale`，总览页据此给出「流量数据已过期」提示。
- **节点状态**：心跳本身即在线证据，`validate-token` 会同步把该设备的节点置为 `online`；
  超过 6 分钟无心跳的设备及其节点由采集循环统一置为 `offline`，
  避免 Console 重启期间丢失 `node-connected` 事件导致状态失真。

「待处理事项」覆盖：待审批设备、已批准设备离线（区分是否仍承载活跃实例）、
采集数据缺失/过期、监控摘要不可用，以及（私有部署已关闭配额的）容量提醒。
条目按优先级排序并直接跳转到对应处理页面。

## 中继节点运维

「自建中继」页面提供与官方 `admin/infra/relay-nodes` 等价的运维能力：

- 增删改查中继节点，记录区域、端口、关联网络；
- 并发 TCP 健康探测（本机中继走回环，规避云主机不支持 hairpin NAT 的问题），展示延迟与错误；
- 「接入材料」输出 `relay.toml`、systemd 单元与一键安装脚本，脚本地址带 join token：
  `/api/v1/infra/relay-nodes/<id>/install.sh?token=<join_token>`，token 错误返回 403。
- Windows 客户端可用安装器自带的非交互入口，避开 TTY 依赖：
  `easytier-pro-installer.exe desktop install --json`，从 stdin 读
  `{"bootstrap_token":"dek_xxx","version":"v2.6.4","config_server":"tcp://<host>:22020","install_dir":"C:\\et-install"}`，
  逐行输出 `started/…/finished` JSON 事件，并注册 `easytier-pro` 服务。

### 中继协议

官方中继的数据面默认是 **UDP `11010`**（TCP 共用同一端口），**WSS 只是可选项**：它需要在中继
前面部署 TLS 反代，多一层加密与 WebSocket 分帧，吞吐和延迟都明显劣于 UDP/TCP。网络的
「中继协议」（`relay_protocol`，取值 `udp|tcp|wss|quic`，默认 `udp`）会改写下发给节点的
`peer_urls`：

| 协议 | 客户端 peer_url | 说明 |
| --- | --- | --- |
| udp | `udp://<relay>:11010` | 默认，开销最低、NAT 友好 |
| tcp | `tcp://<relay>:11010` | 兼容性最好，受限网络穿透首选 |
| wss | `wss://<relay>:11013` | 仅当有 TLS 反代时使用 |
| quic | `quic://<relay>:11012` | 高丢包链路的备选 |

只有地址仍是中继默认端口时才会替换端口，运维自定义的端口映射不会被覆盖。
健康探测按协议区分：tcp/ws/wss 做 TCP 握手，udp/quic 只发探测包并监听 ICMP，
结果返回 `unknown`（无法主动确认）而不是误报 `unhealthy`。

实测：中继 `tcp+udp :11010` 监听、网络配置 `udp`，两个 Windows 节点直连（tcp 隧道，<1ms）；
把 `p2p_mode` 设为 `relay` 后强制经中继转发，延迟约 74ms、丢包 0%。

### 中继协议校验（preflight）

「网络配置」弹窗在选中中继协议（以及打开弹窗时）会自动调用
`POST /tenants/:tid/networks/:id/relay-preflight`，逐项检查并在弹窗里列出结论：

| 级别 | 触发条件 | 含义 |
| --- | --- | --- |
| error | 中继监听协议与网络所选协议不一致 / 缺 WS 端口 / TCP 或 WSS 端口不可达 | 保存后节点无法经中继转发 |
| warning | 网络 `relay_urls` 协议与所选不一致 / 中继已停用 / 多中继关联同一网络 / WSS 证书不受信 | 有隐患但可保存 |
| info | 端口可达、UDP/QUIC “无法主动确认”、WSS 101 握手成功 | 仅供参考 |

校验细节：

- tcp/ws/wss 做真实握手，udp/quic 只发探测包（无握手返回 `info` 而非误报不可达）；
- wss 先做 TLS 握手再发一次 `Upgrade`，期望 HTTP `101`；证书不受信只降级为 warning，
  没有 TLS 或端口未放行则报 error；
- 保存时若有 error 会弹二次确认，直接点「应用到在线节点」则拒绝下发。
- 该行为由 `internal/api/relaypreflight.go` 实现，`relaypreflight_test.go` 覆盖
  TLS 成功 / 端口关闭 / 证书不受信 与端口推导四类场景。

### 审计留痕

「审计」页记录两类与中继协议相关的变更，便于回溯误配：

- `network.relay_protocol.check`：用户手动切换协议时写入，包含协议、是否通过、
  问题数与阻断原因（如「中继按 UDP 监听，但网络选择了 TCP」）。
  请求体带 `{"record": true}` 才写审计，打开配置弹窗时的自动校验不会产生噪音。
- `network.config.update`：保存网络配置时写入，`details.changes` 是字段级差异，
  形如 `{"relay_protocol":{"from":"udp","to":"wss"}}`，`updated_at` 等元数据会被忽略。

审计页把 `details` 压成一行展示（`relay_protocol: udp → wss`、
`中继协议 WSS：3 个问题`），动作标识同时映射为中文标签，原始值仍保留在 tooltip 中。

已用公网节点验证：异地节点经 `tcp://<relay>:11010` 接入后与中继直连（约 30ms），
三节点组网（异地 → 中继 → 同机房节点）路由可达。部署中继时注意两点：

- 中继的 `--network-name` / `--network-secret` 必须与目标网络完全一致；
- 不要添加 `--relay-network-whitelist "*"`，该参数会被当作字面量导致握手失败。

## 网络配置与访问控制

网络详情页提供与官方 `networks/:id/config`、`networks/:id/access-policy` 对齐的配置项：

- 网络配置：中继开关、P2P 模式（auto/p2p/relay）、打洞开关、KCP/QUIC 代理、Magic DNS、
  监听协议、TTL 等，保存后随 webhook 的 `network_config` 下发。
- 访问控制：规则支持方向（inbound/outbound/forward）、协议、源/目的网段、端口、动作与优先级；
  草稿保存后需「发布」才会下发，发布版本号随规则递增。
- 配置变更需要节点重新拉取：`POST /tenants/:tid/networks/:id/config/apply` 会通过 `proxy-rpc`
  对在线节点以 `overwrite=true` 重下发配置；离线节点在下次上线时自动获取。

`config_revision` 由「节点 IP + 配置更新时间 + ACL 发布时间」组成，任一项变化都会触发
配置服务器重新同步，避免节点长期使用旧配置。

## 已知边界

- 未实现计费、OpenID Connect 登录、服务穿透隧道（含终端/桌面）、WireGuard 授权等官方高级能力；这些接口在官方前端中存在，本控制面未覆盖。
- 设备在线状态依赖 `easytier-web` 的 node-connected / node-disconnected webhook，短暂抖动会体现为状态切换。
- 自建中继必须与目标网络使用相同网络名和密钥；中继与控制面是两份独立配置，需显式对齐。
- 上游 easytier 只会自动启动「尚未运行」的网络实例，因此控制台的配置变更对已运行实例不会即时生效，需调用上面的 apply 接口或等待节点重连。
- Windows 上若安装了第三方安全软件（如火绒）的「联网控制」，`easytier-core.exe` 的入站监听与出站连接都会被
  静默拦截。表现很有迷惑性：进程存活、`--rpc-portal` 正常监听，但 `--listeners` 的端口在 `netstat` 里不出现，
  trace 日志停在 `convert url to socket addrs` 之后既无报错也无 `ListenerAdded`，出站则只有
  `connect timeout after 1.99s`，而同一端口用 PowerShell / Python 测试完全正常——因为被拦截的是这
  一个可执行文件，而非网络栈或网关。排查方法：查看火绒 `C:\ProgramData\Huorong\Sysdiag\log.db` 的
  `HrLogV3_60` 表，`fname='appnetctrl'` 的记录里 `detail.treatment` 为 `3` 即表示被自动阻止、`0` 为放行，
  `notify=false` 说明拦截时不会弹窗。放行规则按**完整路径**匹配，把 exe 复制到别的目录会重新被拦。
  在处理办法上，于「安全设置 → 系统防护 → 联网控制 → 自动处理规则」中为 `easytier-core.exe`
  添加「自动允许」，或直接关闭联网控制。
