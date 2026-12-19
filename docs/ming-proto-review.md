# Ming 私有协议评估 · 2026-12-19

## 实施结果

正式范围见 `crates/ming-proto/STABILITY.md`。通过构建时安装的会话钩子，在标准首心跳成功后启用独立的 Ming 一元 RPC，不修改标准消息。普通设备在本地 TCP 实测新 Hub + 新 Ming 使用 v1；以 Hub 0.3.41、Ming 0.1.17 为旧端，新旧、旧新、旧旧均使用标准通道。覆盖断开重连及新端两项上报开关的四种组合。这不是对命令副作用、灾备恢复或流式传输的验收。

## 上传原稿评审（实施前）

以下结论只针对上传原稿，插件设计、实验和排期不属于本次交付。

**有条件可行；建议进入传输验证，不建议冻结 v1。** Buf + prost 可以承载这套结构。全量策略、异构上报、模块独立版本适合作为长期基础。但目前纯 TCP 客户端不能直接调用新增服务，失去流式后也就失去命令、回执和设备互发；现有 Hello 甚至不能完全取代版本串。`Any` 解决的是消息格式扩展，不提供投递、身份、权限、数据流或插件 ABI。不能承诺覆盖全部未来功能。

范围：上传的 `files.zip`（下文短文件名及行号均指压缩包，不是仓库 `ming/proto/stun.proto:3` 的 HTTP 草案）。上游路径 `core/`、`etp/` 分别简写 `.upstream/source/easytier-core/src/`、`.upstream/source/easytier-proto/src/`，仓库锁定值见 `upstream.rev:1`。只评估，不修改标准协议、心跳或草案。

## 扩展边界

需求依据：`gh issue view <编号> -R ca-x/minghub --json title,body`。以下是设计映射，不代表已实现。

