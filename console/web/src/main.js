import { createApp } from 'vue'
import { createRouter, createWebHashHistory } from 'vue-router'
import naive from 'naive-ui'
import App from './App.vue'
import { session } from './stores/session'
import './styles.css'

const routes = [
  { path: '/login', name: 'login', component: () => import('./views/LoginView.vue'), meta: { public: true } },
  { path: '/device', name: 'device-auth', component: () => import('./views/DeviceAuthView.vue') },
  {
    path: '/',
    component: () => import('./views/AppLayout.vue'),
    children: [
      { path: '', redirect: '/dashboard' },
      { path: 'dashboard', name: 'dashboard', component: () => import('./views/DashboardView.vue') },
      { path: 'monitor', name: 'monitor', component: () => import('./views/MonitorView.vue') },
      { path: 'devices', name: 'devices', component: () => import('./views/DevicesView.vue') },
      { path: 'networks', name: 'networks', component: () => import('./views/NetworksView.vue') },
      { path: 'networks/:id', name: 'network-detail', component: () => import('./views/NetworkDetailView.vue') },
      { path: 'services', name: 'services', component: () => import('./views/ServicesView.vue') },
      { path: 'access-control', name: 'access-control', component: () => import('./views/AccessControlView.vue') },
      { path: 'relays', name: 'relays', component: () => import('./views/RelaysView.vue') },
      { path: 'members', name: 'members', component: () => import('./views/MembersView.vue') },
      { path: 'audit', name: 'audit', component: () => import('./views/AuditView.vue') },
      { path: 'settings', name: 'settings', component: () => import('./views/SettingsView.vue') },
      { path: 'billing', name: 'billing', component: () => import('./views/BillingView.vue') },
      { path: 'support', name: 'support', component: () => import('./views/SupportView.vue') },
    ],
  },
]

const router = createRouter({ history: createWebHashHistory(), routes })

router.beforeEach(async (to) => {
  if (to.meta.public) return true
  if (!session.state.loaded) await session.load()
  if (!session.state.user) return { name: 'login', query: { return_to: to.fullPath } }
  return true
})

createApp(App).use(router).use(naive).mount('#app')
