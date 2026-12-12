<template>
  <div>
    <div class="page-title">设备</div>

    <n-grid :cols="4" :x-gap="12" style="margin: 14px 0 18px">
      <n-gi v-for="s in stats" :key="s.label">
        <n-card size="small" :bordered="false" class="stat-card">
          <div class="stat-label">{{ s.label }}</div>
          <div class="stat-value">{{ s.value }}</div>
        </n-card>
      </n-gi>
    </n-grid>

    <n-space style="margin-bottom: 12px">
      <n-button type="primary" @click="showKey = true">创建接入密钥</n-button>
      <n-button :loading="loadingSessions" @click="loadSessions">刷新终端状态</n-button>
    </n-space>

    <n-tabs type="line" v-model:value="tab">
      <n-tab-pane name="devices" :tab="`设备 (${devices.length})`">
        <n-space style="margin-bottom: 12px">
          <n-input v-model:value="search" placeholder="搜索名称、主机名、机器 ID 或标签" style="width: 360px" clearable />
          <n-select v-model:value="filterApproval" :options="approvalOptions" placeholder="审批状态" clearable style="width: 140px" />
          <n-select v-model:value="filterOnline" :options="onlineOptions" placeholder="连接状态" clearable style="width: 140px" />
        </n-space>
        <n-data-table :columns="columns" :data="filtered" :bordered="false" :pagination="{ pageSize: 10 }"
          :row-props="deviceRowProps" :row-class-name="deviceRowClass" :scroll-x="1080" />
      </n-tab-pane>
      <n-tab-pane name="keys" :tab="`设备接入密钥 (${keys.length})`">
        <n-space style="margin-bottom: 12px">
          <n-button type="primary" @click="showKey = true">创建接入密钥</n-button>
        </n-space>
        <n-data-table :columns="keyColumns" :data="keys" :bordered="false" />
      </n-tab-pane>
    </n-tabs>

    <n-modal v-model:show="showTrafficModal" preset="card" :title="'流量历史：' + (trafficTitle || '')" style="width: 720px">
      <n-space style="margin-bottom: 8px">
        <n-radio-group v-model:value="trafficRange" size="small" @update:value="loadTraffic">
          <n-radio-button value="1h">1 小时</n-radio-button>
          <n-radio-button value="24h">24 小时</n-radio-button>
          <n-radio-button value="7d">7 天</n-radio-button>
        </n-radio-group>
      </n-space>
      <n-data-table :columns="trafficColumns" :data="trafficPoints" :bordered="false" size="small" :max-height="360" />
    </n-modal>

    <n-drawer v-model:show="showDetail" :width="720" placement="right">
      <n-drawer-content :title="detail?.device?.display_name || detail?.device?.hostname || '设备详情'" closable>
        <n-spin :show="detailLoading">
          <template v-if="detail">
            <n-space :size="8">
              <n-tag size="small" :bordered="false" :type="detail.session_online ? 'success' : 'default'">
                {{ detail.session_online ? '在线' : '离线' }}
              </n-tag>
              <n-tag size="small" :bordered="false" :type="approveType(detail.device.approval_state)">{{ approveLabel(detail.device.approval_state) }}</n-tag>
              <n-tag v-if="detail.device.tags?.length" size="small" :bordered="false" type="info">{{ detail.device.tags.join(', ') }}</n-tag>
            </n-space>

            <div class="detail-title">设备信息</div>
            <n-descriptions :column="2" bordered size="small" label-placement="left">
              <n-descriptions-item label="主机名">{{ detail.device.hostname }}</n-descriptions-item>
              <n-descriptions-item label="公网 IP">{{ detail.device.public_ip || '-' }}</n-descriptions-item>
              <n-descriptions-item label="Machine ID"><span class="mono" style="font-size:12px">{{ detail.device.machine_id }}</span></n-descriptions-item>
              <n-descriptions-item label="接入密钥">{{ detail.device.enrollment_key_name || '-' }}</n-descriptions-item>
              <n-descriptions-item label="归属成员">{{ detail.device.owner_display_name || detail.device.owner_email || '-' }}</n-descriptions-item>
              <n-descriptions-item label="连接状态">{{ detail.session_online ? '在线' : '离线' }}</n-descriptions-item>
              <n-descriptions-item label="授权状态">{{ approveLabel(detail.device.approval_state) }}</n-descriptions-item>
              <n-descriptions-item label="最近在线">{{ detail.device.last_seen ? new Date(detail.device.last_seen).toLocaleString() : '-' }}</n-descriptions-item>
              <n-descriptions-item label="接入时间">{{ detail.device.created_at ? new Date(detail.device.created_at).toLocaleString() : '-' }}</n-descriptions-item>
              <n-descriptions-item label="24h 流量">{{ fmtBytes(detail.device.usage_24h_bytes) }}</n-descriptions-item>
              <n-descriptions-item label="系统">{{ detail.device.os_distribution || detail.device.os }} {{ detail.device.os_version }}</n-descriptions-item>
              <n-descriptions-item label="客户端版本">{{ detail.device.version || '-' }}</n-descriptions-item>
            </n-descriptions>

            <div class="detail-title">编辑设备</div>
            <n-form label-placement="left" :label-width="88" size="small">
              <n-form-item label="显示名称">
                <n-input v-model:value="editForm.display_name" placeholder="留空则继续使用主机名" />
              </n-form-item>
              <n-form-item label="分组标签">
                <n-dynamic-tags v-model:value="editForm.tags" />
              </n-form-item>
            </n-form>
            <n-space justify="end" style="margin-top: 4px">
              <n-button size="small" @click="resetEdit">取消</n-button>
              <n-button size="small" type="primary" :loading="saving" @click="saveEdit">保存修改</n-button>
            </n-space>

            <div class="detail-title">所在网络（{{ detail.instances.length }}）</div>
            <n-data-table :columns="instanceColumns" :data="detail.instances" :bordered="false" size="small"
              :row-props="instanceRowProps" :row-class-name="instanceRowClass" />
            <div v-if="!detail.instances.length" class="muted" style="font-size:13px">该设备还没有挂载到任何网络。</div>
          </template>
        </n-spin>
        <template #footer>
          <n-space justify="end">
            <n-button v-if="detail" @click="showTrafficFromDetail">流量历史</n-button>
            <n-button @click="showDetail = false">关闭</n-button>
          </n-space>
        </template>
      </n-drawer-content>
    </n-drawer>

    <n-modal v-model:show="showKey" preset="card" title="创建接入密钥" style="width: 420px">
      <n-form>
        <n-form-item label="名称"><n-input v-model:value="keyForm.display_name" placeholder="例如：研发团队" /></n-form-item>
        <n-form-item label="可复用"><n-switch v-model:value="keyForm.reusable" /></n-form-item>
        <n-form-item label="免审批"><n-switch v-model:value="keyForm.pre_approved" /></n-form-item>
      </n-form>
      <template #footer>
        <n-space justify="end">
          <n-button @click="showKey = false">取消</n-button>
          <n-button type="primary" @click="createKey">创建</n-button>
        </n-space>
      </template>
    </n-modal>
  </div>
