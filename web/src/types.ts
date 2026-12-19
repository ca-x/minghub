import type { Endpoint, Reports } from './RelayEndpoints'
import type { RelayConnection } from './RelayTraffic'
import type { Site } from './RelaySites'
import type { Tunnel } from './ServiceTunnels'
import type { Session } from './Sessions'
import type { License } from './Settings'

export type Network = {
  mesh: string
  id: number
  name: string
  subnet: string
  peer: string
  transports?: Endpoint[] | null
  relay_ipv4?: string | null
  relay_ipv6?: string | null
  embedded: boolean
  shared: boolean | null
  ip_mode: 'ipv4' | 'ipv6' | 'dual_stack'
  no_tun: boolean
  disable_p2p: boolean
  revision: number
}
export type DeviceView = 'info' | 'diagnostics' | 'policy'
export type HostLoad = Record<'cpu' | 'memory' | 'disk' | 'down' | 'up' | 'rx' | 'tx' | 'overlayRx' | 'overlayTx', number | null>
export type HostSample = {
  time: number
  load: HostLoad | null
  details: { cpu: string; cores: number | null; memory: number | null; disk: number | null; addresses: string[] } | null
}
export type DeviceSort = 'name-asc' | 'name-desc' | 'seen-asc' | 'seen-desc' | 'source-ip-asc' | 'source-ip-desc' | 'virtual-ip-asc' | 'virtual-ip-desc'
export type Device = {
  metrics?: HostSample
  connectedSince?: number
  id: string
  network: number
  hostname: string
  displayName?: string
  note: string | null
  os: string
  os_version: string
  os_distribution: string
  version: string
  machine: string
  ip: string
  status: string
  seen: number
  created_at?: number | null
  source_ip?: string | null
  running: boolean
  failed: boolean
}
export type User = { name: string; nickname: string | null; role: string; workspace: string }
export type Overview = {
  checks?: Record<number, Record<string, Reports>>
  fakeTcp?: boolean
  sites?: Site[]
  lazycat?: boolean
  maskAddresses: boolean | null
  workspaceName: string | null
  files?: { mib: number; revision: number; usage?: { reserved: number; available: number; capacity: number } | null }
  tier: number
  tunnels: Tunnel[]
  sshCa: boolean
  terminal: Session[] | null
  sshSubject: string | null
  version: string
  license: License | null
  user: User
  networks: Network[]
  devices: Device[]
  pendingLimit?: number
  pendingAddresses?: string[]
  deadlines?: Record<string, number>
  members: User[]
  audit: { id: number; actor: string; time: number; event: string }[]
  policies: { target: string; body: string }[]
  peers: Record<
    number,
    {
      count: number
      listeners?: string[]
      connections: RelayConnection[]
      latencies?: Record<string, number>
    }
  >
  host: string | null
  defaultHost: string | null
  port: number
  now: number
}
export type Snapshot = {
  listeners?: string[]
  addresses?: string[]
  virtualIpv6?: string | null
  publicIpv6?: string | null
  peer: number
  time: number
  running: boolean
  revision: number | null
  udp: string
  tcp: string
  routes: {
    peer: number
    via: number
    ip: string | null
    host: string
    subnets: string[]
    cost: number
  }[]
  links: {
    id: string
    peer: number
    primary?: boolean
    addressFamily?: 'IPv4' | 'IPv6' | null
    protocol: string | null
    latency: number | null
    rx: number | null
    tx: number | null
    loss: number | null
  }[]
}
