# 鸣台 · ming

鸣台是 MingHub 的图形客户端，使用 NSH、nsh-longbridge 和 EasyTier。终端客户端 `ming-cli` 与图形版共享 Rust 连接核心和中英文词典。

[下载鸣台 0.1.15](https://github.com/ca-x/minghub/releases/tag/ming-v0.1.15) · [平台验证范围](REVIEW.md)

推荐配合 MingHub 0.3.25 或更新版本使用。Android 包使用调试签名，iOS 包未签名，两者仅供测试。

## 界面预览

鸣台 0.1.15 在 Linux 上的原生界面，使用示例数据。

| 接入设备 | 控制台登录 |
| --- | --- |
| ![接入设备](../docs/screenshots/ming-setup-v0.1.15.png) | ![控制台登录](../docs/screenshots/ming-login-v0.1.15.png) |

| 连接与切换 | 网络列表 |
| --- | --- |
| ![连接与切换](../docs/screenshots/ming-overview-v0.1.15.png) | ![网络列表](../docs/screenshots/ming-networks-v0.1.15.png) |

| 设备列表 | 设备详情 |
| --- | --- |
| ![设备列表](../docs/screenshots/ming-list-v0.1.15.png) | ![设备详情](../docs/screenshots/ming-device-v0.1.15.png) |

| 文件收发 | 设置 |
| --- | --- |
| ![文件收发](../docs/screenshots/ming-receive-v0.1.15.png) | ![设置](../docs/screenshots/ming-settings-v0.1.15.png) |

| 关于 | 窄屏连接 |
| --- | --- |
| ![关于](../docs/screenshots/ming-about-v0.1.15.png) | <img src="../docs/screenshots/ming-mobile-v0.1.15.png" width="280" alt="窄屏深色连接页"> |

## 接入一台设备

1. 配置设备可访问的 `MINGHUB_HOST` 和 TCP 配置端口（默认 22020）。Web 可留在内网。仅开放配置端口支持注册和心跳，无法直连时还需转发中继端口。
2. 将 `MINGHUB_PUBLIC_URL` 配置为设备可访问的 HTTPS 控制台地址。在新版控制台的「接入设备 → 鸣台」点「生成鸣台链接」。用鸣台扫码，或复制链接粘贴到桌面端的「连接 → 接入链接」或 CLI 的「连接 → [C] 导入接入链接」。已安装桌面端的电脑也可直接点「打开鸣台」。
3. 核对服务器地址和本机名称，再点「连接」。首次使用移动 VPN 需要系统授权。等待接入时，在控制台批准设备。
4. 打开连接页查看虚拟地址、最近的收发速率、流量和延迟。实例运行仅表示本地实例已启动，实际可达性还取决于对端和路由。

鸣台链接使用 `ming://`，有效期 120 秒，只能兑换一次。默认兑换出的密钥可在 10 分钟内登记设备，已登记的设备可继续连接。同一账号为同一网络重新生成会撤销旧码。服务端重启会清空内存中的接入码。多实例部署需把签发和兑换路由到同一进程。二维码也可用于加入，请勿公开分享。设备只能访问配置端口时，可展开「TCP 接入」。

macOS 的 `Ming.app` 和 Windows 安装器声明了 `ming://`。Linux 解压后，将包内的 `app.minghub.ming.desktop` 放到 `${XDG_DATA_HOME:-$HOME/.local/share}/applications/`，将其中的 `Exec=ming %u` 改为指向解压目录中的鸣台程序并保留 `%u`，再运行 `xdg-mime default app.minghub.ming.desktop x-scheme-handler/ming`。

TCP 链接 `tcp://host:22020/token` 和对应二维码包含长期凭据，请勿粘贴到聊天、日志、命令行参数或公开截图。

## 中继传输

从 0.1.1 开始，鸣台和 ming-cli 会在连接心跳里报告 WG、WS、WSS 和 QUIC 支持。Linux 构建还会在进程具备 `CAP_NET_RAW` 时报告 FakeTCP。这项兼容性信息用于配置下发，独立于可选的使用统计。控制台授权和接入链接继续使用原来的配置服务地址。连接页在直连对端旁显示当前连接的协议。

在控制台「跨网互通」中选择两个网络，分别选择全部鸣台设备或指定设备，再选一台已运行新版鸣台并配置为自建中继的主机。给中继主机配置并放行规则使用的 TCP 端口。预览会列出将收到规则的设备。发布规则后，可在「查看路径」中选设备检查配置和实际下一跳。

跨网可配置为仅经指定中继、仅 P2P 直连或优先直连。仅直连时仍通过中继发现对端，打洞失败时跨网流量保持阻断。停用或删除规则会撤回跨网实例。鸣台检测到配置服务失联后约 20 秒会撤下跨网实例，原有同网配置仍在。官方 EasyTier 客户端继续使用原有的同网配置。

## 账号与桌面设置

在「网络」中输入控制台地址，在浏览器打开的控制台内核对设备码并确认授权。选择注册本机后等待首次心跳，再选择网络加入。还可以添加已注册设备，查看节点配置与子网路由，移除节点或删除网络。新建网络时网段可留空自动分配，也可指定尚未使用的私有 IPv4 `/24` 网段。移除和删除影响服务端，请核对确认框中的名称。

前台连接成功后，在「连接」页点切换框旁的加号可以添加接入配置。选择另一项并确认后，鸣台会用该配置重新连接。开启记住登录后，接入配置会保存到系统凭据库。系统服务运行时，先停止服务才能用前台配置切换。

桌面端默认通过系统密钥库保存登录，可在「设置」关闭。Linux 桌面需要 Secret Service。移动端可手动启用保存，Android 通过 Keystore 加密。CLI 保存到当前用户的配置目录，Linux 默认为 `~/.config/ming/console-session.json`，也支持 `MING_CLI_HOME`。升级后如果旧会话失效，重新登录一次即可。桌面支持登录时启动和最小化到托盘。使用系统 TUN 需要相应网络权限，Windows 还需要同架构 Wintun。

### 后台连接

- 只在登录后连接时，打开「登录时启动」，在安全保存凭据后选「打开鸣台时恢复连接」。打开托盘后，最小化或关闭窗口可保留会话，从托盘退出会断开前台连接。
- 需要重启后自动接入时，连接一次，在「连接 → 高级 → 系统服务」点加号安装并批准系统授权。服务接管同一设备，应用退出后会继续运行。服务运行状态与网络连通性分开判断。停止服务后可以手动连接。卸载会删除服务的程序副本和独立凭据，退出账号只清除当前用户的登录信息。新版客户端发现旧服务时会提示「更新后台服务」。确认系统授权后，原先运行的服务会短暂断开再启动，设备身份与凭据会保留。旧服务如果缺少状态目录，或需要更换接入链接，请先卸载再安装。
- Linux 需要 TUN 时可选「授权并重连」，由 systemd 和 Polkit 为本次网络进程授予 CAP_NET_ADMIN。请确认系统存在 /dev/net/tun，桌面会话有授权代理。图形版安装服务需要 pkexec。

## 终端

直接运行 `ming-cli`。按 1–3 直达页面，Tab、Shift+Tab 或左右键切页，? 查看当前可用快捷键，Esc 返回，Q 退出。PgUp 和 PgDn 滚动。输入时按左右键移动，Ctrl+U 清空。建议终端至少 32 列 11 行。

![在 ming-cli 中查看本机和同网络设备](../docs/screenshots/ming-daemon-v0.1.7.png)

| 页面 | 操作 |
| --- | --- |
| 1 状态 | C 导入链接，Y 确认，D 断开，R 重连，A 请求网络权限。S 保存前台连接，B 转到临时后台。上下键选设备，Enter 查看详情，/ 按名称或 IP 过滤 |
| 2 网络 | L 登录，R 刷新，B 注册本机，N 创建网络，上下键选择，Enter 查看详情，J 加入，Delete 删除。X 退出并忘记连接，Y 确认 |
| 3 设置 | E 修改设备名，I 切换语言，U 检查更新，T 切换使用统计。F 安装或卸载系统服务，S 启动临时进程或已安装的系统服务 |

```sh
ming-cli --lang zh-CN --name "办公电脑"
ming-cli --lang en check-update
ming-cli daemon start --config /path/to/private-link
ming-cli daemon install --config /path/to/private-link
ming-cli daemon status --json
ming-cli daemon upgrade
ming-cli daemon stop
ming-cli daemon uninstall
ming-cli daemon run --config /path/to/private-link
```

配置文件只有一行可复用的 TCP 接入链接，Unix 权限设为 0600。省略 `--config` 时从标准输入读取。终端仅在按 S 并确认后保存用户连接，私有文件 `connection` 未加密。重开后按 R 即可重连。B 会以同一设备身份短暂重连，终端关闭后继续运行，重启系统后结束。

需要开机启动时，用管理员权限执行 `daemon install`。Linux 使用 systemd，排在 network-online.target 之后。macOS 使用 launchd，Windows 服务依赖 TCP/IP 和 DNS 客户端，延迟自动启动。三者都等待服务器 TCP 可达再接入。已安装时用 `daemon start`、`stop`、`status` 和 `uninstall` 管理系统服务。未安装时 `daemon start` 启动临时进程，`daemon run` 在前台运行。

设备名可包含中文和空格，最多 100 个 UTF-8 字节。优先使用 `--name`，其次使用 `MING_DEVICE_NAME`，再读取 TUI 保存的名称。未设置时使用系统主机名。更改前请先断开连接。系统服务沿用安装时的名称。

`MING_LANG` 设置语言，`MING_DEVICE_NAME` 设置设备名，`MING_CLI_HOME` 指定应用的私有数据目录。系统服务的网络状态只提供给安装者及本机管理员。旧服务需要重新安装一次才能查看详情。终端中的 `daemon status` 为可读文本，管道中或带 `--json` 时仍输出 JSON。

## 使用统计和更新

- 使用统计默认关闭。图形版在「设置」关闭，终端在「设置」按 T 关闭。仅登录账号后才向当前 MingHub 发送，独立链接模式和后台服务不主动报告。关闭后停止后续报告，正在发送的请求可能已到达。
- 报告仅含客户端类型、版本、操作系统和 CPU 架构。请求使用现有登录会话认证，服务器可以识别请求账号，接入层也可能记录来源 IP。统计内容不含安装 ID、设备名、节点、地址、网络配置、密钥和流量。客户端成功上报后间隔至少 24 小时。
- 管理员通过 `GET /api/v1/ming/telemetry` 查看本工作区当天汇总，数据是报告次数。服务端只在内存中累计，按 UTC 日切换，重启清空，无数据库迁移。
- 自动检查更新独立控制，默认关闭。开启后每天查询 GitHub Releases。图形版与 CLI 均只识别本仓库已公开的稳定 `ming-vX.Y.Z` 版本。CLI 和未配置签名的版本提供发布页链接。可安装的桌面包经 NSH 验证并由用户确认下载后，在退出时安装。

## 构建和测试

需要 Rust stable、protoc、Python 3、NSH 0.10.0。先按 [服务端构建说明](../docs/build.md) 准备环境。在仓库根目录运行以下命令。

```sh
python3 scripts/prepare.py
cargo build --locked --manifest-path ming/cli/Cargo.toml
cargo test --locked --manifest-path ming/cli/Cargo.toml
python3 ming/cli/test-tui.py
(cd ming && nsh check && nsh test && nsh build)
npm ci --prefix web
npm run build --prefix web
cargo build -p minghub
bash ming/test-hub.sh
```

从 NSH 0.9.0 升级本地工作区时，先移走旧的 `ming/.nsh` 构建目录。新版会重新生成依赖锁和平台产物。

终端集成测试需要 Unix 伪终端。服务端联调使用临时 SQLite、随机管理员密码和本机端口。Android 先执行 `ming/android/build.sh`，iOS 在有 Xcode 的 macOS 上执行 `ming/ios/build.sh`。iOS 应用和 Tunnel 扩展都需要具备 Network Extension 权限的签名描述文件。

运行 `MING_TEST_LARGE_TRANSFER=1 bash ming/test-hub.sh` 可验证 128 GiB 容量预留与 8 GiB 文件在半程重试后的完整性。中转目录所在磁盘需要至少 128 GiB 可用空间。

跨网联调在允许创建用户和网络命名空间的 Linux 上运行。构建服务端和 ming-cli 的调试二进制后，在仓库根目录执行 `unshare -Urn python3 ming/test-cross-network.py`。

独立工作流 [ming.yml](../.github/workflows/ming.yml) 支持手动触发和 `ming-v*` 标签。保持 nsh.json、ming-native 和 ming-cli 的版本一致。标签构建通过后自动发布客户端 Release，仓库的 Latest 继续指向服务端版本。当前 Android 为调试签名，iOS 为未签名应用包，不能直接分发给最终用户。

在「设置 → 关于」查看当前版本并检查更新。开启「自动安装更新」后，鸣台会下载通过 NSH 签名验证的更新，并在正常退出时安装。Linux 的官方便携压缩包支持自更新，软件包请由原包管理器更新。Windows 自更新沿用 `ming.exe`，改过名的副本可手动更新。移动端通过发布页获取安装包。

如需桌面自更新，用 `nsh keygen` 生成专用签名密钥。将公钥文件内容配置为仓库变量 `MING_UPDATE_PUBLIC_KEY`，私钥内容配置为 Actions 密钥 `MING_UPDATE_SECRET_KEY`，切勿提交私钥。客户端固定公钥，签名清单按发布标签获取。轮换公钥前需安排旧版本的升级路径。

### 图形端的设备操作

登录并注册本机后，在网络内搜索设备，打开详情复制虚拟 IP。桌面端可调用系统 SSH 或 RDP 客户端，需要安装对应程序。点本机的「路由与出口」可设置局域网网段、提供或选用出口以及按套餐开启 Magic DNS。系统路由和 TUN 权限会影响实际可达性。连接页的端口共享只绑定运行中的虚拟 IPv4，将同网段 TCP 连接转给本机同端口，断开时关闭。桌面设置可填写一个 Wi-Fi 名称，在应用运行且可读到 SSID 时自动重连。名称不能验证网络身份。

在两台设备上进入同一网络并展开「文件收发」。发送方选文件和接收设备，接收方确认后开始上传，完成后点保存。桌面端保存至下载目录下的 ming 文件夹，移动端使用系统分享面板。新版服务端和客户端支持磁盘中转与 SHA-256 分块校验。短暂断网后，上传会从服务端确认的位置继续，接收方可以点「继续下载」。传输期间请保持应用运行。管理员可在控制台「工作区成员」调整单文件上限，最多 8 GiB。发送超过 64 MiB 的文件前，请先升级两端客户端和服务端。

桌面「设置」可启用或移除右键发送，默认关闭。Windows 11 可能需要展开「显示更多选项」。Linux 支持 Nautilus 脚本和 KDE 服务菜单，macOS 使用 Finder 服务。每次选择一个普通文件，检查文件名、大小和目标设备后再确认。移动应用程序位置前建议先关闭此项。
