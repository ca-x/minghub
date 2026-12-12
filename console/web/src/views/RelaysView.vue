<template>
  <div>
    <div class="page-title">自建中继</div>
    <p class="muted">
      登记并运维中继节点。健康状态通过 TCP 探测得出；「接入材料」给出可直接执行的安装脚本与 systemd 单元，
      中继会以相同 network_name/secret 加入目标网络，从而为节点转发流量。
      默认走 UDP 11010（开销最低、NAT 穿透最好），TCP 兼容性最强；WSS 需要在中继前置 TLS 反代，吞吐与延迟不如 UDP/TCP。
    </p>
    <n-space style="margin-bottom: 16px">
      <n-button type="primary" @click="openCreate">新增中继节点</n-button>
      <n-button :loading="probing" @click="probe">全部探测</n-button>
      <n-button quaternary @click="load">刷新</n-button>
    </n-space>

    <n-card :bordered="false">
      <n-data-table :columns="columns" :data="rows" :bordered="false" :loading="loading" />
    </n-card>

    <n-modal v-model:show="showForm" preset="card" :title="editing ? '编辑中继节点' : '新增中继节点'" style="width: 520px">
      <n-form label-placement="left" label-width="110">
        <n-form-item label="名称"><n-input v-model:value="form.name" placeholder="relay-ningbo-1" /></n-form-item>
        <n-form-item label="区域"><n-input v-model:value="form.region" placeholder="cn-ningbo" /></n-form-item>
        <n-form-item label="公网地址"><n-input v-model:value="form.host" placeholder="42.193.122.117" /></n-form-item>
        <n-form-item label="中继协议">
          <n-select v-model:value="form.protocol" :options="protoOptions" style="width:100%" />
        </n-form-item>
        <n-form-item label="中继端口"><n-input-number v-model:value="form.relay_port" style="width:100%" /></n-form-item>
        <n-form-item v-if="form.protocol === 'ws' || form.protocol === 'wss'" label="WS 端口">
          <n-input-number v-model:value="form.ws_port" style="width:100%" placeholder="0 表示与中继端口相同" />
        </n-form-item>
        <n-form-item label="关联网络">
          <n-select v-model:value="form.network_name" :options="networkOptions" clearable placeholder="选择网络（可选）" />
        </n-form-item>
        <n-form-item label="启用"><n-switch v-model:value="form.enabled" /></n-form-item>
      </n-form>
      <template #footer>
        <n-space justify="end">
          <n-button @click="showForm = false">取消</n-button>
          <n-button type="primary" @click="save">保存</n-button>
        </n-space>
      </template>
    </n-modal>

    <n-modal v-model:show="showEnroll" preset="card" title="中继接入材料" style="width: 760px">
      <n-tabs type="line">
        <n-tab-pane name="script" tab="一键脚本">
          <n-alert type="info" :bordered="false" style="margin-bottom: 10px">
            在目标机以 root 执行：<span class="mono">bash -c "$(curl -fsSL {{ enrollURL }})"</span>
          </n-alert>
          <n-input type="textarea" :value="enroll?.install_script" :rows="16" readonly />
        </n-tab-pane>
        <n-tab-pane name="toml" tab="relay.toml">
          <n-input type="textarea" :value="enroll?.toml" :rows="16" readonly />
        </n-tab-pane>
        <n-tab-pane name="unit" tab="systemd">
          <n-input type="textarea" :value="enroll?.systemd_unit" :rows="12" readonly />
        </n-tab-pane>
      </n-tabs>
    </n-modal>
  </div>
</template>

<script setup>
import { computed, h, onMounted, reactive, ref } from 'vue'
import { NButton, NSpace, NTag, useMessage, useDialog } from 'naive-ui'
import { api } from '../api/client'
import { session } from '../stores/session'

const message = useMessage()
const dialog = useDialog()
const rows = ref([])
const loading = ref(false)
const probing = ref(false)
const showForm = ref(false)
const showEnroll = ref(false)
const editing = ref(null)
const enroll = ref(null)
const enrollURL = ref('')
const networks = ref([])

const protoOptions = [
  { label: 'UDP（默认，开销最低）', value: 'udp' },
  { label: 'TCP', value: 'tcp' },
  { label: 'WSS（经反代 TLS）', value: 'wss' },
  { label: 'WS（明文）', value: 'ws' },
  { label: 'QUIC', value: 'quic' },
]
const blank = () => ({ name: '', region: '', host: '', protocol: 'udp', relay_port: 11010, ws_port: 0, network_name: '', enabled: true })
const form = reactive(blank())

