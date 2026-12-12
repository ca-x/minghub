<template>
  <div v-if="net">
    <div class="network-detail-layout">
      <main class="network-main">
        <div class="network-header">
          <n-space align="center" :wrap="false">
            <n-button quaternary circle @click="$router.push('/networks')">←</n-button>
            <div class="page-title">{{ net.name }}</div>
            <n-tag size="small" :bordered="false" type="success">运行中</n-tag>
          </n-space>
          <n-space class="network-actions" :wrap="true">
            <n-button type="primary" @click="showAttach = true">挂载设备</n-button>
            <n-button @click="showEdit = true">网络设置</n-button>
            <n-button @click="openSubnets">子网路由</n-button>
            <n-button @click="openConfig">网络配置</n-button>
            <n-button @click="showWireGuard = true">WireGuard 客户端</n-button>
            <n-button class="wide-action" quaternary @click="selectNetworkAction('services')">服务穿透</n-button>
            <n-button class="wide-action" quaternary @click="selectNetworkAction('access')">访问控制</n-button>
            <n-button class="wide-action" quaternary @click="selectNetworkAction('monitor')">监控视图</n-button>
            <n-button class="wide-action" type="error" quaternary @click="delNetwork">删除网络</n-button>
            <span class="compact-actions">
              <n-dropdown trigger="click" :options="networkActions" @select="selectNetworkAction">
                <n-button quaternary>更多 ···</n-button>
              </n-dropdown>
            </span>
          </n-space>
        </div>

        <n-tabs v-model:value="deviceTab" type="line" class="network-tabs">
          <n-tab-pane name="instances" tab="网络设备">
            <div class="device-toolbar">
              <span class="muted">{{ nodes.length }} 台设备</span>
              <n-space :size="4">
                <n-button size="small" :type="deviceView === 'table' ? 'primary' : 'default'" @click="deviceView = 'table'">表格</n-button>
                <n-button size="small" :type="deviceView === 'cards' ? 'primary' : 'default'" @click="deviceView = 'cards'">卡片</n-button>
              </n-space>
            </div>
            <n-card v-if="deviceView === 'table'" :bordered="false">
              <n-data-table :columns="columns" :data="nodes" :bordered="false" :row-props="rowProps" :row-class-name="rowClassName" />
            </n-card>
            <div v-else class="device-grid">
              <n-card v-for="node in nodes" :key="node.id" :bordered="false" class="device-card" @click="openNodeDetails(node)">
                <div class="device-card__title">{{ node.hostname }}</div>
                <div class="device-card__ip mono">{{ node.ipv4_addr }}</div>
                <div class="device-card__meta">{{ node.os_distribution || node.os }} · {{ node.version }}</div>
                <n-tag size="small" :bordered="false" :type="node.status === 'online' ? 'success' : 'default'">{{ node.status === 'online' ? '运行中' : '离线' }}</n-tag>
              </n-card>
            </div>
          </n-tab-pane>
          <n-tab-pane name="sessions" tab="终端状态">
            <div class="session-toolbar">
              <span class="muted">当前连接到配置服务器的终端</span>
              <n-button size="small" :loading="sessionsLoading" @click="loadSessions">刷新</n-button>
            </div>
            <n-alert v-if="sessionInfo && !sessionInfo.available" type="warning" :bordered="false" style="margin-bottom:12px">
              终端状态不可用：{{ sessionInfo.reason }}
            </n-alert>
            <n-card :bordered="false">
              <n-data-table v-if="!sessionInfo || sessionInfo.available" :columns="sessionColumns" :data="liveSessions" :bordered="false" size="small" />
            </n-card>
          </n-tab-pane>
        </n-tabs>
      </main>
      <aside class="network-summary">
        <h2>网络概况</h2>
        <div class="summary-item"><span>虚拟 IP</span><strong class="mono">{{ net.ipv4_cidr }}</strong></div>
        <div class="summary-item"><span>网络名称</span><strong class="mono">{{ net.network_name }}</strong></div>
        <div class="summary-item"><span>网络设备</span><strong>{{ nodes.length }}</strong></div>
      </aside>
    </div>

    <n-modal v-model:show="showRuntime" preset="card" closable :title="'运行状态 · ' + (runtimeTitle || '')" class="runtime-dialog" :style="{ width: 'min(1240px, calc(100vw - 48px))' }">
      <div class="runtime-modal">
      <n-tabs v-model:value="runtimeView" type="line" animated class="runtime-tabs">
        <n-tab-pane name="node" tab="Node">
          <div class="rt-desc">查看当前实例自身的运行时身份、监听器和网络环境。</div>
          <div class="rt-toolbar">
            <n-button size="small" quaternary :loading="runtimeLoading" @click="loadRuntime">刷新</n-button>
            <n-button size="small" quaternary @click="copyRuntime">复制原始数据</n-button>
          </div>
          <n-alert v-if="viewInfo('node') && !viewInfo('node').available" type="warning" :bordered="false">{{ viewInfo('node').reason }}</n-alert>
          <div v-else class="runtime-panel">
            <div class="runtime-summary">
              <div v-for="metric in nodeMetrics" :key="metric.label" class="runtime-pill">
                <span>{{ metric.label }}</span><strong>{{ metric.value }}</strong>
              </div>
            </div>
            <n-spin :show="runtimeLoading">
              <div v-if="nodeInfo.hostname || nodeInfo.ipv4 || nodeInfo.peer_id" class="runtime-facts">
                <div class="runtime-fact"><span>Hostname</span><strong>{{ nodeInfo.hostname || '-' }}</strong></div>
                <div class="runtime-fact"><span>Virtual IP</span><strong>{{ nodeInfo.ipv4 || '-' }}</strong></div>
                <div class="runtime-fact"><span>Peer ID</span><strong>{{ nodeInfo.peer_id || '-' }}</strong></div>
                <div class="runtime-fact"><span>Version</span><strong>{{ nodeInfo.version || '-' }}</strong></div>
                <div class="runtime-fact"><span>Listeners</span><strong class="mono">{{ nodeInfo.listeners.join(', ') || '-' }}</strong></div>
                <div class="runtime-fact"><span>STUN / NAT</span><strong>{{ nodeInfo.stun || '-' }}</strong></div>
                <div class="runtime-fact"><span>公网地址</span><strong class="mono">{{ nodeInfo.public_ips.join(', ') || '-' }}</strong></div>
              </div>
              <n-empty v-else description="暂时没有 node 运行态数据" />
            </n-spin>
          </div>
        </n-tab-pane>

        <n-tab-pane name="peer" tab="Peer">
          <div class="rt-desc">查看当前实例已经建立的对等连接、链路质量和承载协议。</div>
          <div class="rt-toolbar">
            <n-button size="small" quaternary :loading="runtimeLoading" @click="loadRuntime">刷新</n-button>
            <n-button size="small" quaternary @click="copyRuntime">复制原始数据</n-button>
          </div>
          <n-alert v-if="viewInfo('peer') && !viewInfo('peer').available" type="warning" :bordered="false">{{ viewInfo('peer').reason }}</n-alert>
          <template v-else>
            <n-space :size="24" class="rt-metrics">
              <div class="rt-stat"><div class="rt-stat-label">已连接对端</div><div class="rt-stat-value">{{ peers.length }}</div></div>
              <div class="rt-stat"><div class="rt-stat-label">P2P 路径</div><div class="rt-stat-value">{{ peers.filter(p => p.path === 'P2P').length }}</div></div>
              <div class="rt-stat"><div class="rt-stat-label">中继路径</div><div class="rt-stat-value">{{ peers.filter(p => p.path === '中继').length }}</div></div>
            </n-space>
            <n-data-table :columns="peerColumns" :data="peers" :bordered="false" size="small" :row-key="r => r.key" />
          </template>
        </n-tab-pane>

        <n-tab-pane name="route" tab="Route">
          <div class="rt-desc">查看当前实例实际生效的路由结果、下一跳和低延迟路径选择。</div>
          <div class="rt-toolbar">
            <n-button size="small" quaternary :loading="runtimeLoading" @click="loadRuntime">刷新</n-button>
            <n-button size="small" quaternary @click="copyRuntime">复制原始数据</n-button>
          </div>
          <n-alert v-if="viewInfo('route') && !viewInfo('route').available" type="warning" :bordered="false">{{ viewInfo('route').reason }}</n-alert>
          <template v-else>
            <n-space :size="24" class="rt-metrics">
              <div class="rt-stat"><div class="rt-stat-label">可达目标</div><div class="rt-stat-value">{{ routes.length }}</div></div>
              <div class="rt-stat"><div class="rt-stat-label">直连路径</div><div class="rt-stat-value">{{ routes.filter(r => r.direct).length }}</div></div>
              <div class="rt-stat"><div class="rt-stat-label">低延迟改道</div><div class="rt-stat-value">{{ routes.filter(r => r.latencyRerouted).length }}</div></div>
            </n-space>
            <n-data-table :columns="routeColumns" :data="routes" :bordered="false" size="small" :row-key="r => r.key" />
          </template>
        </n-tab-pane>

        <n-tab-pane name="proxy" tab="Proxy">
          <div class="rt-desc">查看当前实例上的代理连接状态。这里展示的是会话，而不是代理网段配置。</div>
          <div class="rt-toolbar">
            <n-button size="small" quaternary :loading="runtimeLoading" @click="loadRuntime">刷新</n-button>
            <n-button size="small" quaternary @click="copyRuntime">复制原始数据</n-button>
          </div>
          <n-alert v-if="viewInfo('proxy') && !viewInfo('proxy').available" type="warning" :bordered="false">{{ viewInfo('proxy').reason }}</n-alert>
          <template v-else>
            <n-space :size="24" class="rt-metrics">
              <div class="rt-stat"><div class="rt-stat-label">会话数</div><div class="rt-stat-value">{{ proxies.length }}</div></div>
              <div class="rt-stat"><div class="rt-stat-label">已建立</div><div class="rt-stat-value">{{ proxies.filter(p => p.established).length }}</div></div>
              <div class="rt-stat"><div class="rt-stat-label">端口转发</div><div class="rt-stat-value">{{ portForwards.length }}</div></div>
              <div class="rt-stat"><div class="rt-stat-label">数据来源</div><div class="rt-stat-value rt-sm">{{ rawOf('proxy').source === 'acl_conn_track' ? 'ACL 连接跟踪' : '代理会话' }}</div></div>
            </n-space>
            <n-data-table :columns="proxyColumns" :data="proxies" :bordered="false" size="small" :row-key="r => r.key" />
            <template v-if="portForwards.length">
              <div class="rt-desc" style="margin-top:12px">已配置端口转发</div>
              <n-data-table :columns="portForwardColumns" :data="portForwards" :bordered="false" size="small" :row-key="r => r.key" />
            </template>
          </template>
        </n-tab-pane>

        <n-tab-pane name="acl" tab="ACL">
          <div class="rt-desc">查看控制台已发布的访问控制规则、当前实例所属分组，以及运行中的命中情况。</div>
          <div class="rt-toolbar">
            <n-button size="small" quaternary :loading="runtimeLoading" @click="loadRuntime">刷新</n-button>
            <n-button size="small" quaternary @click="copyRuntime">复制原始数据</n-button>
          </div>
          <n-alert v-if="viewInfo('acl') && !viewInfo('acl').available" type="warning" :bordered="false">{{ viewInfo('acl').reason }}</n-alert>
          <template v-else>
            <n-space :size="24" class="rt-metrics">
              <div class="rt-stat"><div class="rt-stat-label">成员分组</div><div class="rt-stat-value rt-sm">{{ aclGroup || '未分组' }}</div></div>
              <div class="rt-stat"><div class="rt-stat-label">已配置规则</div><div class="rt-stat-value">{{ runtimeAcls.length }}</div></div>
            </n-space>
            <n-data-table :columns="aclRuntimeColumns" :data="runtimeAcls" :bordered="false" size="small" :row-key="r => r.key" />
          </template>
        </n-tab-pane>
      </n-tabs>
      </div>
    </n-modal>

    <n-drawer v-model:show="showNodeDetails" :width="isMobile ? '100%' : 680" placement="right">
      <n-drawer-content v-if="selectedNode" :title="selectedNode.display_name || selectedNode.hostname" closable>
        <div class="node-detail-status">
          <n-tag size="small" :bordered="false" :type="selectedNode.status === 'online' ? 'success' : 'default'">
            {{ selectedNode.status === 'online' ? '运行中' : '离线' }}
          </n-tag>
          <span class="muted">{{ selectedNode.os_distribution || selectedNode.os }} · {{ selectedNode.version || '—' }}</span>
        </div>

        <section class="node-drawer-section">
          <div class="node-drawer-heading">实例上下文</div>
          <div class="node-drawer-facts">
            <div><span>机器 ID</span><strong class="mono">{{ selectedNode.machine_id || '—' }}</strong></div>
            <div><span>EasyTier</span><strong>{{ selectedNode.version || '—' }}</strong></div>
            <div><span>虚拟 IP</span><strong class="mono">{{ selectedNode.ipv4_addr || '—' }}</strong></div>
          </div>
        </section>

        <section v-if="selectedNode.node_operation" class="node-drawer-section node-operation">
          <div class="node-drawer-heading">
            <strong>当前操作</strong>
            <n-tag size="small" :bordered="false" :type="operationStatusType(selectedNode.node_operation.status)">
              {{ operationStatusLabel(selectedNode.node_operation.status) }}
            </n-tag>
          </div>
          <div class="node-drawer-facts">
            <div><span>阶段</span><strong>{{ operationPhaseLabel(selectedNode.node_operation.phase) }}</strong></div>
            <div v-if="selectedNode.node_operation.wait_reason"><span>等待原因</span><strong>{{ operationWaitLabel(selectedNode.node_operation.wait_reason) }}</strong></div>
            <div><span>下次重试</span><strong>{{ formatOperationTime(selectedNode.node_operation.next_attempt_at) }}</strong></div>
          </div>
          <n-alert v-if="selectedNode.node_operation.last_error" type="error" :bordered="false" style="margin-top:12px">
            {{ selectedNode.node_operation.last_error }}
          </n-alert>
          <div class="node-operation-actions">
            <span class="muted">操作会在设备重新连接后继续处理。</span>
            <n-button v-if="selectedNode.node_operation.status === 'waiting' || selectedNode.node_operation.status === 'retrying'" size="small" :loading="retryingNodeOperation" @click="retryNodeOperation">重试</n-button>
          </div>
        </section>

        <section class="node-drawer-section node-relay-control">
          <div><strong>设备中继</strong><div class="muted">允许此设备为同一网络中的其他设备转发流量。平台中继仍会在不可用时自动接管。</div></div>
          <n-switch :value="nodePeerRelay" :loading="savingNodeRelay" :disabled="!nodeConfigLoaded" @update:value="saveNodePeerRelay" />
        </section>

        <section class="node-drawer-section">
          <div class="node-drawer-heading">已分配子网路由</div>
          <div class="muted" style="margin-bottom:10px">此实例当前向网络其他节点通告的代理网络。</div>
          <div v-if="nodeConfigData?.assigned_subnet_routes?.length" class="node-route-list">
            <div v-for="route in nodeConfigData.assigned_subnet_routes" :key="route.id" class="mono">{{ route.cidr }}</div>
          </div>
          <div v-else class="muted">未分配子网路由</div>
        </section>

        <section class="node-drawer-section">
          <div class="node-drawer-section-title"><strong>手动路由下发</strong><n-switch v-model:value="nodeConfigDraft.manual_routes_enabled" size="small" @update:value="markNodeConfigDirty" /></div>
          <div class="muted" style="margin-bottom:10px">所选路由将由控制台直接下发到此实例。</div>
          <n-select v-model:value="nodeConfigDraft.manual_route_ids" multiple :disabled="!nodeConfigDraft.manual_routes_enabled" :options="manualRouteOptions" placeholder="选择要下发的子网路由" @update:value="markNodeConfigDirty" />
          <div v-if="nodeConfigData?.manual_subnet_routes?.length" class="node-route-list" style="margin-top:10px">
            <div v-for="route in nodeConfigData.manual_subnet_routes" :key="route.id" class="mono">{{ route.cidr }}</div>
          </div>
        </section>

        <n-spin :show="nodeConfigLoading">
          <n-alert v-if="nodeConfigError" type="error" :bordered="false">{{ nodeConfigError }}</n-alert>
          <template v-if="nodeConfigLoaded">
            <section class="node-drawer-section">
              <div class="node-drawer-section-title"><strong>配置</strong><n-tag size="small" :bordered="false">{{ nodeConfigScope === 'customized' ? '单机覆盖' : '继承网络默认值' }}</n-tag></div>
              <div class="node-config-grid">
                <label>IPv4 地址<n-input v-model:value="nodeConfigDraft.ipv4" size="small" placeholder="自动分配" @update:value="markNodeConfigDirty" /></label>
                <label>Hostname<n-input v-model:value="nodeConfigDraft.hostname" size="small" placeholder="继承当前主机名" maxlength="32" @update:value="markNodeConfigDirty" /></label>
                <label>P2P 策略<n-select v-model:value="nodeConfigDraft.p2p_mode" size="small" :options="p2pNodeOptions" @update:value="markNodeConfigDirty" /></label>
                <label>监听协议<n-select v-model:value="nodeConfigDraft.listener_protocols" size="small" multiple :options="protoOptions" @update:value="markNodeConfigDirty" /></label>
              </div>
              <div class="node-listener-settings">
                <div><strong>高级监听设置</strong><div class="muted">设置监听端口及 NAT 公网映射。</div></div>
                <n-button size="small" @click="openListenerSettings">配置监听器</n-button>
              </div>
              <div class="node-config-toggles">
                <label v-for="field in nodeConfigToggles" :key="field.key"><span>{{ field.label }}</span><n-switch v-model:value="nodeConfigDraft[field.key]" size="small" @update:value="markNodeConfigDirty" /></label>
              </div>
              <div v-if="nodeConfigDraft.socks5_enabled" class="node-config-grid node-socks5-port">
                <label>SOCKS5 端口<n-input-number v-model:value="nodeConfigDraft.socks5_port" :min="1" :max="65535" size="small" @update:value="markNodeConfigDirty" /></label>
                <span class="muted">监听设备的 IPv4 网络接口；请通过设备防火墙限制访问。</span>
              </div>
              <n-space justify="space-between" style="margin-top:12px">
                <n-button size="small" quaternary :disabled="!nodeConfigScope || nodeConfigScope !== 'customized' || savingNodeConfig" @click="resetNodeConfig">重置为继承</n-button>
                <n-button size="small" type="primary" :loading="savingNodeConfig" :disabled="!nodeConfigDirty" @click="saveNodeConfig">保存并应用</n-button>
              </n-space>
              <div v-if="nodeConfigApplyStatus" class="muted" style="margin-top:8px">{{ nodeConfigApplyStatus === 'pending' ? '配置已保存，将在设备重新连接时应用。' : '配置已应用到设备。' }}</div>
            </section>
          </template>
        </n-spin>

        <section class="node-drawer-section">
          <div class="node-drawer-section-title"><strong>流量历史</strong><n-select v-model:value="nodeTrafficRange" size="small" :options="nodeTrafficRangeOptions" style="width:132px" /></div>
          <div class="node-drawer-facts">
            <div><span>实例流量</span><strong>{{ fmtBytes(selectedNode.usage_24h_bytes) }}</strong></div>
            <div><span>中继转发流量</span><strong>{{ fmtBytes(selectedNode.relay_usage_24h_bytes) }}</strong></div>
          </div>
          <n-spin :show="nodeTrafficLoading">
            <div v-if="nodeTrafficPoints.length" ref="nodeTrafficChartEl" class="node-traffic-chart" />
            <n-empty v-else-if="!nodeTrafficLoading" description="当前时间范围暂无流量采样" size="small" style="margin-top:12px" />
          </n-spin>
        </section>

        <template #footer>
          <n-space justify="space-between">
            <n-button type="error" quaternary @click="removeNode(selectedNode)">从网络移除</n-button>
            <n-button type="primary" @click="openRuntime(selectedNode)">运行状态</n-button>
          </n-space>
        </template>
      </n-drawer-content>
    </n-drawer>

    <n-modal v-model:show="showRenameNode" preset="card" title="修改设备名称" style="width: min(480px, calc(100vw - 24px))">
      <n-form label-placement="top">
        <n-form-item label="设备名称">
          <n-input v-model:value="renameNodeValue" maxlength="32" placeholder="最多 32 个字符" />
        </n-form-item>
      </n-form>
      <template #footer>
        <n-space justify="end">
          <n-button @click="showRenameNode = false">取消</n-button>
          <n-button type="primary" :loading="savingNodeName" :disabled="!renameNodeValue.trim()" @click="saveNodeName">保存</n-button>
        </n-space>
      </template>
    </n-modal>

    <n-modal v-model:show="showListenerSettings" preset="card" title="高级监听设置" style="width: min(720px, calc(100vw - 24px))">
      <n-alert type="info" :bordered="false" style="margin-bottom:14px">
        公网映射需要固定本地监听端口。公网地址与端口需一起填写；未使用端口映射时留空。
      </n-alert>
      <div class="listener-settings-list">
        <div v-for="protocol in nodeConfigDraft.listener_protocols || []" :key="protocol" class="listener-settings-row">
          <strong>{{ protocol.toUpperCase() }}</strong>
          <label>本地监听端口<n-input-number v-model:value="nodeConfigDraft.listener_settings[protocol].port" :min="1" :max="65535" :precision="0" size="small" @update:value="markNodeConfigDirty" /></label>
          <label>公网映射地址<n-input v-model:value="nodeConfigDraft.listener_settings[protocol].mapped_address" :placeholder="`${protocol}://公网地址:端口`" size="small" @update:value="markNodeConfigDirty" /></label>
        </div>
        <n-empty v-if="!(nodeConfigDraft.listener_protocols || []).length" description="先选择至少一个监听协议" size="small" />
      </div>
      <template #footer>
        <n-space justify="end"><n-button @click="showListenerSettings = false">关闭</n-button><n-button type="primary" @click="saveNodeConfig">保存并应用</n-button></n-space>
      </template>
    </n-modal>

    <n-modal v-model:show="showWireGuard" preset="card" title="WireGuard 客户端" class="wireguard-dialog">
      <div class="wg-toolbar">
        <span class="muted">为手机和电脑生成只读的网络接入配置。</span>
        <n-button type="primary" @click="showWireGuardCreate = true">添加客户端</n-button>
      </div>
      <n-alert v-if="!wireGuardInfo.endpoint_configured" type="warning" :bordered="false" style="margin-bottom:12px">
        尚未配置公网 WireGuard 地址。授权可先创建，填写服务端入口后才能下载配置。
      </n-alert>
      <n-data-table :columns="wireGuardColumns" :data="wireGuardItems" :bordered="false" :loading="wireGuardLoading" />
      <template #footer><n-space justify="end"><n-button @click="showWireGuard = false">关闭</n-button></n-space></template>
    </n-modal>

    <n-modal v-model:show="showWireGuardCreate" preset="card" title="添加 WireGuard 客户端" style="width: min(520px, calc(100vw - 24px))">
      <n-form label-placement="top">
        <n-form-item label="客户端名称"><n-input v-model:value="wireGuardForm.name" placeholder="例如 三星手机" /></n-form-item>
        <n-form-item label="标签"><n-input v-model:value="wireGuardForm.tags" placeholder="可选，逗号分隔" /></n-form-item>
      </n-form>
      <template #footer>
        <n-space justify="end">
          <n-button @click="showWireGuardCreate = false">取消</n-button>
          <n-button type="primary" :loading="wireGuardSaving" :disabled="!wireGuardForm.name.trim()" @click="createWireGuardClient">创建授权</n-button>
        </n-space>
      </template>
    </n-modal>

    <n-modal v-model:show="showWireGuardEdit" preset="card" title="编辑 WireGuard 客户端" style="width: min(520px, calc(100vw - 24px))">
      <n-form label-placement="top">
        <n-form-item label="客户端名称"><n-input v-model:value="wireGuardEditForm.name" /></n-form-item>
        <n-form-item label="标签"><n-input v-model:value="wireGuardEditForm.tags" placeholder="逗号分隔" /></n-form-item>
      </n-form>
      <template #footer>
        <n-space justify="end">
          <n-button @click="showWireGuardEdit = false">取消</n-button>
          <n-button type="primary" :loading="wireGuardSaving" @click="saveWireGuardClient">保存</n-button>
        </n-space>
      </template>
    </n-modal>

    <n-modal v-model:show="showWireGuardConfig" preset="card" :title="wireGuardConfig?.filename || 'WireGuard 配置'" style="width: min(720px, calc(100vw - 24px))">
      <div class="wg-config-actions">
        <n-button type="primary" @click="downloadWireGuardConfig">下载 .conf</n-button>
        <n-button @click="copyWireGuardConfig">复制配置</n-button>
      </div>
      <pre class="wg-config mono">{{ wireGuardConfig?.content }}</pre>
      <template #footer><n-space justify="end"><n-button @click="showWireGuardConfig = false">关闭</n-button></n-space></template>
    </n-modal>

    <n-modal v-model:show="showSubnets" preset="card" title="子网路由" style="width: 720px">
      <n-alert type="info" :bordered="false" style="margin-bottom: 12px">
        把节点背后的局域网网段发布到 overlay。网段不能与虚拟 IP 段重叠。
      </n-alert>
      <n-space vertical>
        <n-space v-for="(r, i) in subnetRows" :key="i" align="center">
          <n-input v-model:value="r.cidr" placeholder="192.168.10.0/24" style="width: 200px" />
          <n-select v-model:value="r.via_node_id" :options="nodeOptions" placeholder="经由节点" clearable style="width: 190px" />
          <n-input v-model:value="r.description" placeholder="备注" style="width: 160px" />
          <n-button size="small" type="error" quaternary @click="subnetRows.splice(i, 1)">删除</n-button>
        </n-space>
        <n-button dashed @click="subnetRows.push({ cidr: '', via_node_id: null, description: '' })">添加网段</n-button>
      </n-space>
      <template #footer>
        <n-space justify="end">
          <n-button @click="showSubnets = false">取消</n-button>
          <n-button type="primary" @click="saveSubnets">保存</n-button>
        </n-space>
      </template>
    </n-modal>

    <n-modal v-model:show="showAttach" preset="card" title="挂载设备到网络" style="width: 460px">
      <n-select v-model:value="attachDevice" :options="deviceOptions" placeholder="选择设备" filterable />
      <template #footer>
        <n-space justify="end">
          <n-button @click="showAttach = false">取消</n-button>
          <n-button type="primary" :disabled="!attachDevice" @click="attach">挂载</n-button>
        </n-space>
      </template>
    </n-modal>

    <n-modal v-model:show="showEdit" preset="card" title="网络设置" style="width: 480px">
      <n-form>
        <n-form-item label="名称"><n-input v-model:value="editForm.name" /></n-form-item>
        <n-form-item label="虚拟 IP 段"><n-input v-model:value="editForm.ipv4_cidr" /></n-form-item>
        <n-form-item label="中继地址（每行一个）"><n-input v-model:value="editForm.relay_text" type="textarea" :rows="2" /></n-form-item>
      </n-form>
      <template #footer>
        <n-space justify="end">
          <n-button @click="openACL">编辑 ACL 规则</n-button>
          <n-button @click="showEdit = false">取消</n-button>
          <n-button type="primary" @click="saveNetwork">保存</n-button>
        </n-space>
      </template>
    </n-modal>

    <n-modal v-model:show="showConfig" preset="card" title="网络配置" style="width: 720px">
      <n-alert type="info" :bordered="false" style="margin-bottom: 12px">
        这些参数随配置下发到客户端，影响 overlay 的连接与转发行为。
      </n-alert>
      <n-form label-placement="left" label-width="160">
        <n-form-item label="允许中继"><n-switch v-model:value="cfg.allow_relay" /></n-form-item>
        <n-form-item label="P2P 模式">
          <n-select v-model:value="cfg.p2p_mode" :options="p2pOptions" style="width: 200px" />
        </n-form-item>
        <n-form-item label="无 TUN 模式"><n-switch v-model:value="cfg.no_tun" /></n-form-item>
        <n-form-item label="UDP 打洞"><n-switch v-model:value="cfg.hole_punch_udp_enabled" /></n-form-item>
        <n-form-item label="TCP 打洞"><n-switch v-model:value="cfg.hole_punch_tcp_enabled" /></n-form-item>
        <n-form-item label="关闭对称 NAT 打洞"><n-switch v-model:value="cfg.disable_sym_hole_punching" /></n-form-item>
        <n-form-item label="按需 P2P"><n-switch v-model:value="cfg.lazy_p2p" /></n-form-item>
        <n-form-item label="要求 P2P"><n-switch v-model:value="cfg.need_p2p" /></n-form-item>
        <n-form-item label="低延迟优先"><n-switch v-model:value="cfg.latency_first" /></n-form-item>
        <n-form-item label="使用系统转发"><n-switch v-model:value="cfg.proxy_forward_by_system" /></n-form-item>
        <n-form-item label="Magic DNS"><n-switch v-model:value="cfg.magic_dns_enabled" /></n-form-item>
        <n-form-item label="KCP 代理转发"><n-switch v-model:value="cfg.kcp_proxy_enabled" /></n-form-item>
        <n-form-item label="KCP 入站监听"><n-switch v-model:value="cfg.kcp_input_enabled" /></n-form-item>
        <n-form-item label="QUIC 代理转发"><n-switch v-model:value="cfg.quic_proxy_enabled" /></n-form-item>
        <n-form-item label="QUIC 入站监听"><n-switch v-model:value="cfg.quic_input_enabled" /></n-form-item>
        <n-form-item label="用户态协议栈"><n-switch v-model:value="cfg.userspace_stack" /></n-form-item>
        <n-form-item label="监听协议">
          <n-select v-model:value="cfg.listener_protocols" multiple :options="protoOptions" style="width: 100%" />
        </n-form-item>
        <n-form-item label="中继协议">
          <n-select
            :value="cfg.relay_protocol"
            :options="relayProtoOptions"
            style="width: 100%"
            @update:value="onRelayProtocolSelect"
          />
          <template #feedback>同一网络的中继节点一次只启用一种监听协议。</template>
        </n-form-item>
        <n-form-item v-if="preflight" label="协议校验" :show-feedback="false">
          <div style="width: 100%">
            <n-alert :type="preflightAlertType" :bordered="false" style="margin-bottom: 8px">
              {{ preflightSummary }}
            </n-alert>
            <div v-for="(c, i) in preflight.checks" :key="i" class="pf-check">
              <n-tag size="small" :bordered="false" :type="preflightTagType(c.level)">{{ preflightTagLabel(c.level) }}</n-tag>
              <span class="pf-main">
                <span v-if="c.relay && c.relay !== '-'" class="pf-relay">{{ c.relay }}</span>
                <span class="pf-msg">{{ c.message }}</span>
              </span>
              <span v-if="c.hint" class="pf-hint">{{ c.hint }}</span>
            </div>
            <div v-if="preflightLoading" class="pf-hint" style="margin-top:6px">校验中…</div>
          </div>
        </n-form-item>
        <n-form-item label="连接有效期（秒）">
          <n-input-number v-model:value="cfg.ttl_seconds" :min="0" style="width: 200px" />
        </n-form-item>
      </n-form>
      <template #footer>
        <n-space justify="end">
          <n-button :loading="applyingConfig" @click="applyConfig">应用到在线节点</n-button>
          <n-button @click="showConfig = false">取消</n-button>
          <n-button type="primary" @click="saveConfig">保存</n-button>
        </n-space>
      </template>
    </n-modal>

    <n-modal v-model:show="showACL" preset="card" title="访问控制 (ACL)" style="width: 900px">
      <n-alert type="info" :bordered="false" style="margin-bottom: 12px">
        规则按声明顺序匹配，命中即生效。草稿保存后需发布才会下发到节点。
      </n-alert>
      <n-space align="center" style="margin-bottom: 8px">
        <n-tag size="small" :bordered="false">草稿 v{{ acl.draft_revision }}</n-tag>
        <n-tag size="small" :bordered="false" :type="acl.published_revision ? 'success' : 'default'">已发布 v{{ acl.published_revision }}</n-tag>
        <n-tag v-if="acl.has_unpublished_changes" size="small" type="warning" :bordered="false">有未发布改动</n-tag>
        <n-button size="small" @click="addRule">添加规则</n-button>
        <n-button size="small" type="primary" @click="publishACL">发布</n-button>
      </n-space>
      <n-data-table :columns="aclColumns" :data="aclRows" :bordered="false" size="small" />
      <template #footer>
        <n-space justify="end">
          <n-button @click="showACL = false">关闭</n-button>
          <n-button type="primary" @click="saveACLDraft">保存草稿</n-button>
        </n-space>
      </template>
    </n-modal>
  </div>
