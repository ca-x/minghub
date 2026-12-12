<template>
  <div class="dashboard">
    <div class="page-title">总览</div>
    <dl class="dashboard-summary" aria-label="资源概览">
      <div class="dashboard-metric">
        <dt>虚拟网络</dt>
        <dd>{{ busy ? '—' : networks.length }}</dd>
      </div>
      <div class="dashboard-metric dashboard-metric--online">
        <dt>在线 / 已批准设备</dt>
        <dd>
          {{ busy ? '—' : onlineApprovedCount }}
          <small v-if="!busy"> / {{ approvedCount }}</small>
        </dd>
      </div>
      <div class="dashboard-metric">
        <dt>网络节点</dt>
        <dd>{{ busy ? '—' : nodeCount }}</dd>
      </div>
    </dl>

    <div v-if="loadError" class="app-card panel">
      <div class="empty-state">
        <h3>总览页不可用</h3>
        <p class="muted">当前无法读取完整数据，因此暂时不能给出可靠总览。</p>
        <n-button size="small" @click="load">重试</n-button>
      </div>
    </div>

    <div v-else-if="loading" class="dashboard-workspace" aria-busy="true">
      <div v-for="i in 2" :key="i" class="app-card panel">
        <n-skeleton text style="width: 30%" />
        <div class="dashboard-loading">
          <n-skeleton v-for="j in 2" :key="j" text :repeat="2" />
        </div>
      </div>
    </div>

    <div v-else class="dashboard-workspace">
      <section class="app-card panel dashboard-network-panel">
        <header class="panel-heading">
          <h2 class="panel-title">网络概况</h2>
          <router-link to="/networks" class="dashboard-link">
            查看全部
            <svg class="arrow-svg" viewBox="0 0 512 512" aria-hidden="true">
              <path d="M268 112l144 144-144 144M392 256H100" fill="none" stroke="currentColor" stroke-linecap="round" stroke-width="48" />
            </svg>
          </router-link>
        </header>
        <div v-if="networks.length" class="dashboard-networks">
          <router-link v-for="n in networks.slice(0, 6)" :key="n.id" :to="`/networks/${n.id}`" class="dashboard-network">
            <div class="dashboard-network__identity">
              <svg class="net-globe" viewBox="0 0 512 512" aria-hidden="true">
                <circle cx="256" cy="256" r="208" fill="none" stroke="currentColor" stroke-width="32" />
                <path d="M256 48c-58 0-112.7 93.1-112.7 208S197.9 464 256 464s112.7-93.1 112.7-208S314.1 48 256 48z" fill="none" stroke="currentColor" stroke-width="32" />
                <path d="M117.3 117.3c38.2 27.2 86.4 43.3 138.7 43.3s100.4-16.2 138.7-43.3M394.7 394.7c-38.2-27.2-86.4-43.3-138.7-43.3s-100.4 16.2-138.7 43.3M256 48v416M464 256H48" fill="none" stroke="currentColor" stroke-linecap="round" stroke-width="32" />
              </svg>
              <strong>{{ n.name }}</strong>
              <svg class="dashboard-network__arrow arrow-svg" viewBox="0 0 512 512" aria-hidden="true">
                <path d="M268 112l144 144-144 144M392 256H100" fill="none" stroke="currentColor" stroke-linecap="round" stroke-width="48" />
              </svg>
            </div>
            <div class="dashboard-network__details">
              <span class="mono">{{ n.ipv4_cidr || '—' }}</span>
              <span>{{ n.instance_count }} 个节点</span>
            </div>
          </router-link>
        </div>
        <div v-else class="empty-state">
          <h3>从第一个网络开始</h3>
          <p class="muted">将不同地点的设备连接起来。</p>
          <n-button size="small" type="primary" @click="$router.push('/networks')">创建网络</n-button>
        </div>
      </section>

      <section class="app-card panel dashboard-attention">
        <header class="panel-heading">
          <h2 class="panel-title">待处理事项</h2>
        </header>
        <ul v-if="actions.length" class="dashboard-attention__list">
          <li v-for="a in actions" :key="a.key" :class="['dashboard-item', `dashboard-item--${a.tone}`]">
            <span class="dashboard-item__dot" aria-hidden="true" />
            <div class="dashboard-item__content">
              <h3 :title="a.meta">{{ a.title }}</h3>
              <router-link :to="a.to" class="dashboard-link">
                {{ a.cta }}
                <svg class="arrow-svg" viewBox="0 0 512 512" aria-hidden="true">
                  <path d="M268 112l144 144-144 144M392 256H100" fill="none" stroke="currentColor" stroke-linecap="round" stroke-width="48" />
                </svg>
              </router-link>
            </div>
          </li>
        </ul>
        <div v-else-if="loadingExtra" class="dashboard-loading" role="status">
          <n-skeleton text :repeat="2" />
          <span class="muted">正在更新状态…</span>
        </div>
        <div v-else class="dashboard-clear" role="status">
          <span class="clear-dot">✓</span>
          <span>暂无待处理事项</span>
        </div>
        <span v-if="actions.length && loadingExtra" class="muted">正在更新状态…</span>
      </section>
    </div>
  </div>