</template>

<script setup>
import { computed, h, onMounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import { NButton, NTag, NSpace, NDropdown, useMessage, useDialog } from 'naive-ui'
import { api } from '../api/client'
import { session } from '../stores/session'

const message = useMessage()
const dialog = useDialog()
const router = useRouter()
const tab = ref('devices')
const search = ref('')
const filterApproval = ref(null)
const filterOnline = ref(null)
const devices = ref([])
const keys = ref([])
const showKey = ref(false)
const keyForm = reactive({ display_name: '', reusable: true, pre_approved: true })
const liveSet = ref(new Set())
const loadingSessions = ref(false)
const showTrafficModal = ref(false)
const trafficTitle = ref('')
const trafficRange = ref('24h')
const trafficPoints = ref([])
const showDetail = ref(false)
const detail = ref(null)
const detailLoading = ref(false)
const detailDevice = ref(null)
const saving = ref(false)
const editForm = reactive({ display_name: '', tags: [] })

const tid = () => session.state.activeTenant

const statusTag = (s) => {
  const map = { online: ['success', '在线'], offline: ['default', '离线'] }
  const [t, l] = map[s] || ['default', s]
  return h(NTag, { type: t, size: 'small', bordered: false }, { default: () => l })
}
const approveTag = (s) => {
  const map = { approved: ['success', '已授权'], pending: ['warning', '待审批'], rejected: ['error', '已拒绝'] }
  const [t, l] = map[s] || ['default', s]
  return h(NTag, { type: t, size: 'small', bordered: false }, { default: () => l })
}
const approveType = (s) => ({ approved: 'success', pending: 'warning', rejected: 'error' }[s] || 'default')
const approveLabel = (s) => ({ approved: '已授权', pending: '待审批', rejected: '已拒绝' }[s] || s)
// 行内操作按钮：阻止冒泡，避免顺带触发行点击的详情抽屉。
const rowBtn = (fn) => (e) => { e?.stopPropagation?.(); fn() }

const approvalOptions = [
  { label: '已授权', value: 'approved' },
  { label: '待审批', value: 'pending' },
  { label: '已拒绝', value: 'rejected' },
]
const onlineOptions = [
  { label: '在线', value: 'online' },
  { label: '离线', value: 'offline' },
]

const isOnline = (d) => liveSet.value.has(d.machine_id) || d.connectivity_state === 'online'

const stats = computed(() => {
  const online = devices.value.filter(isOnline).length
  const pending = devices.value.filter((d) => d.approval_state === 'pending').length
  return [
    { label: '设备', value: devices.value.length },
    { label: '在线', value: online },
    { label: '待审批', value: pending },
    { label: '接入密钥', value: keys.value.length },
  ]
})

function fmtBytes(n) {
  if (!n) return '--'
  const u = ['B', 'KB', 'MB', 'GB', 'TB']
  let i = 0
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i++ }
  return `${n.toFixed(i ? 1 : 0)} ${u[i]}`
}

