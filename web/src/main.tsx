import { useConfirmation, Confirmations } from './Confirmation'
import { RelayTraffic, type RelayConnection } from './RelayTraffic'
import { CrossNetworks } from './CrossNetworks'
import { RelaySites,type Site } from "./RelaySites"
import { t, Preferences, brand } from './locale'
import { AccessOptions } from './AccessOptions'
import { DeletedDevices } from './DeletedDevices'
import { SubnetMigration } from './SubnetMigration'
import { useLoginGuard } from './useLoginGuard'
import { apiUrl, apiBase } from './endpoint'
import { About, NetworkOption, type License } from './Settings'
import { ClientGuide } from './ClientGuide'
import {
  ActivityIcon, AuditIcon, CheckIcon, CopyIcon, EditIcon, ExpandIcon, FileClockIcon, InfoIcon, KeyIcon,
  LoginIcon, LogoutIcon, MinimizeIcon, PlusIcon, RadioTowerIcon, RefreshIcon, RouterIcon, SaveIcon,
  TrashIcon, UserCircleIcon, UserMinusIcon, UserPlusIcon, UsersIcon, UserXIcon,
} from 'naive-icons'
import 'animal-island-ui/style'
import { Button, Card, Checkbox, Input, Radio, Select, Switch, Tag } from 'animal-island-ui'
import { lazy, Suspense, useEffect, useRef, useState, type FormEvent } from 'react'
import { createRoot } from 'react-dom/client'
import logo from '../../logo.png'
import './style.css'
import { Topology } from './Topology'
import { PolicyEditor } from './PolicyEditor'
import { ServiceTunnels, type Tunnel } from './ServiceTunnels'
import { TerminalIcon } from 'naive-icons'
import { Sessions, type Session } from './Sessions'
import { QRCodeCanvas } from 'qrcode.react'
import { QrCodeIcon } from 'naive-icons'
import { AuditLog, WireGuard, PolicyDiff } from './NetworkTools'
import { DeleteNetwork, DeviceAddress, PeerCheck } from './NetworkActions'
import { Address, AddressEditor, AddressPreference, AddressPrivacy } from './Address'
import { RelayOverview } from './RelayOverview'