</template>

<script setup>
import { computed, onMounted, onBeforeUnmount, ref } from 'vue'
import { api } from '../api/client'
import { session } from '../stores/session'

const loading = ref(true)
const loadingExtra = ref(false)
const loadError = ref('')
const networks = ref([])
const devices = ref([])
const observability = ref(null)

// 官方把「24 小时内到达」作为待审批设备的时效提示，这里沿用。
const DAY_MS = 24 * 60 * 60 * 1000
const tsOf = (s) => {
  if (!s) return 0
  const t = Date.parse(s)
  return Number.isNaN(t) ? 0 : t
}
const isRecent = (s) => {
  const t = tsOf(s)
  return t ? Date.now() - t <= DAY_MS : false
}

// 与官方一致：已批准且凭证未过期的设备才计入「已批准设备」。
const approvedDevices = computed(() => devices.value.filter((d) => d.approval_state === 'approved'))
const approvedCount = computed(() => approvedDevices.value.length)
const onlineApprovedCount = computed(() =>
  approvedDevices.value.filter((d) => d.connectivity_state === 'online').length)
const nodeCount = computed(() => networks.value.reduce((s, n) => s + (n.instance_count || 0), 0))
const pendingDevices = computed(() => devices.value.filter((d) => d.approval_state === 'pending'))
const recentPending = computed(() =>
  pendingDevices.value.filter((d) => isRecent(d.created_at)).sort((a, b) => tsOf(b.created_at) - tsOf(a.created_at)))
const offlineApproved = computed(() => approvedDevices.value.filter((d) => d.connectivity_state !== 'online'))
const offlineWithInstances = computed(() => offlineApproved.value.filter((d) => (d.active_instance_count || 0) > 0))
const staleNetworks = computed(() => (observability.value?.networks || []).filter((n) => n.state === 'stale'))

const busy = computed(() => loading.value || !!loadError.value)