</template>

<script setup>
import { computed, h, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { NButton, NTag, NSpace, NInput, NSelect, NSwitch, NText, NDrawer, NDrawerContent, useMessage, useDialog } from 'naive-ui'
import * as echarts from 'echarts'
import { api } from '../api/client'
import { session } from '../stores/session'

const route = useRoute()
const router = useRouter()
const message = useMessage()
const dialog = useDialog()
const networkActions = [
  { key: 'services', label: '服务穿透' },
  { key: 'access', label: '访问控制' },
  { key: 'monitor', label: '监控视图' },
  { key: 'delete', label: '删除网络' },
]
const deviceTab = ref('instances')
const deviceView = ref('table')
const showWireGuard = ref(false)
const showWireGuardCreate = ref(false)
const showWireGuardEdit = ref(false)
const showWireGuardConfig = ref(false)
const wireGuardLoading = ref(false)
const wireGuardSaving = ref(false)
const wireGuardItems = ref([])
const wireGuardInfo = ref({})
const wireGuardConfig = ref(null)
const wireGuardForm = reactive({ name: '', tags: '' })
const wireGuardEditForm = reactive({ id: '', name: '', tags: '' })
const net = ref(null)
const nodes = ref([])
const devices = ref([])
const showAttach = ref(false)
const showEdit = ref(false)
const attachDevice = ref(null)
const sessionInfo = ref(null)
const liveSessions = ref([])
const sessionsLoading = ref(false)
const showRuntime = ref(false)
const runtimeView = ref('peer')
const runtimeData = ref(null)
const runtimeTitle = ref('')
const runtimeTarget = ref(null)
const showNodeDetails = ref(false)
const selectedNode = ref(null)
const showRenameNode = ref(false)
const renameNodeValue = ref('')
const savingNodeName = ref(false)
const showListenerSettings = ref(false)
const nodeConfigLoading = ref(false)
const nodeConfigLoaded = ref(false)
const nodeConfigError = ref('')
const nodeConfigData = ref(null)
const nodeConfigDraft = reactive({})
const nodeConfigDirty = ref(false)
const nodeConfigScope = computed(() => nodeConfigData.value?.config_scope || '')
const nodeConfigApplyStatus = computed(() => nodeConfigData.value?.apply_status || '')
const manualRouteOptions = computed(() => (nodeConfigData.value?.available_subnet_routes || []).map((route) => ({ label: route.cidr, value: route.id })))
const nodeTrafficRange = ref('24h')
const nodeTrafficRangeOptions = [
  { label: '最近 1 小时', value: '1h' },
  { label: '最近 24 小时', value: '24h' },
  { label: '最近 7 天', value: '7d' },
  { label: '最近 30 天', value: '30d' },
]
const nodeTrafficPoints = ref([])
const nodeTrafficLoading = ref(false)
const nodeTrafficChartEl = ref(null)
const nodePeerRelay = ref(false)
const savingNodeRelay = ref(false)
const savingNodeConfig = ref(false)
const retryingNodeOperation = ref(false)
let nodeTrafficChart = null
let nodeTrafficResizeObserver = null
let nodeOperationRefreshTimer = null
const p2pNodeOptions = [
  { label: '自动连接', value: 'auto' },
  { label: '优先直连', value: 'p2p_only' },
  { label: '优先中继', value: 'relay_preferred' },
]
const nodeConfigToggles = [
  { key: 'kcp_proxy_enabled', label: 'KCP 代理' },
  { key: 'kcp_input_enabled', label: '允许 KCP 入站' },
  { key: 'quic_proxy_enabled', label: 'QUIC 代理' },
  { key: 'quic_input_enabled', label: '允许 QUIC 入站' },
  { key: 'hole_punch_udp_enabled', label: 'UDP 打洞' },
  { key: 'hole_punch_tcp_enabled', label: 'TCP 打洞' },
  { key: 'disable_sym_hole_punching', label: '禁用对称 NAT 打洞' },
  { key: 'lazy_p2p', label: '延迟 P2P' },
  { key: 'need_p2p', label: '需要 P2P' },
  { key: 'latency_first', label: '延迟优先' },
  { key: 'no_tun', label: 'No-TUN' },
  { key: 'proxy_forward_by_system', label: '系统转发' },
  { key: 'magic_dns_enabled', label: 'Magic DNS' },
  { key: 'userspace_stack', label: '用户态协议栈' },
  { key: 'socks5_enabled', label: '启用 SOCKS5' },
]
const isMobile = ref(window.matchMedia('(max-width: 720px)').matches)
const showSubnets = ref(false)
const subnetRows = ref([])
const showConfig = ref(false)
const showACL = ref(false)
const applyingConfig = ref(false)
const preflight = ref(null)
const preflightLoading = ref(false)
const preflightSummary = computed(() => {
  const p = preflight.value
  if (!p) return ''
  const proto = (p.protocol || '').toUpperCase()
  if (p.ok && !p.warnings) return `${proto} 协议校验通过，中继监听与可达性均正常。`
  if (p.ok) return `${proto} 协议可用，但有 ${p.warnings} 条提醒。`
  return `${proto} 协议有 ${p.errors} 个阻塞问题，保存后将无法正常转发。`
})
const preflightAlertType = computed(() => {
  const p = preflight.value
  if (!p) return 'info'
  if (!p.ok) return 'error'
  return p.warnings ? 'warning' : 'success'
})
const cfg = reactive({})
const acl = reactive({ draft_revision: 0, published_revision: 0, has_unpublished_changes: false })
const aclRows = ref([])
const p2pOptions = [
  { label: '自动', value: 'auto' },
  { label: '优先 P2P', value: 'p2p' },
  { label: '仅中继', value: 'relay' },
]
const protoOptions = ['tcp', 'udp', 'ws', 'wss', 'quic', 'wg', 'faketcp'].map((v) => ({ label: v, value: v }))
const relayProtoOptions = [
  { label: 'UDP（默认，开销最低）', value: 'udp' },
  { label: 'TCP', value: 'tcp' },
  { label: 'WSS（需先配 TLS 反代，比 UDP/TCP 慢）', value: 'wss' },
  { label: 'QUIC', value: 'quic' },
]
const aclColumns = [
  { title: '动作', key: 'action', width: 110, render: (r) => h(NSelect, {
    value: r.action, size: 'small', style: 'width:100%',
    options: [{ label: '允许', value: 'allow' }, { label: '拒绝', value: 'deny' }],
    'onUpdate:value': (v) => { r.action = v },
  }) },
  { title: '方向', key: 'direction', width: 110, render: (r) => h(NSelect, {
    value: r.direction, size: 'small', style: 'width:100%',
    options: [{ label: '入站', value: 'inbound' }, { label: '出站', value: 'outbound' }, { label: '转发', value: 'forward' }],
    'onUpdate:value': (v) => { r.direction = v },
  }) },
  { title: '协议', key: 'protocol', width: 110, render: (r) => h(NSelect, {
    value: r.protocol, size: 'small', style: 'width:100%',
    options: ['any', 'tcp', 'udp', 'icmp'].map((v) => ({ label: v, value: v })),
    'onUpdate:value': (v) => { r.protocol = v },
  }) },
  { title: '来源', key: 'source_cidr', render: (r) => h(NInput, { value: r.source_cidr, size: 'small', placeholder: '10.20.0.0/24 或 *', 'onUpdate:value': (v) => { r.source_cidr = v } }) },
  { title: '目标', key: 'destination_cidr', render: (r) => h(NInput, { value: r.destination_cidr, size: 'small', placeholder: '10.20.0.1/32 或 *', 'onUpdate:value': (v) => { r.destination_cidr = v } }) },
  { title: '端口', key: 'ports', width: 120, render: (r) => h(NInput, { value: r.ports, size: 'small', placeholder: '22,80-90', 'onUpdate:value': (v) => { r.ports = v } }) },
  { title: '备注', key: 'description', render: (r) => h(NInput, { value: r.description, size: 'small', 'onUpdate:value': (v) => { r.description = v } }) },
  { title: '优先级', key: 'priority', width: 90, render: (r) => h(NInput, { value: String(r.priority ?? 0), size: 'small', 'onUpdate:value': (v) => { r.priority = Number(v) || 0 } }) },
  { title: '', key: 'ops', width: 60, render: (row) => h(NButton, { size: 'tiny', type: 'error', quaternary: true, onClick: () => { const i = aclRows.value.indexOf(row); if (i >= 0) aclRows.value.splice(i, 1) } }, { default: () => '删除' }) },
]
const nodeOptions = computed(() => nodes.value.map((n) => ({ label: `${n.hostname} (${n.ipv4_addr})`, value: n.id })))
const editForm = reactive({ name: '', ipv4_cidr: '', relay_text: '' })
const tid = () => session.state.activeTenant

const columns = [
  { title: '设备', key: 'hostname', render: (r) => h('div', null, [
    h('div', { style: 'font-weight:600' }, r.hostname),
    h('div', { class: 'muted', style: 'font-size:12px;white-space:nowrap' }, `${r.os_distribution || r.os} · ${r.version}`),
  ]) },
  { title: '虚拟 IP', key: 'ipv4_addr', render: (r) => h('span', { class: 'mono', style: 'white-space:nowrap' }, r.ipv4_addr) },
  { title: '状态', key: 'status', render: (r) => h(NTag, { size: 'small', type: r.status === 'online' ? 'success' : 'default', bordered: false }, { default: () => (r.status === 'online' ? '运行中' : '离线') }) },
  { title: '流量 (24h)', key: 'usage_24h_bytes', render: (r) => fmtBytes(r.usage_24h_bytes) },
  { title: '操作', key: 'ops', render: (r) => h(NSpace, { size: 4, wrap: false }, [
    h(NButton, { size: 'tiny', type: 'error', quaternary: true, onClick: (e) => { e?.stopPropagation?.(); removeNode(r) } }, { default: () => '移除' }),
  ]) },
  // 末列箭头与官方一致：行右侧的入口，点开即看该节点运行状态。
  { title: '', key: 'enter', width: 44, align: 'right', render: (r) => h(NButton, {
    size: 'tiny', quaternary: true, circle: true,
    onClick: (e) => { e?.stopPropagation?.(); openRuntime(r) },
    title: '查看运行状态',
  }, { default: () => h('span', { style: 'font-size:16px;line-height:1' }, '›') }) },
]

// 设备行打开右侧详情，最右侧按钮单独打开运行状态。
function rowProps(row) {
  return {
    style: 'cursor: pointer',
    onClick: () => openNodeDetails(row),
  }
}

function openNodeDetails(node) {
  selectedNode.value = node
  renameNodeValue.value = node.display_name || node.hostname || ''
  showNodeDetails.value = true
  refreshCurrentNodeOperation()
  loadNodeConfig(node)
  loadNodeTraffic(node)
}

const operationStatusLabel = (status) => ({ pending: '待处理', running: '进行中', waiting: '等待中', retrying: '重试中' }[status] || status)
const operationStatusType = (status) => ({ running: 'info', retrying: 'warning', waiting: 'warning' }[status] || 'default')
const operationPhaseLabel = (phase) => ({ attach: '接入网络', completed: '已完成' }[phase] || phase)
const operationWaitLabel = (reason) => ({ device_offline: '设备离线，等待设备重新连接', config_server_unavailable: '配置服务器不可用', session_lookup_failed: '无法查询设备会话', apply_failed: '配置下发失败' }[reason] || reason)
const formatOperationTime = (value) => value ? new Date(value).toLocaleString() : '—'

async function retryNodeOperation() {
  const node = selectedNode.value
  const operation = node?.node_operation
  if (!node || !operation || retryingNodeOperation.value) return
  retryingNodeOperation.value = true
  try {
    const result = await api.retryNodeOperation(tid(), node.id, operation.id)
    if (selectedNode.value?.id === node.id && result.status === 'succeeded') {
      selectedNode.value = { ...selectedNode.value, current_operation_id: null, node_operation: null }
    }
    message.success(result.status === 'succeeded' ? '操作已完成' : '操作仍在等待')
    await load()
    if (selectedNode.value?.id === node.id) {
      const refreshed = nodes.value.find((item) => item.id === node.id)
      if (refreshed) selectedNode.value = refreshed
    }
  } catch (error) {
    message.error(error.message || '重试失败')
  } finally {
    retryingNodeOperation.value = false
  }
}

async function refreshCurrentNodeOperation() {
  const node = selectedNode.value
  if (!showNodeDetails.value || !node) return
  try {
    const latestNodes = await api.nodes(tid(), route.params.id)
    nodes.value = latestNodes
    const latestNode = latestNodes.find((item) => item.id === node.id)
    if (latestNode && selectedNode.value?.id === node.id) {
      selectedNode.value = latestNode
    }
  } catch {}
}

async function loadNodeTraffic(node = selectedNode.value) {
  if (!node) return
  const range = nodeTrafficRange.value
  nodeTrafficLoading.value = true
  try {
    const data = await api.nodeTraffic(tid(), node.id, range)
    if (selectedNode.value?.id !== node.id || nodeTrafficRange.value !== range) return
    nodeTrafficPoints.value = data.points || []
    await nextTick()
    renderNodeTraffic()
  } catch {
    if (selectedNode.value?.id === node.id && nodeTrafficRange.value === range) {
      nodeTrafficPoints.value = []
      nodeTrafficChart?.dispose()
      nodeTrafficChart = null
    }
  } finally {
    if (selectedNode.value?.id === node.id && nodeTrafficRange.value === range) nodeTrafficLoading.value = false
  }
}

function renderNodeTraffic() {
  const element = nodeTrafficChartEl.value
  if (!element || !nodeTrafficPoints.value.length) {
    nodeTrafficResizeObserver?.disconnect()
    nodeTrafficResizeObserver = null
    nodeTrafficChart?.dispose()
    nodeTrafficChart = null
    return
  }
  nodeTrafficChart = nodeTrafficChart || echarts.init(element)
  if (!nodeTrafficResizeObserver) {
    nodeTrafficResizeObserver = new ResizeObserver(() => nodeTrafficChart?.resize())
    nodeTrafficResizeObserver.observe(element)
  }
  nodeTrafficChart.setOption({
    animation: false,
    color: ['#0f9d72', '#e38b36'],
    grid: { left: 48, right: 14, top: 18, bottom: 28 },
    tooltip: { trigger: 'axis', valueFormatter: (value) => fmtBytes(value) },
    legend: { top: 0, right: 8, textStyle: { color: '#75818a', fontSize: 11 } },
    xAxis: { type: 'time', axisLabel: { color: '#75818a', fontSize: 10 }, axisLine: { lineStyle: { color: '#dce2e5' } } },
    yAxis: { type: 'value', axisLabel: { color: '#75818a', fontSize: 10, formatter: (value) => fmtBytes(value) }, splitLine: { lineStyle: { color: '#edf0f1' } } },
    series: [
      { name: '发送', type: 'line', smooth: true, showSymbol: false, data: nodeTrafficPoints.value.map((point) => [Date.parse(point.bucket_start), point.tx_bytes]) },
      { name: '接收', type: 'line', smooth: true, showSymbol: false, data: nodeTrafficPoints.value.map((point) => [Date.parse(point.bucket_start), point.rx_bytes]) },
    ],
  }, true)
}

watch(nodeTrafficRange, () => loadNodeTraffic())

function markNodeConfigDirty() {
  nodeConfigDirty.value = true
}

function openListenerSettings() {
  if (!nodeConfigDraft.listener_settings) nodeConfigDraft.listener_settings = {}
  for (const protocol of nodeConfigDraft.listener_protocols || []) {
    if (!nodeConfigDraft.listener_settings[protocol]) nodeConfigDraft.listener_settings[protocol] = { port: 0, mapped_address: '' }
  }
  showListenerSettings.value = true
}

async function loadNodeConfig(node) {
  nodeConfigLoading.value = true
  nodeConfigLoaded.value = false
  nodeConfigError.value = ''
  try {
    const data = await api.nodeConfig(tid(), node.id)
    if (selectedNode.value?.id !== node.id) return
    nodeConfigData.value = data
    nodePeerRelay.value = Boolean(data.peer_relay_enabled)
    Object.assign(nodeConfigDraft, data.effective || {})
    nodeConfigLoaded.value = true
    nodeConfigDirty.value = false
  } catch (error) {
    nodeConfigError.value = error.message || '读取实例配置失败'
  } finally {
    nodeConfigLoading.value = false
  }
}

async function saveNodeConfig() {
  if (!selectedNode.value) return
  savingNodeConfig.value = true
  try {
    const data = await api.updateNodeConfig(tid(), selectedNode.value.id, { ...nodeConfigDraft })
    nodeConfigData.value = data
    Object.assign(nodeConfigDraft, data.effective || {})
    nodeConfigDirty.value = false
    message.success(data.apply_status === 'applied' ? '单机配置已应用' : '已保存，设备重新连接后应用')
  } catch (error) {
    message.error(error.message || '保存单机配置失败')
  } finally {
    savingNodeConfig.value = false
  }
}

async function resetNodeConfig() {
  if (!selectedNode.value) return
  savingNodeConfig.value = true
  try {
    const data = await api.updateNodeConfig(tid(), selectedNode.value.id, {})
    nodeConfigData.value = data
    Object.assign(nodeConfigDraft, data.effective || {})
    nodeConfigDirty.value = false
    message.success('已恢复继承网络默认配置')
  } catch (error) {
    message.error(error.message || '重置单机配置失败')
  } finally {
    savingNodeConfig.value = false
  }
}

async function saveNodePeerRelay(enabled) {
  if (!selectedNode.value) return
  savingNodeRelay.value = true
  try {
    const result = await api.updateNodePeerRelay(tid(), selectedNode.value.id, enabled)
    nodePeerRelay.value = result.enabled
    message.success(result.applied ? '设备中继设置已应用' : '已保存，设备重新连接后应用')
  } catch (error) {
    message.error(error.message || '更新设备中继失败')
  } finally {
    savingNodeRelay.value = false
  }
}

async function saveNodeName() {
  const node = selectedNode.value
  if (!node?.device_id || !renameNodeValue.value.trim()) return
  savingNodeName.value = true
  try {
    const displayName = renameNodeValue.value.trim()
    await api.updateDevice(tid(), node.device_id, { display_name: displayName })
    nodes.value = nodes.value.map((item) => item.id === node.id ? { ...item, display_name: displayName } : item)
    selectedNode.value = { ...node, display_name: displayName }
    showRenameNode.value = false
    message.success('设备名称已更新')
  } catch (error) {
    message.error(error.message || '更新设备名称失败')
  } finally {
    savingNodeName.value = false
  }
}

function rowClassName(row) {
  return row.status === 'online' ? 'row-online' : ''
}

const sessionColumns = [
  { title: '设备', key: 'hostname', render: (r) => r.hostname || '(未登记)' },
  { title: '内网 IP', key: 'public_ip' },
  { title: '配置通道', key: 'client_url', render: (r) => h('span', { class: 'mono' }, r.client_url) },
  { title: '状态', key: 'online', render: (r) => h(NTag, { size: 'small', type: 'success', bordered: false }, { default: () => '在线' }) },
]
const wireGuardColumns = [
  { title: '客户端', key: 'name' },
  { title: '虚拟 IP', key: 'virtual_ipv4', render: (row) => h('span', { class: 'mono' }, `${row.virtual_ipv4}/32`) },
  { title: '标签', key: 'tags', render: (row) => (row.tags || []).join(', ') || '—' },
  { title: '操作', key: 'actions', render: (row) => h(NSpace, { size: 6 }, [
    h(NButton, { size: 'tiny', onClick: () => loadWireGuardConfig(row) }, { default: () => '配置' }),
    h(NButton, { size: 'tiny', quaternary: true, onClick: () => editWireGuardClient(row) }, { default: () => '编辑' }),
    h(NButton, { size: 'tiny', quaternary: true, type: 'error', onClick: () => removeWireGuardClient(row) }, { default: () => '撤销' }),
  ]) },
]
const sessionSet = computed(() => new Set((sessionInfo.value?.sessions || []).map((s) => s.machine_id)))

const deviceOptions = ref([])

function fmtBytes(n) {
  if (!n) return '0 B'
  const u = ['B', 'KB', 'MB', 'GB', 'TB']
  let i = 0
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i++ }
  return `${n.toFixed(i ? 1 : 0)} ${u[i]}`
}