const networkOptions = computed(() => networks.value.map((n) => ({ label: n.name, value: n.network_name })))

function healthTag(r) {
  const type = r.health_state === 'healthy' ? 'success' : (r.health_state === 'unhealthy' ? 'error' : 'warning')
  return h(NTag, { size: 'small', type, bordered: false }, { default: () => r.health_hint })
}

// listenURL 展示该中继实际生效的接入地址（协议 + 端口），与下发给客户端的 peer_urls 一致。
function listenURL(r) {
  const proto = (r.protocols && r.protocols[0]) || 'udp'
  const port = (proto === 'ws' || proto === 'wss') && r.ws_port ? r.ws_port : r.relay_port
  return `${proto}://${r.host}:${port}`
}

const columns = [
  { title: '节点', key: 'name', render: (r) => h('div', null, [
    h('div', { style: 'font-weight:600' }, r.name),
    h('div', { class: 'mono muted', style: 'font-size:12px' }, listenURL(r)),
    h('div', { class: 'muted', style: 'font-size:12px' }, r.region || '-'),
  ]) },
  { title: '协议', key: 'protocols', width: 76, render: (r) => h(NTag, { size: 'small', bordered: false, type: 'info' }, { default: () => ((r.protocols && r.protocols[0]) || 'udp').toUpperCase() }) },
  { title: '状态', key: 'health_state', width: 110, render: (r) => h('div', null, [
    healthTag(r),
    r.last_checked ? h('div', { class: 'muted', style: 'font-size:12px;margin-top:2px' }, `${r.latency_ms}ms`) : null,
  ]) },
  { title: '操作', key: 'ops', width: 200, render: (r) => h(NSpace, { size: 4, wrap: false }, [
    h(NButton, { size: 'tiny', onClick: () => openEnroll(r) }, { default: () => '接入材料' }),
    h(NButton, { size: 'tiny', quaternary: true, onClick: () => openEdit(r) }, { default: () => '编辑' }),
    h(NButton, { size: 'tiny', type: 'error', quaternary: true, onClick: () => del(r) }, { default: () => '删除' }),
  ]) },
]

async function load() {
  loading.value = true
  try {
    rows.value = await api.relayNodes()
    const tid = session.state.activeTenant
    if (tid) networks.value = await api.networks(tid)
  } finally {
    loading.value = false
  }
}

function openCreate() {
  editing.value = null
  Object.assign(form, blank())
  showForm.value = true
}

function openEdit(r) {
  editing.value = r
  Object.assign(form, {
    name: r.name, region: r.region, host: r.host,
    protocol: (r.protocols && r.protocols[0]) || 'udp',
    relay_port: r.relay_port, ws_port: r.ws_port,
    network_name: r.network_name || '', enabled: r.enabled,
  })
  showForm.value = true
}

async function save() {
  if (!form.host) return message.warning('请填写公网地址')
  const { protocol, ...rest } = form
  const payload = { ...rest, protocols: [protocol] }
  if (editing.value) await api.updateRelayNode(editing.value.id, payload)
  else await api.createRelayNode(payload)
  message.success('已保存')
  showForm.value = false
  load()
}

async function probe() {
  probing.value = true
  try {
    const res = await api.probeRelayNodes()
    const bad = res.results.filter((x) => x.health_state === 'unhealthy').length
    const unknown = res.results.filter((x) => x.health_state === 'unknown').length
    const hinted = res.results.find((x) => x.hint)
    if (hinted) message.warning(hinted.hint)
    else if (bad) message.warning(`探测完成，${bad} 个不可达`)
    else if (unknown) message.info(`${unknown} 个 UDP/QUIC 中继无法主动确认（需由节点实际连通验证）`)
    else message.success('全部可用')
    load()
  } finally {
    probing.value = false
  }
}

async function openEnroll(r) {
  enroll.value = await api.relayNodeEnrollment(r.id)
  enrollURL.value = `${location.origin}${api.base}/api/v1/infra/relay-nodes/${r.id}/install.sh?token=${encodeURIComponent(enroll.value.join_token)}`
  showEnroll.value = true
}

function del(r) {
  dialog.warning({
    title: '删除中继节点',
    content: `删除 ${r.name}？已部署的中继需在目标机自行停用。`,
    onPositiveClick: async () => { await api.deleteRelayNode(r.id); message.success('已删除'); load() },
  })
}

onMounted(load)
</script>
