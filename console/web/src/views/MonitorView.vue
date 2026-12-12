<template>
  <div>
    <div class="page-title">监控视图</div>

    <section class="obs-controls">
      <div class="obs-field">
        <span>网络范围</span>
        <n-select v-model:value="networkId" :options="networkOptions" style="width: 240px" clearable
          placeholder="全部网络" @update:value="onScopeChange" />
      </div>
      <div class="obs-field">
        <span>时间范围</span>
        <n-select v-model:value="range" :options="rangeOptions" style="width: 150px" @update:value="load" />
      </div>
      <div class="obs-field">
        <span>采样粒度</span>
        <n-select v-model:value="resolution" :options="resolutionOptions" style="width: 150px" @update:value="load" />
      </div>
      <n-button v-if="networkId" @click="clearScope">清除聚焦</n-button>
      <n-button secondary :loading="loading" @click="load">刷新</n-button>
      <button class="obs-health" :data-tone="healthTone" @click="tab = 'collector'">
        <span class="obs-health__dot" />
        <span>{{ healthLabel }}</span>
        <span class="obs-health__time">· 覆盖率 {{ data.summary?.coverage_percent ?? 0 }}%</span>
        <span v-if="data.summary?.last_collected_at" class="obs-health__time">
          · 最近采样 {{ fmtTime(data.summary.last_collected_at) }}
        </span>
        <span class="obs-health__arrow">›</span>
      </button>
    </section>

    <n-tabs v-model:value="tab" type="line" class="page-tabs" @update:value="onTabChange">
      <n-tab-pane name="networks" tab="网络">
        <n-grid :cols="24" :x-gap="16" :y-gap="16">
          <n-grid-item :span="16">
            <n-card :bordered="false" class="app-panel">
              <template #header>
                <div class="panel-head">
                  <div>
                    <div class="panel-title">{{ scopeName || '全部网络' }}</div>
                    <div class="muted small">使用上方筛选器切换当前范围。</div>
                  </div>
                  <n-button v-if="networkId" text type="primary" @click="openNetwork">打开网络（{{ scopeName }}）</n-button>
                </div>
              </template>
              <div class="obs-metrics">
                <div v-for="m in netMetrics" :key="m.label" class="obs-metric">
                  <span>{{ m.label }}</span>
                  <strong>{{ m.value }}</strong>
                </div>
              </div>
              <div class="trend-head">
                <span class="muted small">{{ trendNote }}</span>
                <n-tag v-if="partialSeries" size="small" type="warning" :bordered="false">部分趋势点暂缺</n-tag>
              </div>
              <div ref="chartEl" class="trend-chart" />
              <div class="trend-summary">
                <div><span class="muted small">时间窗口</span><div>{{ windowLabel }}</div></div>
                <div><span class="muted small">分辨率</span><div>{{ data.granularity || '-' }}</div></div>
                <div><span class="muted small">采样完整度</span><div>{{ completeness }}</div></div>
                <div><span class="muted small">RX 峰值</span><div>{{ fmtRate(peak.rx) }}</div></div>
                <div><span class="muted small">TX 峰值</span><div>{{ fmtRate(peak.tx) }}</div></div>
                <div><span class="muted small">中继总流量 峰值</span><div>{{ fmtRate(peak.relay) }}</div></div>
              </div>
              <div class="muted small" style="margin-top: 8px">缺失点表示该时间段还没有可用数据，不代表流量为零。</div>
            </n-card>
          </n-grid-item>
          <n-grid-item :span="8">
            <n-card :bordered="false" class="app-panel">
              <template #header><div class="panel-title">流量排行</div></template>
              <n-radio-group v-model:value="rankMode" size="small" style="margin-bottom: 12px">
                <n-radio-button value="device">设备</n-radio-button>
                <n-radio-button value="node">实例</n-radio-button>
                <n-radio-button value="relay">平台组件</n-radio-button>
              </n-radio-group>
              <n-empty v-if="!rankItems.length" size="small" description="当前范围内暂无流量数据" />
              <div v-else class="rank-list">
                <div v-for="it in rankItems" :key="it.key" class="rank-item" :title="it.hint">
                  <div class="rank-head">
                    <div class="rank-copy">
                      <strong>{{ it.label }}</strong>
                      <span class="muted small">{{ it.sub }}</span>
                    </div>
                    <strong class="rank-value">{{ fmtBytes(it.value) }}</strong>
                  </div>
                  <div class="rank-bar"><div class="rank-fill" :style="{ width: it.pct + '%' }" /></div>
                </div>
              </div>
            </n-card>
          </n-grid-item>
        </n-grid>
      </n-tab-pane>

      <n-tab-pane name="devices" tab="设备">
        <n-card :bordered="false" class="app-panel">
          <template #header><div class="panel-title">设备历史</div></template>
          <n-empty v-if="!deviceRanks.length" description="当前范围内暂无设备流量数据" />
          <div v-else class="device-grid">
            <div v-for="d in deviceRanks" :key="d.device_id" class="device-card"
              :class="{ active: selectedDevice === d.device_id }" @click="selectDevice(d)">
              <div class="device-card__head">
                <strong>{{ d.display_name || d.hostname }}</strong>
                <span class="muted small">{{ fmtBytes(d.total_bytes) }}</span>
              </div>
              <n-tag size="small" :bordered="false" :type="d.connectivity_state === 'online' ? 'success' : 'default'">
                {{ d.connectivity_state === 'online' ? '在线' : '离线' }}
              </n-tag>
              <div class="muted small">
                最后采集 {{ d.last_collected_at ? fmtTime(d.last_collected_at) : '-' }} ·
                {{ d.active_instance_count || 0 }} 个网络实例
              </div>
            </div>
          </div>
          <template v-if="selectedDevice">
            <div class="obs-metrics" style="margin-top: 18px">
              <div v-for="m in deviceMetrics" :key="m.label" class="obs-metric">
                <span>{{ m.label }}</span>
                <strong>{{ m.value }}</strong>
              </div>
            </div>
            <div class="trend-head">
              <span class="muted small">{{ deviceTrendNote }}</span>
              <n-tag v-if="devicePartial" size="small" type="warning" :bordered="false">部分趋势点暂缺</n-tag>
            </div>
            <div ref="deviceChartEl" class="trend-chart" />
          </template>
        </n-card>
      </n-tab-pane>

      <n-tab-pane name="pairs" tab="实例对流量">
        <n-card :bordered="false" class="app-panel">
          <template #header>
            <div class="panel-head">
              <div>
                <div class="panel-title">实例对实例流量</div>
                <div class="muted small">查看所选网络内节点之间的发送与接收流量。</div>
              </div>
              <n-space :size="8" align="center">
                <n-select v-model:value="sourceNodeId" :options="sourceOptions" style="width: 240px" clearable filterable
                  placeholder="全部源节点" :disabled="!networkId" @update:value="loadPairs" />
                <n-select v-model:value="targetNodeId" :options="targetOptions" style="width: 240px" clearable filterable
                  placeholder="全部目标节点" :disabled="!networkId || !sourceNodeId" @update:value="loadPairs" />
              </n-space>
            </div>
          </template>

          <n-empty v-if="!networkId" description="请先选择网络：节点对节点流量视图需要先限定到一个网络。" />
          <n-alert v-else-if="pairError" type="error" show-icon>{{ pairError }}</n-alert>
          <div v-else-if="pairLoading" class="muted">正在加载实例对流量…</div>
          <template v-else>
            <n-empty v-if="!pairData?.pairs?.length" description="当前时间窗口内没有可显示的节点对流量。" />
            <template v-else>
              <div v-if="sourceNodeId" class="obs-metrics">
                <div class="obs-metric"><span>TX</span><strong>{{ fmtBytes(pairData.summary?.tx_bytes) }}</strong></div>
                <div class="obs-metric"><span>RX</span><strong>{{ fmtBytes(pairData.summary?.rx_bytes) }}</strong></div>
                <div class="obs-metric"><span>窗口总量</span><strong>{{ fmtBytes(pairData.summary?.total_bytes) }}</strong></div>
                <div class="obs-metric"><span>最后采集</span><strong>{{ fmtTime(pairData.summary?.last_collected_at) }}</strong></div>
              </div>
              <div v-if="sourceNodeId" class="trend-head">
                <span class="muted small">{{ pairTrendNote }}</span>
                <n-tag v-if="pairPartial" size="small" type="warning" :bordered="false">部分趋势点暂缺</n-tag>
              </div>
              <div v-if="sourceNodeId" ref="pairChartEl" class="trend-chart" />
              <n-data-table :columns="pairColumns" :data="pairData.pairs" :bordered="false" size="small"
                :row-key="(r) => r.source.node_id + ':' + r.target.node_id" />
            </template>
          </template>
        </n-card>
      </n-tab-pane>

      <n-tab-pane name="collector" tab="采集状态">
        <n-card :bordered="false" class="app-panel">
          <template #header><div class="panel-title">采集状态</div></template>
          <n-grid :cols="24" :x-gap="16" :y-gap="16">
            <n-grid-item :span="8">
              <div class="obs-metrics" style="grid-template-columns: 1fr">
                <div class="obs-metric"><span>覆盖率</span><strong>{{ data.summary?.coverage_percent ?? 0 }}%</strong></div>
                <div class="obs-metric"><span>当前状态</span><strong>{{ healthLabel }}</strong></div>
                <div class="obs-metric"><span>目标数</span><strong>{{ collector.last_run_target_count ?? 0 }}</strong></div>
                <div class="obs-metric"><span>成功</span><strong>{{ collector.last_run_success_count ?? 0 }}</strong></div>
                <div class="obs-metric"><span>跳过</span><strong>{{ collector.last_run_skipped_count ?? 0 }}</strong></div>
                <div class="obs-metric"><span>失败</span><strong>{{ collector.last_run_failure_count ?? 0 }}</strong></div>
                <div class="obs-metric"><span>最近开始时间</span><strong>{{ fmtTime(collector.last_run_started_at) }}</strong></div>
                <div class="obs-metric"><span>最近结束时间</span><strong>{{ fmtTime(collector.last_run_finished_at) }}</strong></div>
              </div>
            </n-grid-item>
            <n-grid-item :span="16">
              <div class="panel-title" style="margin-bottom: 8px">概览</div>
              <div class="muted small" style="margin-bottom: 12px">{{ collectorBanner }}</div>
              <div class="panel-title" style="margin-bottom: 8px">最近运行</div>
              <n-empty v-if="!collector.recent_runs?.length" size="small" description="还没有采集记录" />
              <div v-else class="collector-runs">
                <div v-for="(run, i) in collector.recent_runs" :key="i" class="collector-run">
                  <div class="run-head">
                    <n-tag size="small" :bordered="false" :type="runTagType(run.status)">{{ runLabel(run.status) }}</n-tag>
                    <span class="muted small">{{ fmtTime(run.started_at) }}</span>
                  </div>
                  <div class="muted small">
                    成功 {{ run.success_count }} / 失败 {{ run.failure_count }} / 跳过 {{ run.skipped_count }} / 目标 {{ run.target_count }}
                  </div>
                </div>
              </div>
              <div class="panel-title" style="margin: 16px 0 8px">最近错误样本</div>
              <div v-if="!collector.error_samples?.length" class="muted small">最近一次采集中没有记录错误样本。</div>
              <div v-for="(e, i) in collector.error_samples" :key="i" class="collector-error">{{ e }}</div>
            </n-grid-item>
          </n-grid>
        </n-card>
      </n-tab-pane>
    </n-tabs>
  </div>
