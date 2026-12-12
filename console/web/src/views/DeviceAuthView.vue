<template>
  <div class="wrap">
    <n-card :bordered="false" class="card">
      <div class="title">设备授权</div>
      <div class="desc">EasyTier CLI 正在请求访问你的工作区。确认下面显示的验证码一致后即可批准。</div>

      <n-alert v-if="error" type="error" :bordered="false" style="margin-bottom: 12px">{{ error }}</n-alert>

      <n-form-item label="验证码">
        <n-input v-model:value="userCode" placeholder="例如 ABCD-EFGH" :disabled="done" @update:value="lookup" style="width: 100%" />
      </n-form-item>

      <n-alert v-if="info" :type="info.status === 'pending' ? 'info' : (info.status === 'approved' ? 'success' : 'warning')" :bordered="false" style="margin-bottom: 16px">
        {{ statusText }}
      </n-alert>

      <n-space justify="end">
        <n-button @click="$router.push('/dashboard')">返回控制台</n-button>
        <n-button type="error" quaternary :disabled="!canAct" @click="decide(false)">拒绝</n-button>
        <n-button type="primary" :disabled="!canAct" :loading="submitting" @click="decide(true)">批准授权</n-button>
      </n-space>
    </n-card>
  </div>
</template>

<script setup>
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import { NButton, NInput, NSpace, useMessage } from 'naive-ui'
import { api } from '../api/client'

const route = useRoute()
const message = useMessage()
const userCode = ref('')
const info = ref(null)
const error = ref('')
const done = ref(false)
const submitting = ref(false)

const canAct = computed(() => info.value && info.value.status === 'pending' && !done.value)
const statusText = computed(() => {
  if (!info.value) return ''
  const map = {
    pending: '验证码有效，请确认后批准。',
    approved: '已批准，设备即将完成登录。',
    consumed: '该验证码已被使用。',
    denied: '该请求已被拒绝。',
    expired: '验证码已过期，请在设备上重新发起登录。',
  }
  return map[info.value.status] || info.value.status
})

async function lookup() {
  error.value = ''
  info.value = null
  const code = userCode.value.trim()
  if (code.length < 6) return
  try {
    info.value = await api.deviceAuthInfo(code)
  } catch (e) {
    error.value = e.message || '验证码无效'
  }
}

async function decide(approve) {
  submitting.value = true
  try {
    await api.deviceAuthApprove(userCode.value.trim(), approve)
    message.success(approve ? '已批准' : '已拒绝')
    done.value = true
    await lookup()
  } catch (e) {
    error.value = e.message || '操作失败'
  } finally {
    submitting.value = false
  }
}

onMounted(() => {
  const c = route.query.user_code
  if (c) {
    userCode.value = String(c)
    lookup()
  }
})
</script>

<style scoped>
.wrap { display: flex; justify-content: center; padding: 60px 16px; }
.card { width: 480px; }
.title { font-size: 20px; font-weight: 700; margin-bottom: 8px; }
.desc { color: rgba(127, 127, 127, .95); font-size: 13px; margin-bottom: 20px; }
</style>
