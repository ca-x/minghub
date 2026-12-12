<template>
  <div>
    <div class="page-title">服务穿透</div>
    <p class="muted">
      把 overlay 内的网站、SSH、远程桌面或任意端口暴露给成员。tcp/udp 由源节点在本机监听并转发，
      网站/SSH/远程桌面由控制台经 overlay 网关代理，无需在设备上开放端口。
    </p>

    <n-space align="center" style="margin: 14px 0 16px">
      <n-button type="primary" @click="openCreate">
        <template #icon><n-icon><svg viewBox="0 0 24 24"><path fill="currentColor" d="M11 5h2v6h6v2h-6v6h-2v-6H5v-2h6z"/></svg></n-icon></template>
        添加服务穿透
      </n-button>
      <n-select
        :value="networkFilter || null"
        :options="networkOptions"
        clearable
        placeholder="全部网络"
        style="width: 180px"
        @update:value="setNetworkFilter"
      />
      <span class="muted">服务穿透 {{ rows.length }}</span>
      <div style="flex:1"></div>
      <n-button-group size="small">
        <n-button :type="view === 'table' ? 'primary' : 'default'" @click="view = 'table'">表格视图</n-button>
        <n-button :type="view === 'card' ? 'primary' : 'default'" @click="view = 'card'">卡片视图</n-button>
      </n-button-group>
      <n-button quaternary size="small" :loading="loading" @click="load">刷新</n-button>
    </n-space>

    <n-card v-if="!rows.length" :bordered="false">
      <n-empty description="还没有服务穿透">
        <template #extra><n-button type="primary" @click="openCreate">添加服务穿透</n-button></template>
      </n-empty>
    </n-card>

    <n-card v-else-if="view === 'table'" :bordered="false">
      <n-data-table :columns="columns" :data="rows" :bordered="false" :loading="loading" />
    </n-card>

    <div v-else class="svc-grid">
      <n-card v-for="r in rows" :key="r.id" :bordered="false" class="svc-card">
        <div class="svc-card__head">
          <n-tag size="small" :bordered="false" :type="typeTone(r.type)">{{ typeLabel(r.type) }}</n-tag>
          <n-tag size="small" :bordered="false" :type="statusTone(r)">{{ statusLabel(r) }}</n-tag>
        </div>
        <div class="svc-card__name">{{ r.name }}</div>
        <div class="muted svc-card__addr mono">{{ r.public_url || '—' }}</div>
        <div class="muted svc-card__target mono">{{ targetText(r) }}</div>
        <n-space justify="end" style="margin-top: 12px">
          <n-button size="tiny" :disabled="!r.public_url" @click="openTunnel(r)">打开</n-button>
          <n-button size="tiny" quaternary @click="openEdit(r)">编辑</n-button>
          <n-button size="tiny" quaternary type="error" @click="remove(r)">删除</n-button>
        </n-space>
      </n-card>
    </div>

    <n-modal v-model:show="showEditor" preset="card" :title="editorTitle" style="width: 760px">
      <div v-if="!editing" class="svc-type-picker">
        <div v-for="opt in typeOptions" :key="opt.value" class="svc-type-card" @click="pickType(opt.value)">
          <div class="svc-type-card__label">{{ opt.label }}</div>
          <div class="muted svc-type-card__desc">{{ opt.desc }}</div>
        </div>
      </div>

      <n-form v-if="form.type" label-placement="top">
        <n-form-item label="网络">
          <n-select v-model:value="form.network_id" :options="networkOptions" :disabled="!!editing" @update:value="onNetworkChange" />
        </n-form-item>
        <n-form-item label="服务名称">
          <n-input v-model:value="form.name" :placeholder="namePlaceholder" />
        </n-form-item>
        <n-form-item v-if="form.type === 'http'" label="域名前缀">
          <n-input v-model:value="form.slug" placeholder="docs">
            <template #suffix><span class="muted">{{ slugHint }}</span></template>
          </n-input>
        </n-form-item>

        <div class="svc-section">连接目标</div>
        <n-form-item label="目标类型">
          <n-radio-group v-model:value="form.target_type">
            <n-radio-button value="node">网络实例</n-radio-button>
            <n-radio-button value="subnet_route">子网设备</n-radio-button>
            <n-radio-button value="ip">IP 地址</n-radio-button>
          </n-radio-group>
        </n-form-item>
        <n-form-item v-if="form.target_type === 'node'" label="目标实例">
          <n-select v-model:value="form.node_id" :options="targetNodeOptions" />
        </n-form-item>
        <n-form-item v-if="form.target_type === 'subnet_route'" label="子网路由">
          <n-select v-model:value="form.subnet_route_id" :options="subnetRouteOptions" />
        </n-form-item>
        <n-form-item v-if="form.target_type === 'subnet_route' || form.target_type === 'ip'" label="目标地址">
          <n-input v-model:value="form.target_host" placeholder="10.0.0.12" />
        </n-form-item>
        <n-form-item v-if="form.type === 'http'" label="协议">
          <n-radio-group v-model:value="form.target_scheme">
            <n-radio-button value="http">HTTP</n-radio-button>
            <n-radio-button value="https">HTTPS</n-radio-button>
          </n-radio-group>
        </n-form-item>
        <n-form-item :label="portLabel">
          <n-input-number v-model:value="form.target_port" :min="1" :max="65535" style="width: 160px" />
          <n-space style="margin-left: 12px">
            <n-tag v-for="p in portPresets" :key="p" size="small" :bordered="false" style="cursor:pointer" @click="form.target_port = p">
              {{ p }}
            </n-tag>
          </n-space>
        </n-form-item>

        <template v-if="form.type === 'tcp' || form.type === 'udp'">
          <div class="svc-section">端口转发</div>
          <n-form-item label="源实例（在该设备上监听端口）">
            <n-select v-model:value="form.source_node_id" :options="sourceNodeOptions" />
          </n-form-item>
          <n-form-item label="源端口">
            <n-input-number v-model:value="form.source_port" :min="1" :max="65535" style="width: 160px" />
          </n-form-item>
        </template>

        <div class="svc-section">访问权限</div>
        <n-form-item label="访问方式">
          <n-radio-group v-model:value="form.auth_mode">
            <n-radio-button value="console">成员访问</n-radio-button>
            <n-radio-button value="basic">密码访问</n-radio-button>
          </n-radio-group>
        </n-form-item>
        <template v-if="form.auth_mode === 'basic'">
          <n-form-item label="用户名"><n-input v-model:value="form.basic_auth_username" placeholder="guest" /></n-form-item>
          <n-form-item label="密码"><n-input v-model:value="form.basic_auth_password" type="password" show-password-on="click" placeholder="留空表示不修改" /></n-form-item>
        </template>
        <n-form-item label="可见范围">
          <n-select v-model:value="form.visibility_mode" :options="[
            { label: '全部成员', value: 'all' },
            { label: '指定成员', value: 'selected' },
          ]" />
        </n-form-item>
        <n-form-item v-if="form.visibility_mode === 'selected'" label="成员">
          <n-select v-model:value="form.member_ids" multiple :options="memberOptions" />
        </n-form-item>

        <div v-if="previewURL" class="svc-preview">
          <span class="muted">公开访问地址</span>
          <span class="mono">{{ previewURL }}</span>
        </div>
      </n-form>

      <template #footer>
        <n-space justify="end">
          <n-button @click="showEditor = false">取消</n-button>
          <n-button v-if="form.type" type="primary" :loading="saving" @click="save">保存</n-button>
        </n-space>
      </template>
    </n-modal>

    <n-drawer v-model:show="showDetail" :width="620">
      <n-drawer-content v-if="detail" :title="detail.name" closable>
        <n-descriptions :column="1" label-placement="left" bordered size="small">
          <n-descriptions-item label="类型">{{ typeLabel(detail.type) }}</n-descriptions-item>
          <n-descriptions-item label="状态">
            <n-tag size="small" :bordered="false" :type="statusTone(detail)">{{ statusLabel(detail) }}</n-tag>
          </n-descriptions-item>
          <n-descriptions-item label="公开地址">
            <span class="mono">{{ detail.public_url || '—' }}</span>
          </n-descriptions-item>
          <n-descriptions-item label="目标">
            <span class="mono">{{ targetText(detail) }}</span>
          </n-descriptions-item>
          <n-descriptions-item label="检测">{{ detail.probe_checked_at || '尚未检测' }}</n-descriptions-item>
          <n-descriptions-item v-if="detail.last_error" label="错误">{{ detail.last_error }}</n-descriptions-item>
        </n-descriptions>
        <n-space style="margin-top: 16px">
          <n-button type="primary" :disabled="!detail.public_url" @click="openTunnel(detail)">打开</n-button>
          <n-button :loading="probingId === detail.id" @click="probe(detail)">立即检测</n-button>
          <n-button @click="openEdit(detail)">编辑</n-button>
        </n-space>
      </n-drawer-content>
    </n-drawer>

    <n-modal v-model:show="showTerminal" preset="card" :title="`终端 · ${termTunnel?.name || ''}`" style="width: 860px">
      <SshTerminal v-if="termTunnel" :tid="tid()" :tunnel="termTunnel" />
      <template #footer>
        <n-space justify="end"><n-button @click="showTerminal = false">关闭</n-button></n-space>
      </template>
    </n-modal>

    <n-modal v-model:show="showRDP" preset="card" :title="`远程桌面 · ${rdpTunnel?.name || ''}`" style="width: 560px">
      <n-alert type="info" :bordered="false">
        地址：<span class="mono">{{ rdpTunnel?.public_host || rdpTunnel?.target_host }}:{{ rdpTunnel?.target_port }}</span>
        <br />用系统远程桌面客户端连接该地址即可（需通过 overlay 或已开放端口）。
      </n-alert>
      <template #footer>
        <n-space justify="end"><n-button @click="showRDP = false">关闭</n-button></n-space>
      </template>
    </n-modal>
  </div>
