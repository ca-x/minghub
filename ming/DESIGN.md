# 鸣台客户端

连接页优先显示连接状态和网络地址。设备页保留网络、设备、路由与文件收发。设置页放外观、语言、启动、隐私和更新。系统服务和连接历史收进连接页的「高级」区域，端口共享和网关仍从关联的连接或设备打开。把等待审批、连接失败和重试留在操作旁。

## 布局与主题

- Windows、macOS、Linux 共享常驻侧栏和系统窗口控件。宽窗把连接任务和补充信息并排放置，窄窗保留可滚动的内容。窗口缩放保留当前页面和任务状态。
- Android、iOS 使用单列、底部导航和系统安全区。移动控件的常用操作目标至少 48 dp。小窗保留文字标签。
- 浅色使用冷白主面与雾灰侧栏，深色使用低饱和蓝灰。蓝色表示操作和选中，绿、琥珀和红色对应成功、等待和错误。状态始终同时显示文字。
- 主题使用系统字体与语义颜色。间距按 4、8、12、16、24、32 排布。分隔线区分平面，连接面板与弹层用不同级别的阴影。
- 常规控件采用 nsh-longbridge。页面组合使用相同的标题、字段和列表节奏。

## 动效清单

| 区域 | 状态变化 | 实现 |
| --- | --- | --- |
| 全局 | 导航悬停、选中与按压 | Longbridge Button 状态，100–150 ms |
| 连接 | 状态、IP 和流量变化 | 保留布局位置，就地更新数据。连接操作显示忙碌状态 |
| 连接 | 高级选项 | Longbridge Accordion，展开与折叠使用 slow 令牌 |
| 连接 | 复制地址 | Longbridge Toaster，进入和退出使用 fast/slow 令牌 |
| 网络 | 设备管理确认、创建网络 | Longbridge DropdownMenu / AlertDialog / Dialog，进入、退出与焦点归还 |
| 网络 | 文件进度 | Longbridge Progress，文本同步显示字节数 |
| 设置 | 选项菜单、切换开关 | Longbridge Select / Switch，跟随系统减弱动态效果设置 |

## 交互术语

| 术语 | 在鸣台中的含义与验收 |
| --- | --- |
| 系统状态可见性 | 用户随时能读到离线、连接中、待审批或运行中。验收时覆盖状态转换。 [NN/g](https://www.nngroup.com/articles/visibility-system-status/) |
| 渐进披露 | 默认呈现常用操作。验收时从「高级」打开系统服务与日志。 [NN/g](https://www.nngroup.com/articles/progressive-disclosure/) |
| NavigationView | 桌面用持久侧栏显示并标记当前页面。验收时缩放窗口并保留选中项。 [Windows App SDK](https://learn.microsoft.com/en-us/windows/apps/design/controls/navigationview) |
| Navigation bar | 手机底部提供三个一级页面。验收时检查横竖屏和安全区。 [Material Design](https://m3.material.io/components/navigation-bar/overview) |
| 状态消息 | 复制结果不改变当前焦点。验收时在原地读到复制成功。 [WCAG](https://www.w3.org/WAI/WCAG22/Understanding/status-messages.html) |
| Alert dialog | 停止系统服务和删除网络在确认前不执行。验收时分别选择取消和确认。 [ARIA APG](https://www.w3.org/WAI/ARIA/apg/patterns/alertdialog/) |
| 触控目标 | 点击区域随输入方式变化。验收时实际测量点击区域。 [WCAG](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html) |
| 键盘操作 | 仅用键盘可以切换页面、提交表单和退出弹层。验收时走 Tab、Enter、Escape。 [WCAG](https://www.w3.org/WAI/WCAG22/Understanding/keyboard.html) |
| 文字对比度 | 两套外观分别为次要信息和状态文字测量对比度。 [WCAG](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html) |
| 减弱动态效果 | 系统设置控制弹层位移和按压缩放，状态始终有文字可读。 [WCAG](https://www.w3.org/WAI/WCAG22/Understanding/animation-from-interactions.html) |

设备管理界面借用 Windows 资源管理器式的固定导航和当前项标记，主区展示实时连接。移动应用的底部导航和系统返回提供同样的入口，但设备详情需要逐层返回。两者都应测试真实键盘焦点、系统字体放大和 Android 返回手势。

设计任务可表述为「用 nsh-longbridge 重建设备客户端的自适应导航和连接工作区。桌面保留侧栏与并排信息，手机使用底部导航和单列。以文字公开系统状态，并用渐进披露放置诊断与系统服务。验证明暗对比度、焦点、触控目标、确认流程和减弱动态效果。」

## 关于与更新

「设置 → 关于」保留设置导航的选中状态。关于页展示运行中的版本、检查更新的下载图标、发布页和更新状态。系统包保留包管理器作为安装入口。自动更新使用一个默认关闭的开关。旧版仅检查更新的偏好不会自动启用安装。只允许 NSH 验证并暂存同一版本的签名包。下载中关闭自动安装会停止下载，已暂存的包由 NSH 在正常退出时提交。

| 状态变化 | 动效与减弱动态效果 |
| --- | --- |
| 打开关于或返回设置 | Longbridge Button 的悬停、按压和焦点，fast/base。页面替换直接发生，以保留导航焦点 |
| 检查、下载、待安装 | 按钮保留位置。加载图标及进度由 Longbridge 控件负责，数字和状态文字同步。减弱动态效果由控件处理 |
| 打开或关闭自动安装 | Longbridge Switch 的滑块和颜色，base。根据系统减弱动态效果设置降级 |
| 新版本、失败、已暂存 | 在同一状态区更新文字，读屏使用 polite 反馈。没有持续装饰动效 |

系统服务的程序文件独立于桌面程序。发现旧版服务时在连接页提示，授权后只替换固定路径中的服务程序。保留配置和设备身份，原先运行的服务更新后会启动。确认框和成功提示采用 Longbridge 的弹层动效。
