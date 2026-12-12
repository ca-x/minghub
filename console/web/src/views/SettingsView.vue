<template>
  <div>
    <div class="page-title">设置</div>
    <n-card :bordered="false" title="工作区设置" style="margin-top: 16px; max-width: 640px">
      <n-form>
        <n-form-item label="工作区名称"><n-input v-model:value="form.name" /></n-form-item>
        <n-form-item label="加入策略">
          <n-select v-model:value="form.join_policy" :options="[{label:'仅邀请',value:'invite_only'},{label:'开放',value:'open'}]" />
        </n-form-item>
        <n-form-item label="默认成员角色">
          <n-select v-model:value="form.default_member_role" :options="[{label:'成员',value:'member'},{label:'管理员',value:'admin'}]" />
        </n-form-item>
        <n-button type="primary" @click="save">保存</n-button>
      </n-form>
    </n-card>

    <n-card :bordered="false" title="账号信息" style="margin-top: 16px; max-width: 640px">
      <n-descriptions :column="1" label-placement="left">
        <n-descriptions-item label="邮箱">{{ user.email }}</n-descriptions-item>
        <n-descriptions-item label="显示名称">{{ user.display_name }}</n-descriptions-item>
        <n-descriptions-item label="平台管理员">{{ user.is_platform_admin ? '是' : '否' }}</n-descriptions-item>
      </n-descriptions>
    </n-card>

    <n-card :bordered="false" title="修改密码" style="margin-top: 16px; max-width: 640px">
      <n-form>
        <n-form-item label="旧密码"><n-input v-model:value="pw.old" type="password" show-password-on="click" /></n-form-item>
        <n-form-item label="新密码"><n-input v-model:value="pw.new" type="password" show-password-on="click" /></n-form-item>
        <n-button type="primary" @click="changePw">修改密码</n-button>
      </n-form>
    </n-card>
  </div>
</template>

<script setup>
import { computed, onMounted, reactive, ref } from 'vue'
import { useMessage } from 'naive-ui'
import { api } from '../api/client'
import { session } from '../stores/session'

const message = useMessage()
const user = computed(() => session.state.user || {})
const form = reactive({ name: '', join_policy: 'invite_only', default_member_role: 'member' })
const pw = reactive({ old: '', new: '' })
const tenant = computed(() => session.tenant())

onMounted(() => {
  if (tenant.value) {
    form.name = tenant.value.name
  }
})
async function save() {
  await api.updateTenant(session.state.activeTenant, { ...form })
  message.success('已保存')
  await session.load()
}
async function changePw() {
  const res = await fetch('/api/v1/auth/password', {
    method: 'PUT', credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ old_password: pw.old, new_password: pw.new }),
  })
  if (res.ok) { message.success('密码已修改'); pw.old = ''; pw.new = '' }
  else { const d = await res.json().catch(() => ({})); message.error(d.error || '修改失败') }
}
</script>