// 待处理事项按优先级排序，条目与文案对齐官方 Dashboard。
const actions = computed(() => {
  const list = []
  const collector = observability.value?.collector
  const collectorStatus = collector?.availability === 'unavailable' ? 'unavailable' : collector?.status || ''
  if (!collector) {
    // 监控摘要不可用时也提示一次，避免用户以为「一切正常」。
    list.push({
      key: 'observability-unavailable',
      title: '暂时无法读取流量与用量摘要。',
      meta: '请前往监控视图查看详情。',
      cta: '打开监控视图',
      to: '/monitor',
      tone: 'critical',
      priority: 95,
    })
  } else if (['failed', 'partial', 'stale', 'idle', 'unavailable'].includes(collectorStatus)) {
    const titles = {
      failed: '流量数据暂未完整更新',
      partial: '部分网络或设备的流量数据未更新',
      stale: '流量数据已过期',
      idle: '暂时没有可用的流量数据',
      unavailable: '暂时无法读取流量与用量摘要。',
    }
    list.push({
      key: 'collector',
      title: titles[collectorStatus],
      meta: '请前往监控视图查看数据更新情况。',
      cta: '打开监控视图',
      to: '/monitor',
      tone: collectorStatus === 'failed' ? 'critical' : 'warning',
      priority: collectorStatus === 'failed' ? 90 : 72,
    })
  }
  if (pendingDevices.value.length > 0) {
    list.push({
      key: 'pending-devices',
      title: `有 ${pendingDevices.value.length} 个设备审批等待处理。`,
      meta: recentPending.value.length > 0
        ? `其中 ${recentPending.value.length} 个在最近 24 小时内到达。`
        : '在完成审批前，这些设备还不能继续接入。',
      cta: '处理设备',
      to: '/devices',
      tone: 'warning',
      priority: 80,
    })
  }
  if (offlineApproved.value.length > 0) {
    list.push({
      key: 'offline-devices',
      title: `有 ${offlineApproved.value.length} 个已批准设备当前离线。`,
      meta: offlineWithInstances.value.length > 0
        ? `其中 ${offlineWithInstances.value.length} 个仍承载活跃网络实例。`
        : '如果这些设备还要继续承载网络，请先检查它们是否恢复在线。',
      cta: '打开设备页',
      to: '/devices',
      tone: 'warning',
      priority: offlineWithInstances.value.length > 0 ? 88 : 70,
    })
  }
  if (staleNetworks.value.length > 0) {
    list.push({
      key: 'stale-networks',
      title: `${staleNetworks.value.length} 个网络的监控数据已过期`,
      meta: '打开监控视图，确认是采集延迟还是网络本身出现异常。',
      cta: '查看监控',
      to: '/monitor',
      tone: 'warning',
      priority: 68,
    })
  }
  return list.sort((a, b) => b.priority - a.priority)
})

let loadSeq = 0
async function load() {
  const tid = session.state.activeTenant
  const seq = ++loadSeq
  if (!tid) {
    networks.value = []
    devices.value = []
    observability.value = null
    loading.value = false
    loadError.value = ''
    return
  }
  loading.value = true
  loadingExtra.value = true
  loadError.value = ''
  observability.value = null
  try {
    const [nets, devs] = await Promise.all([api.networks(tid), api.devices(tid)])
    if (seq !== loadSeq) return
    networks.value = nets
    devices.value = devs
    loading.value = false
  } catch (e) {
    if (seq !== loadSeq) return
    console.error('Failed to load dashboard', e)
    loadError.value = e.message || '加载失败'
    loading.value = false
    loadingExtra.value = false
    return
  }
  try {
    const obs = await api.observability(tid, '24h')
    if (seq === loadSeq) observability.value = obs
  } catch (e) {
    console.error('Failed to load dashboard observability', e)
  } finally {
    if (seq === loadSeq) loadingExtra.value = false
  }
}

let timer = 0
onMounted(() => {
  load()
  // 官方总览会定时刷新采集状态，这里保持同样节奏。
  timer = setInterval(load, 60_000)
})
onBeforeUnmount(() => clearInterval(timer))
</script>

<style scoped>
.dashboard { display: flex; flex-direction: column; gap: 20px; }

.dashboard-summary {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  margin: 0;
  padding: 18px 0;
  border: 1px solid var(--line-subtle);
  border-radius: var(--radius-panel);
  background: var(--surface-card);
}
.dashboard-metric { min-width: 0; padding: 0 24px; border-left: 1px solid var(--line-subtle); }
.dashboard-metric:first-child { border-left: 0; }
.dashboard-metric dt { color: var(--text-muted); font-size: 12px; line-height: 1.5; }
.dashboard-metric dd {
  margin: 7px 0 0;
  color: var(--text-strong);
  font-size: 30px;
  font-weight: 500;
  letter-spacing: -.035em;
  line-height: 1.15;
  font-variant-numeric: tabular-nums;
}
.dashboard-metric--online dd { color: var(--text-accent); }
.dashboard-metric small { color: var(--text-muted); font-size: 17px; font-weight: 400; white-space: nowrap; }