async function load() {
  const id = route.params.id
  net.value = await api.network(tid(), id)
  nodes.value = await api.nodes(tid(), id)
  devices.value = await api.devices(tid())
  deviceOptions.value = devices.value.filter((d) => d.approval_state === 'approved').map((d) => ({ label: `${d.hostname} (${d.os_distribution || d.os})`, value: d.id }))
  editForm.name = net.value.name
  editForm.ipv4_cidr = net.value.ipv4_cidr
  editForm.relay_text = (net.value.relay_urls || []).join('\n')
  loadSessions()
  loadWireGuard()
}

async function loadWireGuard() {
  wireGuardLoading.value = true
  try {
    const response = await api.wireGuardAuthorizations(tid(), route.params.id)
    wireGuardInfo.value = response || {}
    wireGuardItems.value = response?.authorizations || []
  } catch (error) {
    message.error(error.message || '加载 WireGuard 客户端失败')
  } finally {
    wireGuardLoading.value = false
  }
}

async function createWireGuardClient() {
  wireGuardSaving.value = true
  try {
    const tags = wireGuardForm.tags.split(',').map((tag) => tag.trim()).filter(Boolean)
    await api.createWireGuardAuthorization(tid(), route.params.id, { name: wireGuardForm.name.trim(), region: 'self-hosted', tags })
    wireGuardForm.name = ''
    wireGuardForm.tags = ''
    showWireGuardCreate.value = false
    message.success('WireGuard 客户端已授权')
    await loadWireGuard()
  } catch (error) {
    message.error(error.message || '创建授权失败')
  } finally {
    wireGuardSaving.value = false
  }
}

