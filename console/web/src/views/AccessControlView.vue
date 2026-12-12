<template>
  <div>
    <div class="page-title">访问控制</div>
    <p class="muted">为网络编排入站、出站与转发规则。规则先保存在草稿，发布后才会下发到节点。</p>

    <n-space align="center" style="margin: 16px 0">
      <span class="muted">当前网络</span>
      <n-select v-model:value="networkId" :options="networkOptions" style="width: 240px" @update:value="loadACL" />
      <div style="flex:1"></div>
      <n-button :disabled="!networkId" @click="addRule">新增规则</n-button>
      <n-button type="primary" :disabled="!hasDraftChanges" :loading="publishing" @click="publish">发布</n-button>
    </n-space>

    <n-grid :cols="3" :x-gap="16" style="margin-bottom: 16px">
      <n-gi>
        <n-card :bordered="false" size="small">
          <div class="muted">规则数</div>
          <div class="acl-stat">{{ rules.length }}</div>
        </n-card>
      </n-gi>
      <n-gi>
        <n-card :bordered="false" size="small">
          <div class="muted">已发布</div>
          <div class="acl-stat">{{ publishedRevision ? `v${publishedRevision}` : '无' }}</div>
        </n-card>
      </n-gi>
      <n-gi>
        <n-card :bordered="false" size="small">
          <div class="muted">生效状态</div>
          <div class="acl-stat">{{ hasDraftChanges ? '有未发布改动' : publishedRevision ? '已生效' : '尚未发布' }}</div>
        </n-card>
      </n-gi>
    </n-grid>

    <n-card :bordered="false">
      <template #header>
        <div style="display:flex;align-items:center;gap:8px">
          <span>访问规则</span>
          <n-tag size="small" :bordered="false">未命中规则时：默认允许</n-tag>
        </div>
      </template>
      <n-data-table v-if="rules.length" :columns="columns" :data="rules" :bordered="false" size="small" />
      <n-empty v-else description="当前还没有访问规则，网络会继续保持默认允许" />
      <template #footer>
        <n-space justify="end">
          <n-button :disabled="!networkId" :loading="saving" @click="saveDraft">保存草稿</n-button>
        </n-space>
      </template>
    </n-card>
  </div>
</template>

<script setup>
import { computed, h, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { NButton, NInput, NSelect, NSpace, NTag, useMessage } from 'naive-ui'
import { api } from '../api/client'
import { session } from '../stores/session'

const route = useRoute()
const message = useMessage()
const tid = () => session.state.activeTenant
const networks = ref([])
const networkId = ref(route.query.network_id || '')
const rules = ref([])
const draftRevision = ref(0)
const publishedRevision = ref(0)
const saving = ref(false)
const publishing = ref(false)

const networkOptions = computed(() => networks.value.map((n) => ({ label: n.name, value: n.id })))
const hasDraftChanges = computed(() => draftRevision.value !== publishedRevision.value)

const columns = [
  { title: '动作', key: 'action', width: 110, render: (r) => h(NSelect, {
    value: r.action, size: 'small', style: 'width:100%',
    options: [{ label: '允许', value: 'allow' }, { label: '拒绝', value: 'deny' }],
    'onUpdate:value': (v) => { r.action = v; touch() },
  }) },
  { title: '方向', key: 'direction', width: 110, render: (r) => h(NSelect, {
    value: r.direction, size: 'small', style: 'width:100%',
    options: [{ label: '入站', value: 'inbound' }, { label: '出站', value: 'outbound' }, { label: '转发', value: 'forward' }],
    'onUpdate:value': (v) => { r.direction = v; touch() },
  }) },
  { title: '协议', key: 'protocol', width: 100, render: (r) => h(NSelect, {
    value: r.protocol, size: 'small', style: 'width:100%',
    options: ['tcp', 'udp', 'icmp'].map((v) => ({ label: v.toUpperCase(), value: v })),
    'onUpdate:value': (v) => { r.protocol = v; touch() },
  }) },
  { title: '源地址', key: 'source_cidr', render: (r) => h(NInput, {
    value: r.source_cidr, size: 'small', placeholder: '10.20.0.0/24 或留空',
    'onUpdate:value': (v) => { r.source_cidr = v; touch() },
  }) },
  { title: '目标地址', key: 'destination_cidr', render: (r) => h(NInput, {
    value: r.destination_cidr, size: 'small', placeholder: '任意',
    'onUpdate:value': (v) => { r.destination_cidr = v; touch() },
  }) },
  { title: '端口', key: 'ports', width: 130, render: (r) => h(NInput, {
    value: r.ports, size: 'small', placeholder: '22,80,8000-8100',
    'onUpdate:value': (v) => { r.ports = v; touch() },
  }) },
  { title: '说明', key: 'description', render: (r) => h(NInput, {
    value: r.description, size: 'small', placeholder: '可选',
    'onUpdate:value': (v) => { r.description = v; touch() },
  }) },
  { title: '', key: 'ops', width: 70, render: (r, i) => h(NButton, {
    size: 'tiny', quaternary: true, type: 'error',
    onClick: () => { rules.value.splice(i, 1); touch() },
  }, { default: () => '删除' }) },
]

function touch() { draftRevision.value = publishedRevision.value === draftRevision.value ? draftRevision.value + 1 : draftRevision.value }

async function loadNetworks() {
  networks.value = (await api.networks(tid())) || []
  if (!networkId.value && networks.value.length) networkId.value = networks.value[0].id
}

async function loadACL() {
  if (!networkId.value) return
  const acl = await api.accessPolicy(tid(), networkId.value)
  rules.value = (acl.rules || []).map((r) => ({ ...r }))
  draftRevision.value = acl.draft_revision || 0
  publishedRevision.value = acl.published_revision || 0
}

function addRule() {
  rules.value.push({ action: 'allow', direction: 'inbound', protocol: 'tcp', source_cidr: '', destination_cidr: '', ports: '', description: '', priority: rules.value.length })
  touch()
}

async function saveDraft() {
  saving.value = true
  try {
    const acl = await api.saveAccessPolicyDraft(tid(), networkId.value, rules.value)
    rules.value = (acl.rules || []).map((r) => ({ ...r }))
    draftRevision.value = acl.draft_revision || 0
    publishedRevision.value = acl.published_revision || 0
    message.success('草稿已保存')
  } catch (e) {
    message.error(e.message || '保存失败')
  } finally {
    saving.value = false
  }
}

async function publish() {
  publishing.value = true
  try {
    await saveDraft()
    const acl = await api.publishAccessPolicy(tid(), networkId.value)
    draftRevision.value = acl.draft_revision || 0
    publishedRevision.value = acl.published_revision || 0
    message.success('已发布，规则已下发到在线节点')
  } catch (e) {
    message.error(e.message || '发布失败')
  } finally {
    publishing.value = false
  }
}

onMounted(async () => {
  await loadNetworks()
  await loadACL()
})
watch(() => session.state.activeTenant, async () => { await loadNetworks(); await loadACL() })
</script>

<style scoped>
.acl-stat { font-size: 24px; font-weight: 600; margin-top: 4px; }
</style>
