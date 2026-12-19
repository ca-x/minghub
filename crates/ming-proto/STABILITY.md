# Ming v1：范围与稳定性契约

2026-12-19 冻结 Hello、GetPolicy、Report 与可选 metrics 的线格式和方法号，不冻结未启用能力的运行语义。插件仅预留能力名。命令、投递和恢复相关验收须在对应能力启用前单独完成。

本目录是独立 Buf v2 工作区，`buf ls-files` 包含六个文件。已接入的基线是三项一元调用与可选 metrics，不代表所有消息已启用。`plugin.proto` 未发布，不进入基线；以后按独立模块评审。仓库 `ming/proto/stun.proto` 是另一份 HTTP 草案，不是此协议的输入。

|包（省略 minghub.ming.）|文件|职责|要求|
|---|---|---|---|
|v1|common.proto|平台、客户端类型、特性、健康与通知|内核|
|v1|control.proto|Hello、GetPolicy、Report，命令和设备消息信封、可选 Events|三项一元调用为基线|
|delivery.v1|delivery.proto|Exchange 一元轮询，承载双向事件|无流时按需协商|
|stun.v1|stun.proto|实例策略、有效配置、主动探测与结果|按类型协商|
|diagnostics.v1|diagnostics.proto|限时调整日志级别|按类型协商|
|metrics.v1|metrics.proto|设备信息、实时负载和累计流量|桌面自愿上报|

当前适配器只注册私有 domain `minghub.ming.v1` 的 MingControlService，方法号依次固定为 1、2、3；不注册流式 Events 或 DeliveryService。命令、Bus、STUN 和诊断均未启用。GetPolicy 暂只返回空快照 revision=1。客户端在安全心跳成功后单独运行扩展任务，失败不结束标准会话。运行 `python3 scripts/prepare.py` 安装本地会话扩展钩子，不修改上游标准消息或心跳内容。设备凭据仅使用当前已认证的单设备映射；site 和 pro 的多设备分支不启用本扩展。

## 指标约定

`minghub.ming.metrics.v1.HostSnapshot` 仅作为 Report.items；每批最多一份、最多 4096 字节。details 与 load 独立选择，默认为关，手动断开后重置。缺失指标不是 0；未发送 HostSnapshot 表示不修改，显式空 HostSnapshot 表示清除。关闭负载清除历史，关闭详情移除本地地址等资料。仅工作区 admin/owner 可读。采集与每日使用统计无关。

设备每约 15 秒在本地短窗口测量 CPU 与接口速率。百分比 0–100；容量和累计值单位 byte，速率 byte/s。存储指客户端程序所在卷，不合并多挂载点。整机计数为系统网络接口汇总，可能包含虚拟接口；另列本实例活动连接的累计收发，连接重建可重置，两者不可相加。Hub 以接收时间为准，保留一小时有界内存历史，重启不恢复；Report 成功只表示会话内接受，不保证落盘。离线或超过 45 秒不显示实时数值。时区只影响显示。

## Ming 优先，EasyTier 兜底

1. 连接先完成现有安全认证。标准心跳、实例配置、运行状态继续由 EasyTier 管理，不改变其 wire，不向官方客户端主动发私有消息。Ming 客户端先尝试 Hello，版本串仅为兼容提示，不能证明身份或权限。
2. 有共同版本时优先采用 Ming 的协商结果，逐能力选唯一执行路径。无共同版本、未实现或握手不可达时，仅已存在且语义等价的标准功能回退 EasyTier；私有能力显示不可用。授权拒绝、严格策略不支持、执行结果未知不得换通道绕过或重做。私有链路断开不停止标准网络。重连后重新认证、协商、全量读取；不沿用旧租约。
3. Hello 在认证会话内先于其他私有调用。版本取共同最高值，0 表示无交集。`capability_version=1` 是本候选初始语义；响应回选不超过请求的已实现版本，0 不启用依赖新语义的写入。版本串双写期间只有未成功协商才采用旧解析，不把两个来源做并集。
4. `bindings` 由 hub 从认证记录生成，限当前工作区，是设备与实例的可见范围，不是授权凭证。每次操作重新核权。绑定变化重新协商。多设备不能推断唯一归属时拒绝设备级操作；Bus 来源设备与 grants 均由 hub 重建，源实例仅作核对，目标设备与实例必须匹配。按源、目标、channel、topic 检查权限，不接受未知授权编码。

## 开放登记表

以下消息、服务在 Hello 中使用完整 Protobuf 名称（表中省略 `minghub.ming.`），响应只能取请求子集。Any 发送使用 `type.googleapis.com/<全名>`，亦接受 prost 的 `/<全名>`，按位置白名单解析，绝不访问 URL。未列出的能力默认关闭。

