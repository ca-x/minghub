<template>
  <n-layout has-sider style="height: 100vh">
    <n-layout-sider
      bordered
      collapse-mode="width"
      :collapsed-width="isMobile ? 0 : 64"
      :width="232"
      :collapsed="isMobile ? !mobileNavOpen : collapsed"
      show-trigger="bar"
      @collapse="collapsed = true"
      @expand="collapsed = false"
      :style="isMobile ? { position: 'fixed', inset: '0 auto 0 0', height: '100vh', zIndex: 30 } : undefined"
      :native-scrollbar="false"
    >
      <div class="brand" @click="$router.push('/dashboard')">
        <n-icon size="26" color="#18a058"><svg viewBox="0 0 24 24"><path fill="currentColor" d="M12 2l3 6 6 1-4.5 4.2 1.2 6.3L12 16.8 6.3 19.5l1.2-6.3L3 9l6-1z"/></svg></n-icon>
        <span v-if="!collapsed" class="brand-text">EasyTier 私有控制台</span>
      </div>
      <n-scrollbar style="max-height: calc(100vh - 60px)">
        <n-menu :options="menu" :value="activeKey" :default-expanded-keys="['grp-nets']" @update:value="onMenu" :collapsed="collapsed" :collapsed-width="64" />
      </n-scrollbar>
    </n-layout-sider>
    <n-layout>
      <n-layout-header bordered class="topbar">
        <div class="left">
          <n-button v-if="isMobile" quaternary circle aria-label="打开导航" @click="mobileNavOpen = !mobileNavOpen">☰</n-button>
          <n-select
            v-if="session.state.tenants.length"
            :value="session.state.activeTenant"
            :options="tenantOptions"
            size="small"
            style="width: 200px"
            @update:value="(v) => switchTenant(v)"
          />
        </div>
        <div class="right">
          <n-button quaternary circle @click="toggleTheme"><n-icon><svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="5" fill="currentColor"/></svg></n-icon></n-button>
          <n-dropdown :options="userMenu" @select="onUser">
            <n-avatar round size="small" style="cursor:pointer">{{ initials }}</n-avatar>
          </n-dropdown>
        </div>
      </n-layout-header>
      <n-layout-content :content-style="isMobile ? 'padding: 14px' : 'padding: 24px'" :native-scrollbar="false" style="height: calc(100vh - 57px)">
        <router-view />
      </n-layout-content>
    </n-layout>
  </n-layout>
</template>