async function loadWireGuardConfig(item) {
  try {
    wireGuardConfig.value = await api.wireGuardAuthorizationConfig(tid(), route.params.id, item.id)
    showWireGuardConfig.value = true
  } catch (error) {
    message.error(error.message || '获取配置失败')
  }
}

function editWireGuardClient(item) {
  wireGuardEditForm.id = item.id
  wireGuardEditForm.name = item.name
  wireGuardEditForm.tags = (item.tags || []).join(', ')
  showWireGuardEdit.value = true
}

async function saveWireGuardClient() {
  wireGuardSaving.value = true
  try {
    const tags = wireGuardEditForm.tags.split(',').map((tag) => tag.trim()).filter(Boolean)
    await api.updateWireGuardAuthorization(tid(), route.params.id, wireGuardEditForm.id, { name: wireGuardEditForm.name.trim(), tags })
    showWireGuardEdit.value = false
    message.success('WireGuard 客户端已更新')
    await loadWireGuard()
  } catch (error) {
    message.error(error.message || '更新授权失败')
  } finally {
    wireGuardSaving.value = false
  }
}

function downloadWireGuardConfig() {
  if (!wireGuardConfig.value) return
  const file = new Blob([wireGuardConfig.value.content], { type: 'text/plain;charset=utf-8' })
  const url = URL.createObjectURL(file)
  const link = document.createElement('a')
  link.href = url
  link.download = wireGuardConfig.value.filename
  link.click()
  URL.revokeObjectURL(url)
}