|请求 → 响应|登记项|
|---|---|
|accepted_types → enabled_types|策略 `stun.v1.StunPolicy`、`diagnostics.v1.DiagnosticsPolicy`；命令 `stun.v1.StunProbeCommand`；设备消息 `v1.BusMessage`|
|offered_types → accepted_report_types|`metrics.v1.HostSnapshot`；预留 `stun.v1.StunEffectiveConfig`、`stun.v1.StunProbeResult`；命令结果 `stun.v1.StunProbeCommandResult` 只与对应命令配对，不作为 Report 项|
|supported_services → enabled_services|`delivery.v1.DeliveryService`；服务不是 Any 消息|
|capabilities → enabled_capabilities|`transport.wg`、`transport.ws`、`transport.wss`、`transport.quic`、`network.cross-network`；`plugin.host` 仅保留名字，本版不得启用。无插件清单、下载、授权、宿主或执行接口。|

未知策略逐条 UNSUPPORTED；未知命令回 COMMAND_STATUS_UNSUPPORTED；未知上报跳过并计数；未知枚举保留原值，不能用 getter 的零值扩大权限或网络范围。未知 Condition 以脱敏纯文本显示。新增模块使用独立版本包、登记方向、权限、大小、撤销与重放语义，不修改既有字段含义。

## 数据正确性与故障边界

|权威来源|成功含义|重试与恢复|
|---|---|---|
|hub 已提交策略|GetPolicy 是同一切点的完整可见快照，APPLIED 才表示客户端已生效|0 表示无缓存；revision 只比较相等。绑定或内容变化需新非零标识，恢复备份不得复用同号异义。单会话单在途读取，丢弃旧代响应。|
|客户端实际状态|Report 成功表示 hub 已提交本批受支持项、ACK 和接收序号，不保证历史遥测完整|每会话从 1 连续递增，单批在途；丢响应以相同序号和原始内容重试，重复返回已提交序号，冲突或跳号拒绝。新会话重报当前状态，不回放历史副作用。|
|hub 命令记录、执行方结果|Exchange 确认仅为会话内接收，不表示执行完成；CommandResult 才是执行方声明|操作 request_id 跨重试稳定，相同作用域和 ID 不得改变参数。副作用前持久化去重记录，无法判定外部效果时标记 OUTCOME_UNKNOWN，先核对，不承诺 exactly-once。|

- `unchanged=true` 仅当非零 known_revision 命中且无 bundle；否则必须有完整 bundle。合法空快照撤销全部；缺包、重复 entry_id、截断和超限不可清空缓存。ACK 以绑定、revision、entry_id 对应；旧代与旧版本不能覆盖当前状态。健康缺省不变，显式空集合才清空。离线状态标陈旧，不用丢样推断健康。
- GUI/CLI 并存时只有受权执行者可提交效果。hub 在写入事务内核对当前连接代次；外部资源若不能拒绝旧写者，不自动接管未决操作。超时不是失败证明；TIMEOUT 表示等待超时，不推断未执行。
- Events 与 Exchange 二选一；两者均无时只拉策略和上报。只有 PolicyChanged 可当提示。Exchange 每会话每方向从 1 独立编号，单调用在途，批内连续，空批 first_sequence=0；accepted_through 为对向连续接收水位，初始 0，不得越过已发送末尾。重复不再入队，缺口从首个缺失处重发；未确认前保留原批，断线后不承诺队列持久性。Bus correlation_id 仅关联请求，副作用需要模块业务键。
- 取本地硬限制、对端声明和策略的较小值。`receive_limits` 表示客户端接收上限，`limits` 为 hub 选定限制。`max_policy_entries`、`max_report_items`、`max_bus_payload_bytes`、`max_command_result_bytes`、`max_exchange_events`、`max_message_bytes`（解压后）均需本地有限默认值；缺省不等于无限。超限拒绝，不截断快照。轮询 wait 不得耗尽 RPC deadline；流量拥塞时退避且不得阻塞心跳。
- `stun/<instance-id>` 绑定授权实例 UUID。generation 标识一次实例生命周期；报告必须关联实际应用的 revision，探测 expected_revision 非零且不匹配时拒绝。无法精确表达地址族、顺序、只用自建或回退时不得静默替换。诊断必须有可信、未来且有限的 until，过期、撤销或时钟失信恢复默认。

## 冻结与验收

在本目录运行 `buf format --exit-code`、`buf lint`、`buf build` 和 `buf breaking --against <上个正式协议标签检出的同目录>`。首版建立独立基线。FILE 之外冻结全名、方法顺序与适配层方法号、单位、缺省和错误含义；字段停发后 deprecated，不删除不复用。破坏性变更用新包并行迁移。每个版本留存二进制样本及业务断言，新读旧、旧读新都测。

放行前注入：Report 提交后丢响应 → 同一业务键只有一份效果；旧连接延迟 ACK → 新状态不倒退；命令执行后崩溃 → 未确认不再发；备份恢复 → 首拉与权威快照逐项一致；断流 → 重新协商一元路径且心跳正常；旧 hub、官方客户端 → 标准功能无回归。独立对账缺失、重复、差值和新鲜度。出现错误授权、重复副作用或快照误撤销时停止私有写入，保留操作记录，核对后恢复，不能靠切换通道修复数据。
