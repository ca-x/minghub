# MingHub 安全部署与审计

只把配置端口 TCP 22020 和实际使用的中继端口（首个通常为 TCP、UDP 11010）转发到公网。管理页留在本机、受保护的 HTTPS 入口或懒猫登录后访问。公网入口建议在网关设置连接数和速率限制。不要对配置或中继端口使用 HTTP 代理。

配置服务器地址包含设备接入密钥，不要贴进公开工单、截图或日志。泄露后轮换接入密钥，复核设备和审计记录，撤销不认识的设备。离线设备可能仍持有旧配置。SQLite 包含网络密钥，限制数据目录的访问权限并加密备份。懒猫自动填充会按微服身份保存登录信息，不要共用微服账号。

## v0.3.0 共享中继和 WireGuard · 2026-12-13

共享中继按网络名和密钥摘要选择独立实例，复用监听端口不代表共享授权。仅在需要原生 WireGuard 接入时额外开放对应 UDP 端口（默认从 51820 起）。门户密钥保存在 SQLite；管理员和工作区所有者能读取所属工作区的客户端配置。二维码和下载文件都含私钥。界面隐藏不等于撤销，怀疑泄露时应撤销并新建配置。AllowedIPs 是客户端路由设置，不是访问控制，请单独配置访问策略。

本地回归覆盖跨网络错误密钥、WireGuard 握手与撤销、授权降级后的策略过滤、SSH 录像保留。npm audit 未报告漏洞；缓存 RustSec 库仍报告 hickory-proto 16 条、curve25519-dalek 1 条、zip 8 条，详见下方依赖说明。

## v0.2.4 服务穿透与 SSH · 2026-12-13

服务入口绑定来源设备回环地址，不是公网分享。控制台不启动 shell 或 sshd，不接收用户私钥。下载证书需要有效会话、非只读角色、同工作区的已启用 SSH 规则、两个已批准端点和管理员预设的有效授权。签发事件不是登录记录。保护 CA 私钥及授权文件，不要把 CA 放在数据库、镜像或仓库中。主机失陷时应立即移除目标端的 CA 信任并检查现有会话。

