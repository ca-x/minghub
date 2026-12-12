<template>
  <div>
    <div class="page-title">审计</div>
    <n-card :bordered="false" style="margin-top: 16px">
      <n-data-table :columns="columns" :data="logs" :bordered="false" :loading="loading"
        :pagination="{ pageSize: 20, itemCount: total, onUpdatePage: onPage }" remote :scroll-x="1060" />
    </n-card>
  </div>
</template>

<script setup>
import { h, onMounted, ref } from 'vue'
import { NTag } from 'naive-ui'
import { api } from '../api/client'
import { session } from '../stores/session'

const logs = ref([])
const total = ref(0)
const loading = ref(false)
const offset = ref(0)

const columns = [
  { title: '时间', key: 'created_at', width: 150, render: (r) => h('span', { class: 'mono', style: 'font-size:12px;white-space:nowrap' }, shortTime(r.created_at)) },
  { title: '动作', key: 'action', width: 170, ellipsis: { tooltip: true }, render: (r) => actionLabel(r.action) },
  { title: '对象', key: 'resource_type', width: 150, ellipsis: { tooltip: true }, render: (r) => `${r.resource_type} ${r.resource_id?.slice(0, 8) || ''}` },
  { title: '详情', key: 'details', width: 330, ellipsis: { tooltip: true }, render: (r) => h('span', { class: 'muted', style: 'font-size:12px' }, summary(r.details)) },
  { title: '操作者', key: 'actor_type', width: 90, render: (r) => h(NTag, { size: 'small', bordered: false, type: r.actor_type === 'system' ? 'warning' : 'default' }, { default: () => (r.actor_type === 'system' ? '系统' : '用户') }) },
  { title: 'IP', key: 'ip_address', width: 120 },
]

// shortTime 用 MM-DD HH:mm:ss 单行展示，避免窄屏下换行把行高撑大。
function shortTime(v) {
  const d = new Date(v)
  if (Number.isNaN(d.getTime())) return v || ''
  const p = (n) => String(n).padStart(2, '0')
  return `${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`
}

const ACTION_LABELS = {
  'network.relay_protocol.check': '中继协议校验',
  'network.config.update': '网络配置变更',
  'network.config.apply': '配置下发',
  'network.acl.draft.save': 'ACL 草稿保存',
  'network.acl.publish': 'ACL 发布',
  'network.create': '创建网络',
  'network.update': '更新网络',
  'network.delete': '删除网络',
  'node.create': '挂载节点',
  'node.remove': '移除节点',
  'device.update': '更新设备',
  'device.remove': '删除设备',
  'device.approve': '批准设备',
  'device.reject': '拒绝设备',
  'device_enrollment_key.create': '创建接入密钥',
  'device_enrollment_key.revoke': '吊销接入密钥',
  'auth.login': '登录',
  'relay_node.create': '新增中继',
  'relay_node.update': '更新中继',
  'relay_node.delete': '删除中继',
}

// actionLabel 把 action 标识映射为中文，原始值通过列 tooltip 保留。
function actionLabel(action) {
  return ACTION_LABELS[action] || action
}

// summary 把审计 details 压成一行可读文本，重点展示配置差异与校验结论。
function summary(details) {
  if (!details || typeof details !== 'object') return ''
  if (details.changes && typeof details.changes === 'object') {
    return Object.entries(details.changes)
      .map(([k, v]) => `${k}: ${fmtVal(v?.from)} → ${fmtVal(v?.to)}`)
      .join('；')
  }
  if (details.relay_protocol) {
    const state = details.passed ? '通过' : `${details.errors} 个问题`
    return `中继协议 ${String(details.relay_protocol).toUpperCase()}：${state}`
  }
  if (details.name) return details.name
  if (details.hostname) return details.hostname
  return Object.keys(details).slice(0, 3).join(', ')
}

function fmtVal(v) {
  if (v === null || v === undefined) return '-'
  if (typeof v === 'boolean') return v ? '开' : '关'
  if (Array.isArray(v)) return v.join(',') || '空'
  return String(v)
}

async function load() {
  loading.value = true
  const res = await api.audit(session.state.activeTenant, 20, offset.value)
  logs.value = res.logs
  total.value = res.total
  loading.value = false
}
function onPage(p) { offset.value = (p - 1) * 20; load() }
onMounted(load)
</script>