</template>

<script setup>
import { computed, h, onMounted, reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { NButton, NSpace, NTag, useDialog, useMessage } from 'naive-ui'
import { api, basePath } from '../api/client'
import { session } from '../stores/session'
import SshTerminal from '../components/SshTerminal.vue'

const message = useMessage()
const dialog = useDialog()
const route = useRoute()
const router = useRouter()
const tid = () => session.state.activeTenant

const allRows = ref([])
const networkFilter = computed(() => typeof route.query.network_id === 'string' ? route.query.network_id : '')
const rows = computed(() => networkFilter.value
  ? allRows.value.filter((row) => row.network_id === networkFilter.value)
  : allRows.value)
const loading = ref(false)
const view = ref('table')
const networks = ref([])
const nodes = ref([])
const subnetRoutes = ref([])
const members = ref([])

const showEditor = ref(false)
const showDetail = ref(false)
const detail = ref(null)
const editing = ref(null)
const saving = ref(false)
const probingId = ref('')
const showTerminal = ref(false)
const showRDP = ref(false)
const termTunnel = ref(null)
const rdpTunnel = ref(null)

const emptyForm = () => ({
  network_id: '', type: '', name: '', slug: '', source_node_id: '', source_port: 0,
  target_type: 'node', node_id: '', subnet_route_id: '', target_host: '',
  target_scheme: 'http', target_port: 80, auth_mode: 'console',
  basic_auth_username: '', basic_auth_password: '', visibility_mode: 'all', member_ids: [],
})
const form = reactive(emptyForm())

const typeOptions = [
  { value: 'http', label: '网站服务', desc: '通过控制台代理访问内部网站' },
  { value: 'ssh', label: 'SSH 终端', desc: '浏览器内直接打开终端' },
  { value: 'rdp', label: '远程桌面', desc: '打开 Windows 远程桌面' },
  { value: 'tcp', label: '端口转发', desc: '在源设备上监听并转发 TCP 端口' },
  { value: 'udp', label: 'UDP 转发', desc: '转发 DNS、游戏等 UDP 服务' },
]

const editorTitle = computed(() => {
  if (editing.value) return `编辑${typeLabel(form.type)}`
  if (!form.type) return '选择服务类型'
  return `添加${typeLabel(form.type)}`
})

const namePlaceholder = computed(() => ({
  http: '例如：内部文档站点', ssh: '例如：生产跳板机', rdp: '例如：财务桌面', tcp: '例如：数据库端口', udp: '例如：DNS 转发',
}[form.type] || '服务名称'))

const portLabel = computed(() => ({
  http: '服务端口', ssh: 'SSH 端口', rdp: 'RDP 端口', tcp: '目标端口', udp: '目标端口',
}[form.type] || '端口'))

const portPresets = computed(() => ({
  http: [80, 443, 8080, 3000], ssh: [22], rdp: [3389], tcp: [80, 443, 5432, 3306, 6379], udp: [53, 123, 51820],
}[form.type] || []))

const networkOptions = computed(() => networks.value.map((n) => ({ label: n.name, value: n.id })))
const sourceNodeOptions = computed(() => nodes.value.map((n) => ({ label: `${n.hostname} · ${n.ipv4_addr}`, value: n.id })))
const targetNodeOptions = computed(() => nodes.value.map((n) => ({ label: `${n.hostname} · ${n.ipv4_addr}`, value: n.id })))
const subnetRouteOptions = computed(() => subnetRoutes.value.map((s) => ({ label: `${s.cidr} · ${s.description || '子网路由'}`, value: s.id })))
const memberOptions = computed(() => members.value.map((m) => ({ label: m.user?.display_name || m.user_id, value: m.user_id })))

const slugHint = computed(() => (form.slug ? `${form.slug.length} / 63` : '3-63 个字符'))
const previewURL = computed(() => {
  if (!editing.value?.public_url || !form.slug) return editing.value?.public_url || ''
  return editing.value.public_url.replace(editing.value.slug, form.slug)
})

function typeLabel(t) {
  return { http: '网站服务', ssh: 'SSH 终端', rdp: '远程桌面', tcp: '端口转发', udp: 'UDP 转发' }[t] || t
}
function typeTone(t) {
  return { http: 'info', ssh: 'success', rdp: 'warning', tcp: 'default', udp: 'default' }[t] || 'default'
}
function statusLabel(r) {
  if (r.status === 'error') return '配置失败'
  if (r.status !== 'active') return '配置中'
  if (r.type === 'tcp' || r.type === 'udp') return '转发已配置'
  if (r.probe_status === 'responding') return '服务有响应'
  if (r.probe_status === 'failed') return '服务无响应'
  return '待验证'
}
function statusTone(r) {
  if (r.status === 'error' || (r.status === 'active' && r.probe_status === 'failed')) return 'error'
  if (r.status === 'active' && r.probe_status === 'responding') return 'success'
  return 'warning'
}
function targetText(r) {
  const host = r.target_host || ''
  return `${r.target_scheme || r.type}://${host}:${r.target_port}`
}

const columns = [
  { title: '服务', key: 'name', render: (r) => h('div', null, [
    h('div', { style: 'font-weight:600' }, r.name),
    h('div', { class: 'muted', style: 'font-size:12px' }, typeLabel(r.type)),
  ]) },
  { title: '公开地址', key: 'public_url', render: (r) => h('span', { class: 'mono' }, r.public_url || '—') },
  { title: '目标', key: 'target', render: (r) => h('span', { class: 'mono muted' }, targetText(r)) },
  { title: '状态', key: 'status', width: 120, render: (r) => h(NTag, { size: 'small', bordered: false, type: statusTone(r) }, { default: () => statusLabel(r) }) },
  {
    title: '操作', key: 'ops', width: 210,
    render: (r) => h(NSpace, null, [
      h(NButton, { size: 'tiny', disabled: !r.public_url, onClick: () => openTunnel(r) }, { default: () => '打开' }),
      h(NButton, { size: 'tiny', quaternary: true, onClick: () => { detail.value = r; showDetail.value = true } }, { default: () => '详情' }),
      h(NButton, { size: 'tiny', quaternary: true, onClick: () => openEdit(r) }, { default: () => '编辑' }),
      h(NButton, { size: 'tiny', quaternary: true, type: 'error', onClick: () => remove(r) }, { default: () => '删除' }),
    ]),
  },
]

async function load() {
  loading.value = true
  try {
    const [tunnels, nets, mem] = await Promise.all([api.serviceTunnels(tid()), api.networks(tid()), api.members(tid())])
    allRows.value = tunnels || []
    networks.value = nets || []
    members.value = mem || []
  } finally {
    loading.value = false
  }
}

function setNetworkFilter(networkId) {
  router.replace({ query: { ...route.query, network_id: networkId || undefined } })
}

async function onNetworkChange(nid) {
  form.node_id = ''
  form.source_node_id = ''
  subnetRoutes.value = []
  nodes.value = []
  if (!nid) return
  const [ns, sr] = await Promise.all([api.nodes(tid(), nid), api.subnetRoutes(tid(), nid)])
  nodes.value = ns || []
  subnetRoutes.value = sr || []
  if (!form.node_id && nodes.value.length) form.node_id = nodes.value[0].id
}

function resetForm() {
  Object.assign(form, emptyForm())
  const selected = networks.value.find((network) => network.id === networkFilter.value)
  form.network_id = selected?.id || networks.value[0]?.id || ''
}

async function openCreate() {
  editing.value = null
  resetForm()
  showEditor.value = true
  if (form.network_id) await onNetworkChange(form.network_id)
}

async function pickType(type) {
  form.type = type
  form.target_scheme = type === 'http' ? 'http' : type
  form.target_port = ({ http: 80, ssh: 22, rdp: 3389, tcp: 80, udp: 53 })[type] || 80
  if (type === 'tcp' || type === 'udp') form.source_port = form.target_port
}

async function openEdit(r) {
  editing.value = r
  Object.assign(form, emptyForm(), {
    network_id: r.network_id, type: r.type, name: r.name, slug: r.slug,
    source_node_id: r.source_node_id || '', source_port: r.source_port || 0,
    target_type: r.target_type, node_id: r.node_id || '', subnet_route_id: r.subnet_route_id || '',
    target_host: r.target_host, target_scheme: r.target_scheme, target_port: r.target_port,
    auth_mode: r.auth_mode, basic_auth_username: r.basic_auth_username || '',
    visibility_mode: (r.visibility?.mode) || 'all', member_ids: r.visibility?.member_ids || [],
  })
  subnetRoutes.value = []
  nodes.value = []
  showEditor.value = true
  await onNetworkChange(r.network_id)
}

async function save() {
  if (!form.name.trim()) { message.warning('请填写服务名称'); return }
  const body = {
    network_id: form.network_id, type: form.type, name: form.name.trim(), slug: form.slug.trim(),
    source_node_id: form.source_node_id, source_port: Number(form.source_port) || 0,
    target_type: form.target_type, node_id: form.node_id, subnet_route_id: form.subnet_route_id,
    target_host: form.target_host.trim(), target_scheme: form.target_scheme,
    target_port: Number(form.target_port) || 0, auth_mode: form.auth_mode,
    basic_auth_username: form.basic_auth_username, basic_auth_password: form.basic_auth_password,
    visibility: { mode: form.visibility_mode, tags: [], member_ids: form.visibility_mode === 'selected' ? form.member_ids : [] },
  }
  saving.value = true
  try {
    if (editing.value) await api.updateServiceTunnel(tid(), editing.value.id, body)
    else await api.createServiceTunnel(tid(), form.network_id, body)
    message.success('已保存')
    showEditor.value = false
    await load()
  } catch (e) {
    message.error(e.message || '保存失败')
  } finally {
    saving.value = false
  }
}

function remove(r) {
  dialog.warning({
    title: '删除服务穿透',
    content: `确定删除「${r.name}」吗？`,
    onPositiveClick: async () => {
      try {
        await api.deleteServiceTunnel(tid(), r.id)
        message.success('已删除')
        await load()
      } catch (e) {
        message.error(e.message || '删除失败')
      }
    },
  })
}

async function probe(r) {
  probingId.value = r.id
  try {
    const updated = await api.probeServiceTunnel(tid(), r.id)
    Object.assign(r, updated)
    if (detail.value && detail.value.id === r.id) detail.value = updated
    message.success(statusLabel(updated))
  } catch (e) {
    message.error(e.message || '检测失败')
  } finally {
    probingId.value = ''
  }
}

function openTunnel(r) {
  if (!r.public_url) return
  const local = `${basePath}/api/v1/tenants/${tid()}/service-tunnels/${r.id}/open/`
  if (r.type === 'http') window.open(local, '_blank')
  else if (r.type === 'ssh') { termTunnel.value = r; showTerminal.value = true }
  else if (r.type === 'rdp') { rdpTunnel.value = r; showRDP.value = true }
  else message.info(r.public_url)
}

onMounted(load)
</script>

<style scoped>
.svc-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(300px, 1fr)); gap: 16px; }
.svc-card__head { display: flex; gap: 8px; }
.svc-card__name { font-weight: 600; margin-top: 10px; }
.svc-card__addr, .svc-card__target { font-size: 12px; margin-top: 4px; word-break: break-all; }
.svc-type-picker { display: grid; grid-template-columns: repeat(2, 1fr); gap: 12px; }
.svc-type-card { border: 1px solid #e5e7eb; border-radius: 10px; padding: 14px; cursor: pointer; transition: border-color .15s; }
.svc-type-card:hover { border-color: #18a058; }
.svc-type-card__label { font-weight: 600; }
.svc-type-card__desc { font-size: 12px; margin-top: 4px; }
.svc-section { font-weight: 600; margin: 18px 0 10px; padding-top: 10px; border-top: 1px solid #f0f1f3; }
.svc-preview { background: #f6f8f7; border-radius: 8px; padding: 10px 12px; display: flex; flex-direction: column; gap: 4px; }
</style>