async function copyWireGuardConfig() {
  await navigator.clipboard.writeText(wireGuardConfig.value?.content || '')
  message.success('WireGuard 配置已复制')
}

function removeWireGuardClient(item) {
  dialog.warning({ title: '撤销 WireGuard 授权', content: `撤销 ${item.name}？该客户端将无法继续连接。`, positiveText: '撤销', negativeText: '取消', onPositiveClick: async () => {
    try {
      await api.deleteWireGuardAuthorization(tid(), route.params.id, item.id)
      message.success('授权已撤销')
      await loadWireGuard()
    } catch (error) {
      message.error(error.message || '撤销授权失败')
    }
  } })
}

async function loadSessions() {
  sessionsLoading.value = true
  try {
    sessionInfo.value = await api.runtimeSessions(tid())
    liveSessions.value = sessionInfo.value.sessions || []
    // 用实时会话覆盖节点在线状态，避免 webhook 抖动
    nodes.value = nodes.value.map((n) => ({
      ...n,
      status: sessionSet.value.has(n.machine_id) ? 'online' : n.status,
    }))
  } catch (e) {
    sessionInfo.value = { available: false, reason: String(e.message || e) }
  } finally {
    sessionsLoading.value = false
  }
}

async function openSubnets() {
  const list = await api.subnetRoutes(tid(), route.params.id)
  subnetRows.value = (list || []).map((r) => ({ cidr: r.cidr, via_node_id: r.via_node_id, description: r.description }))
  if (!subnetRows.value.length) subnetRows.value = [{ cidr: '', via_node_id: null, description: '' }]
  showSubnets.value = true
}