请安装发行版对 [OpenSSH 10.6p2 安全公告](https://www.openssh.com/txt/release-10.6p2) 的修复，尤其是 musl Linux 上未启用 PAM 的 sshd。只使用公钥的客户端命令不能修复服务器的认证问题。验证备用管理入口后，在服务器端禁用不需要的认证方式。临时 OpenSSH 10.6p2 实例验证了正确主体登录、错误主体拒绝；不代表其他平台均已验证。

前端依赖审计为零；RustSec 仍报告下述三组依赖共 25 条公告，未引入新的公告组。未通过忽略列表隐藏告警。

## v0.2.0 增量检查 · 2026-12-13

本地回归覆盖设备码单次兑换、刷新令牌轮换、工作区隔离、多网络成员关系、授权额度与过期回退。签名授权绑定配置的主机名，机器 ID 由客户端报告，不提供硬件身份认证。只有在可信 HTTPS 入口配置 `MINGHUB_PUBLIC_URL` 才应开启外部设备登录，确认前核对设备码。请勿公开 `.vk` 文件。

使用缓存的 RustSec 公告库复查锁文件，仍命中下列 25 条公告；更新公告库时网络请求失败。发布后的在线复查见安全工作流。

## v0.1.0 防御性检查 · 2026-12-13

范围：`1a5e741` 的 Linux 服务、嵌入式 Web、配置协议和发布配置。依据本地回归、依赖公告和配置检查，不是公网渗透测试或独立安全认证。

| 检查项 | 结果与边界 |
| --- | --- |
| 管理 API | `authorization_rotation_and_workspace_isolation` 通过，覆盖未登录、只读、跨工作区、接入密钥轮换与登出。会话有效期 8 小时，修改密码后清除对应会话。账号密码摘要、网络密钥与接入令牌不参与模型默认序列化。 |
| 资源限制 | HTTP 提取器默认上限 16 KiB，登录校验并发 3，控制会话任务最多 512。这些是资源上限，不代替公网限速。 |
| 控制与中继 | 官方客户端回归覆盖审批、撤销和强制经中继传输。中继使用私有网络身份，不需要宿主机 TUN。未在用户的公网路由器或微服真机验证。 |
| Web | `npm audit` 全量及 `--omit=dev` 均为 0 条。浏览器通过 HttpOnly、SameSite=Strict 会话 Cookie 恢复登录，HTTPS 下设置 Secure。敏感操作使用内存中的 Bearer 令牌。控制台请使用独立可信域名。连续输错 3 次后，服务端按账号限制重试，间隔从 5 秒递增到 60 秒。PlayCaptcha 在浏览器本地运行，可额外等待 30 秒跳过。 |
| Rust | RustSec 库 `9af89d8d`，锁文件命中 25 条公告，另有 4 条停止维护、1 条 unsound 警告。公告数量不是可利用问题数量。 |

**待处理依赖**：优先跟踪 EasyTier 对 `hickory-proto 0.25.2`（16 条）、经 `x25519-dalek` 引入的 `curve25519-dalek 4.1.3`（1 条）及经 `reed-solomon-erasure` 引入的 `lru 0.7.8`（unsound）的升级。它们在正常依赖树中，未证明公告涉及的功能在实际部署中可达。部分公告无修复版本，其他涉及不兼容版本升级。升级时需重跑官方客户端协商和中继测试。`zip 8.6.0` 的 8 条只命中锁文件，`cargo tree --locked --target <target> -i zip` 在 `x86_64-unknown-linux-gnu` 和 `aarch64-unknown-linux-gnu` 均无依赖路径。

定期检查见 [Security checks](https://github.com/ca-x/minghub/actions/workflows/security.yml)。本地可运行 `cargo audit` 和 `npm audit --prefix web`；按 [构建说明](docs/build.md) 准备源码及前端后运行 `cargo test --locked`。请私下向维护者报告安全问题，不要公开真实密钥、数据库或设备配置。


### 限时接入

数据库只保存限时 Token 的 SHA-256 摘要。设备首次登记时将凭据摘要和设备失效时间绑定到设备，原有机器 ID 不会因换用限时链接自动继承审批。轮换网络接入密钥会一并注销该网络的限时链接并撤销相应设备。修改时间后重新生成链接不会收回之前分享的链接。

服务端按秒检查期限，先提交撤销和审计记录，再通过控制连接通知客户端停止。服务器宕机期间无法发送指令，重启时会补处理到期记录。设备到期保护适用于受管理的客户端。控制连接中断、自行修改客户端、复用机器 ID 或直接使用底层网络密钥都可能影响隔离效果。不要向临时访客公开网络密码。强隔离场景请使用单独的临时网络。

### Device enrollment

A new pending request receives its virtual IP at approval. An administrator can reserve a fixed IP before approval. Upgraded pending rows retain any previously allocated address. The Hub automatically removes stale pending rows only if they have no allocated address, and removes their associated access binding in the same transaction. Network owners and administrators can reject pending requests in batches. Rejecting a request with an allocated address keeps the address and marks the device revoked.

Enrollment quotas and connection limits use the peer IP seen by the configuration listener. NAT and port forwarding can combine multiple devices under that IP. See [Enrollment limits](docs/build.md#enrollment-limits) for tuning.

A one-time Ming URL now redeems to a key that permits new enrollment for ten minutes. Approved devices enrolled with that key can continue heartbeating after the cutoff. Existing devices keep their original credentials. When replacing credentials for a previously approved device, use its existing saved connection, or explicitly remove and re-approve it with a fresh link. The machine ID alone cannot transfer approval from a legacy key to the new key.