</template>

<script setup>
import { computed, h, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { NTag, useMessage } from 'naive-ui'
import * as echarts from 'echarts'
import { api } from '../api/client'
import { session } from '../stores/session'

const route = useRoute()
const router = useRouter()
const message = useMessage()

const tid = () => session.state.activeTenant
const tab = ref(route.query.tab || 'networks')
const range = ref(route.query.range || '6h')
const resolution = ref(route.query.resolution || 'auto')
const networkId = ref(route.query.network_id || '')
const sourceNodeId = ref(route.query.source_node_id || '')
const targetNodeId = ref(route.query.target_node_id || '')

const loading = ref(false)
const data = reactive({ summary: {}, collector: {}, networks: [], series: [], granularity: '' })
const networks = ref([])
const nodes = ref([])
const rankMode = ref('device')
const selectedDevice = ref('')
const deviceHistory = ref(null)
const deviceHistoryLoading = ref(false)
const pairData = ref(null)
const pairLoading = ref(false)
const pairError = ref('')
const chartEl = ref(null)
const deviceChartEl = ref(null)
const pairChartEl = ref(null)
let chart = null
let deviceChart = null
let pairChart = null

const rangeOptions = [
  { label: '最近 1 小时', value: '1h' },
  { label: '最近 6 小时', value: '6h' },
  { label: '最近 24 小时', value: '24h' },
  { label: '最近 7 天', value: '7d' },
  { label: '最近 30 天', value: '30d' },
]
const resolutionOptions = [
  { label: 'Auto', value: 'auto' },
  { label: 'Fine · 5m', value: '5m' },
  { label: 'Balanced · 15m', value: '15m' },
  { label: 'Overview · 1h', value: '1h' },
]

const networkOptions = computed(() => networks.value.map((n) => ({ label: n.name, value: n.id })))
const scopeName = computed(() => networks.value.find((n) => n.id === networkId.value)?.name || '')
const sourceOptions = computed(() => nodes.value.map((n) => ({
  label: `${n.hostname} · ${n.instance_id || n.id}`,
  value: n.id,
})))
const targetOptions = computed(() => nodes.value
  .filter((n) => n.id !== sourceNodeId.value)
  .map((n) => ({ label: `${n.hostname} · ${n.instance_id || n.id}`, value: n.id })))

// ---------- 格式化 ----------
function fmtBytes(n) {
  if (!n) return '0 B'
  const u = ['B', 'KB', 'MB', 'GB', 'TB']
  let i = 0
  let v = n
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++ }
  return `${v.toFixed(i ? 1 : 0)} ${u[i]}`
}
function fmtRate(bytesPerPoint) {
  if (!bytesPerPoint) return '0 B/s'
  return `${fmtBytes(Math.round(bytesPerPoint / 300))}/s`
}
function fmtTime(s) {
  if (!s) return '-'
  const d = new Date(s)
  if (Number.isNaN(d.getTime())) return '-'
  return d.toLocaleString('zh-CN', { hour12: false })
}
function runLabel(s) {
  return { succeeded: '成功', success: '成功', running: '运行中', partial: '部分可用', stale: '陈旧', failed: '失败', unavailable: '不可用', idle: '空闲' }[s] || s || '-'
}
function runTagType(s) {
  if (s === 'succeeded' || s === 'success') return 'success'
  if (s === 'running') return 'info'
  if (s === 'failed') return 'error'
  if (s === 'partial' || s === 'stale' || s === 'unavailable') return 'warning'
  return 'default'
}