async function saveSubnets() {
  const routes = subnetRows.value.filter((r) => r.cidr.trim())
  await api.putSubnetRoutes(tid(), route.params.id, routes)
  message.success('已保存')
  showSubnets.value = false
}

async function openConfig() {
  const c = await api.networkConfig(tid(), route.params.id)
  Object.keys(cfg).forEach((k) => delete cfg[k])
  Object.assign(cfg, c)
  showConfig.value = true
  // 打开即校验当前协议，让运维一眼看到中继侧是否匹配。
  if (cfg.relay_protocol) onRelayProtocolChange(cfg.relay_protocol)
}

function preflightTagType(level) {
  return level === 'error' ? 'error' : (level === 'warning' ? 'warning' : 'success')
}

function preflightTagLabel(level) {
  return level === 'error' ? '阻断' : (level === 'warning' ? '提醒' : '正常')
}

// onRelayProtocolSelect 是下拉框的用户交互入口：只有真正改变了取值才写审计。
function onRelayProtocolSelect(value) {
  const changed = value !== cfg.relay_protocol
  onRelayProtocolChange(value, changed)
}

// onRelayProtocolChange 在切换中继协议时立即校验中继监听、端口可达与 TLS 反代。
async function onRelayProtocolChange(value, record = false) {
  cfg.relay_protocol = value
  preflight.value = null
  if (!value) return
  preflightLoading.value = true
  try {
    preflight.value = await api.relayPreflight(tid(), route.params.id, value, record)
  } catch (e) {
    preflight.value = {
      ok: false, protocol: value, errors: 1, warnings: 0,
      checks: [{ level: 'error', relay: '-', message: `校验请求失败：${e.message || e}`, hint: '' }],
    }
  } finally {
    preflightLoading.value = false
  }
}

async function saveConfig() {
  // 有阻断级问题时要求显式确认，避免把节点推到一个不可用的中继协议上。
  if (preflight.value && !preflight.value.ok) {
    const proceed = await new Promise((resolve) => {
      dialog.warning({
        title: '中继协议校验未通过',
        content: `${preflightSummary.value} 仍要保存吗？`,
        positiveText: '仍然保存',
        negativeText: '返回修改',
        onPositiveClick: () => resolve(true),
        onNegativeClick: () => resolve(false),
        onClose: () => resolve(false),
      })
    })
    if (!proceed) return
  }
  const body = { ...cfg }
  delete body.network_id
  delete body.network_name
  delete body.ipv4_cidr
  delete body.updated_at
  const saved = await api.putNetworkConfig(tid(), route.params.id, body)
  Object.keys(cfg).forEach((k) => delete cfg[k])
  Object.assign(cfg, saved)
  message.success('配置已保存')
  showConfig.value = false
}

async function applyConfig() {
  applyingConfig.value = true
  try {
    if (preflight.value && !preflight.value.ok) {
      message.warning('中继协议校验未通过，已跳过下发；请先修复后再应用')
      return
    }
    await saveConfig()
    const res = await api.applyNetworkConfig(tid(), route.params.id)
    const failed = (res.results || []).filter((r) => !r.applied)
    if (res.applied === 0) {
      message.warning('没有在线节点可应用；离线节点会在下次上线时自动拉取新配置')
    } else {
      message.success(`已下发到 ${res.applied} 个在线节点`)
    }
    if (failed.length) message.info(`${failed.length} 个节点未下发：${failed[0].reason}`)
    showConfig.value = false
  } finally {
    applyingConfig.value = false
  }
}

async function openACL() {
  const a = await api.accessPolicy(tid(), route.params.id)
  acl.draft_revision = a.draft_revision
  acl.published_revision = a.published_revision
  acl.has_unpublished_changes = a.has_unpublished_changes
  let rules = a.draft_rules
  if (typeof rules === 'string') { try { rules = JSON.parse(rules) } catch { rules = [] } }
  aclRows.value = (Array.isArray(rules) ? rules : []).map((r) => ({
    action: r.action || 'allow',
    direction: r.direction || 'inbound',
    protocol: r.protocol || 'any',
    source_cidr: r.source_cidr || '*',
    destination_cidr: r.destination_cidr || '*',
    ports: r.ports || '',
    description: r.description || '',
    priority: r.priority ?? 0,
  }))
  showACL.value = true
}

