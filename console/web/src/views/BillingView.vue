<template>
  <div>
    <div class="page-title">计费</div>
    <p class="muted">本自然月的网络流量和工作区资源使用情况。</p>

    <n-grid :cols="5" :x-gap="16" :y-gap="12" style="margin: 16px 0">
      <n-gi>
        <n-card :bordered="false" size="small">
          <div class="muted">本月用量</div>
          <div class="bill-stat">{{ fmtBytes(overview.traffic?.total_bytes) }}</div>
          <div class="muted" style="font-size:12px">全部网络合计</div>
        </n-card>
      </n-gi>
      <n-gi>
        <n-card :bordered="false" size="small">
          <div class="muted">发送流量</div>
          <div class="bill-stat">{{ fmtBytes(overview.traffic?.tx_bytes) }}</div>
          <div class="muted" style="font-size:12px">所有网络合计</div>
        </n-card>
      </n-gi>
      <n-gi>
        <n-card :bordered="false" size="small">
          <div class="muted">接收流量</div>
          <div class="bill-stat">{{ fmtBytes(overview.traffic?.rx_bytes) }}</div>
          <div class="muted" style="font-size:12px">所有网络合计</div>
        </n-card>
      </n-gi>
      <n-gi>
        <n-card :bordered="false" size="small">
          <div class="muted">中继转发流量</div>
          <div class="bill-stat">{{ fmtBytes(overview.traffic?.billable_bytes) }}</div>
          <div class="muted" style="font-size:12px">来源：中继转发流量</div>
        </n-card>
      </n-gi>
      <n-gi>
        <n-card :bordered="false" size="small">
          <div class="muted">最后采样</div>
          <div class="bill-stat">{{ fmtTime(overview.traffic?.last_sample_at) }}</div>
          <div class="muted" style="font-size:12px">每 2 分钟采集一次</div>
        </n-card>
      </n-gi>
    </n-grid>

    <n-card :bordered="false" title="资源用量" style="margin-bottom: 16px">
      <n-grid :cols="4" :x-gap="16" :y-gap="16">
        <n-gi v-for="item in usageItems" :key="item.label">
          <div class="muted">{{ item.label }}</div>
          <div class="bill-usage">{{ item.value }}</div>
        </n-gi>
      </n-grid>
    </n-card>

    <n-card :bordered="false" title="网络流量">
      <n-data-table :columns="columns" :data="overview.networks || []" :bordered="false" size="small" />
    </n-card>
  </div>
</template>

<script setup>
import { computed, h, onMounted, ref, watch } from 'vue'
import { api } from '../api/client'
import { session } from '../stores/session'
import { fmtBytes } from '../api/format'

const tid = () => session.state.activeTenant
const overview = ref({})

const usageItems = computed(() => {
  const u = overview.value.usage || {}
  return [
    { label: '网络', value: u.networks ?? 0 },
    { label: '节点', value: u.nodes ?? 0 },
    { label: '成员', value: u.members ?? 0 },
    { label: '服务穿透', value: u.service_tunnels ?? 0 },
  ]
})

const columns = [
  { title: '网络', key: 'name', render: (r) => h('div', null, [
    h('div', { style: 'font-weight:600' }, r.name),
    h('div', { class: 'muted', style: 'font-size:12px' }, r.network_id),
  ]) },
  { title: '总流量', key: 'total_bytes', render: (r) => fmtBytes(r.total_bytes) },
  { title: '发送', key: 'tx_bytes', render: (r) => fmtBytes(r.tx_bytes) },
  { title: '接收', key: 'rx_bytes', render: (r) => fmtBytes(r.rx_bytes) },
  { title: '中继流量', key: 'relay_bytes', render: (r) => fmtBytes(r.relay_bytes) },
  { title: '最后采样', key: 'last_usage_at', render: (r) => fmtTime(r.last_usage_at) },
]

function fmtTime(v) {
  if (!v) return '—'
  const d = new Date(v)
  if (Number.isNaN(d.getTime())) return v
  return d.toLocaleString()
}

async function load() {
  overview.value = (await api.billingOverview(tid())) || {}
}

onMounted(load)
watch(() => session.state.activeTenant, load)
</script>

<style scoped>
.bill-stat { font-size: 22px; font-weight: 600; margin: 4px 0; }
.bill-usage { font-size: 20px; font-weight: 600; margin-top: 4px; }
@media (max-width: 900px) {
  :deep(.n-grid) { grid-template-columns: repeat(2, minmax(0, 1fr)) !important; }
}
@media (max-width: 520px) {
  :deep(.n-grid) { grid-template-columns: minmax(0, 1fr) !important; }
}
</style>
