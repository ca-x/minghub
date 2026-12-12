<template>
  <div>
    <div class="page-title">成员</div>
    <n-card :bordered="false" style="margin-top: 16px">
      <n-data-table :columns="columns" :data="members" :bordered="false" />
    </n-card>
  </div>
</template>

<script setup>
import { h, onMounted, ref } from 'vue'
import { NButton, NTag, NSpace, useMessage, useDialog } from 'naive-ui'
import { api } from '../api/client'
import { session } from '../stores/session'

const message = useMessage()
const dialog = useDialog()
const members = ref([])
const tid = () => session.state.activeTenant

const roleTag = (r) => h(NTag, { size: 'small', bordered: false, type: r === 'owner' ? 'success' : 'default' }, { default: () => (r === 'owner' ? '所有者' : r === 'admin' ? '管理员' : '成员') })

const columns = [
  { title: '成员', key: 'user', render: (r) => h('div', null, [
    h('div', { style: 'font-weight:600' }, r.user?.display_name || r.user_id),
    h('div', { class: 'muted', style: 'font-size:12px' }, r.user?.email || ''),
  ]) },
  { title: '角色', key: 'role', render: (r) => roleTag(r.role) },
  { title: '操作', key: 'ops', render: (r) => r.role === 'owner' ? h('span', { class: 'muted' }, '—') : h(NSpace, null, [
    h(NButton, { size: 'tiny', onClick: () => setRole(r, r.role === 'admin' ? 'member' : 'admin') }, { default: () => (r.role === 'admin' ? '设为成员' : '设为管理员') }),
    h(NButton, { size: 'tiny', type: 'error', quaternary: true, onClick: () => remove(r) }, { default: () => '移除' }),
  ]) },
]

async function load() { members.value = await api.members(tid()) }
async function setRole(r, role) { await api.updateMember(tid(), r.user_id, { role }); message.success('已更新'); load() }
function remove(r) {
  dialog.warning({ title: '移除成员', content: `移除 ${r.user?.display_name || r.user_id}？`, onPositiveClick: async () => { await api.removeMember(tid(), r.user_id); message.success('已移除'); load() } })
}
onMounted(load)
</script>