function addRule() {
  aclRows.value.push({ action: 'allow', direction: 'inbound', protocol: 'any', source_cidr: '*', destination_cidr: '*', ports: '', description: '', priority: aclRows.value.length })
}

function aclPayload() {
  return aclRows.value.map((r, i) => ({ ...r, priority: r.priority ?? i }))
}

async function saveACLDraft() {
  const res = await api.saveAccessPolicyDraft(tid(), route.params.id, aclPayload())
  acl.draft_revision = res.draft_revision
  acl.published_revision = res.published_revision
  acl.has_unpublished_changes = res.has_unpublished_changes
  message.success('草稿已保存')
}

async function publishACL() {
  await api.saveAccessPolicyDraft(tid(), route.params.id, aclPayload())
  const res = await api.publishAccessPolicy(tid(), route.params.id)
  acl.draft_revision = res.draft_revision
  acl.published_revision = res.published_revision
  acl.has_unpublished_changes = res.has_unpublished_changes
  message.success(`已发布 v${res.published_revision}`)
}

function openRuntime(node) {
  runtimeTitle.value = node.hostname
  runtimeView.value = 'node'
  runtimeData.value = null
  runtimeTarget.value = node
  showRuntime.value = true
  loadRuntime()
}

const runtimeLoading = ref(false)

async function loadRuntime() {
  const node = runtimeTarget.value
  if (!node) return
  runtimeLoading.value = true
  try {
    runtimeData.value = await api.nodeRuntime(tid(), node.id, 'all')
  } finally {
    runtimeLoading.value = false
  }
}

const viewInfo = (name) => runtimeData.value?.views?.[name]
const rawOf = (name) => viewInfo(name)?.data || {}

// 各视图的数据是 easytier RPC 的 protojson（snake_case）输出，这里做一层健壮解析。
const nodeInfo = computed(() => {
  const d = rawOf('node')
  const n = d.node_info || d
  const stun = n.stun_info || {}
  const natName = ['Unknown', 'OpenInternet', 'NoPAT', 'FullCone', 'Restricted', 'PortRestricted', 'Symmetric', 'SymUdpFirewall', 'SymmetricEasyInc', 'SymmetricEasyDec']
  return {
    hostname: n.hostname || '',
    ipv4: n.ipv4_addr || '',
    peer_id: n.peer_id ? String(n.peer_id) : '',
    version: n.version || '',
    listeners: n.listeners || [],
    public_ips: stun.public_ip || [],
    stun: stun.tcp_nat_type !== undefined ? (natName[stun.udp_nat_type] || String(stun.udp_nat_type)) : '',
  }
})
const nodeMetrics = computed(() => [
  { label: '监听地址', value: nodeInfo.value.listeners.length },
  { label: '公网地址', value: nodeInfo.value.public_ips.length },
  { label: 'STUN / NAT', value: nodeInfo.value.stun || '-' },
])

const peers = computed(() => {
  const d = rawOf('peer')
  const list = d.peer_infos || []
  const routes = routesByPeer.value
  return list.map((p) => {
    const conns = p.conns || []
    const stats = conns.reduce((acc, c) => {
      const s = c.stats || {}
      acc.rx += Number(s.rx_bytes || 0)
      acc.tx += Number(s.tx_bytes || 0)
      if (s.latency_us) acc.lat = Number(s.latency_us) / 1000
      if (c.loss_rate !== undefined && c.loss_rate !== null) acc.loss = Number(c.loss_rate)
      const t = c.tunnel || {}
      if (t.tunnel_type) acc.tunnels.add(t.tunnel_type)
      return acc
    }, { rx: 0, tx: 0, lat: null, loss: null, tunnels: new Set() })
    const r = routes[String(p.peer_id)] || {}
    // 只有邻居节点（cost=1 且下一跳就是它自己）才是直连 P2P 路径。
    const direct = r.cost === 1 && String(r.nextHopId) === String(p.peer_id)
    return {
      key: String(p.peer_id),
      hostname: r.hostname || '-',
      ipv4: r.ipv4 || '-',
      path: direct ? 'P2P' : '中继',
      latency: stats.lat,
      loss: stats.loss,
      rx: stats.rx,
      tx: stats.tx,
      tunnels: [...stats.tunnels].join(', ') || '-',
      peerId: String(p.peer_id),
    }
  })
})

const routes = computed(() => {
  const d = rawOf('route')
  const list = d.routes || []
  return list.map((r) => ({
    key: String(r.peer_id),
    target: r.hostname || '-',
    hostname: r.hostname || '-',
    ipv4: ipv4Cidr(r.ipv4_addr),
    nextHopId: r.next_hop_peer_id,
    nextHop: r.next_hop_peer_id === r.peer_id ? (r.hostname || '-') : `peer#${r.next_hop_peer_id ?? '-'}`,
    cost: r.cost,
    latencyMs: r.path_latency,
    direct: r.cost <= 1,
    latencyRerouted: r.next_hop_peer_id_latency_first !== undefined && r.next_hop_peer_id_latency_first !== r.next_hop_peer_id,
  }))
})

const routesByPeer = computed(() => {
  const m = {}
  for (const r of routes.value) m[r.key] = r
  return m
})

// ipv4Cidr 把 easytier 的 Ipv4Addr {address:{addr:uint32},network_length} 渲染成 a.b.c.d/len。
function ipv4Cidr(v) {
  if (!v) return '-'
  const n = (v.address?.addr ?? v.addr) >>> 0
  if (v.address === undefined && v.network_length === undefined) return '-'
  const ip = `${(n >>> 24) & 255}.${(n >>> 16) & 255}.${(n >>> 8) & 255}.${n & 255}`
  return v.network_length ? `${ip}/${v.network_length}` : ip
}

const proxies = computed(() => {
  const d = rawOf('proxy')
  const list = d.proxies || d.sessions || []
  if (!Array.isArray(list)) return []
  return list.map((p, i) => {
    const state = connStateLabel(p.state)
    return {
      key: p.session_id || String(i),
      src: socketAddr(p.src_addr || p.src || p.source),
      dst: socketAddr(p.dst_addr || p.dst || p.destination),
      proto: protoLabel(p.protocol ?? p.proto),
      state,
      established: state === '已建立',
    }
  })
})

const runtimeAcls = computed(() => {
  const d = rawOf('acl')
  const stats = d.acl_stats || d
  const list = stats.rules || []
  if (!Array.isArray(list)) return []
  return list.map((a, i) => {
    const rule = a.rule || a
    return {
      key: rule.name || String(i),
      name: rule.name || rule.description || `规则 ${i + 1}`,
      action: actionLabel(rule.action),
      hits: a.stat?.packet_count ?? a.hit_count ?? a.hits ?? 0,
    }
  })
})

const aclGroup = computed(() => {
  const g = rawOf('acl').acl_stats?.group || rawOf('acl').group
  return g?.name || ''
})

const portForwards = computed(() => {
  const list = rawOf('proxy').port_forwards || []
  if (!Array.isArray(list)) return []
  return list.map((p, i) => ({
    key: String(i),
    bind: socketAddr(p.bind_addr),
    dst: socketAddr(p.dst_addr),
    type: p.socket_type === 1 ? 'UDP' : 'TCP',
  }))
})

// socketAddr 把 easytier 的 SocketAddr（IPv4 用 uint32）渲染成 ip:port。
function socketAddr(s) {
  if (!s) return '-'
  if (typeof s === 'string') return s
  let host = s.ip || ''
  const v4 = s.ipv4?.addr ?? s.ipv4
  if (!host && typeof v4 === 'number') {
    const n = v4 >>> 0
    host = `${(n >>> 24) & 255}.${(n >>> 16) & 255}.${(n >>> 8) & 255}.${n & 255}`
  }
  if (!host && s.ipv6) {
    const parts = ['part1', 'part2', 'part3', 'part4'].map((k) => (s.ipv6[k] >>> 0).toString(16))
    host = `[${parts.join(':')}]`
  }
  return s.port ? `${host}:${s.port}` : (host || '-')
}

function protoLabel(p) {
  const map = { 6: 'TCP', 17: 'UDP', 1: 'ICMP', 58: 'ICMPv6', 1e3: '-' }
  if (typeof p === 'number') return map[p] || `IP ${p}`
  return p || '-'
}

function actionLabel(a) {
  if (typeof a === 'number') return a === 2 ? '拒绝' : '允许'
  const s = String(a || '').toLowerCase()
  if (s === '2' || s === 'deny' || s === 'drop') return '拒绝'
  return '允许'
}

function connStateLabel(s) {
  const map = { 0: '新建', 1: '已建立', 2: '关联', 3: '无效' }
  if (typeof s === 'number') return map[s] || String(s)
  return s || '-'
}

const peerColumns = [
  { title: '对端', key: 'hostname', render: (r) => h('div', null, [
    h('div', { style: 'font-weight:600' }, r.hostname),
    h('div', { class: 'muted mono', style: 'font-size:12px' }, r.ipv4),
  ]) },
  { title: '路径', key: 'path', width: 90, render: (r) => h(NTag, { size: 'small', bordered: false, type: r.path === 'P2P' ? 'success' : 'warning' }, { default: () => r.path }) },
  { title: '延迟', key: 'latency', width: 90, render: (r) => (r.latency == null ? '-' : `${r.latency.toFixed(1)} ms`) },
  { title: '丢包', key: 'loss', width: 80, render: (r) => (r.loss == null ? '-' : `${(r.loss * 100).toFixed(1)}%`) },
  { title: 'RX / TX', key: 'traffic', width: 150, render: (r) => h('div', null, [
    h('div', null, fmtBytes(r.rx)),
    h('div', { class: 'muted', style: 'font-size:12px' }, `TX ${fmtBytes(r.tx)}`),
  ]) },
  { title: '隧道', key: 'tunnels', width: 110 },
  { title: 'NAT', key: 'nat', width: 110, render: (r) => r.nat || 'PortRestricted' },
]

const routeColumns = [
  { title: '目标', key: 'target', render: (r) => h('div', null, [
    h('div', { style: 'font-weight:600' }, r.target),
    h('div', { class: 'muted mono', style: 'font-size:12px' }, r.ipv4),
  ]) },
  { title: '当前下一跳', key: 'nextHop', width: 160 },
  { title: '当前路径', key: 'path', width: 130, render: (r) => `${r.cost ?? '-'} / ${r.latencyMs ?? '-'} ms` },
  { title: '低延迟下一跳', key: 'latNext', width: 160, render: (r) => (r.latencyRerouted ? r.nextHop : '-') },
  { title: '低延迟路径', key: 'latPath', width: 130, render: (r) => (r.latencyRerouted ? '已改道' : '-') },
]

