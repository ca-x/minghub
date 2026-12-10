# EasyTier 私有中继

EasyTier 节点通过已知对端发现彼此，并尝试建立直连。无法直连、且路由存在时，流量可经过其他节点转发。例如两台内网设备 A、B 都连得上 VPS，则可通过 `A → VPS → B` 通信。绑定到 VPS 的连接本身不能证明 A 与 B 的业务数据经过 VPS。

## 部署同网私有中继

1. 从官方 Releases 下载匹配 VPS 架构的 EasyTier。放行配置中使用的入站 TCP 和 UDP `11010`。https://github.com/EasyTier/EasyTier/releases
2. 复制 [relay.toml](../examples/relay.toml) 到 VPS 的 `/etc/easytier/relay.toml`，设置网络名和长随机密钥，并将文件权限设为 `600`。
3. 前台启动 `sudo easytier-core -c /etc/easytier/relay.toml`。样例中的 `no_tun` 禁止创建本地 TUN，`private_mode` 限制外部网络接入。需要常驻时再按对应版本的说明注册系统服务。https://easytier.cn/guide/network/oneclick-install-as-service.html
4. 两端用相同的网络名和密钥，并在 GUI 中添加 `tcp://VPS公网地址:11010` 作为对等节点，或使用 `easytier-core -d --network-name my-private-net --network-secret '<密钥>' -p tcp://203.0.113.10:11010`。示例地址需换成实际 VPS 地址。
5. 两端互相 ping 虚拟 IP。用 `easytier-cli peer` 和 `easytier-cli route` 检查连接类型和到对端的下一跳，并在传输时核对 VPS 收发流量。验收中继时应实际覆盖无法直连的拓扑。

## 共享中继与设备准入

共享中继可服务使用另一套网络名和密钥的设备。共享中继的客户端只需在各自网络内使用相同的身份配置。`relay_network_whitelist` 按外部网络名称限制服务范围。启用 `relay_all_peer_rpc` 时，白名单外的网络还可能获得发现和 RPC 转发。网络名白名单无法代替逐设备认证。私有样例采用共享密钥，逐设备审批和撤权见 [Pro Console 说明](pro-console.md)。

上游说明见 [EasyTier 中文 README](../references/core/README_CN.md)。本仓库中的样例经过 TOML 解析检查，部署及端到端传输需要在目标环境验证。
