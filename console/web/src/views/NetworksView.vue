<template>
  <div>
    <div class="page-title">网络</div>
    <n-space style="margin: 12px 0">
      <n-button type="primary" @click="showCreate = true">创建网络</n-button>
    </n-space>
    <n-grid :cols="24" :x-gap="16" :y-gap="16">
      <n-grid-item v-for="n in networks" :key="n.id" :span="8">
        <n-card :bordered="false" hoverable style="cursor: pointer" @click="$router.push('/networks/' + n.id)">
          <div style="display:flex; justify-content:space-between; align-items:center">
            <div>
              <div style="font-weight:600; font-size:16px">{{ n.name }}</div>
              <div class="muted mono" style="font-size:12px; margin-top:4px">{{ n.ipv4_cidr }}</div>
            </div>
            <n-tag :bordered="false" size="small" type="success">{{ n.instance_count }} 节点</n-tag>
          </div>
          <div class="muted" style="font-size:12px; margin-top:12px">虚拟 IP 段 {{ n.ipv4_cidr }} · 中继 {{ (n.relay_urls || []).length }} 个</div>
        </n-card>
      </n-grid-item>
      <n-grid-item v-if="!networks.length" :span="24">
        <n-empty description="还没有网络" />
      </n-grid-item>
    </n-grid>

    <n-modal v-model:show="showCreate" preset="card" title="创建网络" style="width: 460px">
      <n-form>
        <n-form-item label="名称"><n-input v-model:value="form.name" placeholder="例如：office" /></n-form-item>
        <n-form-item label="虚拟 IP 段"><n-input v-model:value="form.ipv4_cidr" placeholder="10.20.0.0/24" /></n-form-item>
        <n-form-item label="中继地址（每行一个，可留空）">
          <n-input v-model:value="form.relay_text" type="textarea" :rows="2" placeholder="tcp://relay.example.com:11010" />
        </n-form-item>
        <n-form-item label="不创建 TUN（no_tun）">
          <n-switch v-model:value="form.no_tun" />
          <span class="muted" style="margin-left: 8px; font-size: 12px">非 root 运行时开启</span>
        </n-form-item>
      </n-form>
      <template #footer>
        <n-space justify="end">
          <n-button @click="showCreate = false">取消</n-button>
          <n-button type="primary" @click="create">创建</n-button>
        </n-space>
      </template>
    </n-modal>
  </div>
</template>

<script setup>
import { onMounted, reactive, ref } from 'vue'
import { useMessage } from 'naive-ui'
import { api } from '../api/client'
import { session } from '../stores/session'

const message = useMessage()
const networks = ref([])
const showCreate = ref(false)
const form = reactive({ name: '', ipv4_cidr: '10.20.0.0/24', relay_text: '', no_tun: false })

async function load() { networks.value = await api.networks(session.state.activeTenant) }
async function create() {
  const relays = form.relay_text.split('\n').map((s) => s.trim()).filter(Boolean)
  await api.createNetwork(session.state.activeTenant, { name: form.name, ipv4_cidr: form.ipv4_cidr, relay_urls: relays, no_tun: form.no_tun })
  message.success('已创建网络')
  showCreate.value = false
  form.name = ''
  load()
}
onMounted(load)
</script>