// 官方「最后在线」用相对时间（如 23小时前），这里保持一致。
function relativeTime(s) {
  if (!s) return '--'
  const diff = (Date.now() - new Date(s).getTime()) / 1000
  if (diff < 60) return '刚刚'
  if (diff < 3600) return `${Math.floor(diff / 60)}分钟前`
  if (diff < 86400) return `${Math.floor(diff / 3600)}小时前`
  return `${Math.floor(diff / 86400)}天前`
}

// 设备行点击打开详情抽屉。
function deviceRowProps(row) {
  return {
    style: 'cursor: pointer',
    onClick: () => openDevice(row),
  }
}

function deviceRowClass(row) {
  return isOnline(row) ? 'row-online' : ''
}

async function openDevice(r) {
  detailDevice.value = r
  detail.value = null
  showDetail.value = true
  detailLoading.value = true
  try {
    const res = await api.device(tid(), r.id)
    if (res.device && !res.device.owner_display_name) {
      res.device.owner_display_name = r.owner_display_name
      res.device.owner_email = r.owner_email
    }
    detail.value = res
    resetEdit()
  } catch (e) {
    message.error(`加载设备详情失败：${e.message || e}`)
    showDetail.value = false
  } finally {
    detailLoading.value = false
  }
}

function resetEdit() {
  editForm.display_name = detail.value?.device?.display_name || ''
  editForm.tags = [...(detail.value?.device?.tags || [])]
}

async function saveEdit() {
  const d = detail.value?.device
  if (!d) return
  saving.value = true
  try {
    // 官方约定：显示名称留空即回退为主机名，因此清空时提交空串而非 null。
    await api.updateDevice(tid(), d.id, { display_name: editForm.display_name.trim(), tags: editForm.tags })
    message.success('已保存')
    detail.value = await api.device(tid(), d.id)
    resetEdit()
    load()
  } catch (e) {
    message.error(`保存失败：${e.message || e}`)
  } finally {
    saving.value = false
  }
}

function showTrafficFromDetail() {
  if (detailDevice.value) showTraffic(detailDevice.value)
}

// 实例行点击跳转到对应网络的运行状态页。
function instanceRowProps(row) {
  return {
    style: 'cursor: pointer',
    onClick: () => router.push(`/networks/${row.network_id}`),
  }
}