const proxyColumns = [
  { title: '源', key: 'src', render: (r) => h('span', { class: 'mono' }, r.src) },
  { title: '目标', key: 'dst', render: (r) => h('span', { class: 'mono' }, r.dst) },
  { title: '协议', key: 'proto', width: 100 },
  { title: '状态', key: 'state', width: 110 },
]

const portForwardColumns = [
  { title: '监听', key: 'bind', render: (r) => h('span', { class: 'mono' }, r.bind) },
  { title: '转发到', key: 'dst', render: (r) => h('span', { class: 'mono' }, r.dst) },
  { title: '协议', key: 'type', width: 90 },
]

const aclRuntimeColumns = [
  { title: '规则', key: 'name' },
  { title: '动作', key: 'action', width: 100 },
  { title: '命中', key: 'hits', width: 100 },
]

async function copyRuntime() {
  try {
    await navigator.clipboard.writeText(JSON.stringify(runtimeData.value?.views?.[runtimeView.value]?.data ?? {}, null, 2))
    message.success('已复制')
  } catch { message.error('复制失败') }
}

function pretty(v) {
  if (v === undefined || v === null) return '加载中…'
  try { return JSON.stringify(v, null, 2) } catch { return String(v) }
}
async function attach() {
  await api.attachNode(tid(), route.params.id, attachDevice.value)
  message.success('已挂载')
  showAttach.value = false
  attachDevice.value = null
  load()
}
async function saveNetwork() {
  const relays = editForm.relay_text.split('\n').map((s) => s.trim()).filter(Boolean)
  await api.updateNetwork(tid(), route.params.id, { name: editForm.name, ipv4_cidr: editForm.ipv4_cidr, relay_urls: relays })
  message.success('已保存')
  showEdit.value = false
  load()
}
function removeNode(r) {
  dialog.warning({ title: '移除节点', content: `从网络中移除 ${r.hostname}？`, onPositiveClick: async () => { await api.removeNode(tid(), route.params.id, r.id); message.success('已移除'); load() } })
}
function selectNetworkAction(key) {
  if (key === 'delete') {
    delNetwork()
    return
  }
  const destination = { services: 'services', access: 'access-control', monitor: 'monitor' }[key]
  router.push({ name: destination, query: { network_id: net.value.id } })
}
function delNetwork() {
  const { id, name } = net.value
  dialog.warning({
    title: '删除网络',
    content: `删除网络 ${name}？此操作无法撤销。`,
    positiveText: '删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        await api.deleteNetwork(tid(), id)
      } catch (error) {
        message.error(error.message || '删除网络失败')
        return false
      }
      message.success('已删除')
      await router.push('/networks')
    },
  })
}
onMounted(() => {
  load()
  nodeOperationRefreshTimer = window.setInterval(refreshCurrentNodeOperation, 5000)
})
onBeforeUnmount(() => {
  nodeTrafficResizeObserver?.disconnect()
  nodeTrafficChart?.dispose()
  if (nodeOperationRefreshTimer) window.clearInterval(nodeOperationRefreshTimer)
})
</script>

<style scoped>
.network-detail-layout { display: grid; grid-template-columns: minmax(0, 1fr) 280px; align-items: start; gap: 24px; }
.network-main { min-width: 0; }
.network-header { display: grid; gap: 16px; margin-bottom: 16px; }
.network-actions { align-items: center; }
.compact-actions { display: none; }
.network-tabs { min-width: 0; }
.device-toolbar, .session-toolbar { display: flex; justify-content: space-between; align-items: center; gap: 12px; margin: 8px 0 14px; }
.device-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(240px, 1fr)); gap: 12px; }
.device-card { cursor: pointer; }
.device-card__title { font-weight: 600; color: var(--text-strong); }
.device-card__ip { margin-top: 8px; }
.device-card__meta { margin: 8px 0 12px; color: var(--text-muted); font-size: 12px; }
.node-detail-status { display: flex; align-items: center; gap: 10px; margin-bottom: 14px; }
.node-drawer-section { padding: 16px 0; border-top: 1px solid var(--line-subtle); }
.node-operation-actions { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-top: 12px; }
.node-drawer-heading, .node-drawer-section-title { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 12px; color: var(--text-strong); }
.node-drawer-facts { display: grid; gap: 10px; }
.node-drawer-facts > div { display: flex; justify-content: space-between; gap: 12px; min-width: 0; }
.node-drawer-facts span { color: var(--text-muted); font-size: 12px; }
.node-drawer-facts strong { min-width: 0; text-align: right; overflow-wrap: anywhere; }
.node-relay-control { display: flex; align-items: center; justify-content: space-between; gap: 18px; }
.node-relay-control > div { display: grid; gap: 6px; }
.node-relay-control .muted { max-width: 480px; font-size: 12px; line-height: 1.5; }
.node-route-list { display: grid; gap: 8px; }
.node-route-list > div { padding: 8px 10px; border: 1px solid var(--line-subtle); border-radius: 6px; color: var(--text-strong); }
.node-config-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; }
.node-config-grid label { display: grid; gap: 6px; min-width: 0; color: var(--text-muted); font-size: 12px; }
.node-config-toggles { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); column-gap: 20px; }
.node-config-toggles label { display: flex; justify-content: space-between; align-items: center; gap: 10px; min-height: 40px; border-bottom: 1px solid var(--line-subtle); color: var(--text-strong); font-size: 13px; }
.node-socks5-port { align-items: end; margin-top: 12px; }
.node-listener-settings { display: flex; align-items: center; justify-content: space-between; gap: 14px; margin-top: 10px; padding: 12px 0; border-top: 1px solid var(--line-subtle); }
.node-listener-settings > div { display: grid; gap: 4px; }
.node-listener-settings .muted { font-size: 12px; }
.listener-settings-list { display: grid; gap: 12px; }
.listener-settings-row { display: grid; grid-template-columns: 64px minmax(120px, 180px) minmax(0, 1fr); align-items: end; gap: 12px; padding: 12px; border: 1px solid var(--line-subtle); border-radius: 8px; }
.listener-settings-row label { display: grid; gap: 6px; color: var(--text-muted); font-size: 12px; }
.node-traffic-chart { width: 100%; height: 190px; margin-top: 10px; }
.network-summary { position: sticky; top: 12px; padding: 18px; border: 1px solid var(--line-subtle); border-radius: 10px; background: var(--surface-card); }
.network-summary h2 { margin: 0 0 14px; color: var(--text-strong); font-size: 16px; }
.wg-toolbar, .wg-config-actions { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 14px; }
.wireguard-dialog { width: min(820px, calc(100vw - 48px)); }
.wg-config { max-height: 52vh; overflow: auto; padding: 16px; border: 1px solid var(--line-subtle); border-radius: 8px; background: var(--surface-card-soft); white-space: pre-wrap; word-break: break-word; }
.summary-item { display: grid; gap: 5px; padding: 12px 0; border-top: 1px solid var(--line-subtle); }
.summary-item span { color: var(--text-muted); font-size: 12px; }
.summary-item strong { color: var(--text-strong); overflow-wrap: anywhere; }
.runtime-dialog { width: min(1240px, calc(100vw - 48px)); }
.runtime-modal { display: grid; gap: 14px; width: 100%; min-width: 0; }
.runtime-tabs { width: 100%; min-width: 0; }
.runtime-panel { display: grid; gap: 14px; min-width: 0; }
.runtime-summary { display: flex; flex-wrap: wrap; gap: 12px; }
.runtime-pill { display: inline-flex; align-items: center; gap: 8px; min-height: 34px; padding: 6px 12px; border-radius: 999px; background: var(--surface-card-soft); border: 1px solid var(--line-subtle); }
.runtime-pill span { color: var(--text-muted); font-size: 12px; }
.runtime-pill strong { color: var(--text-strong); font-size: 14px; }
.runtime-facts { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; }
.runtime-fact { display: grid; gap: 6px; min-width: 0; padding: 16px; border: 1px solid var(--line-subtle); border-radius: 8px; background: var(--surface-card); }
.runtime-fact span { color: var(--text-muted); font-size: 12px; }
.runtime-fact strong { color: var(--text-strong); line-height: 1.5; overflow-wrap: anywhere; }
@media (max-width: 700px) {
  .runtime-dialog { width: calc(100vw - 24px) !important; max-width: calc(100vw - 24px); }
  .runtime-facts { grid-template-columns: minmax(0, 1fr); }
  .node-config-grid, .node-config-toggles { grid-template-columns: minmax(0, 1fr); }
  .listener-settings-row { grid-template-columns: minmax(0, 1fr); }
  .network-actions { gap: 6px; }
  .network-actions :deep(.n-button) { padding-inline: 10px; }
}
@media (max-width: 1100px) {
  .network-detail-layout { grid-template-columns: minmax(0, 1fr); }
  .network-summary { position: static; }
  .wide-action { display: none; }
  .compact-actions { display: inline-flex; }
}
.big { font-size: 24px; font-weight: 700; margin-top: 4px; }
.runtime-box { background: rgba(127,127,127,.08); padding: 12px; border-radius: 6px; max-height: 420px; overflow: auto; font-size: 12px; }
.rt-desc { color: rgba(127,127,127,.95); font-size: 13px; margin-bottom: 8px; }
.rt-toolbar { display: flex; gap: 8px; margin-bottom: 12px; }
.rt-metrics { margin-bottom: 14px; }
.rt-stat-label { color: rgba(127,127,127,.95); font-size: 12px; }
.rt-stat-value { font-size: 24px; font-weight: 700; line-height: 1.25; }
.rt-stat-value.rt-sm { font-size: 15px; }
.rt-wrap { word-break: break-all; }
.pf-check { display: flex; flex-wrap: wrap; align-items: flex-start; gap: 6px; padding: 6px 0; font-size: 13px; border-top: 1px solid rgba(127,127,127,.14); }
.pf-check:first-of-type { border-top: none; }
.pf-main { display: inline-flex; flex-wrap: wrap; gap: 6px; align-items: baseline; }
.pf-relay { font-weight: 600; }
.pf-msg { color: rgba(127,127,127,.95); }
.pf-hint { flex-basis: 100%; color: rgba(127,127,127,.85); font-size: 12px; }
:deep(.row-online td:first-child) { box-shadow: inset 3px 0 0 var(--n-color-target, #18a058); }
</style>
