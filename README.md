<img src="logo.png" width="96" align="right" alt="MingHub">

# 鸣枢 · MingHub

[English](README.en.md) · [下载 Linux 版与离线镜像](https://github.com/ca-x/minghub/releases/latest) · [懒猫微服与公网中继](https://github.com/lazycat-contrib/minghub-lzcapp) · [安全部署](SECURITY.md) · [源码构建](docs/build.md)

用一台服务器管理家里、办公室和随身设备上的 EasyTier。你可以在网页上批准设备、分配固定 IP，让家里的小主机共享局域网，再从笔记本访问 NAS。两台设备无法直连时，可以用 MingHub 自带的中继。

![从 Studio-Mini 查看经过中继到达 Office-NAS 的路径和实时收发速率](docs/screenshots/overview.png)

## 启动控制台

服务器运行 Linux amd64 或 arm64。电脑和手机使用支持加密配置服务的 EasyTier 官方客户端，建议从 2.7.1 开始。管理页、配置服务和中继都在同一个程序里。

### Docker Compose

下载并解压对应架构的 `minghub-linux-*.tar.gz`，或克隆本仓库。在包含 `compose.yaml` 的目录执行：

```sh
umask 077
cp -n .env.example .env
openssl rand -hex 24
```

把随机密码存入密码管理器，并填到 `.env` 的 `MINGHUB_ADMIN_PASSWORD`。如果要自建中继，把 `MINGHUB_HOST` 设成客户端能访问的域名或 IPv4，例如 `et.example.org`，不要带协议、端口或路径。

| 你准备使用 | 启动命令 |
|---|---|
| 自带的私有中继 | `docker compose -f compose.yaml -f compose.relay.yaml up -d` |
| 已有的 EasyTier 共享节点 | `docker compose up -d` |

离线部署时，下载同一版本的 `minghub-image-amd64.tar.gz` 或 `minghub-image-arm64.tar.gz`，用 `docker load -i 文件名` 导入，在 `.env` 设置 `MINGHUB_IMAGE=minghub:local` 后启动。默认镜像是 `ghcr.io/ca-x/minghub:latest`。

### 直接运行

用 Release 的 `SHA256SUMS` 校验压缩包。解压后，用普通用户在可写目录执行：

```bash
umask 077
read -rsp '首次管理员密码: ' MINGHUB_ADMIN_PASSWORD; echo
export MINGHUB_ADMIN_PASSWORD
export MINGHUB_HOST=et.example.org
./minghub
```

打开 <http://127.0.0.1:8080>，用 `admin` 和首次设置的密码登录。服务器在远端时，先在自己的电脑运行 `ssh -L 8080:127.0.0.1:8080 user@server`。管理页只需本机访问。多人使用时，通过受保护的 HTTPS 反向代理访问，不要把管理 HTTP 直接开放到公网。

## 接入两台设备

1. 选择「新建网络」，输入名称。使用外部共享节点时填写它的地址，例如 `tcp://relay.example.org:11010`。普通客户端保留默认设置。无 TUN 模式不创建系统虚拟网卡。
2. 点「接入设备」，复制配置服务器地址，或点「显示二维码」用手机扫码获取同一地址。把它粘贴到官方 GUI 的「配置服务器」栏，或复制控制台给出的完整命令。二维码含接入密钥，请勿分享截图。通过 SSH 管理时，检查地址中的主机名是否能从客户端访问。

   ```sh
   easytier-core --config-server 'tcp://et.example.org:22020/dek_替换成实际密钥'
   ```

3. 在设备列表核对机器 ID、系统和主机名。需要固定 IP 时在批准前选择「分配固定 IP」。网络使用 `10.77.N.0/24`，可选 `.2` 至 `.254`。每台设备须有独立的机器 ID。
4. 批准两台设备，等客户端上报运行状态。从一台设备访问另一台设备虚拟 IP 上已开启的服务。客户端约每 5 秒发送心跳，20 秒未收到心跳会显示离线。

| [登录](docs/screenshots/login.png) | [创建网络](docs/screenshots/create.png) | [审批与固定 IP](docs/screenshots/devices.png) |
|---|---|---|
| ![](docs/screenshots/login.png) | ![](docs/screenshots/create.png) | ![](docs/screenshots/devices.png) |

接入地址包含网络共享密钥。只发给可信设备，机器 ID 由客户端自行报告。撤销后，下一次有效心跳会移除托管实例。等设备确认停止后再轮换接入密钥，给保留的设备换上新地址。离线副本无法远程擦除。轮换接入密钥不会更换数据面密钥；数据面密钥泄露时请新建网络。

## 给自建中继映射端口

假设 `et.example.org` 指向路由器公网 IPv4，服务器内网 IP 固定为 `192.168.1.20`。在路由器添加以下端口转发，并在服务器防火墙和云安全组放行相同协议。只在内网使用时，直接填写内网 IP，无需公网转发。

| 用途 | 路由器公网端口 | 转发到 | Docker 映射 |
|---|---|---|---|
| 配置与心跳 | TCP 22020 | `192.168.1.20:22020` | `22020:22020/tcp` |
| 首个网络的中继 | TCP 11010 | `192.168.1.20:11010` | `11010:11010/tcp` |
| 同一中继的 UDP 入口 | UDP 11010 | `192.168.1.20:11010` | `11010:11010/udp` |
| 管理页 | 不转发 | 仅本机 | `127.0.0.1:8080:8080/tcp` |

### 懒猫微服：别漏掉局域网转发

在懒猫的「局域网端口转发工具」里，入口选微服物理网卡，目标选鸣枢（MingHub）。**除 TCP `22020` 外，首个中继还要同时开启 TCP `11010` 和 UDP `11010`**，入口和目标端口保持一致。保存并运行转发应用。`22020` 只负责配置和心跳。无需改成 `host` 网络，也不要在客户端网络策略里配置这三项。

公网 IPv4 在路由器上时，路由器也要把这三项转到微服局域网 IP。使用 Cloudflare 时选择「仅 DNS」。打开「中继自检」：中继回连检查 TCP，中继握手检查 UDP。五项通过后，再从手机热点验证。详见[懒猫逐项配置与排查](https://github.com/lazycat-contrib/minghub-lzcapp#怎么看自检结果)。

### 多个网络与上级路由器

创建网络后才会启动中继。第二个内置网络通常用 `11011`，以「中继监控」为准。Compose 为前四个网络预留 `11010` 至 `11013` 的 TCP 和 UDP。第五个网络要把 `compose.relay.yaml` 中两个范围都扩到 `11014`，重新执行启动命令，同步调整路由器与防火墙。公网、主机、容器端口保持一致。HTTP 反向代理只用于管理页，其他端口需要四层转发。

如果路由器 WAN 地址属于 `100.64.0.0/10` 或私有地址，检查上级路由器。每一层 NAT 都需要映射。运营商不提供入站连接时，可申请公网地址或把服务放到公网 VPS。内网无法访问自己的公网域名时，配置 NAT 回环或内网 DNS。

## 设置网络策略

展开「网络策略」，用表单编辑，再点「写入草稿 → 保存策略」。默认对所有已批准设备生效；只想配置一台设备时，在它的「设备覆盖」里操作。

- **路由**：一般保留自动路由。添加手动网段会替换自动路由。要共享家里的局域网，请使用下方的「宣告局域网」。
- **端口转发**：例如，选择 TCP，监听 `127.0.0.1:8081`，目标填 NAS 的虚拟 IP 和端口 `80`。保存后在客户端打开 `http://127.0.0.1:8081`。这里不会开放微服的中继端口。
- **访问控制**：例如，选「入站 → 添加规则」，协议选 TCP，动作选「拒绝」，名称填「禁止 Telnet」，目标端口填 `23`。来源留空表示任意来源。优先级数字越大越先匹配。

## 从笔记本访问 NAS 服务

在同一个网络批准两台设备，进入「服务穿透 → 添加服务」。来源选笔记本，目标选 NAS。选择 HTTP 模板后，在**笔记本**打开 `http://127.0.0.1:8080`，即可访问 NAS 的 80 端口。也可选 HTTPS、RDP、SSH，或自定义 TCP、UDP 端口。HTTPS 证书仍需匹配访问的主机名。

![在笔记本上访问 NAS 的 SSH 服务](docs/screenshots/tunnels.png)

入口只监听来源设备的 `127.0.0.1`，不用给路由器或懒猫新增映射。同机其他用户也可能访问该端口，目标服务仍需认证。来源客户端需支持端口转发，目标服务要能通过虚拟 IP 访问。变更在下次心跳下发，可能短暂重连；「已启用」不代表端口已连通。失败时检查本机端口占用、目标防火墙、服务监听地址及网络策略。

**SSH**：填写目标系统账号，默认 `2222 → 22`。在来源设备复制并运行连接命令，首次登录前通过可信渠道核对主机指纹。命令忽略个人 SSH 配置，仅尝试公钥认证；非默认密钥在 `ssh` 后加 `-i ~/.ssh/你的密钥`。请及时安装客户端与目标机的 OpenSSH 安全更新。

### 可选：五分钟 SSH 登录证书

1. 管理员准备专用 Ed25519 CA，未加密私钥 `ca` 仅服务进程可读（`0600`）。使用只读目录挂载，设置 `MINGHUB_SSH_CA_DIR` 为容器内绝对路径，目录内另放 `grants.json`。不设置则不启用。不要复用授权签名密钥。
2. 在该目录的 `grants.json` 中登记用户的 **Ed25519 公钥**。下例的设备 UUID 取自连接命令 `HostKeyAlias=minghub-` 后的部分。将 `expires` 改为授权截止的 Unix 秒数；示例值为已过期。工作区标识和账号须与当前登录身份完全一致。

```json
[{"workspace":"default","account":"alice","destination":"11111111-1111-4111-8111-111111111111","login":"ops","public_key":"<用户 id_ed25519.pub 的完整一行>","expires":0}]
```

3. 目标机 `sshd` 使用 `TrustedUserCAKeys` 信任该 CA **公钥**，并设置 `AuthorizedPrincipalsFile /etc/ssh/minghub/%u`。仅在目标账号的文件（例 `/etc/ssh/minghub/ops`）写一行 `minghub:11111111-1111-4111-8111-111111111111:ops`，替换为该机 UUID。文件及父目录由管理员管理。保留现有管理会话，先用 `sshd -t` 检查配置再重载。
4. 在来源设备下载证书，在下载目录运行连接命令，在 `ssh` 后加 `-o CertificateFile=./minghub-cert.pub`，本机须持有匹配私钥。证书不签发给 `root`，只授予 PTY 扩展。每次签发重读授权文件并记录审计。删除授权只阻止新签发，已签证书最多再有效五分钟，已登录会话不会自动终止。设备 UUID 的隔离依赖目标机正确配置主体文件，证书本身不限制来源 IP。

### 网页终端、临时审批和回放

使用内置中继和上面的专用 SSH CA，设置 `MINGHUB_PUBLIC_URL` 为控制台的完整 HTTPS 来源（例如 `https://hub.example.org`），反向代理需允许 `/api/ssh/stream` 的 WebSocket 升级并保留浏览器的 Origin。网页终端通过中继的虚拟地址 `.1` 访问目标设备，不经过笔记本的本地端口。请在目标机允许该来源。

请用户在「服务穿透 → 网页终端」复制终端授权标识。管理员从目标主机的可信渠道核对 Ed25519 主机密钥的 SHA256 指纹。将以下 `web` 对象加入对应的 `grants.json` 授权项，替换标识、指纹及端口。只使用网页时可以省略 `public_key`，避免开放独立的本地证书下载。改名、修改密码或重建账号后需重新登记授权标识。

```json
{"web":{"subject":"<终端授权标识>","fingerprint":"SHA256:<目标主机指纹>","port":22,"approval":true,"record":false}}
```

选择「申请网页终端」。`approval: true` 要求同工作区另一名管理员或工作区所有者审批；单人部署可在明确授权的设备上设为 `false`。获批后点击「打开终端」。申请最多有效 15 分钟，空闲 5 分钟断开。停用规则、撤销设备、退出登录或移除授权后，在下一次权限复查时断开网页会话（正常约 2 秒）。

`record: true` 会在内存中暂存终端输出，包括回显和可能出现的敏感信息。仅管理员或工作区所有者可在会话结束后、申请到期前回放。单场录像达到 1 MiB 会断开；重启后录像消失。开通前请告知用户。审计日志保留申请、审批、连接、结束和回放事件，不含终端内容。

## 共享局域网与使用出口节点

在已批准的设备上展开「设备覆盖」。下面的操作先修改草稿，再点「保存策略」。下发配置可能短暂中断连接。

- **访问家里的 NAS**：在能访问 NAS 的设备上添加 `192.168.50.0/24`，保存后从另一台设备访问 NAS 原来的地址。请选择实际的私有 IPv4 网段，避开虚拟网和访问端本地网段。先用 ACL 限制访问范围。
- **设置出口**：在可信网关上启用「允许作为出口节点」并保存。然后在笔记本的「使用出口节点」里选择它并保存。出口能观察经它转发的流量。只有进入 EasyTier 且没有更具体路由的流量才会使用出口。需要全局上网时，还要在客户端系统配置相应路由，保留到配置服务和中继的原始路径。
- **恢复配置**：网络策略作用于全部已批准设备，设备覆盖优先，列表整体替换。每层保留最近 10 次被替换的版本。选择「历史版本 → 载入草稿」，检查后保存。保存 `{}` 清空当前层。

| [宣告子网](docs/screenshots/gateway.png) | [选择出口](docs/screenshots/exit.png) | [ACL、端口转发与历史](docs/screenshots/policy.png) |
|---|---|---|
| ![](docs/screenshots/gateway.png) | ![](docs/screenshots/exit.png) | ![](docs/screenshots/policy.png) |

## 排查连接

选一台在线设备，点「查看流向」。每 4 秒采样一次。绿色表示发送，蓝色表示接收。第二次采样起按同一连接的字节差计算速率，含心跳。虚线表示经下一跳可达，不能据此推算某台设备的业务流量。点击「连接诊断」查看 NAT、延迟、丢包和路由。

| 现象 | 检查方法 |
|---|---|
| 管理页打不开 | 在服务器运行 `curl -fsS http://127.0.0.1:8080/healthz`，正常返回 `ok`。 |
| 收不到心跳 | 用手机热点测试 `nc -vz et.example.org 22020`，核对配置地址、密钥和客户端版本。 |
| 已上线但无法互访 | 检查中继端口、TUN 权限、路由冲突、ACL、目标服务监听地址与防火墙。 |
| 想确认中继能转发 | 打开「仅中继」关闭 P2P，确认有两个对端，再从 A 访问 B 的服务，观察字节变化。测完关闭「仅中继」。 |

| [连接诊断](docs/screenshots/diagnostics.png) | [中继监控](docs/screenshots/relay.png) | [英文深色界面](docs/screenshots/english.png) |
|---|---|---|
| ![](docs/screenshots/diagnostics.png) | ![](docs/screenshots/relay.png) | ![](docs/screenshots/english.png) |

在「中继自检」选择内置中继，点「开始检查」。页面显示域名解析到的 IPv4、本机 TCP 和 UDP 监听状态、配置服务与中继的 TCP 回连结果，以及 EasyTier UDP 握手结果。检查由服务器发起。路由器不支持 NAT 回环时，回连失败并不代表外网不通。请再用手机热点接入，核对设备心跳和中继连接。

管理员可以在「中继自检」设置域名或 IPv4 地址，默认使用安装时的 `MINGHUB_HOST`。保存后，所有工作区的内置中继和新复制的配置地址都会使用这个主机名，端口不变。使用旧配置地址的客户端需要手动更新。选择「恢复安装默认值」可重新跟随安装参数。此设置不改变外部中继和授权绑定。

![中继自检](docs/screenshots/check.png)

## 成员、审计与备份

点击右上角的账号进入「个人设置」，可设置昵称、修改登录账号或密码。昵称留空时显示账号。修改登录账号后，所有会话退出，请使用新账号登录。

在「工作区成员」添加只读或运维成员。只读成员可查看状态，运维成员可审批设备、获取接入密钥和下发策略。管理员还可以创建独立工作区。改密会注销该账号的全部会话。审计页展示最近 100 条操作。

### 实例授权

免费版可批准 50 台设备，专业版 200 台，旗舰版不限。所有工作区共用额度，同一机器 ID 加入多个网络只计一次。待审批和已撤销的设备不占额度。

管理员在「关于」查看版本、已批准设备数和授权期限，点「升级授权」选择并导入 `.vk` 文件即可离线激活。绑定主机的授权要求 `MINGHUB_HOST` 与签发时的域名或 IPv4 一致。永久授权无需续期；限时授权到期后恢复免费额度，超额设备暂停，配置保留。续期后可重新批准这些设备。

![实例授权](docs/screenshots/license.png)

| [个人设置](docs/screenshots/profile.png) | [工作区成员](docs/screenshots/members.png) | [审计日志](docs/screenshots/audit.png) |
|---|---|---|
| ![](docs/screenshots/profile.png) | ![](docs/screenshots/members.png) | ![](docs/screenshots/audit.png) |

升级前停止服务，备份容器的 `/data` 卷或程序工作目录中的 `minghub.db` 及其日志。备份包含密钥，请加密保存。升级时保留数据卷，不要执行 `docker compose down -v`。恢复时一起还原程序版本和数据库。首次密码只在建库时使用，修改环境变量不会重置已有密码。

<details><summary>移动端截图</summary>

<img src="docs/screenshots/mobile-topology.png" width="31%" alt="拓扑"> <img src="docs/screenshots/mobile-relay.png" width="31%" alt="中继"> <img src="docs/screenshots/mobile-members.png" width="31%" alt="成员">

</details>