function instanceRowClass(row) {
  return row.status === 'online' ? 'row-online' : ''
}

const instanceColumns = [
  { title: '网络', key: 'network_name', render: (r) => h('div', null, [
    h('div', { style: 'font-weight:600' }, r.network_name || '-'),
    h('div', { class: 'muted mono', style: 'font-size:12px' }, r.ipv4_cidr || ''),
  ]) },
  { title: '虚拟 IP', key: 'ipv4_addr', width: 120, render: (r) => h('span', { class: 'mono' }, r.ipv4_addr) },
  { title: '状态', key: 'status', width: 90, render: (r) => h(NTag, { size: 'small', bordered: false, type: r.status === 'online' ? 'success' : 'default' }, { default: () => (r.status === 'online' ? '运行中' : '离线') }) },
  { title: '24h 流量', key: 'usage_24h_bytes', width: 110, render: (r) => fmtBytes(r.usage_24h_bytes) },
]

function rowMenu(r) {
  const opts = [{ label: '查看详情', key: 'detail' }]
  opts.push({ label: '流量历史', key: 'traffic' })
  if (r.approval_state !== 'approved') opts.push({ label: '批准', key: 'approve' })
  if (r.approval_state !== 'rejected') opts.push({ label: '拒绝', key: 'reject' })
  if (isOnline(r)) opts.push({ label: '强制下线', key: 'kick' })
  opts.push({ type: 'divider', key: 'd1' })
  opts.push({ label: '删除设备', key: 'remove' })
  return opts
}

function onRowMenu(r, key) {
  if (key === 'detail') openDevice(r)
  else if (key === 'traffic') showTraffic(r)
  else if (key === 'approve') approve(r)
  else if (key === 'reject') reject(r)
  else if (key === 'kick') kick(r)
  else if (key === 'remove') remove(r)
}

const columns = [
  { title: '设备', key: 'hostname', minWidth: 200, render: (r) => h('div', null, [
    h('div', { style: 'font-weight:600' }, r.display_name || r.hostname),
    h('div', { class: 'muted', style: 'font-size:12px' }, `${r.os_distribution || r.os || '未知系统'} · ${r.version}`),
  ]) },
  { title: '归属成员', key: 'owner_display_name', width: 120, render: (r) => r.owner_display_name || r.owner_email || '—' },
  { title: '连接状态', key: 'connectivity_state', width: 100, render: (r) => statusTag(isOnline(r) ? 'online' : 'offline') },
  { title: '审批状态', key: 'approval_state', width: 96, render: (r) => approveTag(r.approval_state) },
  { title: '接入密钥', key: 'enrollment_key_name', width: 140, render: (r) => r.enrollment_key_name || '—' },
  { title: '活跃实例', key: 'active_instance_count', width: 90, render: (r) => String(r.active_instance_count ?? 0) },
  { title: '24h 流量', key: 'usage_24h_bytes', width: 100, render: (r) => fmtBytes(r.usage_24h_bytes) },
  { title: '最后在线', key: 'last_seen', width: 110, render: (r) => relativeTime(r.last_seen) },
  { title: '操作', key: 'ops', width: 70, render: (r) => h('span', {
    style: 'display:inline-block',
    onClick: (e) => e.stopPropagation(),
  }, [h(NDropdown, {
    trigger: 'click',
    options: rowMenu(r),
    onSelect: (key) => onRowMenu(r, key),
  }, { default: () => h(NButton, { size: 'tiny', quaternary: true }, { default: () => '•••' }) })]) },
]

const keyColumns = [
  { title: '名称', key: 'display_name' },
  { title: '密钥', key: 'key_code', render: (r) => h('span', { class: 'mono' }, r.key_code) },
  { title: '已用', key: 'used_count' },
  { title: '状态', key: 'lifecycle_state', render: (r) => h(NTag, { size: 'small', type: r.revoked ? 'error' : 'success', bordered: false }, { default: () => (r.revoked ? '已撤销' : '有效') }) },
  { title: '操作', key: 'ops', render: (r) => h(NButton, { size: 'tiny', type: 'error', quaternary: true, disabled: r.revoked, onClick: () => revoke(r) }, { default: () => '撤销' }) },
]