// ---------- 头部健康度 ----------
const collector = computed(() => data.collector || {})
const healthTone = computed(() => {
  const s = collector.value.status
  if (s === 'success' || s === 'succeeded') return 'success'
  if (s === 'failed') return 'critical'
  if (s === 'running') return 'success'
  if (!s || s === 'idle') return 'warning'
  return 'warning'
})
const healthLabel = computed(() => {
  const s = collector.value.status
  if (s === 'success' || s === 'succeeded') return '采集 · 正常'
  if (s === 'running') return '采集 · 运行中'
  if (s === 'partial') return '采集 · 部分可用'
  if (s === 'stale') return '采集 · 已过期'
  if (s === 'failed') return '采集 · 异常'
  if (s === 'idle') return '采集 · 空闲'
  return '采集 · 未知'
})
const collectorBanner = computed(() => {
  const s = collector.value.status
  if (s === 'running') return '当前有流量采集任务正在运行。部分总量可能会在任务结束后再次更新。'
  if (s === 'success' || s === 'succeeded') return '最近一轮采集已完成，数据为当前最新。'
  if (s === 'partial') return '部分目标未能采集（多为离线节点），其余数据已更新。'
  if (s === 'stale') return '采集结果已过期，请确认节点与配置服务器是否可达。'
  if (s === 'failed') return '最近一轮采集失败，请检查配置服务器 internal API 与节点会话。'
  return '还没有可用的采集记录。'
})

