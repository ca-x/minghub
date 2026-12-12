<template>
  <div>
    <div class="page-title">问题反馈</div>
    <p class="muted">提交使用问题或建议，所有工单都会记录在当前工作区。</p>

    <n-space align="center" style="margin: 16px 0">
      <n-button type="primary" @click="openCreate">新建工单</n-button>
      <n-button quaternary :loading="loading" @click="load">刷新</n-button>
      <div style="flex:1"></div>
      <n-select v-model:value="statusFilter" :options="statusOptions" style="width: 140px" @update:value="load" />
    </n-space>

    <n-card :bordered="false">
      <n-data-table v-if="tickets.length" :columns="columns" :data="tickets" :bordered="false" size="small" />
      <n-empty v-else description="还没有问题反馈" />
    </n-card>

    <n-modal v-model:show="showCreate" preset="card" title="新建工单" style="width: 620px">
      <n-form label-placement="top">
        <n-form-item label="标题"><n-input v-model:value="form.subject" placeholder="简要描述问题" /></n-form-item>
        <n-form-item label="类型">
          <n-select v-model:value="form.category" :options="categoryOptions" />
        </n-form-item>
        <n-form-item label="优先级">
          <n-select v-model:value="form.priority" :options="priorityOptions" />
        </n-form-item>
        <n-form-item label="详细描述">
          <n-input v-model:value="form.body" type="textarea" :rows="6" placeholder="补充复现步骤、设备、网络等信息" />
        </n-form-item>
      </n-form>
      <template #footer>
        <n-space justify="end">
          <n-button @click="showCreate = false">取消</n-button>
          <n-button type="primary" :loading="saving" @click="create">提交</n-button>
        </n-space>
      </template>
    </n-modal>

    <n-drawer v-model:show="showDetail" :width="640">
      <n-drawer-content v-if="detail" :title="detail.subject" closable>
        <n-descriptions :column="2" label-placement="left" bordered size="small">
          <n-descriptions-item label="状态">{{ statusLabel(detail.status) }}</n-descriptions-item>
          <n-descriptions-item label="优先级">{{ priorityLabel(detail.priority) }}</n-descriptions-item>
          <n-descriptions-item label="类型">{{ categoryLabel(detail.category) }}</n-descriptions-item>
          <n-descriptions-item label="创建时间">{{ fmtTime(detail.created_at) }}</n-descriptions-item>
        </n-descriptions>

        <div class="ticket-thread">
          <div v-for="(m, i) in detail.messages || []" :key="i" class="ticket-msg">
            <div class="ticket-msg__head">
              <strong>{{ m.author_type === 'staff' ? '支持团队' : (m.author_name || '我') }}</strong>
              <span class="muted">{{ fmtTime(m.created_at) }}</span>
            </div>
            <div class="ticket-msg__body">{{ m.body }}</div>
          </div>
        </div>

        <n-input v-model:value="reply" type="textarea" :rows="3" placeholder="补充说明…" style="margin-top: 12px" />
        <n-space justify="end" style="margin-top: 8px">
          <n-button v-if="detail.status !== 'closed'" quaternary @click="closeTicket">关闭工单</n-button>
          <n-button type="primary" :loading="replying" @click="sendReply">回复</n-button>
        </n-space>
      </n-drawer-content>
    </n-drawer>
  </div>
</template>

<script setup>
import { h, onMounted, reactive, ref, watch } from 'vue'
import { NButton, NTag, useMessage } from 'naive-ui'
import { api } from '../api/client'
import { session } from '../stores/session'

const message = useMessage()
const tid = () => session.state.activeTenant
const tickets = ref([])
const loading = ref(false)
const statusFilter = ref('all')
const showCreate = ref(false)
const showDetail = ref(false)
const detail = ref(null)
const reply = ref('')
const saving = ref(false)
const replying = ref(false)