.dashboard-workspace {
  display: grid;
  grid-template-columns: minmax(0, 1.8fr) minmax(280px, 1fr);
  gap: 20px;
  align-items: start;
}
.dashboard-workspace > * { min-width: 0; }

.app-card {
  border: 1px solid var(--line-subtle);
  border-radius: var(--radius-panel);
  background: var(--surface-card);
  box-shadow: var(--shadow-panel);
}
.panel { padding: var(--space-panel); }
.panel-heading {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: var(--space-section);
}
.panel-title { margin: 0; font-size: 15px; font-weight: 600; color: var(--text-main); }

.dashboard-link {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--text-accent);
  font-size: 12px;
  font-weight: 500;
}
.dashboard-link:hover { color: var(--text-main); }
.arrow-svg { width: 12px; height: 12px; flex-shrink: 0; }

.dashboard-networks { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
.dashboard-network {
  min-width: 0;
  display: grid;
  gap: 12px;
  padding: 16px;
  border: 1px solid var(--line-subtle);
  border-radius: 7px;
  transition: background-color .16s ease, border-color .16s ease;
}
.dashboard-network:hover { background: var(--surface-card-soft); border-color: var(--line-accent); }
.dashboard-network__identity { display: flex; align-items: center; gap: 8px; min-width: 0; }
.net-globe {
  flex-shrink: 0;
  width: 16px;
  height: 16px;
  color: var(--text-muted);
}
.dashboard-network__identity strong { min-width: 0; font-size: 14px; font-weight: 500; overflow-wrap: anywhere; }
.dashboard-network__arrow { margin-left: auto; color: var(--text-muted); }
.dashboard-network__details {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  justify-content: space-between;
  gap: 6px 12px;
  color: var(--text-muted);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

.dashboard-attention__list { list-style: none; margin: 0; padding: 0; }
.dashboard-item { display: flex; gap: 10px; padding: 14px 0; border-bottom: 1px solid var(--line-subtle); }
.dashboard-item:first-child { padding-top: 4px; }
.dashboard-item:last-child { padding-bottom: 0; border-bottom: 0; }
.dashboard-item__dot {
  flex: 0 0 5px;
  height: 5px;
  margin-top: 8px;
  border-radius: 50%;
  background: var(--text-muted);
}
.dashboard-item--warning .dashboard-item__dot { background: var(--status-warning-text); }
.dashboard-item--critical .dashboard-item__dot { background: var(--status-error-text); }
.dashboard-item__content { min-width: 0; }
.dashboard-item h3 { margin: 0 0 8px; font-size: 13px; line-height: 1.7; font-weight: 400; overflow-wrap: anywhere; }

.dashboard-clear {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 0 4px;
  color: var(--text-muted);
  font-size: 13px;
}
.clear-dot { color: var(--text-accent); font-size: 16px; }
.dashboard-loading { display: grid; gap: 12px; padding: 12px 0; }

.empty-state { padding: 12px 0 4px; }
.empty-state h3 { margin: 0 0 6px; font-size: 14px; font-weight: 600; }
.empty-state p { margin: 0 0 12px; font-size: 13px; }

@media (max-width: 1000px) {
  .dashboard-workspace { grid-template-columns: minmax(0, 1fr); }
}
@media (max-width: 600px) {
  .dashboard, .dashboard-workspace { gap: 14px; }
  .dashboard-summary { padding: 16px 0; }
  .dashboard-metric { padding: 0 12px; }
  .dashboard-metric dd { font-size: 28px; }
  .dashboard-metric small { font-size: 14px; }
  .dashboard-metric dt { font-size: 11px; }
  .dashboard-networks { grid-template-columns: minmax(0, 1fr); }
  .dashboard-network { padding: 14px; }
}
</style>