// ---------- 网络页 ----------
const netMetrics = computed(() => {
  const s = data.summary || {}
  return [
    { label: '当前范围流量', value: fmtBytes(s.total_bytes) },
    { label: '发送 · TX', value: fmtBytes(s.tx_bytes) },
    { label: '接收 · RX', value: fmtBytes(s.rx_bytes) },
    { label: '当前范围计费流量', value: fmtBytes(s.billable_bytes) },
  ]
})
const partialSeries = computed(() => data.series?.some((p) => !p.has_sample))
const trendNote = computed(() => {
  if (!data.series?.length) return '当前时间范围暂时没有可展示的趋势点。'
  if (partialSeries.value) return '部分趋势点暂缺（该时间段还没有可用数据）。'
  return ''
})
const completeness = computed(() => {
  const total = data.series?.length || 0
  if (!total) return '-'
  const have = data.series.filter((p) => p.has_sample).length
  return `${Math.round((have / total) * 100)}% · ${have} / ${total}`
})
const peak = computed(() => {
  let tx = 0; let rx = 0; let relay = 0
  for (const p of data.series || []) {
    tx = Math.max(tx, p.tx_bytes || 0)
    rx = Math.max(rx, p.rx_bytes || 0)
    relay = Math.max(relay, p.relay_bytes || 0)
  }
  return { tx, rx, relay }
})
const windowLabel = computed(() => {
  if (!data.series?.length) return '-'
  return `${fmtTime(data.series[0].bucket_start)} - ${fmtTime(data.series[data.series.length - 1].bucket_start)}`
})

