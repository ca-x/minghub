<template>
  <div class="login-wrap">
    <div class="login-card">
      <div class="head">
        <n-icon size="34" color="#18a058"><svg viewBox="0 0 24 24"><path fill="currentColor" d="M12 2l3 6 6 1-4.5 4.2 1.2 6.3L12 16.8 6.3 19.5l1.2-6.3L3 9l6-1z"/></svg></n-icon>
        <h1>EasyTier 私有控制台</h1>
        <p class="muted">私有化部署 · 设备准入 · 自建中继</p>
      </div>
      <n-form @submit.prevent="submit">
        <n-form-item label="邮箱">
          <n-input v-model:value="email" placeholder="admin@example.com" size="large" />
        </n-form-item>
        <n-form-item label="密码">
          <n-input v-model:value="password" type="password" show-password-on="click" placeholder="请输入密码" size="large" @keyup.enter="submit" />
        </n-form-item>
        <n-button type="primary" block size="large" :loading="loading" @click="submit">登录</n-button>
      </n-form>
      <n-alert v-if="error" type="error" :bordered="false" style="margin-top: 16px">{{ error }}</n-alert>
    </div>
  </div>
</template>

<script setup>
import { ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { NIcon } from 'naive-ui'
import { session } from '../stores/session'

const email = ref('admin@example.com')
const password = ref('')
const loading = ref(false)
const error = ref('')
const router = useRouter()
const route = useRoute()

async function submit() {
  error.value = ''
  loading.value = true
  try {
    await session.login(email.value, password.value)
    router.push(route.query.return_to || '/dashboard')
  } catch (e) {
    error.value = e.message || '登录失败'
  } finally {
    loading.value = false
  }
}
</script>

<style scoped>
.login-wrap { height: 100vh; display: flex; align-items: center; justify-content: center; background: radial-gradient(1200px 600px at 50% -10%, #e7f6ee, #f5f6f8); }
html.dark .login-wrap { background: radial-gradient(1200px 600px at 50% -10%, #1b2a22, #101014); }
.login-card { width: 380px; padding: 36px 32px; border-radius: 16px; background: #fff; box-shadow: 0 12px 40px rgba(0,0,0,.08); }
html.dark .login-card { background: #18181c; }
.head { text-align: center; margin-bottom: 24px; }
.head h1 { font-size: 20px; margin: 10px 0 4px; }
</style>
