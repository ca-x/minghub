import { reactive } from 'vue'
import { api } from '../api/client'

export const session = {
  state: reactive({ user: null, tenants: [], activeTenant: null, loaded: false, tenantMap: {} }),
  async load() {
    try {
      const me = await api.me()
      this.apply(me)
    } catch {
      this.state.user = null
    } finally {
      this.state.loaded = true
    }
  },
  apply(me) {
    this.state.user = me.user
    this.state.tenants = me.tenants || []
    const map = {}
    for (const t of this.state.tenants) map[t.id] = t
    this.state.tenantMap = map
    const active = me.active_tenant_id || this.state.activeTenant || this.state.tenants[0]?.id || null
    this.state.activeTenant = active
  },
  tenant() {
    return this.state.tenantMap[this.state.activeTenant] || null
  },
  tenantName(id) {
    return this.state.tenantMap[id]?.name || id
  },
  async login(email, password) {
    const me = await api.login(email, password)
    this.state.loaded = true
    this.apply(me)
    return me
  },
  async logout() {
    try { await api.logout() } catch {}
    this.state.user = null
    this.state.tenants = []
    this.state.activeTenant = null
  },
  setTenant(id) {
    this.state.activeTenant = id
    api.setTenant(id)
  },
}