const form = reactive({ subject: '', category: 'other', priority: 'normal', body: '' })
const statusOptions = [
  { label: '全部状态', value: 'all' },
  { label: '待处理', value: 'open' },
  { label: '处理中', value: 'pending' },
  { label: '已解决', value: 'resolved' },
  { label: '已关闭', value: 'closed' },
]
const categoryOptions = [
  { label: '使用问题', value: 'usage' },
  { label: '连接故障', value: 'connectivity' },
  { label: '计费', value: 'billing' },
  { label: '其他', value: 'other' },
]
const priorityOptions = [
  { label: '普通', value: 'normal' },
  { label: '较高', value: 'high' },
  { label: '紧急', value: 'urgent' },
]

function statusLabel(s) { return { open: '待处理', pending: '处理中', resolved: '已解决', closed: '已关闭' }[s] || s }
function statusTone(s) { return { open: 'warning', pending: 'info', resolved: 'success', closed: 'default' }[s] || 'default' }
function priorityLabel(p) { return { normal: '普通', high: '较高', urgent: '紧急' }[p] || p }
function categoryLabel(c) { return { usage: '使用问题', connectivity: '连接故障', billing: '计费', other: '其他' }[c] || c }
function fmtTime(v) { if (!v) return '—'; const d = new Date(v); return Number.isNaN(d.getTime()) ? v : d.toLocaleString() }

const columns = [
  { title: '标题', key: 'subject', render: (r) => h('a', { style: 'font-weight:600;cursor:pointer', onClick: () => openDetail(r) }, r.subject) },
  { title: '类型', key: 'category', width: 110, render: (r) => categoryLabel(r.category) },
  { title: '状态', key: 'status', width: 100, render: (r) => h(NTag, { size: 'small', bordered: false, type: statusTone(r.status) }, { default: () => statusLabel(r.status) }) },
  { title: '优先级', key: 'priority', width: 90, render: (r) => priorityLabel(r.priority) },
  { title: '创建时间', key: 'created_at', width: 170, render: (r) => fmtTime(r.created_at) },
  { title: '', key: 'ops', width: 80, render: (r) => h(NButton, { size: 'tiny', quaternary: true, onClick: () => openDetail(r) }, { default: () => '查看' }) },
]

async function load() {
  loading.value = true
  try {
    const res = await api.supportTickets(tid(), statusFilter.value)
    tickets.value = res.tickets || []
  } finally {
    loading.value = false
  }
}

function openCreate() {
  Object.assign(form, { subject: '', category: 'other', priority: 'normal', body: '' })
  showCreate.value = true
}

async function create() {
  if (!form.subject.trim()) { message.warning('请填写标题'); return }
  saving.value = true
  try {
    await api.createSupportTicket(tid(), { ...form })
    message.success('已提交')
    showCreate.value = false
    await load()
  } catch (e) {
    message.error(e.message || '提交失败')
  } finally {
    saving.value = false
  }
}

async function openDetail(r) {
  detail.value = await api.supportTicket(tid(), r.id)
  reply.value = ''
  showDetail.value = true
}

async function sendReply() {
  if (!reply.value.trim()) return
  replying.value = true
  try {
    detail.value = await api.replySupportTicket(tid(), detail.value.id, reply.value.trim())
    reply.value = ''
    await load()
  } catch (e) {
    message.error(e.message || '回复失败')
  } finally {
    replying.value = false
  }
}

async function closeTicket() {
  detail.value = await api.updateSupportTicket(tid(), detail.value.id, { status: 'closed' })
  message.success('工单已关闭')
  await load()
}

onMounted(load)
watch(() => session.state.activeTenant, load)
</script>

<style scoped>
.ticket-thread { margin-top: 16px; display: flex; flex-direction: column; gap: 10px; }
.ticket-msg { background: #f7f8fa; border-radius: 8px; padding: 10px 12px; }
.ticket-msg__head { display: flex; justify-content: space-between; font-size: 12px; margin-bottom: 6px; }
.ticket-msg__body { white-space: pre-wrap; }
</style>
