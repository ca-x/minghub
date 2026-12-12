<template>
  <div class="ssh-term">
    <div v-if="!connected" class="ssh-term__auth">
      <n-form label-placement="top">
        <n-form-item label="用户名"><n-input v-model:value="username" placeholder="root" /></n-form-item>
        <n-form-item label="密码（可选，留空则用统一密钥）">
          <n-input v-model:value="password" type="password" show-password-on="click" />
        </n-form-item>
        <n-button type="primary" block :loading="connecting" @click="connect">连接</n-button>
      </n-form>
      <n-alert v-if="error" type="error" :bordered="false" style="margin-top: 12px">{{ error }}</n-alert>
    </div>
    <div ref="termEl" class="ssh-term__screen" :class="{ hidden: !connected }"></div>
  </div>
</template>

<script setup>
import { nextTick, onBeforeUnmount, ref } from 'vue'
import { Terminal } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import '@xterm/xterm/css/xterm.css'
import { api, basePath } from '../api/client'

const props = defineProps({ tid: { type: String, required: true }, tunnel: { type: Object, required: true } })

const termEl = ref(null)
const username = ref('root')
const password = ref('')
const connected = ref(false)
const connecting = ref(false)
const error = ref('')

let term = null
let fit = null
let ws = null
let resizeObserver = null

function wsURL() {
  const base = basePath || ''
  const proto = location.protocol === 'https:' ? 'wss:' : 'ws:'
  const path = `${base}/api/v1/tenants/${props.tid}/service-tunnels/${props.tunnel.id}/terminal`
  return `${proto}//${location.host}${path}`
}

async function connect() {
  connecting.value = true
  error.value = ''
  connected.value = true
  await nextTick()
  if (!term) {
    term = new Terminal({ fontSize: 13, fontFamily: 'Menlo, Consolas, monospace', cursorBlink: true, theme: { background: '#101418' } })
    fit = new FitAddon()
    term.loadAddon(fit)
    term.open(termEl.value)
  }
  fit.fit()
  ws = new WebSocket(wsURL())
  ws.onopen = () => {
    ws.send(JSON.stringify({ type: 'auth', username: username.value, password: password.value, cols: term.cols, rows: term.rows }))
  }
  ws.onmessage = (ev) => {
    let msg
    try { msg = JSON.parse(ev.data) } catch { return }
    if (msg.type === 'data') term.write(msg.data)
    else if (msg.type === 'error') { error.value = msg.message; connected.value = false; connecting.value = false; ws?.close() }
    else if (msg.type === 'ready') { connecting.value = false; term.focus() }
  }
  ws.onerror = () => { error.value = '连接失败'; connecting.value = false; connected.value = false }
  ws.onclose = () => { connecting.value = false }
  term.onData((d) => { if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify({ type: 'input', data: d })) })
  resizeObserver = new ResizeObserver(() => {
    if (!fit) return
    fit.fit()
    if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify({ type: 'resize', cols: term.cols, rows: term.rows }))
  })
  resizeObserver.observe(termEl.value)
}

onBeforeUnmount(() => {
  resizeObserver?.disconnect()
  if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify({ type: 'close' }))
  ws?.close()
  term?.dispose()
})

defineExpose({ connect })
</script>

<style scoped>
.ssh-term__auth { max-width: 380px; margin: 24px auto; }
.ssh-term__screen { height: 480px; background: #101418; border-radius: 8px; padding: 8px; }
.ssh-term__screen.hidden { display: none; }
</style>