const rankItems = computed(() => {
  let list = []
  if (rankMode.value === 'device') {
    list = (data.top_devices || []).map((d) => ({
      key: d.device_id,
      label: d.display_name || d.hostname,
      sub: `${d.connectivity_state === 'online' ? '在线' : '离线'} · ${d.active_instance_count || 0} 个实例`,
      value: d.total_bytes || 0,
      hint: `${fmtBytes(d.tx_bytes)} TX / ${fmtBytes(d.rx_bytes)} RX`,
    }))
  } else if (rankMode.value === 'node') {
    list = (data.top_nodes || []).map((n) => ({
      key: n.node_id,
      label: n.hostname,
      sub: n.network_name,
      value: n.total_bytes || 0,
      hint: `${fmtBytes(n.tx_bytes)} TX / ${fmtBytes(n.rx_bytes)} RX`,
    }))
  } else {
    list = (data.relay_nodes || []).map((r) => ({
      key: r.relay_node_id,
      label: r.name,
      sub: r.region || r.host,
      value: r.total_bytes || 0,
      hint: `${r.host} · ${r.health_state}`,
    }))
  }
  const max = Math.max(...list.map((i) => i.value), 0)
  return list.map((i) => ({ ...i, pct: max > 0 ? Math.max(6, Math.round((i.value / max) * 100)) : 0 }))
})

// ---------- 设备页 ----------
const deviceRanks = computed(() => data.top_devices || [])
const deviceMetrics = computed(() => {
  const d = deviceRanks.value.find((x) => x.device_id === selectedDevice.value)
  if (!d) return []
  return [
    { label: '窗口流量', value: fmtBytes(d.total_bytes) },
    { label: '发送 · TX', value: fmtBytes(d.tx_bytes) },
    { label: '接收 · RX', value: fmtBytes(d.rx_bytes) },
    { label: '最后采集', value: fmtTime(d.last_collected_at) },
  ]
})
const devicePartial = computed(() => deviceHistory.value?.points?.some((p) => !p.has_sample))
const deviceTrendNote = computed(() => {
  if (!selectedDevice.value) return '选择一个设备查看其流量趋势。'
  if (!deviceHistory.value?.points?.length) return '该设备在当前范围暂时没有趋势点。'
  return ''
})

// ---------- 实例对 ----------
const pairPartial = computed(() => pairData.value?.series?.some((p) => !p.has_sample))
const pairTrendNote = computed(() => {
  if (!sourceNodeId.value) return ''
  if (!pairData.value?.series?.some((p) => p.has_sample)) return '所选节点对在当前时间范围暂时没有可展示的趋势点。'
  return ''
})

const pairColumns = [
  { title: '源节点', key: 'source', minWidth: 200, render: (r) => h('div', null, [
    h('strong', null, r.source.hostname || '-'),
    h('div', { class: 'muted small mono' }, r.source.instance_id || ''),
  ]) },
  { title: '目标节点', key: 'target', minWidth: 200, render: (r) => h('div', null, [
    h('strong', null, r.target.hostname || '-'),
    h('div', { class: 'muted small mono' }, r.target.instance_id || ''),
  ]) },
  { title: 'TX', key: 'tx_bytes', width: 120, render: (r) => fmtBytes(r.tx_bytes) },
  { title: 'RX', key: 'rx_bytes', width: 120, render: (r) => fmtBytes(r.rx_bytes) },
  { title: '总用量', key: 'total_bytes', width: 120, render: (r) => fmtBytes(r.total_bytes) },
  { title: '操作', key: 'actions', width: 100, render: (r) => h('a', {
    class: 'pair-inspect',
    onClick: () => { sourceNodeId.value = r.source.node_id; targetNodeId.value = r.target.node_id; loadPairs() },
  }, '查看') },
]

// ---------- 数据加载 ----------
async function loadNetworks() {
  if (!tid()) return
  networks.value = await api.networks(tid())
}

