// 支持挂在反代子路径（如 /console）下部署
const BASE = (import.meta.env.VITE_API_BASE ?? import.meta.env.BASE_URL ?? '/').replace(/\/$/, '')

async function req(method, path, body) {
  const opts = { method, headers: {}, credentials: 'include' }
  if (body !== undefined) {
    opts.headers['Content-Type'] = 'application/json'
    opts.body = JSON.stringify(body)
  }
  const res = await fetch(BASE + path, opts)
  const text = await res.text()
  let data = null
  if (text) { try { data = JSON.parse(text) } catch { data = text } }
  if (!res.ok) {
    const msg = (data && (data.error || data.message)) || `HTTP ${res.status}`
    throw new Error(msg)
  }
  return data
}

const t = (tid) => `/api/v1/tenants/${tid}`

export const api = {
  login: (email, password) => req('POST', '/api/v1/auth/login', { email, password }),
  logout: () => req('POST', '/api/v1/auth/logout'),
  me: () => req('GET', '/api/v1/auth/me'),
  tenants: () => req('GET', '/api/v1/tenants'),

  // 设备码授权（安装器）
  deviceAuthInfo: (userCode) => req('GET', `/api/v1/auth/device/info?user_code=${encodeURIComponent(userCode)}`),
  deviceAuthApprove: (userCode, approve) => req('POST', '/api/v1/auth/device/approve', { user_code: userCode, approve }),

  tenant: (tid) => req('GET', `${t(tid)}`),
  devices: (tid) => req('GET', `${t(tid)}/devices`),
  device: (tid, id) => req('GET', `${t(tid)}/devices/${id}`),
  updateDevice: (tid, id, body) => req('PATCH', `${t(tid)}/devices/${id}`, body),
  deleteDevice: (tid, id) => req('DELETE', `${t(tid)}/devices/${id}`),
  approveDevice: (tid, id) => req('POST', `${t(tid)}/devices/${id}/approve`),
  rejectDevice: (tid, id) => req('POST', `${t(tid)}/devices/${id}/reject`),

  keys: (tid) => req('GET', `${t(tid)}/device-enrollment-keys`),
  createKey: (tid, body) => req('POST', `${t(tid)}/device-enrollment-keys`, body),
  revokeKey: (tid, id) => req('DELETE', `${t(tid)}/device-enrollment-keys/${id}`),

  networks: (tid) => req('GET', `${t(tid)}/networks`),
  network: (tid, id) => req('GET', `${t(tid)}/networks/${id}`),
  createNetwork: (tid, body) => req('POST', `${t(tid)}/networks`, body),
  updateNetwork: (tid, id, body) => req('PATCH', `${t(tid)}/networks/${id}`, body),
  deleteNetwork: (tid, id) => req('DELETE', `${t(tid)}/networks/${id}`),
  nodes: (tid, id) => req('GET', `${t(tid)}/networks/${id}/nodes`),
  subnetRoutes: (tid, id) => req('GET', `${t(tid)}/networks/${id}/subnet-routes`),
  putSubnetRoutes: (tid, id, routes) => req('PUT', `${t(tid)}/networks/${id}/subnet-routes`, { routes }),
  networkConfig: (tid, id) => req('GET', `${t(tid)}/networks/${id}/config`),
  putNetworkConfig: (tid, id, body) => req('PUT', `${t(tid)}/networks/${id}/config`, body),
  applyNetworkConfig: (tid, id) => req('POST', `${t(tid)}/networks/${id}/config/apply`),
  accessPolicy: (tid, id) => req('GET', `${t(tid)}/networks/${id}/access-policy`),
  saveAccessPolicyDraft: (tid, id, rules) => req('PUT', `${t(tid)}/networks/${id}/access-policy/draft`, { rules }),
  publishAccessPolicy: (tid, id) => req('POST', `${t(tid)}/networks/${id}/access-policy/publish`),
  attachNode: (tid, id, deviceId) => req('POST', `${t(tid)}/networks/${id}/nodes`, { device_id: deviceId }),
  removeNode: (tid, id, nid) => req('DELETE', `${t(tid)}/networks/${id}/nodes/${nid}`),
  operation: (tid, id) => req('GET', `${t(tid)}/operations/${id}`),
  retryNodeOperation: (tid, nodeId, operationId) => req('POST', `${t(tid)}/nodes/${nodeId}/operations/${operationId}/retry`),

  members: (tid) => req('GET', `${t(tid)}/members`),
  updateMember: (tid, uid, body) => req('PATCH', `${t(tid)}/members/${uid}`, body),
  removeMember: (tid, uid) => req('DELETE', `${t(tid)}/members/${uid}`),

  audit: (tid, limit = 50, offset = 0) => req('GET', `${t(tid)}/audit-logs?limit=${limit}&offset=${offset}`),
  observability: (tid, range = '24h', opts = {}) => {
    const q = new URLSearchParams({ range })
    if (opts.resolution) q.set('resolution', opts.resolution)
    if (opts.network_id) q.set('network_id', opts.network_id)
    if (opts.relay_node_id) q.set('relay_node_id', opts.relay_node_id)
    return req('GET', `${t(tid)}/observability/overview?${q.toString()}`)
  },
  pairTraffic: (tid, opts = {}) => {
    const q = new URLSearchParams()
    if (opts.network_id) q.set('network_id', opts.network_id)
    if (opts.range) q.set('range', opts.range)
    if (opts.resolution) q.set('resolution', opts.resolution)
    if (opts.source_node_id) q.set('source_node_id', opts.source_node_id)
    if (opts.target_node_id) q.set('target_node_id', opts.target_node_id)
    return req('GET', `${t(tid)}/observability/pair-traffic?${q.toString()}`)
  },
  updateTenant: (tid, body) => req('PATCH', `${t(tid)}`, body),

  // 服务穿透（对齐官方 service-tunnels）
  serviceTunnels: (tid) => req('GET', `${t(tid)}/service-tunnels`),
  networkServiceTunnels: (tid, nid) => req('GET', `${t(tid)}/networks/${nid}/service-tunnels`),
  createServiceTunnel: (tid, nid, body) => req('POST', `${t(tid)}/networks/${nid}/service-tunnels`, body),
  serviceTunnel: (tid, id) => req('GET', `${t(tid)}/service-tunnels/${id}`),
  updateServiceTunnel: (tid, id, body) => req('PATCH', `${t(tid)}/service-tunnels/${id}`, body),
  deleteServiceTunnel: (tid, id) => req('DELETE', `${t(tid)}/service-tunnels/${id}`),
  probeServiceTunnel: (tid, id) => req('POST', `${t(tid)}/service-tunnels/${id}/probe`),
  serviceTunnelSSHKey: (tid) => req('GET', `${t(tid)}/service-tunnels/ssh-key`),
  regenerateServiceTunnelSSHKey: (tid) => req('POST', `${t(tid)}/service-tunnels/ssh-key`),
  deleteServiceTunnelSSHKey: (tid) => req('DELETE', `${t(tid)}/service-tunnels/ssh-key`),

  // 问题反馈
  supportTickets: (tid, status) => req('GET', `${t(tid)}/support-tickets${status && status !== 'all' ? `?status=${status}` : ''}`),
  createSupportTicket: (tid, body) => req('POST', `${t(tid)}/support-tickets`, body),
  supportTicket: (tid, id) => req('GET', `${t(tid)}/support-tickets/${id}`),
  replySupportTicket: (tid, id, body) => req('POST', `${t(tid)}/support-tickets/${id}/messages`, { body }),
  updateSupportTicket: (tid, id, body) => req('PATCH', `${t(tid)}/support-tickets/${id}`, body),

  // 计费（私有化：仅用量）
  billingOverview: (tid) => req('GET', `${t(tid)}/billing/overview`),
  billingTransactions: (tid) => req('GET', `${t(tid)}/billing/transactions`),

  relays: () => req('GET', '/api/v1/relays'),
  createRelay: (body) => req('POST', '/api/v1/relays', body),
  deleteRelay: (id) => req('DELETE', `/api/v1/relays/${id}`),

  // 中继节点（对齐官方 admin/infra/relay-nodes）
  relayNodes: () => req('GET', '/api/v1/infra/relay-nodes'),
  createRelayNode: (body) => req('POST', '/api/v1/infra/relay-nodes', body),
  updateRelayNode: (id, body) => req('PUT', `/api/v1/infra/relay-nodes/${id}`, body),
  deleteRelayNode: (id) => req('DELETE', `/api/v1/infra/relay-nodes/${id}`),
  relayNodeEnrollment: (id) => req('GET', `/api/v1/infra/relay-nodes/${id}/enrollment`),
  probeRelayNodes: () => req('POST', '/api/v1/infra/relay-nodes/probe'),
  relayPreflight: (tid, nid, relayProtocol, record = false) =>
    req('POST', `${t(tid)}/networks/${nid}/relay-preflight`, { relay_protocol: relayProtocol, record }),

  // 终端状态 / 节点运行时
  runtimeSessions: (tid) => req('GET', `${t(tid)}/runtime/sessions`),
  nodeRuntime: (tid, id, view) => req('GET', `${t(tid)}/nodes/${id}/runtime/${view}`),
  nodeConfig: (tid, id) => req('GET', `${t(tid)}/nodes/${id}/config`),
  updateNodeConfig: (tid, id, body) => req('PUT', `${t(tid)}/nodes/${id}/config`, body),
  updateNodePeerRelay: (tid, id, enabled) => req('PUT', `${t(tid)}/nodes/${id}/peer-relay`, { enabled }),
  nodeTraffic: (tid, id, range = '24h') => req('GET', `${t(tid)}/nodes/${id}/traffic-history?range=${range}`),
  wireGuardAuthorizations: (tid, nid) => req('GET', `${t(tid)}/networks/${nid}/wireguard`),
  createWireGuardAuthorization: (tid, nid, body) => req('POST', `${t(tid)}/networks/${nid}/wireguard/authorizations`, body),
  updateWireGuardAuthorization: (tid, nid, id, body) => req('PATCH', `${t(tid)}/networks/${nid}/wireguard/authorizations/${id}`, body),
  deleteWireGuardAuthorization: (tid, nid, id) => req('DELETE', `${t(tid)}/networks/${nid}/wireguard/authorizations/${id}`),
  wireGuardAuthorizationConfig: (tid, nid, id) => req('POST', `${t(tid)}/networks/${nid}/wireguard/authorizations/${id}/config`),
  deviceTraffic: (tid, id, range = '24h') => req('GET', `${t(tid)}/devices/${id}/traffic-history?range=${range}`),
  kickDevice: (tid, id) => req('POST', `${t(tid)}/devices/${id}/kick`),
}

export const basePath = BASE
api.base = BASE