<script setup>
import { computed, h, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { NIcon, useMessage } from 'naive-ui'
import { api } from '../api/client'
import { session } from '../stores/session'

const route = useRoute()
const router = useRouter()
const message = useMessage()
const collapsed = ref(false)
const mobileNavOpen = ref(false)
const isMobile = ref(window.matchMedia('(max-width: 720px)').matches)
const networks = ref([])

function updateViewport() { isMobile.value = window.matchMedia('(max-width: 720px)').matches }

// 侧边栏直接列出每个网络，和官方一致；网络增删后随工作区刷新。
async function loadNetworks() {
  if (!session.state.activeTenant) return
  try {
    networks.value = (await api.networks(session.state.activeTenant)) || []
  } catch {
    networks.value = []
  }
}
onMounted(() => {
  window.addEventListener('resize', updateViewport)
  loadNetworks()
})
onBeforeUnmount(() => window.removeEventListener('resize', updateViewport))
watch(() => session.state.activeTenant, loadNetworks)

const icon = (d) => () => h(NIcon, null, { default: () => h('svg', { viewBox: '0 0 24 24' }, [h('path', { fill: 'currentColor', d })]) })

const menu = computed(() => {
  const nets = [{
    label: '网络', key: 'grp-nets',
    icon: icon('M4 6h16v5H4zM4 13h16v5H4z'),
    children: networkChildren(),
  }]
  return [
    { type: 'group', label: '工作区', key: 'g1', children: [
      { label: '总览', key: '/dashboard', icon: icon('M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z') },
      { label: '监控视图', key: '/monitor', icon: icon('M3 17l5-6 4 4 5-7 4 5v4H3z') },
    ]},
    { type: 'group', label: '资源', key: 'g2', children: [
      { label: '设备', key: '/devices', icon: icon('M4 4h16v11H4zM8 20h8') },
      ...nets,
      { label: '服务穿透', key: '/services', icon: icon('M12 2a10 10 0 100 20 10 10 0 000-20zM2 12h20M12 2c3 3 3 17 0 20') },
      { label: '自建中继', key: '/relays', icon: icon('M4 12h16M12 4v16M6 6l12 12') },
    ]},
    { type: 'group', label: '权限与审计', key: 'g3', children: [
      { label: '成员', key: '/members', icon: icon('M8 11a3 3 0 100-6 3 3 0 000 6zM2 20c0-3 3-5 6-5s6 2 6 5M17 9a2.5 2.5 0 100-5 2.5 2.5 0 000 5zM22 20c0-2.5-2-4-4.5-4') },
      { label: '访问控制', key: '/access-control', icon: icon('M12 2l8 3v6c0 6-4 9-8 11-4-2-8-5-8-11V5z') },
      { label: '审计', key: '/audit', icon: icon('M6 2h9l5 5v15H6zM9 12h8M9 16h8M9 8h3') },
    ]},
    { type: 'group', label: '工作区设置', key: 'g4', children: [
      { label: '设置', key: '/settings', icon: icon('M12 15a3 3 0 100-6 3 3 0 000 6zM19 12l2 1-2 3-2-1-2 1v3h-4v-3l-2-1-2 1-2-3 2-1-2-1 2-3 2 1 2-1V4h4v3l2 1 2-1 2 3z') },
      { label: '计费', key: '/billing', icon: icon('M3 6h18v12H3zM3 10h18M7 15h4') },
      { label: '问题反馈', key: '/support', icon: icon('M12 3a9 9 0 100 18 9 9 0 000-18zM9.5 9a2.5 2.5 0 115 0c0 2-2.5 2-2.5 4M12 17h.01') },
    ]},
  ]
})

// networkChildren 生成侧边栏里的网络子项（与官方一致：直接列出每个网络）。
function networkChildren() {
  const nets = networks.value || []
  const items = nets.map((n) => ({ label: n.name, key: `/networks/${n.id}` }))
  items.push({ label: '全部网络', key: '/networks' })
  return items
}

const activeKey = computed(() => route.path)

function onMenu(key) {
  mobileNavOpen.value = false
  router.push(key)
}

const tenantOptions = computed(() =>
  session.state.tenants.map((t) => ({ label: `${t.name}`, value: t.id })),
)
const initials = computed(() => (session.state.user?.display_name || 'U').slice(0, 1).toUpperCase())
const userMenu = computed(() => [
  { label: session.state.user?.email || '', key: 'email', disabled: true },
  { label: '退出登录', key: 'logout' },
])

function switchTenant(id) { session.setTenant(id); router.go(0) }
function toggleTheme() {
  const dark = !document.documentElement.classList.contains('dark')
  document.documentElement.classList.toggle('dark', dark)
  localStorage.setItem('console-theme-preference', dark ? 'dark' : 'light')
  location.reload()
}
async function onUser(key) {
  if (key === 'logout') {
    await session.logout()
    message.success('已退出登录')
    router.push('/login')
  }
}
</script>

<style scoped>
.brand { display: flex; align-items: center; gap: 10px; height: 57px; padding: 0 18px; cursor: pointer; font-weight: 600; }
.brand-text { font-size: 15px; white-space: nowrap; }
.topbar { display: flex; align-items: center; justify-content: space-between; height: 57px; padding: 0 20px; }
.topbar .left { display: flex; align-items: center; gap: 10px; }
.topbar .right { display: flex; align-items: center; gap: 8px; }
@media (max-width: 720px) {
  .topbar { padding: 0 12px; }
  .topbar .left { gap: 6px; min-width: 0; }
  .topbar .left :deep(.n-select) { width: min(200px, 52vw) !important; }
}
</style>