async function load() {
  const tenant = tid()
  if (!tenant) return
  loading.value = true
  try {
    const res = await api.observability(tenant, range.value, {
      network_id: networkId.value || undefined,
      resolution: resolution.value === 'auto' ? undefined : resolution.value,
    })
    Object.assign(data, {
      summary: res.summary || {},
      collector: res.collector || {},
      networks: res.networks || [],
      series: res.series || [],
      granularity: res.granularity || '',
      top_devices: res.top_devices || [],
      top_nodes: res.top_nodes || [],
      relay_nodes: res.relay_nodes || [],
    })
    await nextTick()
    renderTrend()
    if (selectedDevice.value) renderDeviceTrend()
  } catch (e) {
    message.error(`加载监控数据失败：${e.message || e}`)
  } finally {
    loading.value = false
  }
  syncQuery()
}

async function loadNodes() {
  if (!tid() || !networkId.value) { nodes.value = []; return }
  nodes.value = await api.nodes(tid(), networkId.value)
}

async function loadPairs() {
  if (!tid() || !networkId.value) { pairData.value = null; return }
  pairLoading.value = true
  pairError.value = ''
  try {
    pairData.value = await api.pairTraffic(tid(), {
      network_id: networkId.value,
      range: range.value,
      resolution: resolution.value === 'auto' ? undefined : resolution.value,
      source_node_id: sourceNodeId.value || undefined,
      target_node_id: targetNodeId.value || undefined,
    })
  } catch (e) {
    pairError.value = e.message || String(e)
    pairData.value = null
  } finally {
    pairLoading.value = false
  }
  await nextTick()
  renderPairTrend()
  syncQuery()
}

function renderPairTrend() {
  if (!sourceNodeId.value || !pairChartEl.value) return
  pairChart = pairChart || echarts.init(pairChartEl.value)
  const s = seriesToPoints(pairData.value?.series || [])
  pairChart.setOption({
    color: ['#0f7b6c', '#155e75'],
    grid: { left: 60, right: 20, top: 30, bottom: 36 },
    tooltip: { trigger: 'axis', valueFormatter: (v) => (v == null ? '暂无数据' : fmtBytes(v)) },
    legend: { data: ['TX', 'RX'], right: 0, top: 0, textStyle: { fontSize: 11 } },
    xAxis: { type: 'category', data: s.xs, axisLabel: { formatter: (v) => String(v).slice(5, 16).replace('T', ' '), hideOverlap: true } },
    yAxis: { type: 'value', axisLabel: { formatter: (v) => fmtBytes(v) }, splitLine: { lineStyle: { color: 'rgba(127,127,127,.15)' } } },
    series: [
      { name: 'TX', type: 'line', smooth: true, showSymbol: false, areaStyle: { opacity: 0.14 }, connectNulls: false, data: s.tx },
      { name: 'RX', type: 'line', smooth: true, showSymbol: false, connectNulls: false, data: s.rx },
    ],
  }, true)
  pairChart.resize()
}

async function selectDevice(d) {
  selectedDevice.value = d.device_id
  deviceHistoryLoading.value = true
  try {
    const res = await api.deviceTraffic(tid(), d.device_id, range.value)
    deviceHistory.value = { points: res.points || [] }
  } catch (e) {
    message.error(`加载设备历史失败：${e.message || e}`)
    deviceHistory.value = null
  } finally {
    deviceHistoryLoading.value = false
    await nextTick()
    renderDeviceTrend()
  }
}

function onScopeChange() {
  sourceNodeId.value = ''
  targetNodeId.value = ''
  pairData.value = null
  load()
  loadNodes()
}
function clearScope() {
  networkId.value = ''
  onScopeChange()
}
function onTabChange(name) {
  if (name === 'pairs') { loadNodes(); loadPairs() }
  syncQuery()
}
function openNetwork() {
  if (networkId.value) router.push(`/networks/${networkId.value}`)
}
let syncing = false
function syncQuery() {
  const q = { tab: tab.value, range: range.value }
  if (resolution.value !== 'auto') q.resolution = resolution.value
  if (networkId.value) q.network_id = networkId.value
  if (sourceNodeId.value) q.source_node_id = sourceNodeId.value
  if (targetNodeId.value) q.target_node_id = targetNodeId.value
  syncing = true
  router.replace({ query: q }).finally(() => { syncing = false })
}

