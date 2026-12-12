<template>
  <n-config-provider :theme="theme" :theme-overrides="overrides" :locale="zhCN" :date-locale="dateZhCN">
    <n-message-provider>
      <n-dialog-provider>
        <router-view />
      </n-dialog-provider>
    </n-message-provider>
  </n-config-provider>
</template>

<script setup>
import { computed, ref, onMounted } from 'vue'
import { NConfigProvider, NMessageProvider, NDialogProvider, zhCN, dateZhCN, darkTheme } from 'naive-ui'

const dark = ref(false)
onMounted(() => {
  const p = localStorage.getItem('console-theme-preference')
  dark.value = document.documentElement.classList.contains('dark') || p === 'dark'
  if (p === 'light') dark.value = false
})

const theme = computed(() => (dark.value ? darkTheme : null))
const overrides = {
  common: {
    primaryColor: '#18a058',
    primaryColorHover: '#36ad6a',
    primaryColorPressed: '#0c7a43',
    borderRadius: '8px',
  },
}
</script>
