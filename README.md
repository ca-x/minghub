<p align="center"><img src="logo.png" width="128" alt="MingHub"></p>

# MingHub

自托管的 EasyTier 控制台。一个 Rust 进程提供 React 管理页、官方客户端配置服务和可选的私有中继。浏览器资源打包进程序，运行时不需要 Node、Go、独立的 `easytier-web` 或 `easytier-core`。客户端仍需安装 EasyTier。

**这是独立实现，不是 Go 版数据库的原地升级程序。** 请新建数据目录，勿指向旧数据库。已验证的基线是 `upstream.rev` 对应的 EasyTier 2.7.1 源码；仅接受支持官方加密配置隧道的客户端。具体迁移范围见 [PORTING.md](PORTING.md)。

## 设备运维

- 按主机名、虚拟 IP、系统、版本或机器 ID 搜索，按在线、离线、待审批、已撤销和启动失败等状态过滤。在线指最近 20 秒收到心跳，不代表业务可达。
- 需要固定地址时，在批准前展开「分配固定 IP」，选择本网络 `.2`–`.254` 的空闲地址。已批准的设备先撤销并确认实例停止，再改地址、重新批准。离线设备仍可能持有旧配置，不要提前复用地址。
- 已批准的在线设备点击「连接诊断」，通过官方 `CollectNetworkInfo` 获取该实例的 NAT、活动隧道、流量、延迟、丢包和路由下一跳。每类最多显示 512 条，手动刷新。最近下发版本表示客户端接受了启动请求，不等同于配置逐项回读。
- 「网络策略」与「设备覆盖」各自保留最近 10 次被替换的策略。点击「历史版本 → 载入草稿」，检查 JSON 后保存为新版本。只回滚当前层的策略，不改设备审批、密钥或地址；只读成员无权读取历史。

## 选择部署方式

| 需求 | 启动方式 | 需要从客户端可达的端口 |
| --- | --- | --- |
| 已有外部共享节点 | 只启动控制面，创建网络时填写共享节点 URI | 本机 TCP 22020；另需能访问外部节点 |
| 既管理设备又中继 | 设置 `MINGHUB_HOST`，创建网络时使用内置中继 | TCP 22020，加每个内置网络独立的 TCP、UDP 端口 |
| 仅局域网 | 同上，主机名用客户端可达的内网地址 | 允许 LAN 入站，不需要公网映射 |

管理页默认仅主机回环地址 `http://127.0.0.1:8080` 可访问。远程主机可用 `ssh -L 8080:127.0.0.1:8080 user@server`，再打开本机浏览器。不要直接把管理 HTTP 暴露到公网。

### Docker Compose