// 地址栏 query 是唯一事实来源：外部跳转（例如从总览的「查看监控」进入
// ?tab=collector）时同步到本地状态，避免同路由内导航不重建组件导致状态不更新。
watch(() => route.query, async (q) => {
  if (syncing) return
  const nextTab = ['networks', 'devices', 'pairs', 'collector'].includes(q.tab) ? q.tab : 'networks'
  const nextRange = q.range || '6h'
  const nextRes = q.resolution || 'auto'
  const nextNet = q.network_id || ''
  const nextSource = q.source_node_id || ''
  const nextTarget = q.target_node_id || ''
  const changed = nextTab !== tab.value || nextRange !== range.value || nextRes !== resolution.value ||
    nextNet !== networkId.value || nextSource !== sourceNodeId.value || nextTarget !== targetNodeId.value
  if (!changed) return
  tab.value = nextTab
  range.value = nextRange
  resolution.value = nextRes
  networkId.value = nextNet
  sourceNodeId.value = nextSource
  targetNodeId.value = nextTarget
  await load()
  if (tab.value === 'pairs') { await loadNodes(); await loadPairs() }
  if (tab.value === 'devices' && selectedDevice.value) {
    const d = deviceRanks.value.find((x) => x.device_id === selectedDevice.value)
    if (d) await selectDevice(d)
  }
}, { deep: true })

// ---------- 图表 ----------
function seriesToPoints(list, txKey = 'tx_bytes', rxKey = 'rx_bytes', relayKey = 'relay_bytes') {
  return {
    xs: list.map((p) => p.bucket_start || p.timestamp),
    tx: list.map((p) => (p.has_sample === false ? null : p[txKey] || 0)),
    rx: list.map((p) => (p.has_sample === false ? null : p[rxKey] || 0)),
    relay: list.map((p) => (p.has_sample === false ? null : p[relayKey] || 0)),
  }
}

function renderTrend() {
  if (!chartEl.value) return
  chart = chart || echarts.init(chartEl.value)
  const s = seriesToPoints(data.series || [])
  chart.setOption({
    color: ['#0f7b6c', '#155e75', '#d97706'],
    grid: { left: 60, right: 20, top: 36, bottom: 46 },
    tooltip: { trigger: 'axis', valueFormatter: (v) => (v == null ? '暂无数据' : fmtBytes(v)) },
    legend: { data: ['TX', 'RX', '中继'], right: 0, top: 0, textStyle: { fontSize: 11 } },
    xAxis: { type: 'category', data: s.xs, axisLabel: { formatter: (v) => String(v).slice(5, 16).replace('T', ' '), hideOverlap: true } },
    yAxis: { type: 'value', axisLabel: { formatter: (v) => fmtBytes(v) }, splitLine: { lineStyle: { color: 'rgba(127,127,127,.15)' } } },
    series: [
      { name: 'TX', type: 'line', smooth: true, showSymbol: false, areaStyle: { opacity: 0.14 }, connectNulls: false, data: s.tx },
      { name: 'RX', type: 'line', smooth: true, showSymbol: false, areaStyle: { opacity: 0.1 }, connectNulls: false, data: s.rx },
      { name: '中继', type: 'line', smooth: true, showSymbol: false, connectNulls: false, data: s.relay },
    ],
  }, true)
  chart.resize()
}

function renderDeviceTrend() {
  if (!deviceChartEl.value) return
  deviceChart = deviceChart || echarts.init(deviceChartEl.value)
  const s = seriesToPoints(deviceHistory.value?.points || [])
  deviceChart.setOption({
    color: ['#0f7b6c', '#155e75'],
    grid: { left: 60, right: 20, top: 30, bottom: 36 },
    tooltip: { trigger: 'axis', valueFormatter: (v) => (v == null ? '暂无数据' : fmtBytes(v)) },
    legend: { data: ['TX', 'RX'], right: 0, top: 0, textStyle: { fontSize: 11 } },
    xAxis: { type: 'category', data: s.xs, axisLabel: { formatter: (v) => String(v).slice(5, 16).replace('T', ' '), hideOverlap: true } },
    yAxis: { type: 'value', axisLabel: { formatter: (v) => fmtBytes(v) }, splitLine: { lineStyle: { color: 'rgba(127,127,127,.15)' } } },
    series: [
      { name: 'TX', type: 'line', smooth: true, showSymbol: false, areaStyle: { opacity: 0.14 }, connectNulls: false, data: s.tx },
      { name: 'RX', type: 'line', smooth: true, showSymbol: false, connectNulls: false, data: s.rx },
    ],
  }, true)
  deviceChart.resize()
}

