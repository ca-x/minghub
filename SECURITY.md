# MingHub 安全部署与审计

只把配置端口 TCP 22020 和实际使用的中继端口（首个通常为 TCP、UDP 11010）转发到公网。管理页留在本机、受保护的 HTTPS 入口或懒猫登录后访问。公网入口建议在网关设置连接数和速率限制。不要对配置或中继端口使用 HTTP 代理。

配置服务器地址包含设备接入密钥，不要贴进公开工单、截图或日志。泄露后轮换接入密钥，复核设备和审计记录，撤销不认识的设备。离线设备可能仍持有旧配置。SQLite 包含网络密钥，限制数据目录的访问权限并加密备份。懒猫自动填充会按微服身份保存登录信息，不要共用微服账号。

## v0.1.0 防御性检查 · 2026-12-13

范围：`1a5e741` 的 Linux 服务、嵌入式 Web、配置协议和发布配置。依据本地回归、依赖公告和配置检查，不是公网渗透测试或独立安全认证。

| 检查项 | 结果与边界 |
| --- | --- |
| 管理 API | `authorization_rotation_and_workspace_isolation` 通过，覆盖未登录、只读、跨工作区、接入密钥轮换与登出。会话有效期 8 小时，修改密码后清除对应会话。账号密码摘要、网络密钥与接入令牌不参与模型默认序列化。 |
| 资源限制 | HTTP 提取器默认上限 16 KiB，登录校验并发 3，控制会话任务最多 512。这些是资源上限，不代替公网限速。 |
| 控制与中继 | 官方客户端回归覆盖审批、撤销和强制经中继传输。中继使用私有网络身份，不需要宿主机 TUN。未在用户的公网路由器或微服真机验证。 |
| Web | `npm audit` 全量及 `--omit=dev` 均为 0 条。浏览器会话令牌存于 `sessionStorage`，只通过可信入口访问。 |
| Rust | RustSec 库 `9af89d8d`，锁文件命中 25 条公告，另有 4 条停止维护、1 条 unsound 警告。公告数量不是可利用问题数量。 |

**待处理依赖**：优先跟踪 EasyTier 对 `hickory-proto 0.25.2`（16 条）、经 `x25519-dalek` 引入的 `curve25519-dalek 4.1.3`（1 条）及经 `reed-solomon-erasure` 引入的 `lru 0.7.8`（unsound）的升级。它们在正常依赖树中，未证明公告涉及的功能在实际部署中可达。部分公告无修复版本，其他涉及不兼容版本升级。升级时需重跑官方客户端协商和中继测试。`zip 8.6.0` 的 8 条只命中锁文件，`cargo tree --locked --target <target> -i zip` 在 `x86_64-unknown-linux-gnu` 和 `aarch64-unknown-linux-gnu` 均无依赖路径。

定期检查见 [Security checks](https://github.com/ca-x/minghub/actions/workflows/security.yml)。本地可运行 `cargo audit` 和 `npm audit --prefix web`；按 [构建说明](docs/build.md) 准备源码及前端后运行 `cargo test --locked`。请私下向维护者报告安全问题，不要公开真实密钥、数据库或设备配置。