在仓库根目录或解压后的发布目录执行。需要 Docker Compose v2。`latest` 由正式版本标签发布。如果 GHCR 要求登录或网络受限，从 [Release](https://github.com/ca-x/minghub/releases/latest) 下载对应架构的 `minghub-image-amd64.tar.gz` 或 `minghub-image-arm64.tar.gz`，核对 `SHA256SUMS` 后执行 `docker load -i minghub-image-amd64.tar.gz`（ARM 主机替换文件名），并在 `.env` 中设置 `MINGHUB_IMAGE=minghub:local`。Compose 示例包含在 `minghub-linux-*.tar.gz` 中。

```sh
umask 077
cp -n .env.example .env
openssl rand -hex 24
```

把生成的随机值保存到密码管理器并填写 `.env` 的 `MINGHUB_ADMIN_PASSWORD`，首次账号为 `admin`。启用中继还要设置 `MINGHUB_HOST=et.example.org`，替换成真实域名或 IPv4，不带协议、端口和路径。仅首次创建管理员会读取密码，重启不会重置已有密码。

```sh
# 只选一种。控制面模式：
docker compose up -d

# 控制面 + 内置中继：
docker compose -f compose.yaml -f compose.relay.yaml up -d
docker compose -f compose.yaml -f compose.relay.yaml logs -f minghub
```

从源码构建镜像（需要完整仓库和 BuildKit），无需等待 GHCR 发布：

```sh
docker build -t minghub:local .
MINGHUB_IMAGE=minghub:local docker compose -f compose.yaml -f compose.relay.yaml up -d
```

容器用 UID/GID `65532`，数据在命名卷 `/data`。改成绑定目录时须先给该 UID 写权限。服务端使用无 TUN 中继，不要求 `privileged`、`NET_ADMIN`、`/dev/net/tun` 或 `host` 网络。**首次启动只监听管理与配置端口**，创建内置网络才会启动对应的中继实例。

### Linux 单二进制

下载匹配架构的 `minghub-linux-amd64.tar.gz` 或 `minghub-linux-arm64.tar.gz`，用同一 Release 的 `SHA256SUMS` 校验。二进制按 Ubuntu 24.04 构建，老发行版建议用容器。以普通用户在可写的独立目录运行：

```sh
umask 077
read -rsp '首次管理员密码: ' MINGHUB_ADMIN_PASSWORD; echo
export MINGHUB_ADMIN_PASSWORD
export MINGHUB_HOST=et.example.org
./minghub
```

| 环境变量 | 默认值 | 说明 |
| --- | --- | --- |
| `MINGHUB_ADMIN_PASSWORD` | 无 | 初始化必填，12–256 字节，无内置默认密码 |
| `DATABASE_URL` | `sqlite://minghub.db?mode=rwc` | SeaORM + SQLite；相对路径以启动目录为准 |
| `MINGHUB_HTTP` | `127.0.0.1:8080` | Docker 内为 `0.0.0.0:8080`，Compose 仅发布到主机回环地址 |
| `MINGHUB_CONTROL` | `0.0.0.0:22020` | 原生 EasyTier TCP 配置协议，不是 HTTP 或通用 gRPC |
| `MINGHUB_HOST` | 不设置 | 客户端可达的 DNS 名或 IPv4，设置后可创建内置中继。未设置时接入向导取浏览器主机名 |
| `MINGHUB_RELAY_BASE` | `11010` | 内置中继从此端口向上分配，每个网络一个端口号，TCP、UDP 共用 |

主机名和端口会保存在已创建网络的中继 URI 中。更换域名优先更新 DNS 指向；修改环境变量只影响接入提示和新分配的中继，不会自动重写旧网络。启动时恢复数据库里已有的中继实例，即使不再设置 `MINGHUB_HOST`，也不会自动删除它们。

## 官方客户端接入

1. 登录后在「网络与设备」创建网络。选择内置中继，或填写一个允许该网络接入的外部共享节点，例如 `tcp://relay.example.org:11010`。外部私有节点若要求另一套网络名和密钥，不能直接混用。
2. 选择「接入设备」，复制完整的 `tcp://et.example.org:22020/dek_…`。**这是配置服务器地址，不是公共服务器、Peer 地址或管理页面 URL。** 通过 SSH 隧道访问且未设置 `MINGHUB_HOST` 时，把 `127.0.0.1` 换成设备实际可达的主机名。
3. 官方 GUI 中选择配置服务器接入并填入该地址，或使用下方命令。控制台也能直接复制 CLI 命令；非 HTTPS 且非 localhost 时浏览器可能禁用剪贴板，请手动复制。

```sh
easytier-core --config-server 'tcp://et.example.org:22020/dek_替换为实际接入密钥'
```

4. 等待设备上报，核对机器 ID、系统、版本和主机名后批准。未批准不下发网络密钥。每个网络使用独立 `10.77.N.0/24`，从 `.2` 分配固定地址，最多 253 个登记设备。不要与现有网段重叠。克隆虚拟机应设置独立机器 ID。
5. 第二台设备重复以上步骤。普通设备保留 TUN，客户端按系统要求授予虚拟网卡权限。无 TUN 不会在系统路由表创建虚拟网卡，适合用户态转发。仅中继用于禁止 P2P、验证中继链路。
6. 心跳请求间隔为 5 秒；20 秒无心跳显示离线。配置变化会覆盖重启托管实例，可能短暂断线。「运行中」来自客户端上报，不能代替业务连通性测试。

**密钥与撤销**：接入 URL 是凭据，每个网络内共享；机器 ID 是客户端声明值，不是硬件身份认证。只给受信设备发放，不要贴入截图、工单或公共日志。撤销设备会在下一次有效心跳删除该设备的托管实例，不能擦除离线副本。先撤销并确认实例停止，再轮换接入密钥。轮换后旧 URL 不能继续心跳，保留的设备需更换地址；它不会更换数据面的网络密钥。若网络密钥泄露，请建新网络并迁移可信设备，最后停掉旧中继。管理会话有效期 8 小时，重启失效。

## 自建 Relay：映射到哪里

以公网域名 `et.example.org` 指向路由器公网 IPv4、服务器固定内网地址 `192.168.1.20` 为例。下表为第一个使用内置中继的网络：

| 用途 | 路由器 WAN → 服务器 LAN | Docker 主机 → 容器 | 必要性 |
| --- | --- | --- | --- |
| 管理 UI | 不做公网转发 | `127.0.0.1:8080 → 8080/tcp` | 本机或 HTTPS 反代 |
| 配置和心跳 | `22020/tcp → 192.168.1.20:22020` | `22020:22020/tcp` | 所有托管客户端 |
| 中继 TCP | `11010/tcp → 192.168.1.20:11010` | `11010:11010/tcp` | 默认下发 `tcp://et.example.org:11010` |
| 中继 UDP | `11010/udp → 192.168.1.20:11010` | `11010:11010/udp` | 使用 UDP 入口时需要，与 TCP 是独立规则 |

- **一网一端口**：第二个内置网络使用 `11011`，依次类推。以「中继监控」显示为准。`compose.relay.yaml` 预留 `11010–11013` 两种协议，支持前四个内置网络。这里的 11011、11012、11013 不是 WS、QUIC、WSS 入口。第五个网络需将两个范围都扩到 `11014`，重建容器并同步更新 NAT 和安全组。只用一个网络时可把两条范围缩为单端口。
- **三层都要通**：云安全组、主机防火墙、家用路由器 DNAT 分别放行。优先限制来源网段。云主机已有公网地址则跳过家用路由器步骤。双重 NAT 每层都要映射。建议公网端口、主机端口、容器端口完全一致；只改 Docker 左侧会导致控制台下发不可达的地址。若要改起始端口，请在创建网络前同时改环境变量、端口映射和防火墙。
- **CGNAT**：若 WAN 为 `100.64.0.0/10` 或私有地址，且无法控制上游 NAT，仅在自家路由器做端口映射通常不够。可申请公网地址，或将服务放到公网 VPS。内网访问公网域名需要 NAT 回环或内外分离 DNS。默认监听 IPv4，不要给域名配置不可达的 AAAA。
- **反代边界**：普通 Nginx/Caddy HTTPS 站点只代理 `127.0.0.1:8080`。配置服务和中继是原生协议，需直通 TCP 或独立四层转发；UDP 另配。不要将 22020 放入 HTTP 路径，也不要向公网暴露客户端的本地管理 RPC。官方配置通道使用 Noise 加密，但不等于 TLS 域名身份验证，敏感部署应叠加受信网络及来源限制。

### 验证与故障定位

```sh
# 服务器上
curl -fsS http://127.0.0.1:8080/healthz
docker compose -f compose.yaml -f compose.relay.yaml ps
# 从另一条网络（例如手机热点）执行
nc -vz et.example.org 22020
nc -vz et.example.org 11010
```

`nc` 仅证明 TCP 能连接，不证明握手、UDP 或转发成功。用两台已批准客户端打开「仅中继」，确认中继监控中有两个对端，再从 A 访问 B 虚拟 IP 上已监听的测试服务，观察接收、发送字节变化。统计是当前连接累计值，含协议流量，连接断开后重置。控制面可见但设备不能互通时，依次检查中继端口、客户端 TUN、网段冲突、ACL 和目标系统防火墙。无法创建内置网络时检查主机名、同名网络和 TCP/UDP 端口占用。

## 高级配置与权限

管理员能创建只读、运维或独立工作区账号；独立工作区负责人可管理本区成员。只读账号不能获取接入密钥或更改配置。运维账号可审批、下发策略和轮换密钥，请只授予可信人员。登录后从「工作区成员 → 修改我的密码」更换初始密码，保存后该账号的会话全部失效。管理页记录最近 100 条审计操作，底层数据库保留更早记录。

「网络策略」和「设备覆盖」接受官方 `NetworkConfig` 的一部分 snake_case JSON 字段。设备同名字段优先，数组整体替换，`{}` 清空本层。界面提供低延迟、子网代理、ACL 和转发模板；可用字段见 `rust/app/src/policy.rs`。例如仅在指定设备上把本地 8081 转发给另一台设备的 80：

```json
{"port_forwards":[{"proto":"tcp","bind_ip":"127.0.0.1","bind_port":8081,"dst_ip":"10.77.1.3","dst_port":80}]}
```

支持 `tcp`、`udp`，源端口要空闲，目标为 IP 地址。请按实际分配的虚拟 IP 修改。`proxy_cidrs` 仅配置在能访问该子网的设备。ACL 和路由影响可达性，先在单台测试设备验证。策略保存会校验字段、协议、地址和端口，具体功能能否启用仍取决于客户端版本与编译特性。

## 构建、更新与备份

需要 Rust stable（至少 1.95）、C 编译工具、Python 3.12+、curl、Node 24、npm、Buf CLI 和 `protoc`。`scripts/prepare.py` 在 `.upstream` 还原固定版本 EasyTier 及其锁文件引用的 Git 依赖，不修改相邻仓库。国内网络可设置 `EASYTIER_SRC=../EasyTier` 从本地 Git 提取主仓库提交，其他依赖仍需下载。

```sh
python3 scripts/prepare.py
npm ci --prefix web
npm run build --prefix web
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
cargo build --release --locked
```

产物 `target/release/minghub` 可单独复制。构建脚本调用 `buf build --as-file-descriptor-set` 和 Prost 生成 `web`、`api.manage`，官方库提供自定义 RPC、隧道与运行时。修改前端后先重建 `web/dist`，再编译 Rust。更新上游时保留旧 `.upstream` 作为对照，修改 `upstream.rev` 为完整提交 SHA，移走 `.upstream`，重新准备、执行 `cargo test` 并审查 `Cargo.lock`。每周工作流自动检查上游 HEAD、Buf WIRE 兼容性与测试，成功才提出更新 PR，不自动合并。仓库需允许 Actions 创建 PR。

GitHub Actions 在 PR 和 main 上验证原生 Linux amd64/arm64 构建，main 推送 `edge` 和 SHA 镜像，`vX.Y.Z` 标签发布 GHCR 多架构镜像、两份压缩包和 SHA256SUMS。首次使用需确认 GHCR 包可见性或先 `docker login ghcr.io`。

升级前停止进程或容器，备份整个 `/data` 或二进制工作目录中的 SQLite 数据文件及其日志。备份含接入密钥、网络密钥和密码摘要，应加密保管。保留旧程序或镜像标签；回滚时同时恢复备份。切勿用 `docker compose down -v` 做常规升级。