|需求|可复用|尚缺什么；是否动内核|
|---|---|---|
|[#18](https://github.com/ca-x/minghub/issues/18) 自建 STUN|`stun.proto:42,71,87`，策略、确认、探测分离|模块增有效服务器快照、实例代次和策略版本，区分期望与实际；主动探测依赖命令投递。NAT 与真实路径仍看标准通道，不能用探测成功推断直连。|
|[#8](https://github.com/ca-x/minghub/issues/8) 终端看板|`control.proto:155` 的 items|新增 metrics 模块，区分整机/实例、采样窗口、累计量、重启标记、缺值和采样时间；历史留存与聚合在 hub。允许丢样不动内核，可靠补传另做批次服务。|
|[#16](https://github.com/ca-x/minghub/issues/16) 中继多选、多网络|`rust/app/src/control.rs:505` 已有多设备分支|主要是控制台、hub 编排、端口冲突和逐节点结果，不要改标准实例配置。私有状态可按实例上报；必须先明确会话可管理的设备集合。|
|[#19](https://github.com/ca-x/minghub/issues/19) WOL|`control.proto:208`、`plugin.proto:166`|模块定义目标授权、唤醒请求及回执，限制广播域和频率；需补无流投递与接收端选择。发送成功不等于已开机。|
|#19 USB、Tailremote|`plugin.proto:31,74` 仅描述运行时与包|模块负责发现、同意、租约、撤销、会话建立；高吞吐数据另走受授权 overlay。驱动、平台权限、远控接口及第三方 ABI 未验证，不能由 Bus 承诺。|
|#19 SDK、API key、审批|`control.proto:42` 是设备协商|独立管理 API、租户权限、密钥轮换和审批审计；不要把管理凭证放进设备 Hello。无需改设备内核。|
|限时诊断及后续插件|`diagnostics.proto:21`、`plugin.proto:199`|新增模块即可；日志传输、离线队列、双向流控都不是 `Condition` 的职责。|

## 发现表

|编号|位置|严重度|问题与建议|
|---|---|---|---|
|01|`control.proto:27,231,240`|blocker|只有 Events 能发命令、回结果和传 Bus；事件并非都可丢。保留流作优化，增加一元交换服务或明确无流禁用这些功能。不要把命令塞进全量策略。|
|02|`common.proto:25`、`control.proto:42,61`、`ming/ext/ming-native/src/engine.rs:36`|blocker|Feature 只有 Events；无 wg/ws/wss/quic/cross-network 等价声明，也无回选语义版本。不能直接停双写。区分传输能力、可接收消息、可调用服务和可上报类型。|
|03|`rust/app/src/control.rs:498,505,527`、`control.proto:218`|blocker|普通分支才设置单个 device_id，site/pro 可能不同。Hello 不证明身份；未绑定或多义时禁敏感操作，不能把首个设备当整条连接。|
|04|`control.proto:218,221,227`|blocker|客户端能编码来源和 grants，且 grants 是不透明字节。hub 丢弃自报值，按工作区、网络、源/目标、插件、动作重建；定义版本化授权内容、有效期和关联 ID，接收端再检查本机权限。|
|05|`stun.proto:18,30,45`、`STABILITY.md:39`|blocker|未知枚举转零会扩成双栈或 UDP，可能违反仅自建要求。保留原始值，未知或无法精确执行则整条 UNSUPPORTED，不偷偷回退；严格模式未就绪不能宣称已生效。|
|06|`control.proto:93,133,141`|should-fix|仅比较相等仍有备份恢复后计数复用风险。保留 0 为无缓存，非零随有效内容变化；只接受 unchanged 且无 bundle，或 changed 且有完整 bundle。非法包不清空旧策略。|
|07|`control.proto:124,155,164`|should-fix|空 ReportResponse 无逐项确认。定义 ACK 幂等键与健康快照缺省/空集合区别；需要可靠单据的模块另定义确认。|
|08|`STABILITY.md:48`、`control.proto:79,138`|should-fix|条目数不能限制单条 Any、解压后总量、字符串、grants、并发和队列。设置本机硬上限，协商只能收紧；Duration 校验正负、范围及溢出。|
|09|`plugin.proto:112,127`|blocker|直链可能绕开逐段授权。受限包禁用直链或经过同等鉴权代理；每段绑定不可变版本和摘要，校验范围、总长、空块及最终精确长度与 SHA-256。|
|10|`plugin.proto:74,83,98,147`|should-fix|相同 sequence 不同清单、跨 hub 重用授权、授权开关缺省 false 有歧义。固定发布者命名空间、同序同摘要、许可适用域；未知安全语义拒绝运行。|
|11|`plugin.proto:65,171,173`|should-fix|arch 不区分 Linux GNU/musl，配置无版本。按目标三元组登记制品，配置由插件自带版本；生效权限取签名声明、hub 授予和本机允许的交集。|
|12|`diagnostics.proto:21`、`common.proto:44`|should-fix|要求未来且有限的 until，过期、撤销、重启均恢复；日志及 params 脱敏、限长、按文本展示。|
|13|`STABILITY.md:24,25,65`|nit|FILE 下删除字段再 reserved 仍可能失败；v1 原位 deprecated、停发不删除。服务名不是 Any 类型，登记表加方向、版本、所需权限及大小。|

## 验证结果

|编号|结论|证据|影响|
|---|---|---|---|
|A 复用 22020 与流|部分|`rust/app/src/control.rs:638,654`；`core/rpc/bidirect.rs:243`；`core/management/full/web_client.rs:158,250,272,463`；`etp/rpc_types/handler.rs:22,33`|hub 有注册表；客户端 backend、with_backend 是 crate 私有，未暴露同会话 client。原始调用是 Bytes → Bytes、方法号 u8，双向发起不等于双向流。未跑实网。|
|B 创建前注入|成立（源码）|`core/management/full/process_rpc.rs:40,266,308,452`；`core/config/toml.rs:178`；`core/instance/manager.rs:43`|普通启动先走 pre_run，setter 接受共享引用，可替换 `engine.rs:354` 的 DefaultHooks。另有直接启动路径；要求全覆盖时验证工厂包装及恢复路径，非热更新证明。|
|C STUN|部分|`core/instance/config.rs:366`、`core/config/toml.rs:177`|UDP v4/v6、TCP 列表可配；TCP 缺省继承 UDP，自定义时 TCP v6 可能清空，无独立自定义入口。按序失败回退未验证，追加列表不等于有序回退。|
|D prost|成立（消息）|下列实验 `1 passed`|Any、map、oneof、未知枚举实测；未生成 EasyTier 服务适配器。|
|E 双 workspace|部分|独立 `[workspace]` 的 native-check 用 path 引用另一 workspace 的 ming-proto 并运行 `runtime ok`|最小结构成立；未改真实两个 manifest，完整依赖图未验证。|
|F rutis|部分|`ming/ext/ming-native/Cargo.toml:22`、`.github/workflows/ming.yml:170`；下列实验|Linux x86_64 GNU 运行、musl check；Linux arm64、Windows、macOS 和真实 native 链接未验证。未通过全矩阵前保留小型 trait 注册表选项。|

实验目录 `/tmp/ming-audit.9c7g/spikes/`，不入库。ZIP 是平铺文件，按包名原样复制至 `proto/minghub/ming/{v1,stun/v1,plugin/v1,diagnostics/v1}`，保留上传的独立 buf.yaml。Buf 1.76.0：`buf lint && buf build --as-file-descriptor-set -o schema.bin` 成功（53006 字节）。`prost-build 0.14.6` 用 `file_descriptor_set_path`、`skip_protoc_run`、`enable_type_names`、`include_file`。`cargo test --offline -- --nocapture` 输出 `/minghub.ming.stun.v1.StunPolicy`，`Any::from_msg/to_msg` 往返成功；limits、KeepAlive 往返相等；枚举 99 在原字段保留，getter 返回 Unspecified。不要依赖 getter 做权限判断；未知 oneof 无已知分支时跳过并计数。Hello 传裸全名，Any 约定统一前缀并按登记表分发，不能把 URL 当下载地址。

`cargo run --offline --manifest-path native/Cargo.toml` 在 Tokio full 内启动并关闭 rutis 0.25.2 `Ctx::root()`；`cargo check --offline --manifest-path native/Cargo.toml --target x86_64-unknown-linux-musl` 成功。未验证插件卸载资源回收。

**调用预算**：`etp/rpc_types/controller.rs:96` 默认 5000 ms，`core/rpc/client.rs:352` 和 `core/rpc/dispatch.rs:28` 据控制器限时；`control.rs:638` 的 45 秒是接收超时，不是调用预算。wait 未设上限，建议初测 ≤3 秒或显式提高调用预算并留网络余量。`core/rpc/packet.rs:116,226` 按编码预算分片，最多 32768 片，不是 32 KiB。64 KiB、256 KiB 未见直接分片冲突，但未验证整链路吞吐、解压、队列与心跳竞争；大包压测通过前不要承诺默认值。

## 冻结前候选补丁（仅文本，未采纳）

```diff
@@ control.proto / HelloRequest
+  repeated string capabilities = 8;
@@ control.proto / HelloResponse
+  uint32 selected_capability_version = 10;
+  repeated string enabled_capabilities = 11;
@@ 新文件 delivery/v1/delivery.proto（包 minghub.ming.delivery.v1，导入 control.proto）
+service DeliveryService {
+  rpc Exchange(ExchangeRequest) returns (ExchangeResponse);
+}
+message ExchangeRequest {
+  uint64 accepted_through = 1;
+  uint64 first_sequence = 2;
+  repeated minghub.ming.v1.EventsRequest outbound = 3;
+}
+message ExchangeResponse {
+  uint64 accepted_through = 1;
+  uint64 first_sequence = 2;
+  repeated minghub.ming.v1.EventsResponse inbound = 3;
+}
```

前两处为追加字段，旧端忽略，缺省按旧规则，避免拿 Events 猜网络能力；代价是现在改一次内核。若完全不改，可加独立 capabilities 服务，多一次往返且版本串要保留更久。第三处新增模块不动已有 RPC 编号，服务全名经 accepted_types/enabled_types 取交集。每会话每方向序号从 1 连续递增，0 表示未收，累计确认只表示接收，缺口重传，限窗限时，空批可轮询。Events 和 Exchange 同会话二选一；重连不自动重放副作用。此方案不承诺离线可靠送达。若只做 STUN 声明式配置，可延期，但无流时不能宣称支持 WOL 或即时探测。

## 落地与迁移

1. **传输先行**（A）。优先向上游申请可选会话回调，暴露已连接的 RPC client 与关闭通知，不改标准 wire；仅客户端主动调用一元 RPC 不需要反向注册。固定私有 domain、服务和方法号清单，禁止重排，FILE 不能代替方法号测试。若不允许改嵌入层，另测同端口独立分流及重新认证，不假定现有端口支持；控制台 WS 只覆盖已登录设备。拿不到安全绑定则纯 TCP 维持 Legacy，不影响实例。
2. **身份与状态**（03）。标准安全心跳成功后才接受 Hello（私有首调用）。Unknown → Official 或 MingLegacy，成功 Hello 升 MingV1，后续心跳不降级。按连接代次绑定工作区、网络、设备集合和角色；多设备需按目标实例核权，无法确定则拒绝。GUI/CLI 各自协商、各自 ACK；按设备与实例选唯一执行租约，冲突不广播，旧代回包无效。重连清协商和事件队列。未经验证的客户端自报 ID 不授予权限。
3. **快照与存储**（06、07）。参照 `rust/app/src/store.rs:292,587` 加独立实体和迁移。按租户、设备、角色和协商能力生成完整可见快照；规范化有序条目与 map，保留签名字节及 STUN 顺序。事务保存内容摘要、非零随机 u64 修订号和快照，相同内容沿用，变更重取并查碰撞；恢复后强制首拉。比计数器多存摘要，但避免恢复后复用计数。不要直接哈希随机遍历的 map。有效空包撤销，网络故障不等于空包。重复 ID 拒包，未知条目单独 UNSUPPORTED。按会话代次、revision、entry_id 幂等更新 ACK；健康有值覆盖、缺省保留，未知上报计数，限制保存期。
4. **实例**（B、C）。`rust/app/src/cross_network.rs:117,123,152` 的 mhcx UUID 与 mh_cross_ 名称只作分类，按 hub 当前已授权的完整 UUID 对应，不按名称赋权。跨网实例默认不继承来源不明的网络策略，删除时清缓存。钩子只读本地策略缓存，不等待长轮询；晚到策略先 PENDING，安全重建或确认生效才 APPLIED，不能重建则明确原因。严格仅自建与标准启动不可阻塞发生冲突时，首次启动前无法保证的配置须明确拒绝而非承诺零外发。
5. **命令与宿主**（01、04、11）。入队与执行前核权、设截止时间，按会话和 request_id 缓存结果，同号异参拒绝；跨会话副作用需业务幂等键。限制探测目标为批准服务器。审计操作者、设备、授权结论、版本、耗时与结果，不存敏感载荷。桌面和 CLI 显式启用 plugin-host feature 加目标门控；移动端不链接宿主，不协商插件，仍支持策略、诊断、上报。
6. **签名与时钟**（09、10）。`plugin.proto:44` 的不同固定域 + NUL + 原始 bytes 可用，先限长验签后解析，禁止重编码验签。`rust/app/src/license.rs:11,167` 使用 vouchkit，`vouchkit-core-0.2.0/Cargo.toml:72` 依赖 ed25519-dalek；可复用 dalek 严格验证，不复用许可证格式或密钥用途。固定算法、按角色和 key_id 查本地信任库，独立密钥去重后按选定门槛验，拒未知必需角色。持久化最高序号和摘要；合法回退用更高序号重签旧制品，不降低水位。授权必须绑定本机和插件，必要时添加签名域内租户约束；起止时间必填且有序，可信墙钟加单调计时，到期即停、过半前续签。时钟回拨或无法确认有效期暂停受限插件和调试，标准网络照常。每段下载重验当前权限、策略、设备与制品，撤权中止。|
7. **工程与退出**。`crates/ming-proto/{buf.yaml,proto/,STABILITY.md,build.rs,src/lib.rs}` 单独 STANDARD/FILE，根 `buf.yaml:3` 和 `rust/app/build.rs:20` 保持上游 WIRE。build.rs 在 crate 目录调用 Buf 输出到 OUT_DIR，跟踪 proto/ 和配置；两个 workspace 以 path 引用。每个协议发布 tag 保存二进制 golden、原始签名向量、方法号和语义断言。CI 拉完整基线，在独立目录执行 `buf lint`、`buf build`、`buf breaking --against <上一协议发布tag检出的同目录>`；首次无基线要显式建档。覆盖新旧两端四组合、官方客户端、纯 TCP、无流、掉线、双进程、备份恢复与限流。`store.rs:142`、`cross_network.rs:44` 双读，客户端暂时保持原版本串；无共同版本、未实现、超时则本会话退回并停止重试。待等价能力齐全、支持窗口内旧 hub 退出、降级指标达标且可回滚后才停止写，最后移除旧解析。

## 里程碑与待决策

单人有效开发日粗估，非实测工期：A/B 实网与心跳隔离 3–6 天（拿不到回调则重新估算）；共享 crate、Hello、双写与 CI 3–5 天；#18 闭环含实际生效验证 5–9 天；投递、宿主、WOL 7–12 天；分发、授权、撤销和审计 10–18 天。#8 另估 5–10 天，USB 先做 5–10 天平台可行性研究，不含驱动和产品化。主要风险是上游接入、离线授权和跨平台验证，不是 Buf。

待人决定（`STABILITY.md:44,86`）：hub 签便于自建但需预置信任，许可证方签便于集中控制但依赖签发服务，双签增加轮换与可用性成本；长有效期利离线、短有效期利吊销；64 条、64 KiB、256 KiB 需按压测选择吞吐与延迟平衡；只做内置插件成本低，开放第三方需独立沙箱、能力模型、ABI 与发布者治理。以上均未定案。