function onResize() {
  chart && chart.resize()
  deviceChart && deviceChart.resize()
  pairChart && pairChart.resize()
}

onMounted(async () => {
  await loadNetworks()
  await load()
  if (tab.value === 'pairs') { await loadNodes(); await loadPairs() }
  window.addEventListener('resize', onResize)
})
onBeforeUnmount(() => {
  window.removeEventListener('resize', onResize)
  chart && chart.dispose()
  deviceChart && deviceChart.dispose()
  pairChart && pairChart.dispose()
})
</script>

<style scoped>
.obs-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 12px 24px;
  padding: 14px 16px;
  margin: 14px 0 12px;
  border: 1px solid var(--line-subtle);
  border-radius: 12px;
  background: var(--surface-card);
}
.obs-field { display: flex; align-items: center; gap: 8px; }
.obs-field > span { color: var(--text-muted); font-size: 12px; white-space: nowrap; }
.obs-health {
  display: flex; flex-wrap: wrap; align-items: center; gap: 8px;
  margin-left: auto; border: 0; background: none; cursor: pointer;
  color: var(--text-muted); font-size: 12px; padding: 4px 0;
}
.obs-health:hover { color: var(--text-accent); }
.obs-health__dot { width: 6px; height: 6px; border-radius: 50%; background: var(--text-muted); }
.obs-health[data-tone='success'] .obs-health__dot { background: #38a169; }
.obs-health[data-tone='warning'] .obs-health__dot { background: #d99a32; }
.obs-health[data-tone='critical'] .obs-health__dot { background: #db5d68; }

.app-panel { border: 1px solid var(--line-subtle); border-radius: 10px; background: var(--surface-card); }
.panel-head { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; }
.panel-title { font-size: 15px; font-weight: 600; }
.small { font-size: 12px; }

.obs-metrics {
  display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 16px;
  padding: 6px 0 20px; margin-bottom: 12px; border-bottom: 1px solid var(--line-subtle);
}
.obs-metric { display: grid; gap: 7px; min-width: 0; }
.obs-metric span { font-size: 12px; color: var(--text-muted); }
.obs-metric strong {
  font-size: clamp(18px, 1.6vw, 24px); font-weight: 600;
  color: var(--text-strong); font-variant-numeric: tabular-nums;
}

.trend-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-height: 22px; }
.trend-chart { width: 100%; height: 300px; margin: 8px 0; }
.trend-summary { display: flex; flex-wrap: wrap; gap: 8px 28px; font-size: 13px; }
.trend-summary span { display: block; margin-bottom: 2px; }

.rank-list { display: flex; flex-direction: column; gap: 4px; }
.rank-item { display: flex; flex-direction: column; gap: 8px; padding: 10px 0; border-bottom: 1px solid var(--line-subtle); }
.rank-item:last-child { border-bottom: 0; }
.rank-head { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; }
.rank-copy { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.rank-copy > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.rank-value { font-variant-numeric: tabular-nums; flex-shrink: 0; }
.rank-bar { height: 4px; border-radius: 999px; background: rgba(127,127,127,.18); overflow: hidden; }
.rank-fill { height: 100%; border-radius: inherit; background: linear-gradient(90deg, #0f7b6c, #155e75); }

.device-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(240px, 1fr)); gap: 12px; }
.device-card {
  display: grid; gap: 8px; padding: 14px; border: 1px solid var(--line-subtle);
  border-radius: 10px; cursor: pointer; background: var(--surface-card);
}
.device-card:hover, .device-card.active { border-color: var(--line-accent); background: rgba(15,123,108,.06); }
.device-card__head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.device-card :deep(.n-tag) { justify-self: start; width: fit-content; }

.collector-runs { display: grid; gap: 0; }
.collector-run { padding: 12px 0; border-bottom: 1px solid var(--line-subtle); }
.run-head { display: flex; align-items: center; gap: 10px; margin-bottom: 4px; }
.collector-error { color: var(--status-error-text); font-size: 12px; word-break: break-all; }
:deep(.pair-inspect) { color: var(--text-accent); cursor: pointer; font-size: 12px; }

@media (max-width: 1000px) {
  .obs-metrics { grid-template-columns: repeat(2, minmax(0, 1fr)); }
}
</style>