type Network = {
  mesh: string
  id: number
  name: string
  subnet: string
  peer: string
  transports?: import('./RelayEndpoints').Endpoint[] | null
  embedded: boolean
  shared: boolean | null
  ip_mode: 'ipv4' | 'ipv6' | 'dual_stack'
  no_tun: boolean
  disable_p2p: boolean
  revision: number
}
type DeviceView = 'info' | 'diagnostics' | 'policy'
type DeviceSort = 'name-asc' | 'name-desc' | 'seen-asc' | 'seen-desc' | 'source-ip-asc' | 'source-ip-desc' | 'virtual-ip-asc' | 'virtual-ip-desc'
type Device = {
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
type User = { name: string; nickname: string | null; role: string; workspace: string }
export type Overview = {
  checks?: Record<number,Record<string,import('./RelayEndpoints').Reports>>
  fakeTcp?:boolean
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
const roles: Record<string, string> = {
  admin: t('管理员'),
  viewer: t('只读成员'),
  operator: t('运维成员'),
  owner: t('独立工作区'),
}
function fileCapacity(size: number) {
  const GiB = 1024 ** 3
  return size >= GiB ? `${(size / GiB).toLocaleString(undefined, { maximumFractionDigits: 1 })} GiB`
    : `${Math.floor(size / 1024 ** 2).toLocaleString()} MiB`
}
const date = (seconds: number) =>
  new Date(seconds * 1000).toLocaleString(document.documentElement.lang, { hour12: false })
const relativeFormat = new Intl.RelativeTimeFormat(document.documentElement.lang, { numeric: 'auto', style: 'short' })
const relativeTime = (seconds: number, now: number) => {
  const diff = Math.max(0, now - seconds)
  if (diff < 60) return relativeFormat.format(-Math.round(diff), 'second')
  if (diff < 3600) return relativeFormat.format(-Math.round(diff / 60), 'minute')
  if (diff < 86400) return relativeFormat.format(-Math.round(diff / 3600), 'hour')
  return relativeFormat.format(-Math.round(diff / 86400), 'day')
}
const pages = [t('网络与设备'), t('中继监控'), t('工作区成员'), t('审计日志'), t('关于'), t('个人设置'), t('服务穿透'), t('跨网互通')]
const navigation = [[0, RouterIcon], [1, RadioTowerIcon], [7, RouterIcon], [6, TerminalIcon], [2, UsersIcon], [3, AuditIcon], [4, InfoIcon]] as const
const online = (data: Overview, node: Device) => data.now - node.seen < 20

function numericIp(value: string): bigint | undefined {
  let address = value.split('%')[0]
  if (!address.includes(':')) {
    const parts = address.split('.')
    if (parts.length !== 4 || parts.some(part => !/^\d{1,3}$/.test(part) || Number(part) > 255)) return
    return parts.reduce((result, part) => (result << 8n) | BigInt(Number(part)), 0n)
  }
  if (address.includes('.')) {
    const split = address.lastIndexOf(':')
    const ipv4 = numericIp(address.slice(split + 1))
    if (ipv4 === undefined) return
    address = `${address.slice(0, split)}:${(ipv4 >> 16n).toString(16)}:${(ipv4 & 0xffffn).toString(16)}`
  }
  const halves = address.split('::')
  if (halves.length > 2) return
  const left = halves[0] ? halves[0].split(':') : []
  const right = halves[1] ? halves[1].split(':') : []
  const missing = 8 - left.length - right.length
  if ((halves.length === 1 && missing !== 0) || (halves.length === 2 && missing < 1)) return
  const parts = [...left, ...Array(halves.length === 2 ? missing : 0).fill('0'), ...right]
  if (parts.length !== 8 || parts.some(part => !/^[\da-f]{1,4}$/i.test(part))) return
  return parts.reduce((result, part) => (result << 16n) | BigInt(parseInt(part, 16)), 0n)
}

function compareIp(left: string, right: string): number {
  const a = numericIp(left)
  const b = numericIp(right)
  if (a !== undefined && b !== undefined) return a < b ? -1 : a > b ? 1 : 0
  if (a !== undefined) return -1
  if (b !== undefined) return 1
  return left.localeCompare(right, undefined, { numeric: true })
}

function dnsName(data: Overview, net: Network, node: Device) {
  if (data.tier < 2 || node.status !== 'approved') return ''
  const policy = (id: string) => JSON.parse(data.policies.find(row => row.target === id)?.body ?? '{}')
  const fields = { ...policy(String(net.id)), ...policy(node.id) }
  if (fields.enable_magic_dns !== true) return ''
  const domain = data.tier === 3 ? fields.dns?.domain || 'et.net' : 'et.net'
  const host = fields.hostname || node.hostname
  return host ? `${host}.${domain.replace(/\.$/, '')}` : ''
}

function MingInvite({ id, server, endpoint, copy, request, timedKey }: { timedKey?: string, id: number, server: string, endpoint: string, copy: (link: string) => void, request: (path: string, body: object) => Promise<{ link: string, ttl: number }> }) {
  const [link, setLink] = useState('')
  const [pending, setPending] = useState(false)
  const [failed, setFailed] = useState(false)
  const [deadline, setDeadline] = useState(0)
  const [seconds, setSeconds] = useState(0)
  useEffect(() => {
    if (!deadline) return
    function tick() {
      const left = Math.max(0, Math.ceil((deadline - Date.now()) / 1000))
      setSeconds(left)
      if (!left) { setLink(''); setDeadline(0) }
    }
    tick()
    const timer = window.setInterval(tick, 1000)
    return () => clearInterval(timer)
  }, [deadline])
  async function generate() {
    setFailed(false)
    setPending(true)
    setLink('')
    const start = Date.now()
    try {
      const result = await request(`ming/invite/${id}`, timedKey ? { timed_key: timedKey } : {})
      if (!result.link.startsWith('ming://join?')) throw Error()
      setDeadline(start + result.ttl * 1000)
      setLink(result.link)
    } catch { setFailed(true) }
    finally { setPending(false) }
  }
  return <div className="stack">
    <strong>{t('鸣台专用链接')}</strong>
    <small>{t('用鸣台扫码，或把链接粘贴到 CLI 或桌面端。也可以在此浏览器打开鸣台。链接仅能使用一次。')}</small>
    {link && seconds > 0 && <div className="access-qr">
      <QRCodeCanvas value={link} size={320} level="M" marginSize={4} role="img" aria-label={t('设备接入二维码')} />
      <Address>{link}</Address>
      <small>{seconds} s</small>
    </div>}
    {failed && <small role="alert">{t('无法生成接入码，请检查 MINGHUB_PUBLIC_URL 和配置服务器地址。')}</small>}
    <div className="row">
      {link && <>
        <Button type="primary" onClick={() => { if (Date.now() < deadline) location.assign(link) }}>{t('打开鸣台')}</Button>
        {navigator.clipboard && <Button icon={<CopyIcon />} onClick={() => copy(link)}>{t('复制鸣台链接')}</Button>}
      </>}
      <Button loading={pending} icon={<QrCodeIcon />} onClick={generate}>{t('生成鸣台链接')}</Button>
    </div>
    <details>
      <summary>{t('TCP 接入')}</summary>
      <div className="address"><Address>{server}</Address></div>
      <small>{t('只需能访问配置端口，无需登录控制台。将完整链接粘贴到鸣台的「连接 → 接入链接」，或用鸣台扫码。')}</small>
      <div className="row">
        {navigator.clipboard && <Button icon={<CopyIcon />} onClick={() => copy(endpoint)}>{t('复制 TCP 接入链接')}</Button>}
        <AccessCode key={endpoint} endpoint={endpoint} />
      </div>
      <div className="address"><Address>{endpoint}</Address></div>
    </details>
  </div>
}

function AccessCode({ endpoint }: { endpoint: string }) {
  const [shown, setShown] = useState(false)
  return <div className="access-code">
    <Button icon={<QrCodeIcon />} aria-expanded={shown} onClick={() => setShown(!shown)}>
      {shown ? t('隐藏二维码') : t('显示二维码')}
    </Button>
    {shown && <div className="access-qr">
      <QRCodeCanvas value={endpoint} size={320} level="M" marginSize={4} role="img" aria-label={t('设备接入二维码')} />
      <small>{t('扫码获取配置服务器地址。二维码含接入密钥，请勿公开或分享截图。')}</small>
    </div>}
  </div>
}

export type Snapshot = {
  listeners?:string[]
  addresses?:string[]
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
    primary?:boolean
    addressFamily?: 'IPv4' | 'IPv6' | null
    protocol: string | null
    latency: number | null
    rx: number | null
    tx: number | null
    loss: number | null
  }[]
}

function Diagnostics({ load, revision }: { load: () => Promise<Snapshot>; revision: number }) {
  const [snapshot, show] = useState<Snapshot>()
  const [busy, setBusy] = useState(false)
  const [error, warn] = useState('')
  async function refresh() {
    setBusy(true)
    warn('')
    try {
      show(await load())
    } catch {
      show(undefined)
      warn(t('未取得实例快照，请确认客户端已启动并保持连接后重试。'))
    } finally {
      setBusy(false)
    }
  }
  useEffect(() => { void refresh() }, [])
  return (
    <div className="stack">
      <div className="row">
        <Button icon={<ActivityIcon />} loading={busy} disabled={busy} onClick={refresh}>
          {snapshot ? t('刷新诊断') : t('连接诊断')}
        </Button>
        {snapshot && <Button onClick={() => show(undefined)}>{t('收起')}</Button>}
        {error && <small role="alert">{error}</small>}
      </div>
      {snapshot && (
        <section className="snapshot stack" aria-label={t('实例快照')}>
          <strong>
            Peer {snapshot.peer} · {snapshot.running ? t('运行中') : t('未运行')} · {date(snapshot.time)}
          </strong>
          <small>
            {t('最近下发版本')} {snapshot.revision ?? '—'} {t('/ 目标版本')} {revision} · UDP NAT{' '}
            {snapshot.udp} · TCP NAT {snapshot.tcp}
          </small>
          <small>{t('虚拟 IPv6 地址')} · <Address>{snapshot.virtualIpv6 || t('未知')}</Address></small>
          <small>{t('探测到的公网 IPv6')} · <Address>{snapshot.publicIpv6 || t('未知')}</Address></small>
          <strong>
            {t('活动连接 ·')} {snapshot.links.length}
          </strong>
          {snapshot.links.map((link, index) => (
            <div key={index}>
              <Tag color="app-green">{link.protocol || t('未知协议')}</Tag> Peer {link.peer} · {link.addressFamily ?? t('地址族未知')} ·{' '}
              {link.latency ? `${(link.latency / 1000).toFixed(1)} ms` : t('延迟未知')} {t('· 丢包')}{' '}
              {link.loss == null ? '—' : `${(link.loss * 100).toFixed(1)}%`}
              <br />
              <small>
                {t('接收')} {link.rx?.toLocaleString() ?? '—'} {t('B · 发送')}{' '}
                {link.tx?.toLocaleString() ?? '—'} B
              </small>
            </div>
          ))}
          <strong>
            {t('路由 ·')} {snapshot.routes.length}
          </strong>
          {snapshot.routes.map((route, index) => (
            <div className="route" key={index}>
              <div>
                {route.host || `Peer ${route.peer}`} · {route.ip || t('无虚拟地址')}
                <br />
                <small>
                  Peer {route.peer} {route.subnets.join(' · ')}
                </small>
              </div>
              <strong>
                {route.peer === snapshot.peer
                  ? t('本机')
                  : !route.via
                    ? t('下一跳未知')
                    : route.peer === route.via
                      ? t('直连')
                      : `${t('经 Peer')} ${route.via} ${t('中转')}`}{' '}
                {t('· 开销')} {route.cost}
              </strong>
            </div>
          ))}
          <small>{t('来自客户端的瞬时快照，每项最多 512 条。路由可见不代表业务端口可达。')}</small>
        </section>
      )}
    </div>
  )
}

function Policy({
  data,
  net,
  node,
  save,
  request,
  busy,
}: {
  data: Overview
  net: Network
  node?: Device
  save: (body: object, done: () => void) => void
  request: (
    path: string,
  ) => Promise<{ revision: number; time: number; replaced_by: string; body: string }[]>
  busy: boolean
}) {
  const ask = useConfirmation()
  const target = node?.id ?? String(net.id)
  const original = data.policies.find((row) => row.target === target)?.body ?? '{}'
  const [draft, edit] = useState<{ text: string; revision: number }>()
  const [advanced, showAdvanced] = useState(false)
  const [warning, warn] = useState('')
  const [versions, list] = useState<Awaited<ReturnType<typeof request>>>()
  const text = draft?.text ?? JSON.stringify(JSON.parse(original), null, 2)
  function set(value: string) {
    warn('')
    edit({ text: value, revision: draft?.revision ?? net.revision })
  }
  function parse() {
    const fields = JSON.parse(text)
    if (!fields || Array.isArray(fields) || typeof fields !== 'object') throw Error()
    return fields
  }
  function preset(value: object) {
    try {
      set(JSON.stringify({ ...parse(), ...value }, null, 2))
    } catch {
      warn(t('请先修正 JSON 格式'))
    }
  }
  function submit() {
    try {
      const fields = parse()
      save(
        {
          action: 'policy',
          id: net.id,
          device: node?.id,
          fields,
          revision: draft?.revision ?? net.revision,
        },
        () => {
          edit(undefined)
          list(undefined)
        },
      )
    } catch {
      warn(t('需要 JSON 对象，请检查字段、引号和逗号'))
    }
  }
  const gateways = data.devices.filter(
    (candidate) =>
      candidate.network === net.id &&
      candidate.id !== node?.id &&
      candidate.status === 'approved' &&
      JSON.parse(data.policies.find((row) => row.target === candidate.id)?.body ?? '{}')
        .enable_exit_node === true,
  )
  let fields
  try {
    fields = parse()
  } catch {
    fields = null
  }
  const exits = Array.isArray(fields?.exit_nodes) ? fields.exit_nodes : []
  const [lan, setLan] = useState('')
  const advertised = Array.isArray(fields?.proxy_cidrs) ? fields.proxy_cidrs.map(String) : []
  const inherited = node ? JSON.parse(data.policies.find(row => row.target === String(net.id))?.body ?? '{}') : undefined
  function hostnameError(fields: { hostname?: unknown } | null) {
    if (!node || !fields || !draft || data.tier < 2 || fields.hostname === JSON.parse(original).hostname) return ''
    if (fields.hostname !== undefined && (typeof fields.hostname !== 'string' || !/^[a-z0-9](?:[a-z0-9-]{0,30}[a-z0-9])?$/i.test(fields.hostname))) {
      return t('主机名限 1 至 32 个英文字母、数字或短横线，不能以短横线开头或结尾。')
    }
    const desired = fields.hostname ?? inherited.hostname ?? node.hostname
    const names = new Map(data.policies.map(row => [row.target, JSON.parse(row.body).hostname]))
    const conflict = data.devices.some(peer => peer.network === net.id && peer.id !== node.id && peer.status === 'approved' &&
      String(names.get(peer.id) ?? inherited.hostname ?? peer.hostname).toLowerCase() === String(desired).toLowerCase())
    return desired && conflict ? t('此网络已有设备使用该主机名，请换一个。') : ''
  }
  const hostError = hostnameError(fields)
  const gatewaySettings = node && fields && !advanced ? (
    <section className="snapshot stack">
      <strong>{t('宣告局域网 · Advertise routes')}</strong>
      <small>
        {t('仅在能访问目标局域网的设备上设置私有 IPv4 网段。应用前请检查访问权限和网段冲突。')}
      </small>
      <Input
        aria-label={t('局域网 CIDR')}
        placeholder="192.168.10.0/24"
        value={lan}
        onChange={(event) => setLan(event.target.value)}
      />
      <div className="row">
        <Button
          disabled={!lan.trim()}
          onClick={() => {
            preset({ proxy_cidrs: [...new Set([...advertised, lan.trim()])] })
            setLan('')
          }}
        >
          {t('添加网段')}
        </Button>
        {advertised.map((cidr: string, index: number) => (
          <Button
            key={index}
            onClick={() =>
              preset({
                proxy_cidrs: advertised.filter(
                  (_: string, position: number) => position !== index,
                ),
              })
            }
          >
            {cidr} ×
          </Button>
        ))}
      </div>
      <div className="row spread">
        <strong>{t('允许作为出口节点')}</strong>
        <Switch
          aria-label={t('允许作为出口节点')}
          checked={fields.enable_exit_node === true}
          disabled={exits.length > 0}
          onChange={(enabled) => preset({ enable_exit_node: enabled })}
        />
      </div>
      {!fields.enable_exit_node && (
        <>
          <strong>{t('使用出口节点 · Exit node')}</strong>
          <Select
            aria-label={t('使用出口节点')}
            value={exits.length ? String(exits[0]) : 'none'}
            onChange={(ip) => preset({ exit_nodes: ip === 'none' ? [] : [ip] })}
            options={[
              { key: 'none', label: t('不使用出口') },
              ...gateways.map((candidate) => ({
                key: candidate.ip,
                label: `${candidate.displayName || candidate.hostname} · ${candidate.ip}${online(data, candidate) ? '' : ' ' + t('· 离线')}`,
              })),
              ...(exits.length && !gateways.some((candidate) => candidate.ip === exits[0])
                ? [{ key: String(exits[0]), label: `${t('不可用 ·')} ${exits[0]}` }]
                : []),
            ]}
          />
          {exits.length > 1 && <small>{t('已设置多个出口，重新选择将替换整个列表。')}</small>}
        </>
      )}
      <small>
        {t(
          '出口能看到经它转发的流量。仅对进入 EasyTier 的流量生效，不会强制更改系统默认路由。修改后需在下方保存策略。',
        )}
      </small>
    </section>
  ) : null
  const editor = (
    <div className="stack">
      <small>
        {node ? t('同名字段优先使用设备值，列表整体替换。') : t('应用到本网络所有已批准设备。')}{' '}
        {t('修改先存入草稿，点击「保存策略」后才会下发。')}
      </small>
      {advanced ? (
        <label>{t('策略 JSON')}
          <textarea rows={12} value={text} spellCheck={false} onChange={event => set(event.target.value)} />
        </label>
      ) : fields && (
        <PolicyEditor gatewaySettings={gatewaySettings} fields={fields} subnet={net.subnet} tier={data.tier} relayOnly={net.disable_p2p}
          inherited={inherited} deviceHost={node?.hostname} hostError={hostError}
          update={preset} />
      )}
      <div className="row spread">
        <Button type="text" size="small" onClick={() => {
          if (!fields) return warn(t('请先修正 JSON 格式'))
          warn('')
          showAdvanced(!advanced)
        }}>{advanced ? t('图形编辑') : t('高级 JSON')}</Button>
        {draft && <small>{t('草稿未保存')}</small>}
      </div>
      {warning && <strong role="alert">{warning}</strong>}
      {hostError && (advanced || !(fields?.enable_magic_dns ?? inherited?.enable_magic_dns)) && <strong role="alert">{hostError}</strong>}
      {draft && draft.revision !== net.revision && (
        <small>
          {t('服务器已更新至版本')} {net.revision}
          {t('，请重新载入后再编辑。')}
        </small>
      )}
      <div className="row">
        <Button
          icon={<SaveIcon />}
          type="primary"
          disabled={busy || !draft || !!hostError || draft.revision !== net.revision}
          onClick={submit}
        >
          {t('保存策略')}
        </Button>
        <Button
          icon={<RefreshIcon />}
          onClick={() => {
            edit(undefined)
            warn('')
          }}
        >
          {t('重新载入')}
        </Button>
        <Button
          icon={<FileClockIcon />}
          onClick={async () => {
            try {
              list(await request(`history/${net.id}/${target}`))
            } catch {
              warn(t('无法获取历史版本'))
            }
          }}
        >
          {t('历史版本')}
        </Button>
      </div>
      {versions && !versions.length && <small>{t('暂无历史版本')}</small>}
      {versions?.map((version) => (
        <div key={version.revision} className="row spread">
          <small>
            {t('版本')} {version.revision} · {date(version.time)} {t('由')} {version.replaced_by}{' '}
            {t('替换')}
          </small>
          <Button
            size="small"
            onClick={async () => {
              if (!draft || await ask(t('载入草稿'), t('用此版本替换当前草稿？保存后才会下发。'), String(version.revision), false))
                set(JSON.stringify(JSON.parse(version.body), null, 2))
            }}
          >
            {t('载入草稿')}
          </Button>
          {fields && <PolicyDiff current={fields} saved={JSON.parse(version.body)} update={preset} />}
        </div>
      ))}
    </div>
  )
  if (node) return editor
  return (
    <details>
      <summary>{t('网络策略')} {t('· ACL / 路由 / 端口转发')}</summary>
      {editor}
    </details>
  )
}

function EmbeddedCredentials({ mesh, load, copy, busy }: {
  mesh: string
  load: (show: (value: string) => void) => void
  copy: (value: string) => void
  busy: boolean
}) {
  const [secret, setSecret] = useState('')
  useEffect(() => {
    if (!secret) return
    const hide = () => setSecret('')
    const timer = setTimeout(hide, 30000)
    document.addEventListener('visibilitychange', hide)
    return () => {
      clearTimeout(timer)
      document.removeEventListener('visibilitychange', hide)
    }
  }, [secret])
  return <div className="stack">
    <strong>{t('EasyTier 网络名')}</strong>
    <div className="row spread">
      <div className="address"><Address>{mesh}</Address></div>
      <Button icon={<CopyIcon />} onClick={() => copy(mesh)}>{t('复制网络名')}</Button>
    </div>
    <small>{t('手动组网时使用这个网络名和密码。通过配置服务器接入时会自动下发。')}</small>
    <div className="row">
      <Button icon={<KeyIcon />} disabled={busy} onClick={() => secret ? setSecret('') : load(setSecret)}>
        {secret ? t('隐藏网络密码') : t('查看网络密码')}
      </Button>
      {secret && <Button icon={<CopyIcon />} onClick={() => copy(secret)}>{t('复制网络密码')}</Button>}
    </div>
    {secret && <>
      <div className="address" style={{ whiteSpace: 'pre-wrap' }}>{secret}</div>
      <small>{t('30 秒后自动隐藏。持有网络凭据的设备可直接组网，请勿公开。')}</small>
    </>}
  </div>
}

function NetworkCredentials({ external }: { external: boolean }) {
  const [networkName, setNetworkName] = useState('')
  const joining = external && networkName.length > 0
  return <>
    <label>
      {t('EasyTier 网络名')}
      <Input name="network_name" value={networkName} maxLength={128} pattern=".*\S.*"
        onChange={(event) => setNetworkName(event.target.value)}
        placeholder={t(external ? '接入已有网络时填写' : '留空自动生成')} />
      {external && <small>{t('使用对方提供的网络名和密码。通过公共节点新建网络时，网络名可留空。')}</small>}
    </label>
    <label>
      {joining ? t('网络密码') : t('网络密码（可选）')}
      <Input name="network_secret" type="password" autoComplete="new-password" required={joining}
        maxLength={128} pattern=".*\S.*" placeholder={joining ? t('输入对方提供的网络密码') : t('留空自动生成')} />
    </label>
  </>
}

const LoginChallenge = lazy(() => import('./LoginChallenge'))
const consoleHeaders = { 'X-MingHub-Console': location.protocol }
const logoutKey = 'logout:' + apiBase.href

function App() {
  const ask = useConfirmation()
  const [deviceCode, setDeviceCode] = useState(new URLSearchParams(location.search).get('device'))
  const approvalDialog = useRef<HTMLDialogElement>(null)
  function dismissDeviceApproval() {
    const url = new URL(location.href)
    url.searchParams.delete('device')
    history.replaceState(history.state, '', url)
    setDeviceCode(null)
  }
  const [token, setToken] = useState('')
  const [restoring, restore] = useState(true)
  const guard = useLoginGuard()
  const [view] = useState(() => history.state?.consoleView)
  const [wideLayout, setWideLayout] = useState(() => localStorage.getItem('minghub-console-width') === 'wide')
  const [data, setData] = useState<Overview>()
  useEffect(() => {
    const dialog = approvalDialog.current
    if (deviceCode !== null && dialog && !dialog.open) {
      dialog.showModal()
      dialog.querySelector<HTMLButtonElement>('[data-approval-cancel]')?.focus()
    }
  }, [deviceCode, !!data])
  const [page, setPage] = useState<string>(pages[view?.page] ?? pages[0])
  const [relayQuery,filterRelays]=useState('')
  const [selected, select] = useState<number>(view?.network ?? 0)
  const [query, search] = useState('')
  const [deviceSort, setDeviceSort] = useState<DeviceSort>('seen-desc')
  const [filter, setFilter] = useState('all')
  const [access, setAccess] = useState<{ network: number; key: string }>()
  const accessGeneration = useRef(0)
  function hideAccess() {
    accessGeneration.current++
    setAccess(undefined)
  }
  async function showAccess(network: number) {
    const generation = ++accessGeneration.current
    const { key } = await request(`access/${network}`, {})
    if (generation === accessGeneration.current) setAccess({ network, key })
  }
  const [busy, setBusy] = useState(false)
  const [notice, notify] = useState('')
  const [role, setRole] = useState('viewer')
  const invite = useRef<HTMLDialogElement>(null)
  const [inviteError, setInviteError] = useState('')
  const [create, setCreate] = useState(false)
  const [noTun, setNoTun] = useState(false)
  const [relayOnly, setRelayOnly] = useState(false)
  const [client, setClient] = useState('ming')
  const [mode, setMode] = useState('shared')
  const [relayIpMode, setRelayIpMode] = useState<'ipv4' | 'ipv6' | 'dual_stack'>('ipv4')
  const [configureSite, setConfigureSite] = useState(false)
  const [pendingSelection, setPendingSelection] = useState<string[]>([])
  const [section, setSection] = useState<string>(view?.section ?? 'devices')
  useEffect(() => {
    history.replaceState({ ...history.state, consoleView: { page: pages.indexOf(page), network: selected, section } }, '')
  }, [page, selected, section])
  useEffect(() => setPendingSelection([]), [selected])
  useEffect(() => {
    const key = `minghub-device-sort:${data?.user.name ?? ''}`
    const saved = localStorage.getItem(key) as DeviceSort | null
    if (saved && ['name-asc','name-desc','seen-asc','seen-desc','source-ip-asc','source-ip-desc','virtual-ip-asc','virtual-ip-desc'].includes(saved)) setDeviceSort(saved)
  }, [data?.user.name])
  const [panel, setPanel] = useState<{ id: string; view: DeviceView }>()
  const [visitedDevices, visit] = useState<Set<string>>(new Set())
  function showDevices() {
    setPanel(undefined)
    visit(new Set())
    setSection('devices')
    search('')
    setFilter('all')
    hideAccess()
  }

  function clear() {
    setPanel(undefined)
    visit(new Set())
    sessionStorage.removeItem('session')
    restore(false)
    setSection('devices')
    setData(undefined)
    setToken('')
    hideAccess()
    select(0)
    search('')
    setFilter('all')
    filterRelays('')
    setPage(pages[0])
    setRole('viewer')
    setInviteError('')
    setCreate(false)
  }
  useEffect(() => {
    const controller = new AbortController()
    const { signal } = controller
    function signedOut(event: StorageEvent) {
      if (event.key === logoutKey) {
        controller.abort()
        clear()
      }
    }
    window.addEventListener('storage', signedOut)
    async function resume() {
      try {
        const response = await fetch(apiUrl('session'), {
          method: 'POST', headers: consoleHeaders, cache: 'no-store', signal,
        })
        const saved = response.ok ? (await response.json()).token : sessionStorage.getItem('session')
        if (!signal.aborted) {
          if (saved) setToken(saved)
          else restore(false)
        }
      } catch {
        if (!signal.aborted) restore(false)
      }
    }
    resume()
    return () => {
      controller.abort()
      window.removeEventListener('storage', signedOut)
    }
  }, [])
  async function request(path: string, body?: object, signal?: AbortSignal) {
    const response = await fetch(apiUrl(path), {
      method: body ? 'POST' : 'GET',
      headers: { ...consoleHeaders, 'Content-Type': 'application/json', Authorization: `Bearer ${token}` },
      body: JSON.stringify(body),
      cache: 'no-store',
      signal,
    })
    if (path === 'login' && response.status === 429) {
      const seconds = Number(response.headers.get('Retry-After'))
      if (seconds > 0) {
        guard.start(seconds)
        return
      }
    }
    if (response.status === 401) {
      clear()
      throw Error(path === 'login' ? t('账号或密码不正确') : t('登录已过期，请重新登录'))
    }
    if (path.startsWith('ssh/') && response.status === 403)
      throw Error(t('未获 SSH 授权，请让管理员检查账号、设备、系统用户与有效期。'))
    if (response.status === 400 && path.endsWith('/limited')) throw Error(t('请选择有效的未来时间。'))
    if (path.startsWith('network-subnet/')) {
      if (response.status === 422) throw Error(t('请输入有效的私有 IPv4 /24 网段。'))
      if (response.status === 412) throw Error(t('网络配置已变化，请重新预览。'))
      if (response.status === 409) throw Error(t('中继切换失败，未保存新网段。'))
    }
    if (response.status === 507 && body && 'action' in body && body.action === 'approve')
      throw Error(t('网段已满。请释放地址后再批准设备。'))
    if (response.status === 410) throw Error(t('已失效'))
    if (response.status === 403 && path === 'password')
      throw Error(t('当前密码不正确，或新密码与原密码相同'))
    if (path === 'profile' && response.status === 409) throw Error(t('账号已被使用，请换一个'))
    if (path === 'profile' && response.status === 400) throw Error(t('账号限 1 至 48 个英文字母、数字、点、短横线或下划线。'))
    if (response.status===422 && path==='change' && body && 'action' in body && body.action==='delete_device') throw Error(t('请先移除关联的服务穿透或出口节点引用。'))
    if (response.status===400 && (path==='sites'||path==='embedded')) throw Error(t('请检查协议、地址、端口冲突和设备能力。'))
    if (response.status === 400 && body && 'action' in body && body.action === 'relay_host')
      throw Error(t('请输入有效的域名或 IP 地址，不含协议、端口或路径。'))
    if (response.status === 409 && body && 'action' in body && body.action === 'delete_network')
      throw Error(t('请先撤销已批准的设备和 WireGuard 客户端，等待在线实例停止。'))
    if (response.status === 409 && body && 'action' in body && body.action === 'create')
      throw Error(t('请检查显示名称、EasyTier 网络名或中继端口是否已被使用。'))
    if (path === 'change' && body && 'action' in body && body.action === 'assign') {
      if (response.status === 400) throw Error(t('地址不在当前网段。'))
      if (response.status === 409) throw Error(t('地址已被设备占用。'))
      if (response.status === 422) throw Error(t('地址已保留，请使用其他地址。'))
      if (response.status === 412) throw Error(t('网络配置已更新，请刷新后重试。'))
    }
    if (!response.ok)
      throw Error(
        (
          {
            400: t(
              '请检查地址、密码长度或策略字段。子网需为不与虚拟网重叠的私有 IPv4 CIDR，出口需为同网络已批准的出口设备。',
            ),
            403: t('当前账号没有操作权限'),
            402: t('设备已达授权上限，请先撤销其他设备或升级授权'),
            404: t('记录不存在，或授权码已失效'),
            422: t('请检查授权签名、绑定地址和有效期'),
            409: t('名称、IP、端口、设备状态或配置版本发生冲突，请刷新后重试'),
            429: t('请求过于频繁，请稍后重试'),
          } as Record<number, string>
        )[response.status] ?? `${t('操作失败 (')}${response.status})`,
      )
    return response.json()
  }
  async function run(task: () => Promise<void>) {
    setBusy(true)
    notify('')
    try {
      await task()
    } catch (error) {
      notify(error instanceof Error ? error.message : t('操作失败'))
    } finally {
      setBusy(false)
    }
  }
  useEffect(() => {
    if (!token) return
    let current = true
    async function refresh() {
      try {
        let value = await request('overview')
        if (current && localStorage.getItem('maskAddresses') === 'true') {
          if (value.maskAddresses == null) {
            await request('address-privacy', { masked: true, migrate: true })
            value = await request('overview')
          }
          localStorage.removeItem('maskAddresses')
        }
        if (current) { setData(value); restore(false) }
      } catch {
        if (current) { restore(false); notify(t('无法刷新，请检查网络或重新登录')) }
      }
    }
    refresh()
    const timer = setInterval(refresh, 5000)
    return () => {
      current = false
      clearInterval(timer)
    }
  }, [token])
  function change(body: object, success?: (created?: number) => void) {
    run(async () => {
      const { created } = await request('change', body)
      if (created) { select(created); showDevices() }
      success?.(created)
      setData(await request('overview'))
      notify(t('已保存，在线设备将在下次心跳同步'))
    })
  }
  const form = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    return Object.fromEntries(new FormData(event.currentTarget))
  }
  const message = notice && (
    <div className="notice" role="status">
      {notice}
      <Button type="text" onClick={() => notify('')}>
        {t('关闭')}
      </Button>
    </div>
  )
  if (!data && restoring) return <main className="login" aria-busy="true">{brand}</main>
  if (!data)
    return (
      <main className="login">
        <Preferences />
        {guard.challenge && <div className="login-challenge">
          <p role="status">{t('连续登录失败，请完成验证或等待 {s} 秒后重试。').replace('{s}', String(guard.remaining + 30))}</p>
          <small>{t('用摇杆或方向键移动，用红色按钮或空格键抓取玩具，再移到出口放下。')}</small>
          <Suspense><LoginChallenge done={guard.done} /></Suspense>
        </div>}
        <Card pattern="app-green">
          <form
            onSubmit={(event) => {
              const credentials = form(event)
              if (busy || guard.blocked) return
              run(async () => {
                const result = await request('login', credentials)
                if (!result) return
                sessionStorage.removeItem('session')
                restore(true)
                setToken(result.token)
              })
            }}
          >
            <img width="116" height="116" src={logo} alt="" />
            <h1>{brand}</h1>
            <p className="login-caption">{t('EasyTier 私有控制台')}</p>
            <label>
              {t('账号')}
              <Input name="name" autoComplete="username" defaultValue="admin" required />
            </label>
            <label>
              {t('密码')}
              <Input
                name="password"
                type="password"
                autoComplete="current-password"
                required
                placeholder={t('输入管理员或成员密码')}
              />
            </label>
            {guard.blocked && !guard.challenge && <span role="status">{t('验证通过，{s} 秒后可重试。').replace('{s}', String(guard.remaining))}</span>}
            <Button disabled={guard.blocked} icon={<LoginIcon />} type="primary" htmlType="submit" block loading={busy}>
              {t('进入工作区')}
            </Button>
            {message}
          </form>
        </Card>
      </main>
    )

  const net = data.networks.find((item) => item.id === selected) ?? data.networks[0]
  const devices = data.devices.filter((node) => node.network === net?.id)
  const pending = devices.filter(node => node.status === 'pending')
  const selectedPending = pending.filter(node => pendingSelection.includes(node.id))
  async function rejectPending(nodes: Device[], all: boolean) {
    if (!net || !nodes.length) return
    if (!(await ask(t(all ? '清空待审批' : '拒绝所选'),
      t('拒绝这些设备的接入申请。已分配固定地址的设备会标记为已撤销。'), String(nodes.length)))) return
    run(async () => {
      await request(`pending-devices/${net.id}/reject`, { ids: nodes.map(node => node.id) })
      setPendingSelection([])
      setData(await request('overview'))
    })
  }

  const visible = devices.filter((node) => {
    const matches =
      filter === 'all' ||
      node.status === filter ||
      (filter === 'online' && online(data, node)) ||
      (filter === 'offline' && !online(data, node)) ||
      (filter === 'failed' && node.failed)
    return (
      matches &&
      [node.note ?? '', node.displayName ?? '', node.hostname, node.os, node.ip, node.machine, node.version].some((value) =>
        value.toLowerCase().includes(query.trim().toLowerCase()),
      )
    )
  })
  const sortDirection = deviceSort.endsWith('-desc') ? -1 : 1
  const sortField = deviceSort.replace(/-(asc|desc)$/, '')
  visible.sort((left, right) => {
    let order = 0
    if (sortField === 'name') order = left.hostname.localeCompare(right.hostname, undefined, { numeric: true, sensitivity: 'base' })
    if (sortField === 'seen') order = left.seen - right.seen
    if (sortField === 'source-ip') order = compareIp(left.source_ip ?? '', right.source_ip ?? '')
    if (sortField === 'virtual-ip') order = compareIp(left.ip, right.ip)
    return order * sortDirection || left.id.localeCompare(right.id)
  })
  const editable = data.user.role !== 'viewer'
  const canManageCrossNetworks = data.user.role === 'admin' || data.user.role === 'owner'
  const canInvite = ['admin', 'owner'].includes(data.user.role)
  const key = access && access.network === net?.id ? access.key : ''
  const server = `tcp://${data.host || location.hostname}:${data.port}`

  async function saveRelayHost(host: string) {
    if (data?.host && host !== data.host && !await ask(t('保存设置'), t('将更新所有工作区的内置中继地址。使用旧配置地址的客户端需要手动更换地址。继续吗？'), host)) return
    run(async () => {
      await request('change', { action: 'relay_host', host })
      setData(await request('overview'))
      notify(t('中继地址已保存'))
    })
  }
  function copy(value: string) {
    run(async () => {
      if (!navigator.clipboard) throw Error(t('当前页面不是安全上下文，请手动选择地址复制'))
      await navigator.clipboard.writeText(value)
      notify(t('已复制到剪贴板'))
    })
  }
  const settings = (
    noTun: boolean,
    relayOnly: boolean,
    onTun: (value: boolean) => void,
    onRelay: (value: boolean) => void,
  ) => (
    <div className="network-options">
      <NetworkOption label={t('无 TUN')} value={noTun} toggle={onTun}
        help={t('不创建虚拟网卡。适合无网卡权限的容器或仅做转发的节点。要通过虚拟 IP 直接访问其他设备，请保持关闭。')} />
      <NetworkOption label={t('仅中继')} value={relayOnly} toggle={onRelay}
        help={t('关闭设备间的 P2P 直连，流量全部经过中继。仅在直连受限或需要集中转发时开启，会占用中继带宽。')} />
    </div>
  )
  function navigate(item: string) {
    setPage(item)
    hideAccess()
    notify('')
  }
  function toggleWideLayout() {
    setWideLayout(current => {
      const next = !current
      localStorage.setItem('minghub-console-width', next ? 'wide' : 'standard')
      return next
    })
  }
  return (
    <AddressPrivacy.Provider value={data.maskAddresses ?? false}>
    <main className={wideLayout ? 'console-wide' : undefined}>
      <header>
        <div className="brand">
          <img width="58" height="58" src={logo} alt="" />
          <div>
            <h1>{brand}</h1>
            <small>{data.workspaceName || (data.user.workspace === 'default' ? t('默认工作区') : data.user.workspace)} · EasyTier</small>
          </div>
        </div>
        <div className="row">
          <Button
            type="text"
            icon={wideLayout ? <MinimizeIcon aria-hidden="true" /> : <ExpandIcon aria-hidden="true" />}
            title={wideLayout ? t('标准宽度') : t('宽版布局')}
            aria-label={t('宽版布局')}
            aria-pressed={wideLayout}
            onClick={toggleWideLayout}
          />
          <Preferences />
          <Button icon={<UserCircleIcon />} title={t('个人设置')} aria-label={`${t('个人设置')} · ${data.user.name}`}
            type={page === pages[5] ? 'primary' : 'text'} onClick={() => navigate(pages[5])}>
            {data.user.nickname || data.user.name}
          </Button>
          <Tag color="app-green">{roles[data.user.role]}</Tag>
          <Button
            icon={<LogoutIcon />}
            onClick={() => run(async () => {
              await request('logout', {})
              clear()
              localStorage.setItem(logoutKey, String(Date.now()))
            })}
          >
            {t('退出')}
          </Button>
        </div>
      </header>
      <nav>
        <div className="nav-glass" aria-hidden="true">
          <span /><span /><span /><span />
        </div>
        {navigation.map(([index, Icon]) => (index === 6 && !editable) || (index === 7 && !canManageCrossNetworks) ? null : (
          <Button
            key={pages[index]}
            icon={<Icon color="currentColor" />}
            aria-label={pages[index]}
            aria-current={page === pages[index] ? 'page' : undefined}
            type={page === pages[index] ? 'primary' : 'text'}
            onClick={() => navigate(pages[index])}
          >
            {index === 0 || index === 7
              ? <><span className="wide-name">{pages[index]}</span><span className="compact-name">{t(index === 0 ? '虚拟网络' : '跨网')}</span></>
              : pages[index]}
          </Button>
        ))}
      </nav>
      {deviceCode === null && message}
      {deviceCode !== null && (
        <dialog ref={approvalDialog} className="device-approval-dialog" aria-labelledby="device-approval-title"
          onCancel={event => { event.preventDefault(); if (!busy) dismissDeviceApproval() }}>
          <h2 id="device-approval-title">{t('授权客户端')}</h2>
          <p>{t('请核对客户端上的设备码。仅允许本人发起的请求，授权后客户端可以使用当前账号的网络管理权限。')}</p>
          <form onSubmit={(event) => {
            const { code } = form(event)
            const approve = (event.nativeEvent as SubmitEvent).submitter?.getAttribute('value') === 'yes'
            run(async () => {
              await request('v1/auth/device/confirm', { code, approve })
              dismissDeviceApproval()
              notify(approve ? t('已授权，请返回客户端') : t('已拒绝授权'))
            })
          }}>
            <p>{t('权限范围')} · {data.workspaceName || data.user.workspace} · {roles[data.user.role]}</p>
            <Input name="code" required defaultValue={deviceCode} autoComplete="off" aria-label={t('设备码')} />
            <div className="row">
              <Button htmlType="button" data-approval-cancel disabled={busy} onClick={dismissDeviceApproval}>{t('取消')}</Button>
              <Button htmlType="submit" value="no" disabled={busy}>{t('拒绝')}</Button>
              <Button htmlType="submit" value="yes" type="primary" disabled={busy}>{t('确认授权')}</Button>
            </div>
          </form>
          {message}
        </dialog>
      )}
      {(page === pages[0] || page === pages[1]) && <section className="stats">
        {(() => {
          const embeddedCount = data.networks.filter(item => item.embedded).length
          const siteCount = new Set((data.sites ?? []).map(site => site.node)).size
          return [
            [t('虚拟网络'), data.networks.length],
            [t('在线设备'), data.devices.filter((node) => online(data, node)).length],
            [t('待审批'), data.devices.filter((node) => node.status === 'pending').length],
            [t('内置中继'), embeddedCount],
            [t('自建中继'), siteCount],
            [t('中继合计'), embeddedCount + siteCount],
          ]
        })().map(([name, count]) => (
          <div key={name}>
            <strong>{count}</strong>
            {name}
          </div>
        ))}
      </section>}
      {page === pages[0] && (
        <section className="layout">
          <aside>
            <Card>
              <div className="stack">
                <div className="client-guide-heading">
                  <h2>{t('我的网络')}</h2>
                  <ClientGuide />
                </div>
                {data.networks.map((item) => (
                  <Button
                    key={item.id}
                    type={item === net && !create ? 'primary' : 'default'}
                    onClick={() => {
                      select(item.id)
                      setCreate(false)
                      showDevices()
                    }}
                  >
                    {item.name}
                  </Button>
                ))}
                {editable && (
                  <Button
                    icon={<PlusIcon />}
                    type="dashed"
                    onClick={() => {
                      setCreate(true)
                      setMode('shared')
                      setRelayIpMode('ipv4')
                      setConfigureSite(false)
                      hideAccess()
                    }}
                  >
                    {t('新建网络')}
                  </Button>
                )}
              </div>
            </Card>
          </aside>
          {!net || create ? (
            editable ? (
              <Card>
                <form
                  onSubmit={(event) => {
                    const values = form(event)
                    change(
                      { action: 'create', peer: '', ...values, shared: !!data.host && mode === 'shared', ip_mode: mode === 'external' ? 'ipv4' : relayIpMode, no_tun: noTun, disable_p2p: relayOnly },
                      (created) => {
                        setCreate(false)
                        if (created && configureSite) {
                          filterRelays(String(values.name).trim())
                          navigate(pages[1])
                        }
                        setConfigureSite(false)
                      },
                    )
                  }}
                >
                  <h2>{t('创建虚拟网络')}</h2>
                  <label>
                    {t('网络显示名称')}
                    <Input name="name" required maxLength={40} placeholder={t('例如：家庭实验室')} />
                  </label>
                  {data.host && (
                    <div className="stack">
                      <strong>{t('中继模式')}</strong>
                      <Select aria-label={t('中继模式')} value={mode} onChange={setMode} options={[
                        { key: 'shared', label: t('共享中继') }, { key: 'dedicated', label: t('独立中继') }, { key: 'external', label: t('外部中继') },
                      ]} />
                      {mode !== 'external' && <label>{t('内置中继 IP 监听')}<Select aria-label={t('内置中继 IP 监听')} value={relayIpMode} onChange={value => setRelayIpMode(value as typeof relayIpMode)} options={[
                        {key:'ipv4',label:'IPv4'}, {key:'ipv6',label:'IPv6'}, {key:'dual_stack',label:t('双栈')},
                      ]} /></label>}
                      {data.user.role === 'admin' && (
                        <Checkbox value={configureSite ? ['site'] : []}
                          options={[{ value: 'site', label: t('创建后配置自建中继') }]}
                          onChange={(values) => setConfigureSite(values.length > 0)} />
                      )}
                    </div>
                  )}
                  {mode === 'external' || !data.host ? (
                    <label>
                      {t('外部共享节点地址')}
                      <Input name="peer" required placeholder="tcp://relay.example.com:11010" />
                      <small>{t('支持 wg:// 等 EasyTier 节点地址。原生 WireGuard 客户端请使用内置中继。')}</small>
                    </label>
                  ) : mode === 'shared' ? <p><Address>{data.host}</Address> · {t('多个网络共用一组 TCP 和 UDP 端口，各自使用独立密钥。')}</p> : (
                    <p>
                      {t('将在')} <Address>{data.host}</Address> {t('启动独立中继，请在创建后查看需映射的端口。')}
                    </p>
                  )}
                  <NetworkCredentials key={mode} external={mode === 'external' || !data.host} />
                  {settings(noTun, relayOnly, setNoTun, setRelayOnly)}
                  <Button icon={<PlusIcon />} htmlType="submit" type="primary" loading={busy}>
                    {t('创建网络')}
                  </Button>
                </form>
              </Card>
            ) : (
              <Card>{t('请联系管理员创建网络。')}</Card>
            )
          ) : (
            <div className="stack" key={net.id}>
              <Card pattern="app-green">
                <div className="stack">
                  <div className="row spread">
                    <div className="row"><h2>{net.name}</h2><Tag color="app-teal">{net.subnet}.0/24</Tag></div>
                    <strong>{t('在线')} {devices.filter(node => online(data,node)).length} / {devices.length}</strong>
                  </div>
                  <div>{net.embedded ? net.shared ? t('共享中继') : t('独立中继') : t('外部中继')} · <Address>{net.peer}</Address></div>
                  <Button htmlType="button" onClick={() => { filterRelays(net.name); navigate(pages[1]) }}>
                    {t('查看此网络的中继')}
                  </Button>
                  {!net.embedded && canInvite && (
                    <PeerCheck check={() => request(`check/${net.id}`, {}, AbortSignal.timeout(16000))} />
                  )}
                  {editable && (
                    <>
                      <div className="row">
                        <Button
                          icon={<KeyIcon />}
                          type="primary"
                          loading={busy}
                          onClick={() => key ? hideAccess() : run(() => showAccess(net.id))}
                        >
                          {key ? t('隐藏密钥') : t('接入设备')}
                        </Button>
                        {key && <Button
                          icon={<RefreshIcon />}
                          danger
                          onClick={async () =>
                            await ask(t('轮换密钥'),
                              t('旧接入地址将失效，已有设备需更换地址。不会清除已保存的网络配置。'), net.name,
                            ) && change({ action: 'rotate', id: net.id }, hideAccess)
                          }
                        >
                          {t('轮换密钥')}
                        </Button>}
                      </div>
                      {key && (
                        <div className="stack">
                          <div className="network-sections" role="group" aria-label={t('客户端类型')}>
                            {['core', 'pro', 'ming'].map(type => (
                              <Button key={type} aria-pressed={client === type} type={client === type ? 'primary' : 'default'}
                                onClick={() => setClient(type)}>{type === 'core' ? 'Core / GUI' : type === 'ming' ? t('鸣台') : 'EasyTier Pro'}</Button>
                            ))}
                          </div>
                          <AccessOptions permanent={key} issue={async limits => (await request(`access/${net.id}/limited`, limits)).key}>
                            {(key, limited) => {
                              const endpoint = `${server}/${key}`
                              if (client === 'ming') return <MingInvite timedKey={limited ? key : undefined} key={key} id={net.id}
                                server={server} endpoint={endpoint} copy={copy} request={request} />
                              return client === 'pro' ? <>
                                <strong>{t('配置服务器地址')}</strong>
                                <div className="row spread">
                                  <div className="address"><Address>{server}</Address></div>
                                  <Button icon={<CopyIcon />} onClick={() => copy(server)}>{t('复制地址')}</Button>
                                </div>
                                <strong>Token</strong>
                                <div className="row spread">
                                  <div className="address"><Address>{key}</Address></div>
                                  <Button icon={<CopyIcon />} onClick={() => copy(key)}>{t('复制 Token')}</Button>
                                </div>
                                <small>{t('在 EasyTier Pro 中分别填写配置服务器地址和 Token。请勿公开 Token。')}</small>
                              </> : <>
                                <strong>{t('官方 GUI · 配置服务器地址')}</strong>
                                <div className="address"><Address>{endpoint}</Address></div>
                                <AccessCode key={endpoint} endpoint={endpoint} />
                                <div className="row">
                                  <Button icon={<CopyIcon />} onClick={() => copy(endpoint)}>{t('复制地址')}</Button>
                                  <Button icon={<CopyIcon />} onClick={() => copy(`easytier-core --config-server '${endpoint}'`)}>
                                    {t('复制 CLI 命令')}
                                  </Button>
                                </div>
                                <small>
                                  {t(
                                    '不要填入「公共服务器」。启动客户端后，在下方核对机器 ID 并审批。地址包含接入密钥，请勿公开。',
                                  )}
                                </small>
                              </>
                            }}
                          </AccessOptions>
                        </div>
                      )}
                    </>
                  )}
                  <div className="network-sections" role="group" aria-label={t('网络分区')}>
                    {([
                      ['devices',t('设备列表'),UsersIcon], ['topology',t('网络拓扑'),ActivityIcon],
                      ['settings',t('网络设置'),RouterIcon], ['wireguard','WireGuard',KeyIcon], ['deleted',t('已删除设备'),TrashIcon],
                    ] as const).map(([value,label,Icon]) => {
                      if ((value === 'settings' && !editable) || (value === 'wireguard' && !(canInvite && net.embedded))) return null
                      if (value === 'deleted' && !canInvite) return null
                      return <Button key={value} icon={<Icon />} aria-pressed={section === value} type={section === value ? 'primary' : 'default'}
                        onClick={() => { hideAccess(); setSection(value) }}>{label}</Button>
                    })}
                  </div>
                </div>
              </Card>
              {section === 'deleted' && canInvite && <DeletedDevices network={net.id} request={request} />}
              {section === 'wireguard' && canInvite && net.embedded && <WireGuard key={`${net.id}-${data.host}`} network={net.id} host={data.host ?? ''} request={request} />}
              {editable && <div hidden={section !== 'settings'}><Card><div className="stack">
                      {section === 'settings' && canInvite && <SubnetMigration cidr={net.subnet + '.0/24'}
                        preview={input => request(`network-subnet/${net.id}/preview`, input)}
                        apply={async input => {
                          await request(`network-subnet/${net.id}/apply`, input)
                          setData(await request('overview'))
                        }} />}
                      {section === 'settings' && canInvite && net.embedded && (
                        <EmbeddedCredentials key={net.id} mesh={net.mesh} copy={copy} busy={busy}
                          load={show => run(async () => {
                            const result = await request(`network-secret/${net.id}`, {})
                            if (!document.hidden) show(result.secret)
                          })} />
                      )}
                      <details>
                        <summary>
                          {t('高级配置 · 版本')} {net.revision}
                        </summary>
                        {settings(
                          net.no_tun,
                          net.disable_p2p,
                          (value) =>
                            change({
                              action: 'configure',
                              id: net.id,
                              no_tun: value,
                              disable_p2p: net.disable_p2p,
                            }),
                          (value) =>
                            change({
                              action: 'configure',
                              id: net.id,
                              no_tun: net.no_tun,
                              disable_p2p: value,
                            }),
                        )}
                        <small>{t('修改会重新下发配置，连接可能短暂中断。')}</small>
                        {canInvite && section === 'settings' && (
                          <DeleteNetwork name={net.name} embedded={net.embedded} busy={busy}
                            blocked={devices.some(node => node.status === 'approved' || (node.running && online(data, node)))}
                            remove={async () => {
                              const signal = AbortSignal.timeout(12000)
                              try {
                                await request('change', { action: 'delete_network', id: net.id }, signal)
                              } catch (error) {
                                if (signal.aborted) throw Error(t('删除请求超时，请先核对网络列表再重试。'))
                                throw error
                              }
                              setData(current => current && ({
                                ...current,
                                networks: current.networks.filter(item => item.id !== net.id),
                                devices: current.devices.filter(node => node.network !== net.id),
                                tunnels: current.tunnels.filter(item => item.network !== net.id),
                              }))
                              showDevices()
                              select(0)
                              notify(t('网络已删除'))
                            }} />
                        )}
                      </details>
                      <Policy
                        key={`${net.id}-${data.tier}`}
                        data={data}
                        net={net}
                        save={change}
                        request={request}
                        busy={busy}
                      />
              </div></Card></div>}
              {section === 'topology' && <Topology
                key={net.id}
                devices={devices.filter((node) => node.status === 'approved' && online(data, node))}
                load={(id) => request(`inspect/${id}`, {})}
              />}
              <div hidden={section !== 'devices'}><Card>
                <div className="stack">
                  <div className="row spread">
                    <h2>
                      {t('设备 ·')} {visible.length} / {devices.length}
                    </h2>
                    <Select
                      aria-label={t('设备状态')}
                      value={filter}
                      onChange={setFilter}
                      options={Object.entries({
                        all: t('全部状态'),
                        pending: t('待审批'),
                        paused: t('授权额度不足，已暂停'),
                        approved: t('已批准'),
                        revoked: t('已撤销'),
                        online: t('在线'),
                        offline: t('离线'),
                        failed: t('启动失败'),
                      }).map(([key, label]) => ({ key, label }))}
                    />
                  </div>
                  <Input
                    type="search"
                    aria-label={t('搜索设备')}
                    placeholder={t('搜索备注、主机名、虚拟 IP、系统、版本或机器 ID')}
                    value={query}
                    onChange={(event) => search(event.target.value)}
                  />
                  <Select aria-label={t('设备排序')} value={deviceSort} onChange={(value) => {
                    const sort = value as DeviceSort
                    setDeviceSort(sort)
                    localStorage.setItem(`minghub-device-sort:${data.user.name}`, sort)
                  }} options={[
                    {key:'name-asc',label:t('设备名称升序')}, {key:'name-desc',label:t('设备名称降序')},
                    {key:'seen-desc',label:t('最近心跳优先')}, {key:'seen-asc',label:t('最早心跳优先')},
                    {key:'source-ip-asc',label:t('心跳来源 IP 升序')}, {key:'source-ip-desc',label:t('心跳来源 IP 降序')},
                    {key:'virtual-ip-asc',label:t('分配 IP 升序')}, {key:'virtual-ip-desc',label:t('分配 IP 降序')},
                  ]} />
                  {!devices.length && (
                    <p>
                      {t('尚未收到心跳。请检查配置地址和 TCP')} {data.port} {t('端口。')}
                    </p>
                  )}
                  {devices.length > 0 && !visible.length && (
                    <Button
                      onClick={() => {
                        search('')
                        setFilter('all')
                      }}
                    >
                      {t('未找到设备，清除筛选')}
                    </Button>
                  )}
                  {canInvite && pending.length > 0 && <div className="row spread">
                    <span aria-live="polite">
                      {pending.length}/{data.pendingLimit ?? '—'} · {t('待审批')}
                      {data.pendingLimit && pending.length >= data.pendingLimit ? ` · ${t('待审批已达上限')}` : ''}
                    </span>
                    <div className="row">
                      <Button size="small" danger disabled={busy || !selectedPending.length}
                        onClick={() => void rejectPending(selectedPending, false)}>
                        {t('拒绝所选')}{selectedPending.length ? ` (${selectedPending.length})` : ''}
                      </Button>
                      <Button size="small" disabled={busy} onClick={() => void rejectPending(pending, true)}>{t('清空待审批')}</Button>
                    </div>
                  </div>}
                  <div className="device-list">
                  {visible.map((node) => {
                    const virtualIp = node.ip.startsWith("pending:") ? "" : node.ip
                    const expires = data.deadlines?.[node.id]
                    const expired = expires !== undefined && expires <= data.now
                    const active = panel?.id === node.id ? panel.view : undefined
                    const connected = online(data, node)
                    const diagnose = connected && node.status === 'approved'
                    const latency = data.peers[net.id]?.latencies?.[node.ip]
                    const target = `device-${node.id}`
                    function toggle(view: DeviceView) {
                      setPanel(active === view ? undefined : { id: node.id, view })
                      if (view === 'policy' && !visitedDevices.has(node.id)) {
                        visit(previous => new Set(previous).add(node.id))
                      }
                      if (active !== view) {
                        requestAnimationFrame(() => {
                          const area = document.getElementById(target)
                          if (!area || area.hidden) return
                          area.scrollTop = 0
                          area.closest('.device-item')?.scrollIntoView({ block: 'nearest' })
                        })
                      }
                    }
                    return <section className="device-item" key={node.id}>
                      <div className="device-summary">
                        <button className="device-name" aria-expanded={active === 'info'} aria-controls={target}
                          onClick={() => toggle('info')}>
                          <strong>{node.displayName || node.hostname || t('未命名设备')}</strong>
                          {node.note && <span className="device-note">{node.note}</span>}
                          <small>{virtualIp || t('尚未分配')} · {node.os} {node.version}</small>
                        </button>
                        <div className="device-metrics">
                          <span>{t('心跳')} <time dateTime={new Date(node.seen * 1000).toISOString()} title={date(node.seen)}>
                            {relativeTime(node.seen, data.now)}
                          </time></span>
                          <span>{t('延迟')} <b>
                            {connected && latency != null && latency > 0 ? <>
                              <svg key={node.seen} aria-hidden="true" width="21" height="14" viewBox="0 0 24 16">
                                <path d="M1 9h5l3-7 4 12 3-8 2 3h5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinejoin="round" />
                              </svg>{(latency / 1000).toFixed(1)} ms
                            </> : '—'}
                          </b></span>
                        </div>
                        <div className="row">
                          {expires !== undefined && <Tag color={expired ? 'app-orange' : 'app-teal'}>{expired ? t('已失效') : t('失效时间')} · {new Date(expires * 1000).toLocaleString(document.documentElement.lang, { dateStyle: 'short', timeStyle: 'short' })}</Tag>}
                          {!expired && (node.status !== 'approved' || node.failed) ? <Tag color="app-orange">{node.status === 'pending' ? t('待审批') : node.status === 'paused' ? t('授权额度不足，已暂停') : node.status === 'revoked' ? t('已撤销') : t('启动失败')}</Tag> : null}
                          <Tag color={connected ? 'app-green' : 'default'}>{connected ? t('在线') : t('离线')}</Tag>
                        </div>
                        <div className="device-actions">
                          <Button size="small" type="text" aria-expanded={active === 'info'} aria-controls={target} onClick={() => toggle('info')}>{t('详情')}</Button>
                          {diagnose && <Button size="small" type="text" aria-expanded={active === 'diagnostics'} aria-controls={target} onClick={() => toggle('diagnostics')}>{t('连接诊断')}</Button>}
                          {editable && <Button size="small" type="text" aria-expanded={active === 'policy'} aria-controls={target} onClick={() => toggle('policy')}>{t('设备覆盖')}</Button>}
                        </div>
                      </div>
                      {canInvite && node.status === 'pending' && <div className="row spread pending-device-meta">
                          <Checkbox size="small" disabled={busy}
                            value={pendingSelection.includes(node.id) ? [node.id] : []}
                            options={[{ value: node.id, label: t('选择设备') + ' ' + (node.displayName || node.hostname || t('未命名设备')) }]}
                            onChange={values => setPendingSelection(ids => values.length ? [...ids, node.id] : ids.filter(id => id !== node.id))} />
                          <small>{t('来源 IP')} · {node.source_ip ? <Address>{node.source_ip}</Address> : '—'}
                            {' · '}{t('首次出现')} · {node.created_at ? date(node.created_at) : '—'}</small>
                        </div>}
                      <div id={target} className="device-panel snapshot" hidden={!active || (active === 'diagnostics' && !diagnose)}>
                      <div className="stack" hidden={active !== 'info'}>
                      {editable && <details>
                        <summary><EditIcon /> {t('重命名设备')}</summary>
                        <form className="stack" key={`${node.id}:${node.displayName ?? node.hostname}`} onSubmit={event => {
                          event.preventDefault()
                          const form = event.currentTarget
                          const name = String(new FormData(form).get('name')).trim()
                          run(async () => {
                            await request('change', { action: 'set_device_name', id: node.id, name })
                            form.closest('details')?.removeAttribute('open')
                            setData(await request('overview'))
                            notify(t('设备名称已更新'))
                          })
                        }}>
                          <label>{t('设备名称')}<Input name="name" maxLength={64} defaultValue={node.displayName ?? ''} autoComplete="off" /></label>
                          <small>{t('此名称保存在 Hub，不会更改客户端上报的主机名。留空可恢复客户端名称。')}</small>
                          <Button icon={<SaveIcon />} htmlType="submit" disabled={busy}>{t('保存名称')}</Button>
                        </form>
                      </details>}
                      {editable && <details>
                        <summary><EditIcon /> {t('更新设备备注')}</summary>
                        <form className="stack" key={node.note} onSubmit={event => {
                          event.preventDefault()
                          const form = event.currentTarget
                          const note = String(new FormData(form).get('note')).trim()
                          run(async () => {
                            await request('change', { action: 'set_device_note', id: node.id, note })
                            form.closest('details')?.removeAttribute('open')
                            setData(await request('overview'))
                            notify(t('设备备注已更新'))
                          })
                        }}>
                          <label>{t('设备备注')}<Input name="note" maxLength={48} defaultValue={node.note ?? ''} autoComplete="off" /></label>
                          <small>{t('此网络的成员可见，留空可清除备注。')}</small>
                          <Button icon={<SaveIcon />} htmlType="submit" disabled={busy}>{t('保存备注')}</Button>
                        </form>
                      </details>}
                      {dnsName(data, net, node) && <div className="row spread"><span>{t('预期域名')} · {dnsName(data,net,node)}</span>
                        <Button icon={<CopyIcon />} onClick={() => copy(dnsName(data,net,node))}>{t('复制域名')}</Button></div>}
                      <small>
                        {node.os} · {node.version} {t('· 最后心跳')} {date(node.seen)}
                        <br />
                        {t('机器 ID：')}
                        {node.machine}
                      </small>
                      <dl className="device-system-info">
                        <dt>{t('操作系统')}</dt><dd>{[node.os_distribution || node.os, node.os_version].filter(Boolean).join(' ') || t('未上报')}</dd>
                        <dt>{t('设备本地 IP')}</dt><dd>{t('未上报')}</dd>
                        <dt>{t('CPU 型号与核心数')}</dt><dd>{t('未上报')}</dd>
                        <dt>{t('内存总容量')}</dt><dd>{t('未上报')}</dd>
                        <dt>{t('硬盘总容量')}</dt><dd>{t('未上报')}</dd>
                        {node.source_ip && <><dt>{t('心跳来源 IP')}</dt><dd><Address>{node.source_ip}</Address></dd></>}
                      </dl>
                      <div className="row spread">
                        <span>
                          {node.status === 'paused' ? t('授权额度不足，已暂停') : node.status === 'pending'
                            ? t('待审批')
                            : node.status === 'revoked'
                              ? t('已撤销')
                              : node.failed
                                ? t('启动失败')
                                : node.running
                                  ? t('最近上报运行中')
                                  : t('等待配置生效')}
                        </span>
                        {editable && (
                          <div className="row">
                            {node.status === 'approved' && online(data,node) && <Button icon={<RefreshIcon />} disabled={busy} onClick={() => run(async () => {
                              await request(`retry/${node.id}`, {}); notify(t('下次心跳将重新下发配置。'))
                            })}>{t('重新下发配置')}</Button>}
                            {!expired && node.status !== 'approved' && (
                              <Button
                                icon={<CheckIcon />}
                                type="primary"
                                disabled={busy}
                                onClick={() => change({ action: 'approve', id: node.id })}
                              >
                                {t('批准')}
                              </Button>
                            )}
                            {node.status === 'revoked' && (
                              <Button icon={<TrashIcon />} danger disabled={busy}
                                onClick={async () => {
                                  if (await ask(t('移至已删除设备'), t('设备会移到「已删除设备」，虚拟地址会释放。设备重新连接后需要再次审批。'), (node.displayName || node.hostname) + ' · ' + node.ip))
                                    change({ action: 'delete_device', id: node.id, revision: net.revision })
                                }}>{t('移除设备')}</Button>
                            )}
                            {node.status !== 'revoked' && node.status !== 'pending' && (
                              <Button
                                icon={<UserXIcon />}
                                danger
                                disabled={busy}
                                onClick={async () =>
                                  await ask(t('撤销设备'),
                                    t('撤销后将在下次有效心跳移除托管实例，离线设备不能立即回收。'), (node.displayName || node.hostname) + ' · ' + (virtualIp || t('尚未分配')),
                                  ) && change({ action: 'revoke', id: node.id })
                                }
                              >
                                {t('撤销')}
                              </Button>
                            )}
                          </div>
                        )}
                      </div>
                      {active === 'info' && <DeviceAddress address={virtualIp} subnet={net.subnet} editable={editable && !busy}
                        online={connected} running={node.status === 'approved' && node.running && !node.failed}
                        pending={data.pendingAddresses?.includes(node.id) ?? false}
                        requiresApply={node.status === 'approved'}
                        save={async ip => {
                          await request('change', { action: 'assign', id: node.id, ip, revision: net.revision })
                          setData(await request('overview'))
                        }} />}
                      </div>
                      {diagnose && active === 'diagnostics' && (
                        <Diagnostics
                          revision={net.revision}
                          load={() => request(`inspect/${node.id}`, {})}
                        />
                      )}
                      <div hidden={active !== 'policy'}>
                      {editable && visitedDevices.has(node.id) && (
                        <Policy
                          key={data.tier}
                          data={data}
                          net={net}
                          node={node}
                          save={change}
                          request={request}
                          busy={busy}
                        />
                      )}
                      </div>
                      </div>
                    </section>
                  })}
                  </div>
                </div>
              </Card></div>
            </div>
          )}
        </section>
      )}
      {page === pages[7] && canManageCrossNetworks && <CrossNetworks request={request} />}
      {page === pages[6] && editable && <ServiceTunnels data={data} copy={copy}
        open={row => run(async () => {
          await request(`ssh/${row.id}/request`, { revision: row.revision })
          setData(await request('overview'))
        })}
        issue={row => run(async () => {
          const { certificate } = await request(`ssh/${row.id}/certificate`, { revision: row.revision })
          const link = document.createElement('a')
          link.href = URL.createObjectURL(new Blob([certificate + '\n'], { type: 'text/plain' }))
          link.download = 'minghub-cert.pub'
          link.click()
          setTimeout(() => URL.revokeObjectURL(link.href), 10000)
        })} save={async body => {
        await request('change', body)
        setData(await request('overview'))
        notify(t('已保存，在线设备将在下次心跳同步'))
      }} />}
      {page === pages[6] && editable && data.terminal && <Sessions data={data} token={token} manage={async (id, action) => {
        const result = await request(`ssh/session/${id}`, { action })
        setData(await request('overview'))
        return result
      }} />}
      {page === pages[1] && (
        <Card>
          <h2>{t('中继监控')}</h2>
          <p>
            {t('配置服务 TCP')} {data.port} {t('· 中继连接数不是转发流量。')}
          </p>
          <RelayOverview data={data} request={request} locate={target => {
            setPage(pages[1])
            requestAnimationFrame(() => requestAnimationFrame(() => {
              const entry = document.getElementById(`relay-entry-${target.network}-${target.node}-${target.protocol}${target.family === 'ipv6' ? '-ipv6' : ''}`)
                ?? document.getElementById(`relay-entry-${target.network}-${target.node}`)
              if (entry instanceof HTMLDetailsElement) entry.open = true
              entry?.querySelector<HTMLButtonElement>('.endpoint > button[aria-expanded="false"]')?.click()
              entry?.scrollIntoView({
                behavior: window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth',
                block: 'center',
              })
            }))
          }} />
          <details open={!data.host}>
            <summary>{t('中继域名或 IP 地址')}</summary>
            {data.user.role === 'admin' ? (
              <AddressEditor key={data.host} host={data.host}>
                <form
                  className="relay-address"
                  onSubmit={(event) => saveRelayHost(String(form(event).host).trim())}
                >
                  <label htmlFor="relay-host">{t('中继域名或 IP 地址')}</label>
                  <Input
                    id="relay-host"
                    name="host"
                    required
                    maxLength={253}
                    defaultValue={data.host ?? ''}
                    placeholder="relay.example.org"
                    aria-describedby="relay-help"
                    autoCapitalize="none"
                    spellCheck={false}
                  />
                  <small id="relay-help">
                    {t(
                      '只填域名或 IP，不含协议、端口或路径。IPv6 字面地址可用方括号包裹。所有工作区的内置中继和客户端配置地址共用此设置。',
                    )}
                  </small>
                  <div className="row">
                    <Button type="primary" htmlType="submit" icon={<SaveIcon />} loading={busy}>
                      {t('保存地址')}
                    </Button>
                    {data.defaultHost && data.defaultHost !== data.host && (
                      <Button
                        htmlType="button"
                        disabled={busy}
                        icon={<RefreshIcon />}
                        onClick={() => saveRelayHost(data.defaultHost!)}
                      >
                        {t('恢复安装默认值')}
                      </Button>
                    )}
                    {data.defaultHost && (
                      <small>
                        {t('安装默认值：')}
                        <Address>{data.defaultHost}</Address>
                      </small>
                    )}
                  </div>
                </form>
              </AddressEditor>
            ) : data.host ? (
              <p>
                {t('中继域名或 IP 地址')} · <Address>{data.host}</Address>
              </p>
            ) : (
              <p>{t('请让管理员设置中继地址。')}</p>
            )}
          </details>
          <details>
            <summary>{t('外网验证')}</summary>
            <p>{t('检查从服务器发起。回连成功不代表公网可达；路由器不支持 NAT 回环时，回连也可能失败。')}</p>
            <p>
              {t(
                '用手机热点连接电脑，在官方客户端填入配置地址。确认收到心跳后，在连接诊断中核对中继地址与传输协议。',
              )}
            </p>
          </details>
          {!data.networks.length && <Button onClick={() => navigate(pages[0])}>{t('新建网络')}</Button>}
          <Input
            value={relayQuery}
            onChange={(e) => filterRelays(e.target.value)}
            aria-label={t('筛选网络或中继设备')}
            placeholder={t('筛选网络或中继设备')}
          />
          {data.networks.map((item) => (
            <article id={`relay-network-${item.id}`}
              key={item.id}
              hidden={
                ![
                  item.name,
                  item.peer,
                  ...data.devices
                    .filter((d) => d.network === item.id && (d.status === 'approved' || data.sites?.some((s) => s.node === d.id)))
                    .map((d) => d.hostname),
                  ...(data.peers[item.id]?.connections ?? []).map(c => String(c.peer)),
                ].some((s) => s.toLowerCase().includes(relayQuery.trim().toLowerCase()))
              }
            >
              <h3>{item.name}</h3>
              {item.embedded ? (
                <RelayTraffic network={item.id} devices={data.devices}
                  time={data.now} count={data.peers[item.id]?.count} links={data.peers[item.id]?.connections} />
              ) : (
                <div>
                  {t('外部节点 · 无本地运行数据')} · <Address>{item.peer}</Address>
                </div>
              )}
              <RelaySites
                data={data}
                net={item}
                request={request}
                busy={busy}
                copy={copy}
                run={run}
                refresh={async () => setData(await request('overview'))}
              />
            </article>
          ))}
        </Card>
      )}
      {page === pages[4] && (
        <About renew={() => request('license/renewal', {})} version={data.version} license={data.license} lazycat={data.lazycat} install={async document => {
          await request('change', { action: 'license', document })
          setData(await request('overview'))
          notify(t('授权已更新'))
        }} />
      )}
      {page === pages[5] && (
        <Card>
          <form onSubmit={event => {
            const input = form(event)
            run(async () => {
              const result = await request('profile', input)
              if (result.renamed) {
                clear()
                notify(t('账号已更新，请用新账号登录'))
              } else {
                setData(await request('overview'))
                notify(t('资料已保存'))
              }
            })
          }}>
            <h2>{t('个人设置')}</h2>
            <label>{t('昵称')}<Input name="nickname" maxLength={32} defaultValue={data.user.nickname ?? ''} placeholder={t('留空时显示账号')} /></label>
            <label>{t('账号')}<Input name="name" defaultValue={data.user.name} required maxLength={48} pattern="[a-zA-Z0-9._\-]+" /></label>
            <small>{t('更改账号后，所有会话将退出。请用新账号重新登录。')}</small>
            <Button type="primary" icon={<SaveIcon />} htmlType="submit" loading={busy}>{t('保存资料')}</Button>
          </form>
          <AddressPreference busy={busy} save={masked => run(async () => {
            await request('address-privacy', { masked })
            setData(await request('overview'))
          })} />
          <details>
            <summary>{t('修改我的密码')}</summary>
            <form
              onSubmit={(event) => {
                const input = form(event)
                run(async () => {
                  await request('password', input)
                  clear()
                  notify(t('密码已更新，请重新登录'))
                })
              }}
            >
              <label>
                {t('当前密码')}
                <Input name="current" type="password" required autoComplete="current-password" />
              </label>
              <label>
                {t('新密码')}
                <Input
                  name="replacement"
                  type="password"
                  required
                  minLength={12}
                  autoComplete="new-password"
                />
              </label>
              <Button icon={<KeyIcon />} type="primary" htmlType="submit" loading={busy}>
                {t('更新密码并退出所有会话')}
              </Button>
            </form>
          </details>
        </Card>
      )}
      {page === pages[2] && (
        <Card>
          <div className="row spread">
            <h2>{t('工作区成员')} · {data.members.length}</h2>
            {canInvite && <Button icon={<UserPlusIcon />} type="primary" onClick={() => invite.current?.showModal()}>{t('添加成员')}</Button>}
          </div>
          {canInvite && <details>
            <summary><EditIcon /> {t('工作区名称')}</summary>
            <form key={data.workspaceName} onSubmit={event => {
              const name = String(form(event).name).trim()
              run(async () => {
                await request('change', { action: 'workspace_name', name })
                setData(await request('overview'))
                notify(t('工作区名称已更新'))
              })
            }}>
              <label>{t('显示名称')}<Input name="name" maxLength={32} defaultValue={data.workspaceName ?? ''} placeholder={data.user.workspace === 'default' ? t('默认工作区') : data.user.workspace} /></label>
              <small>{t('所有成员可见，留空恢复默认名称。')}</small>
              <Button icon={<SaveIcon />} htmlType="submit" disabled={busy}>{t('保存名称')}</Button>
            </form>
          </details>}
          {data.user.role === 'admin' && data.files && <details>
            <summary><EditIcon /> {t('鸣台文件中转')} · {data.files.mib ? fileCapacity(data.files.mib * 1024 ** 2) : t('已关闭')}</summary>
            {data.files.usage && <p>{t('已预留')} {fileCapacity(data.files.usage.reserved)} · {t('可用')} {fileCapacity(data.files.usage.available)} · {t('总容量上限')} {fileCapacity(data.files.usage.capacity)}</p>}
            <form key={data.files.revision} onSubmit={event => {
              const mib = Number(form(event).mib)
              run(async () => {
                await request('change', { action: 'file_limit', mib, revision: data.files!.revision })
                setData(await request('overview'))
                notify(t('文件中转设置已保存'))
              })
            }}>
              <label>{t('单文件上限（MiB）')}<Input name="mib" type="number" min={0} max={8192} step={1} required inputMode="numeric" defaultValue={String(data.files.mib)} /></label>
              <small>{t('可设为 1–8192，填 0 关闭。降低上限会取消超限传输。')}</small>
              <Button icon={<SaveIcon />} htmlType="submit" disabled={busy}>{t('保存设置')}</Button>
            </form>
          </details>}
          <ul className="members">
          {data.members.map((member) => (
            <li key={member.name}>
              <div className="identity">
                <UserCircleIcon />
                <div><strong>{member.nickname || member.name}</strong>
                  {member.nickname && <small>@{member.name}</small>}
                </div>
              </div>
              <Tag color={member.role === 'viewer' ? 'default' : 'app-green'}>{roles[member.role]}</Tag>
              {member.name === data.user.name && <small>{t('当前账号')}</small>}
              {canInvite && member.name !== data.user.name && (
                <Button
                  icon={<UserMinusIcon />}
                  aria-label={`${t('移除')} ${member.name}`}
                  title={`${t('移除')} ${member.name}`}
                  type="text"
                  danger
                  onClick={async () =>
                    await ask(t('移除'), t('移除该成员？'), member.name) && change({ action: 'remove', name: member.name })
                  }
                />
              )}
            </li>
          ))}
          </ul>
          {canInvite && (
            <dialog ref={invite} aria-labelledby="invite-title" onClose={event => {
              event.currentTarget.querySelector('form')?.reset()
              setInviteError('')
              setRole('viewer')
            }}>
            <form
              onSubmit={async (event) => {
                const input = form(event)
                setBusy(true)
                setInviteError('')
                try {
                  await request('change', { action: 'invite', role, ...input })
                  invite.current?.close()
                  notify(t('成员已添加'))
                  setData(await request('overview'))
                } catch (cause) {
                  setInviteError(cause instanceof Error ? cause.message : t('操作失败'))
                } finally { setBusy(false) }
              }}
            >
              <h3 id="invite-title">{t('添加成员')}</h3>
              <label>
                {t('账号')}
                <Input required name="name" pattern="[a-zA-Z0-9._\-]+" maxLength={48} />
              </label>
              <label>
                {t('初始密码')}
                <Input
                  type="password"
                  autoComplete="new-password"
                  required
                  name="password"
                  minLength={12}
                />
              </label>
              <strong>{t('角色')}</strong>
              <Radio
                direction="vertical"
                value={role}
                onChange={value => setRole(String(value))}
                options={Object.keys(roles)
                  .filter((key) => key !== 'admin' && (key !== 'owner' || data.user.role === 'admin'))
                  .map((key) => ({ value: key, label: roles[key] }))}
              />
              <small>{t('独立工作区账号只能管理自己的网络，不出现在本工作区成员列表。')}</small>
              {inviteError && <p role="alert">{inviteError}</p>}
              <div className="row spread">
              <Button disabled={busy} onClick={() => invite.current?.close()}>{t('取消')}</Button>
              <Button icon={<UserPlusIcon />} type="primary" htmlType="submit" loading={busy}>
                {t('添加成员')}
              </Button>
              </div>
            </form>
            </dialog>
          )}
        </Card>
      )}
      {page === pages[3] && <AuditLog request={request} />}
    </main>
    </AddressPrivacy.Provider>
  )
}

createRoot(document.getElementById('root')!).render(<Confirmations cancel={t('取消')}><App /></Confirmations>)