const trafficColumns = [
  { title: '时间', key: 'bucket_start', render: (r) => new Date(r.bucket_start).toLocaleString() },
  { title: '上行', key: 'tx_bytes', render: (r) => fmtBytes(r.tx_bytes) },
  { title: '下行', key: 'rx_bytes', render: (r) => fmtBytes(r.rx_bytes) },
  { title: '合计', key: 'total_bytes', render: (r) => fmtBytes(r.total_bytes) },
]

const filtered = computed(() => {
  let list = devices.value
  if (filterApproval.value) list = list.filter((d) => d.approval_state === filterApproval.value)
  if (filterOnline.value) {
    list = list.filter((d) => (filterOnline.value === 'online' ? isOnline(d) : !isOnline(d)))
  }
  if (!search.value) return list
  const q = search.value.toLowerCase()
  return list.filter((d) => [d.hostname, d.machine_id, d.display_name, ...(d.tags || [])]
    .filter(Boolean).some((v) => String(v).toLowerCase().includes(q)))
})

async function load() {
  const [d, k] = await Promise.all([api.devices(tid()), api.keys(tid())])
  devices.value = d
  keys.value = k
  loadSessions()
}

async function loadSessions() {
  loadingSessions.value = true
  try {
    const res = await api.runtimeSessions(tid())
    liveSet.value = new Set((res.sessions || []).map((s) => s.machine_id))
  } catch {
    liveSet.value = new Set()
  } finally {
    loadingSessions.value = false
  }
}

async function showTraffic(r) {
  trafficTitle.value = r.display_name || r.hostname
  trafficRange.value = '24h'
  showTrafficModal.value = true
  await loadTrafficFor(r)
}
let trafficDeviceId = ''
async function loadTraffic() {
  if (trafficDeviceId) await loadTrafficFor({ id: trafficDeviceId })
}
async function loadTrafficFor(r) {
  trafficDeviceId = r.id
  const res = await api.deviceTraffic(tid(), r.id, trafficRange.value)
  trafficPoints.value = res.points || []
}

function kick(r) {
  dialog.warning({
    title: '强制下线',
    content: `断开 ${r.hostname} 的配置通道？设备可重新发起心跳恢复。`,
    onPositiveClick: async () => {
      await api.kickDevice(tid(), r.id)
      message.success('已断开')
      loadSessions()
    },
  })
}
async function approve(r) { await api.approveDevice(tid(), r.id); message.success('已批准'); load(); if (showDetail.value && detail.value?.device?.id === r.id) openDevice(r) }
async function reject(r) { await api.rejectDevice(tid(), r.id); message.success('已拒绝'); load(); if (showDetail.value && detail.value?.device?.id === r.id) openDevice(r) }
function remove(r) {
  dialog.warning({ title: '删除设备', content: `确定删除 ${r.hostname}？其凭据将被吊销。`, onPositiveClick: async () => {
    await api.deleteDevice(tid(), r.id)
    message.success('已删除')
    if (detail.value?.device?.id === r.id) showDetail.value = false
    load()
  } })
}
function revoke(r) {
  dialog.warning({ title: '撤销密钥', content: `撤销后使用 ${r.key_code} 的设备将无法再加入。`, onPositiveClick: async () => { await api.revokeKey(tid(), r.id); message.success('已撤销'); load() } })
}
async function createKey() {
  await api.createKey(tid(), { ...keyForm })
  message.success('已创建')
  showKey.value = false
  keyForm.display_name = ''
  load()
}
onMounted(load)
</script>

<style scoped>
.stat-card { background: rgba(127,127,127,.06); }
.stat-label { color: rgba(127,127,127,.95); font-size: 12px; }
.stat-value { font-size: 26px; font-weight: 600; line-height: 1.3; }
.detail-title { margin: 18px 0 8px; font-weight: 600; }
:deep(.row-online td:first-child) { box-shadow: inset 3px 0 0 #18a058; }
</style>
