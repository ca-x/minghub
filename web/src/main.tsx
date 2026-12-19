import { useConfirmation, Confirmations } from './Confirmation'
import { RelayTraffic, type RelayConnection } from './RelayTraffic'
import { DeviceBoard, ViewSwitch, currentSample, percent, initialFilters } from './DeviceBoard'
import { CrossNetworks } from './CrossNetworks'
import { RelaySites, type Site } from './RelaySites'
import { t, Preferences, brand } from './locale'
import { AccessOptions } from './AccessOptions'
import { DeletedDevices } from './DeletedDevices'
import { SubnetMigration } from './SubnetMigration'
import { useLoginGuard } from './useLoginGuard'
import { apiUrl, apiBase } from './endpoint'
import { About, NetworkOption, type License } from './Settings'
import { ClientGuide } from './ClientGuide'
import { Badge } from '@cloudflare/kumo/components/badge'
import { Button } from '@cloudflare/kumo/components/button'
import { Checkbox } from '@cloudflare/kumo/components/checkbox'
import { Input } from '@cloudflare/kumo/components/input'
import { LayerCard } from '@cloudflare/kumo/components/layer-card'
import { Radio } from '@cloudflare/kumo/components/radio'
import { Select } from '@cloudflare/kumo/components/select'
import { Switch } from '@cloudflare/kumo/components/switch'
import { Tabs } from '@cloudflare/kumo/components/tabs'
import { KumoLocaleProvider } from '@cloudflare/kumo/utils'
import '@fontsource-variable/geist'
import '@fontsource-variable/geist-mono'
import {
  ActivityIcon, AppWindowMacIcon, AppWindowsIcon, AppleIcon, ArrowDownIcon, ArrowUpIcon, AuditIcon, CheckIcon, CopyIcon, EditIcon, ExpandIcon, FileClockIcon, InfoIcon, KeyIcon,
  LoginIcon, LogoutIcon, MinimizeIcon, MonitorIcon, PlusIcon, RadioTowerIcon, RefreshIcon, RouterIcon, SaveIcon,
  SettingsIcon, SmartphoneIcon, TerminalIcon, TrashIcon, UserCircleIcon, UserMinusIcon, UserPlusIcon, UsersIcon, UserXIcon,
} from './icons'
import { lazy, Suspense, useEffect, useId, useRef, useState, type FormEvent } from 'react'
import { createRoot } from 'react-dom/client'
import logo from '../../logo.png'
import './style.css'
import { Topology } from './Topology'
import { ServiceTunnels, type Tunnel } from './ServiceTunnels'
import { Sessions, type Session } from './Sessions'
import { AuditLog, WireGuard } from './NetworkTools'
import { DeleteNetwork, DeviceAddress, PeerCheck } from './NetworkActions'
import { Address, AddressEditor, AddressPreference, AddressPrivacy } from './Address'
import { RelayOverview } from './RelayOverview'
import { AccessCode, MingInvite } from './components/Invite'
import { Diagnostics } from './components/Diagnostics'
import { EmbeddedCredentials, NetworkCredentials } from './components/Credentials'
import { Policy } from './components/Policy'
import type { Device, DeviceSort, DeviceView, Network, Overview, Snapshot } from './types'
import { changeZone, compareIp, date, displayZone, dnsName, fileCapacity, online, pages, relativeTime, roles, zones } from './utils'
import { Modal } from './ui'

const navigation = [[0, RouterIcon], [1, RadioTowerIcon], [7, RouterIcon], [6, TerminalIcon], [2, UsersIcon], [3, AuditIcon], [4, InfoIcon]] as const


const LoginChallenge = lazy(() => import('./LoginChallenge'))
const consoleHeaders = { 'X-MingHub-Console': location.protocol }
const logoutKey = 'logout:' + apiBase.href
type DeviceSubtitleField = 'ip' | 'os' | 'kernel'
type DeviceSubtitleSetting = { field: DeviceSubtitleField; visible: boolean }
const subtitleLabels: Record<DeviceSubtitleField, string> = {
  ip: t('虚拟 IP'),
  os: t('操作系统'),
  kernel: t('内核版本'),
}
const defaultSubtitleSettings: DeviceSubtitleSetting[] = [
  { field: 'ip', visible: true },
  { field: 'os', visible: true },
  { field: 'kernel', visible: true },
]
function loadSubtitleSettings(name: string): DeviceSubtitleSetting[] {
  try {
    const saved = JSON.parse(localStorage.getItem(`minghub-device-subtitle:${name}`) ?? 'null')
    if (!Array.isArray(saved)) return defaultSubtitleSettings
    const valid = saved.filter((item) => item && typeof item.field === 'string' && typeof item.visible === 'boolean'
      && ['ip', 'os', 'kernel'].includes(item.field) && item.field in subtitleLabels)
    const fields = new Set(valid.map((item) => item.field))
    if (!valid.length || fields.size !== valid.length || fields.size !== defaultSubtitleSettings.length) return defaultSubtitleSettings
    return valid as DeviceSubtitleSetting[]
  } catch {
    return defaultSubtitleSettings
  }
}

function deviceOsKind(os: string) {
  const value = os.toLowerCase()
  if (value.includes('win')) return 'windows'
  if (value.includes('mac') || value.includes('darwin') || value.includes('osx')) return 'macos'
  if (value.includes('ios') || value.includes('ipados')) return 'ios'
  if (value.includes('android')) return 'android'
  if (value.includes('linux')) return 'linux'
  if (value.includes('bsd') || value.includes('unix')) return 'unix'
  return 'other'
}

function DeviceOsIcon({ os }: { os: string }) {
  const kind = deviceOsKind(os)
  if (kind === 'windows') return <AppWindowsIcon size={17} />
  if (kind === 'macos') return <AppWindowMacIcon size={17} />
  if (kind === 'ios') return <AppleIcon size={17} />
  if (kind === 'android') return <SmartphoneIcon size={17} />
  if (kind === 'linux' || kind === 'unix') return <TerminalIcon size={17} />
  return <MonitorIcon size={17} />
}

function DeviceFieldEditor({
  title,
  label,
  value,
  displayValue,
  placeholder,
  description,
  maxLength,
  saveLabel,
  save,
}: {
  title: string
  label: string
  value: string
  displayValue?: string
  placeholder: string
  description: string
  maxLength: number
  saveLabel: string
  save: (value: string) => Promise<void>
}) {
  const formId = useId()
  const [open, setOpen] = useState(false)
  const [draft, setDraft] = useState(value)
  const [pending, setPending] = useState(false)
  const [error, setError] = useState('')
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (pending) return
    setPending(true)
    setError('')
    try {
      await save(draft.trim())
      setOpen(false)
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : t('操作失败'))
    } finally {
      setPending(false)
    }
  }
  return <>
    <div className="device-setting-row">
      <div className="device-setting-copy">
        <span className="device-setting-label">{title}</span>
        <strong className={value ? undefined : 'is-empty'}>{value || displayValue || placeholder}</strong>
        <small>{description}</small>
      </div>
      <Button className="device-setting-action" variant="secondary" size="sm" icon={<EditIcon />} onClick={() => {
        setDraft(value)
        setError('')
        setOpen(true)
      }}>{t('编辑')}</Button>
    </div>
    <Modal open={open} onOpenChange={next => { if (!pending) setOpen(next) }}
      title={title} description={description} size="sm" dismissDisabled={pending}
      footer={<div className="row end">
        <Button variant="secondary" disabled={pending} onClick={() => setOpen(false)}>{t('取消')}</Button>
        <Button variant="primary" type="submit" form={formId} loading={pending} disabled={pending}>{saveLabel}</Button>
      </div>}>
      <form id={formId} className="stack" onSubmit={submit}>
        <Input label={label} value={draft} maxLength={maxLength} autoComplete="off" autoFocus
          placeholder={displayValue || placeholder}
          onChange={event => setDraft(event.target.value)} />
        {error && <span className="form-error" role="alert">{error}</span>}
      </form>
    </Modal>
  </>
}

function App() {
  const ask = useConfirmation()
  const [deviceCode, setDeviceCode] = useState(new URLSearchParams(location.search).get('device'))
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
  const [page, setPage] = useState<string>(pages[view?.page] ?? pages[0])
  const mobileNav = useRef<HTMLElement>(null)
  useEffect(() => {
    const bar = mobileNav.current
    if (!bar) return
    const reveal = () => {
      const active = bar.querySelector<HTMLElement>('[aria-current="page"]')
      if (!active || !bar.clientWidth) return
      bar.scrollLeft = active.offsetLeft - (bar.clientWidth - active.offsetWidth) / 2
    }
    const observer = new ResizeObserver(reveal)
    observer.observe(bar)
    return () => observer.disconnect()
  }, [page, data?.user.name])
  const [relayQuery,filterRelays]=useState('')
  const [relayTab, setRelayTab] = useState('overview')
  const [selected, select] = useState<number>(view?.network ?? 0)
  const [query, search] = useState('')
  const [deviceSort, setDeviceSort] = useState<DeviceSort>('seen-desc')
  const [board, setBoard] = useState(false)
  const [zone, setZone] = useState(displayZone)
  const [boardFilters, setBoardFilters] = useState(initialFilters)
  const [subtitleSettings, setSubtitleSettings] = useState<DeviceSubtitleSetting[]>(defaultSubtitleSettings)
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
  const [inviteOpen, setInviteOpen] = useState(false)
  const inviteForm = useRef<HTMLFormElement>(null)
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
    if (data?.user.name) setSubtitleSettings(loadSubtitleSettings(data.user.name))
  }, [data?.user.name])
  function updateSubtitleSettings(next: DeviceSubtitleSetting[]) {
    setSubtitleSettings(next)
    if (data?.user.name) localStorage.setItem(`minghub-device-subtitle:${data.user.name}`, JSON.stringify(next))
  }
  function moveSubtitleField(index: number, offset: number) {
    const next = [...subtitleSettings]
    const target = index + offset
    if (target < 0 || target >= next.length) return
    ;[next[index], next[target]] = [next[target], next[index]]
    updateSubtitleSettings(next)
  }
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
    setBoard(false)
    setBoardFilters(initialFilters)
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
    if (response.status === 400 && body && 'action' in body && (body.action === 'relay_host' || body.action === 'relay_families'))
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
      <Button variant="ghost" size="xs" onClick={() => notify('')}>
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
        <LayerCard className="login-card p-6">
          <form
            className="stack"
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
            <Input label={t('账号')} name="name" autoComplete="username" placeholder={t('输入账号')} required />
            <Input
              label={t('密码')}
              name="password"
              type="password"
              autoComplete="current-password"
              required
              placeholder={t('输入管理员或成员密码')}
            />
            {guard.blocked && !guard.challenge && <span role="status">{t('验证通过，{s} 秒后可重试。').replace('{s}', String(guard.remaining))}</span>}
            <Button disabled={guard.blocked} icon={<LoginIcon />} variant="primary" type="submit" className="w-full" loading={busy}>
              {t('进入工作区')}
            </Button>
            {message}
          </form>
        </LayerCard>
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
    window.scrollTo({ top: 0 })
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
  const navItems = navigation.map(([index, Icon]) => {
    if ((index === 6 && !editable) || (index === 7 && !canManageCrossNetworks)) return null
    const active = page === pages[index]
    return (
      <Button
        key={pages[index]}
        className="nav-item"
        variant={active ? 'secondary' : 'ghost'}
        icon={<Icon />}
        aria-label={pages[index]}
        aria-current={active ? 'page' : undefined}
        onClick={() => navigate(pages[index])}
      >
        {index === 0 || index === 7
          ? <><span className="wide-name">{pages[index]}</span><span className="compact-name">{t(index === 0 ? '虚拟网络' : '跨网')}</span></>
          : pages[index]}
      </Button>
    )
  })
  const workspace = data.workspaceName || (data.user.workspace === 'default' ? t('默认工作区') : data.user.workspace)
  return (
    <AddressPrivacy.Provider value={data.maskAddresses ?? false}>
    <main className={wideLayout ? 'console-wide' : undefined}>
      <header className="app-topbar">
        <div className="brand mobile-brand">
          <img width="34" height="34" src={logo} alt="" />
          <div>
            <h1>{brand}</h1>
            <small>{workspace}</small>
          </div>
        </div>
        <div className="topbar-actions">
          <Button
            variant="ghost"
            shape="square"
            icon={wideLayout ? <MinimizeIcon /> : <ExpandIcon />}
            title={wideLayout ? t('标准宽度') : t('宽版布局')}
            aria-label={t('宽版布局')}
            aria-pressed={wideLayout}
            onClick={toggleWideLayout}
          />
          <Preferences />
          <Button className="topbar-user" variant={page === pages[5] ? 'secondary' : 'ghost'} icon={<UserCircleIcon />}
            title={t('个人设置')} aria-label={`${t('个人设置')} · ${data.user.name}`} onClick={() => navigate(pages[5])}>
            {data.user.nickname || data.user.name}
          </Button>
          <Badge variant="success">{roles[data.user.role]}</Badge>
          <Button
            variant="ghost"
            className="logout-button"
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
      <nav ref={mobileNav} className="mobile-nav" aria-label={t('主导航')}>{navItems}</nav>
      <div className="app-body">
        <aside className="app-sidebar">
          <div className="brand">
            <img width="40" height="40" src={logo} alt="" />
            <div>
              <h1>{brand}</h1>
              <small>{workspace} · EasyTier</small>
            </div>
          </div>
          <nav className="app-nav" aria-label={t('主导航')}>{navItems}</nav>
        </aside>
        <div className="app-content">
      {message}
      <Modal open={deviceCode !== null} onOpenChange={next => { if (!next && !busy) dismissDeviceApproval() }}
        title={t('授权客户端')}
        description={t('请核对客户端上的设备码。仅允许本人发起的请求，授权后客户端可以使用当前账号的网络管理权限。')}
        size="sm" dismissDisabled={busy}
        footer={<div className="row end">
          <Button variant="secondary" type="button" data-approval-cancel disabled={busy} onClick={dismissDeviceApproval}>{t('取消')}</Button>
          <Button variant="secondary" type="submit" form="device-approval-form" value="no" disabled={busy}>{t('拒绝')}</Button>
          <Button variant="primary" type="submit" form="device-approval-form" value="yes" disabled={busy}>{t('确认授权')}</Button>
        </div>}>
          <form id="device-approval-form" className="stack" onSubmit={(event) => {
            const { code } = form(event)
            const approve = (event.nativeEvent as SubmitEvent).submitter?.getAttribute('value') === 'yes'
            run(async () => {
              await request('v1/auth/device/confirm', { code, approve })
              dismissDeviceApproval()
              notify(approve ? t('已授权，请返回客户端') : t('已拒绝授权'))
            })
          }}>
            <p>{t('权限范围')} · {data.workspaceName || data.user.workspace} · {roles[data.user.role]}</p>
            <Input label={t('设备码')} name="code" required defaultValue={deviceCode ?? ''} autoComplete="off" />
          </form>
      </Modal>
      {page === pages[0] && canInvite && <ViewSwitch board={board} switchTo={value => { hideAccess(); setBoard(value) }} />}
      {page === pages[0] && board && canInvite && <DeviceBoard data={data} filters={boardFilters} update={setBoardFilters} request={request}
        open={(node, view) => {
          showDevices()
          setCreate(false)
          select(node.network)
          setPanel({id: node.id, view})
          if (view === 'policy') visit(new Set([node.id]))
          setBoard(false)
          requestAnimationFrame(() => document.getElementById(`device-${node.id}`)?.closest('.device-item')?.scrollIntoView({block:'start'}))
        }} />}
      {page === pages[0] && !(board && canInvite) && <section className="stats">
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
      {page === pages[0] && !(board && canInvite) && (
        <section className="layout">
          <aside>
            <LayerCard className="p-4">
              <div className="stack">
                <div className="client-guide-heading">
                  <h2>{t('我的网络')}</h2>
                  <ClientGuide />
                </div>
                {data.networks.length > 0 && <div className="network-list">{data.networks.map((item) => (
                  <Button
                    key={item.id}
                    className="network-pick"
                    title={item.name}
                    variant={item === net && !create ? 'secondary' : 'ghost'}
                    aria-current={item === net && !create ? 'true' : undefined}
                    onClick={() => {
                      select(item.id)
                      setCreate(false)
                      showDevices()
                    }}
                  >
                    <span className="network-name">{item.name}</span>
                  </Button>
                ))}</div>}
                {editable && (
                  <Button
                    icon={<PlusIcon />}
                    variant="outline"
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
            </LayerCard>
          </aside>
          {!net || create ? (
            editable ? (
              <LayerCard className="p-5">
                <form
                  className="stack"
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
                  <Input label={t('网络显示名称')} name="name" required maxLength={40} placeholder={t('例如：家庭实验室')} />
                  {data.host && (
                    <div className="stack">
                      <Select label={t('中继模式')} value={mode} onValueChange={value => setMode(value ?? 'shared')} items={[
                        { value: 'shared', label: t('共享中继') }, { value: 'dedicated', label: t('独立中继') }, { value: 'external', label: t('外部中继') },
                      ]} />
                      {mode !== 'external' && <Select label={t('内置中继 IP 监听')} value={relayIpMode} onValueChange={value => setRelayIpMode((value ?? 'ipv4') as typeof relayIpMode)} items={[
                        {value:'ipv4',label:'IPv4'}, {value:'ipv6',label:'IPv6'}, {value:'dual_stack',label:t('双栈')},
                      ]} />}
                      {data.user.role === 'admin' && (
                        <Checkbox checked={configureSite} label={t('创建后配置自建中继')}
                          onCheckedChange={checked => setConfigureSite(checked)} />
                      )}
                    </div>
                  )}
                  {mode === 'external' || !data.host ? (
                    <div className="stack">
                      <Input label={t('外部共享节点地址')} name="peer" required placeholder="tcp://relay.example.com:11010" />
                      <small>{t('支持 wg:// 等 EasyTier 节点地址。原生 WireGuard 客户端请使用内置中继。')}</small>
                    </div>
                  ) : mode === 'shared' ? <p><Address>{data.host}</Address> · {t('多个网络共用一组 TCP 和 UDP 端口，各自使用独立密钥。')}</p> : (
                    <p>
                      {t('将在')} <Address>{data.host}</Address> {t('启动独立中继，请在创建后查看需映射的端口。')}
                    </p>
                  )}
                  <NetworkCredentials key={mode} external={mode === 'external' || !data.host} />
                  {settings(noTun, relayOnly, setNoTun, setRelayOnly)}
                  <Button icon={<PlusIcon />} type="submit" variant="primary" loading={busy}>
                    {t('创建网络')}
                  </Button>
                </form>
              </LayerCard>
            ) : (
              <LayerCard className="p-5">{t('请联系管理员创建网络。')}</LayerCard>
            )
          ) : (
            <div className="stack" key={net.id}>
              <LayerCard className="network-header p-5">
                <div className="stack">
                  <div className="row spread">
                    <div className="row"><h2>{net.name}</h2><Badge variant="info">{net.subnet}.0/24</Badge></div>
                    <strong>{t('在线')} {devices.filter(node => online(data,node)).length} / {devices.length}</strong>
                  </div>
                  <div>{net.embedded ? net.shared ? t('共享中继') : t('独立中继') : t('外部中继')} · <Address>{net.peer}</Address></div>
                  <div className="row">
                    {editable && <>
                      <Button
                        icon={<KeyIcon />}
                        variant="primary"
                        loading={busy}
                        onClick={() => key ? hideAccess() : run(() => showAccess(net.id))}
                      >
                        {key ? t('隐藏密钥') : t('接入设备')}
                      </Button>
                      {key && <Button
                        icon={<RefreshIcon />}
                        variant="secondary-destructive"
                        onClick={async () =>
                          await ask(t('轮换密钥'),
                            t('旧接入地址将失效，已有设备需更换地址。不会清除已保存的网络配置。'), net.name,
                          ) && change({ action: 'rotate', id: net.id }, hideAccess)
                        }
                      >
                        {t('轮换密钥')}
                      </Button>}
                    </>}
                    <Button variant="secondary" onClick={() => { filterRelays(net.name); navigate(pages[1]) }}>
                      {t('查看此网络的中继')}
                    </Button>
                    {!net.embedded && canInvite && (
                      <PeerCheck key={net.id} check={() => request(`check/${net.id}`, {}, AbortSignal.timeout(16000))} />
                    )}
                  </div>
                  {editable && key && (
                    <div className="stack">
                      <Tabs className="client-guide-tabs" variant="segmented" aria-label={t('客户端类型')}
                        value={client} onValueChange={value => setClient(String(value))}
                        tabs={[
                          { value: 'core', label: 'Core / GUI' },
                          { value: 'pro', label: 'EasyTier Pro' },
                          { value: 'ming', label: t('鸣台') },
                        ]} />
                      <AccessOptions permanent={key} issue={async limits => (await request(`access/${net.id}/limited`, limits)).key}>
                        {(key, limited) => {
                          const endpoint = `${server}/${key}`
                          if (client === 'ming') return <MingInvite timedKey={limited ? key : undefined} key={key} id={net.id}
                            server={server} endpoint={endpoint} copy={copy} request={request} />
                          return client === 'pro' ? <>
                            <strong>{t('配置服务器地址')}</strong>
                            <div className="row spread">
                              <div className="address"><Address>{server}</Address></div>
                              <Button variant="secondary" size="sm" icon={<CopyIcon />} onClick={() => copy(server)}>{t('复制地址')}</Button>
                            </div>
                            <strong>Token</strong>
                            <div className="row spread">
                              <div className="address"><Address>{key}</Address></div>
                              <Button variant="secondary" size="sm" icon={<CopyIcon />} onClick={() => copy(key)}>{t('复制 Token')}</Button>
                            </div>
                            <small>{t('在 EasyTier Pro 中分别填写配置服务器地址和 Token。请勿公开 Token。')}</small>
                          </> : <>
                            <strong>{t('官方 GUI · 配置服务器地址')}</strong>
                            <div className="address"><Address>{endpoint}</Address></div>
                            <AccessCode key={endpoint} endpoint={endpoint} />
                            <div className="row">
                              <Button variant="secondary" size="sm" icon={<CopyIcon />} onClick={() => copy(endpoint)}>{t('复制地址')}</Button>
                              <Button variant="secondary" size="sm" icon={<CopyIcon />} onClick={() => copy(`easytier-core --config-server '${endpoint}'`)}>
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
                  <Tabs className="network-tabs" variant="underline" aria-label={t('网络分区')} value={section}
                    onValueChange={value => { hideAccess(); setSection(String(value)) }}
                    tabs={([
                      ['devices',t('设备列表'),UsersIcon], ['topology',t('网络拓扑'),ActivityIcon],
                      ['settings',t('网络设置'),RouterIcon], ['wireguard','WireGuard',KeyIcon], ['deleted',t('已删除设备'),TrashIcon],
                    ] as const).filter(([value]) => {
                      if (value === 'settings') return editable
                      if (value === 'wireguard') return canInvite && net.embedded
                      if (value === 'deleted') return canInvite
                      return true
                    }).map(([value, label, Icon]) => ({ value, label: <><Icon />{label}</> }))} />
                </div>
              </LayerCard>
              {section === 'deleted' && canInvite && <DeletedDevices network={net.id} request={request} />}
              {section === 'wireguard' && canInvite && net.embedded && <WireGuard key={`${net.id}-${data.host}`} network={net.id} host={data.host ?? ''} request={request} />}
              {editable && <div hidden={section !== 'settings'}><LayerCard className="p-5"><div className="stack">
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
              </div></LayerCard></div>}
              {section === 'topology' && <Topology
                key={net.id}
                devices={devices.filter((node) => node.status === 'approved' && online(data, node))}
                load={(id) => request(`inspect/${id}`, {})}
              />}
              <div hidden={section !== 'devices'}><LayerCard className="p-5">
                <div className="stack">
                  <h2>{t('设备 ·')} {visible.length} / {devices.length}</h2>
                  <div className="device-filters">
                    <Input type="search" aria-label={t('搜索设备')}
                      placeholder={t('搜索备注、主机名、IP 或系统')}
                      value={query} onChange={(event) => search(event.target.value)} />
                    <Select
                      label={t('设备状态')}
                      value={filter}
                      onValueChange={value => setFilter(value ?? 'all')}
                      items={Object.entries({
                        all: t('全部状态'),
                        pending: t('待审批'),
                        paused: t('授权额度不足，已暂停'),
                        approved: t('已批准'),
                        revoked: t('已撤销'),
                        online: t('在线'),
                        offline: t('离线'),
                        failed: t('启动失败'),
                      }).map(([value, label]) => ({ value, label }))}
                    />
                    <Select label={t('设备排序')} value={deviceSort} onValueChange={(value) => {
                      const sort = value as DeviceSort
                      setDeviceSort(sort)
                      localStorage.setItem(`minghub-device-sort:${data.user.name}`, sort)
                    }} items={[
                      {value:'name-asc',label:t('设备名称升序')}, {value:'name-desc',label:t('设备名称降序')},
                      {value:'seen-desc',label:t('最近心跳优先')}, {value:'seen-asc',label:t('最早心跳优先')},
                      {value:'source-ip-asc',label:t('心跳来源 IP 升序')}, {value:'source-ip-desc',label:t('心跳来源 IP 降序')},
                      {value:'virtual-ip-asc',label:t('分配 IP 升序')}, {value:'virtual-ip-desc',label:t('分配 IP 降序')},
                    ]} />
                  </div>
                  <details className="device-display-settings">
                    <summary><SettingsIcon size={15} /> {t('显示设置')} <small>{t('设备名下方的字段与顺序')}</small></summary>
                    <div className="device-display-options">
                      {subtitleSettings.map((item, index) => <div className="device-display-option" key={item.field}>
                        <Checkbox checked={item.visible} label={subtitleLabels[item.field]}
                          onCheckedChange={checked => updateSubtitleSettings(subtitleSettings.map(entry =>
                            entry.field === item.field ? { ...entry, visible: checked } : entry))} />
                        <div className="row">
                          <Button variant="ghost" shape="square" size="xs" icon={<ArrowUpIcon size={14} />}
                            disabled={index === 0} aria-label={`${t('上移')} ${subtitleLabels[item.field]}`}
                            title={t('上移')} onClick={() => moveSubtitleField(index, -1)} />
                          <Button variant="ghost" shape="square" size="xs" icon={<ArrowDownIcon size={14} />}
                            disabled={index === subtitleSettings.length - 1} aria-label={`${t('下移')} ${subtitleLabels[item.field]}`}
                            title={t('下移')} onClick={() => moveSubtitleField(index, 1)} />
                        </div>
                      </div>)}
                    </div>
                  </details>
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
                      <Button size="sm" variant="secondary-destructive" disabled={busy || !selectedPending.length}
                        onClick={() => void rejectPending(selectedPending, false)}>
                        {t('拒绝所选')}{selectedPending.length ? ` (${selectedPending.length})` : ''}
                      </Button>
                      <Button size="sm" variant="secondary" disabled={busy} onClick={() => void rejectPending(pending, true)}>{t('清空待审批')}</Button>
                    </div>
                  </div>}
                  <div className="device-list">
                  {visible.map((node) => {
                    const virtualIp = node.ip.startsWith("pending:") ? "" : node.ip
                    const expires = data.deadlines?.[node.id]
                    const expired = expires !== undefined && expires <= data.now
                    const active = panel?.id === node.id ? panel.view : undefined
                    const connected = online(data, node)
                    const sample = currentSample(data, node)
                    const hardware = sample?.details
                    const osKind = deviceOsKind(node.os)
                    const diagnose = connected && node.status === 'approved'
                    const latency = data.peers[net.id]?.latencies?.[node.ip]
                    const target = `device-${node.id}`
                    const subtitle = subtitleSettings
                      .filter((item) => item.visible)
                      .map((item) => {
                        if (item.field === 'ip') return virtualIp || t('尚未分配')
                        if (item.field === 'os') return node.os || '—'
                        return node.version || '—'
                      })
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
                          <span className="device-os-icon" data-os={osKind}>
                            <DeviceOsIcon os={node.os} />
                          </span>
                          <span className="device-name-copy">
                            <strong>{node.displayName || node.hostname || t('未命名设备')}</strong>
                            {node.note && <span className="device-note">{node.note}</span>}
                            {subtitle.length > 0 && <small className="device-subtitle">
                              {subtitle.map((value, index) => <span key={index}>
                                {index > 0 && <span className="device-subtitle-sep" aria-hidden="true"> · </span>}{value}
                              </span>)}
                            </small>}
                          </span>
                        </button>
                        <div className="device-metrics">
                          <span className="heartbeat">
                            <i className="heartbeat-led" data-online={connected ? 'true' : 'false'} aria-hidden="true" />
                            {t('心跳')} <time dateTime={new Date(node.seen * 1000).toISOString()} title={date(node.seen)}>
                              {node.seen ? relativeTime(node.seen, data.now) : '—'}
                            </time>
                          </span>
                          <span className="latency">{t('延迟')} <b>
                            {connected && latency != null && latency > 0 ? <>
                              <svg key={node.seen} aria-hidden="true" width="21" height="14" viewBox="0 0 24 16">
                                <path d="M1 9h5l3-7 4 12 3-8 2 3h5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinejoin="round" />
                              </svg>{(latency / 1000).toFixed(1)} ms
                            </> : '—'}
                          </b></span>
                        </div>
                        <div className="row">
                          {expires !== undefined && <Badge variant={expired ? 'warning' : 'info'}>{expired ? t('已失效') : t('失效时间')} · {date(expires)}</Badge>}
                          {!expired && (node.status !== 'approved' || node.failed) ? <Badge variant="warning">{node.status === 'pending' ? t('待审批') : node.status === 'paused' ? t('授权额度不足，已暂停') : node.status === 'revoked' ? t('已撤销') : t('启动失败')}</Badge> : null}
                          <Badge variant={connected ? 'success' : 'secondary'}>{connected ? t('在线') : t('离线')}</Badge>
                        </div>
                        <div className="device-actions">
                          <Button size="sm" variant={active === 'info' ? 'secondary' : 'ghost'} aria-expanded={active === 'info'} aria-controls={target} onClick={() => toggle('info')}>{t('详情')}</Button>
                          {diagnose && <Button size="sm" variant={active === 'diagnostics' ? 'secondary' : 'ghost'} aria-expanded={active === 'diagnostics'} aria-controls={target} onClick={() => toggle('diagnostics')}>{t('连接诊断')}</Button>}
                          {editable && <Button size="sm" variant={active === 'policy' ? 'secondary' : 'ghost'} aria-expanded={active === 'policy'} aria-controls={target} onClick={() => toggle('policy')}>{t('设备覆盖')}</Button>}
                        </div>
                      </div>
                      {canInvite && node.status === 'pending' && <div className="row spread pending-device-meta">
                          <Checkbox disabled={busy}
                            checked={pendingSelection.includes(node.id)}
                            label={t('选择设备') + ' ' + (node.displayName || node.hostname || t('未命名设备'))}
                            onCheckedChange={checked => setPendingSelection(ids => checked ? [...ids, node.id] : ids.filter(id => id !== node.id))} />
                          <small>{t('来源 IP')} · {node.source_ip ? <Address>{node.source_ip}</Address> : '—'}
                            {' · '}{t('首次出现')} · {node.created_at ? date(node.created_at) : '—'}</small>
                        </div>}
                      <div id={target} className="device-panel snapshot" hidden={!active || (active === 'diagnostics' && !diagnose)}>
                      <div className="device-detail stack" hidden={active !== 'info'}>
                      <section className="device-detail-section">
                        <div className="device-section-head"><h3>{t('连接信息')}</h3></div>
                        <div className="device-facts">
                          <div className="device-fact">
                            <span>{t('机器 ID')}</span>
                            <code>{node.machine}</code>
                          </div>
                          {dnsName(data, net, node) && <div className="device-fact">
                            <span>{t('预期域名')}</span>
                            <div className="device-fact-value">
                              <code>{dnsName(data, net, node)}</code>
                              <Button variant="ghost" size="xs" shape="square" icon={<CopyIcon />}
                                aria-label={t('复制域名')} title={t('复制域名')}
                                onClick={() => copy(dnsName(data, net, node))} />
                            </div>
                          </div>}
                          <div className="device-fact">
                            <span>{t('最后心跳')}</span>
                            <strong>{date(node.seen)}</strong>
                          </div>
                        </div>
                      </section>
                      <section className="device-detail-section">
                        <div className="device-section-head"><h3>{t('设备设置')}</h3></div>
                        <div className="device-settings">
                          {editable && <DeviceFieldEditor
                            title={t('设备名称')} label={t('设备名称')} value={node.displayName ?? ''}
                            displayValue={node.hostname} placeholder={t('未设置')}
                            description={t('此名称保存在 Hub，不会更改客户端上报的主机名。留空可恢复客户端名称。')}
                            maxLength={64} saveLabel={t('保存名称')}
                            save={async name => {
                              await request('change', { action: 'set_device_name', id: node.id, name })
                              setData(await request('overview'))
                              notify(t('设备名称已更新'))
                            }} />}
                          {editable && <DeviceFieldEditor
                            title={t('设备备注')} label={t('设备备注')} value={node.note ?? ''}
                            placeholder={t('未设置')} description={t('此网络的成员可见，留空可清除备注。')}
                            maxLength={48} saveLabel={t('保存备注')}
                            save={async note => {
                              await request('change', { action: 'set_device_note', id: node.id, note })
                              setData(await request('overview'))
                              notify(t('设备备注已更新'))
                            }} />}
                          <DeviceAddress address={virtualIp} subnet={net.subnet} editable={editable && !busy}
                            online={connected} running={node.status === 'approved' && node.running && !node.failed}
                            pending={data.pendingAddresses?.includes(node.id) ?? false}
                            requiresApply={node.status === 'approved'}
                            save={async ip => {
                              await request('change', { action: 'assign', id: node.id, ip, revision: net.revision })
                              setData(await request('overview'))
                            }} />
                        </div>
                      </section>
                      <section className="device-detail-section">
                        <div className="device-section-head"><h3>{t('系统信息')}</h3></div>
                        <dl className="device-specs">
                          <div><dt>{t('操作系统')}</dt><dd>{[node.os_distribution || node.os, node.os_version].filter(Boolean).join(' ') || t('未上报')}</dd></div>
                          <div><dt>{t('设备本地 IP')}</dt><dd>{hardware?.addresses.length ? <Address>{hardware.addresses.join(' · ')}</Address> : t('未上报')}</dd></div>
                          <div><dt>{t('CPU 型号与核心数')}</dt><dd>{[hardware?.cpu, hardware?.cores].filter(Boolean).join(' · ') || t('未上报')}</dd></div>
                          <div><dt>{t('内存总容量')}</dt><dd>{hardware?.memory ? fileCapacity(hardware.memory) : t('未上报')}</dd></div>
                          <div><dt>{t('系统盘')}</dt><dd>{hardware?.disk ? fileCapacity(hardware.disk) : t('未上报')}</dd></div>
                          {sample?.load && <div><dt>CPU · {t('内存占用')} · {t('系统盘')}</dt><dd>{[sample.load.cpu,sample.load.memory,sample.load.disk].map(percent).join(' · ')}</dd></div>}
                          {node.metrics && <div><dt>{t('最后采样')}</dt><dd>{date(node.metrics.time)}</dd></div>}
                          {node.source_ip && <div><dt>{t('心跳来源 IP')}</dt><dd><Address>{node.source_ip}</Address></dd></div>}
                        </dl>
                      </section>
                      <div className="device-detail-footer">
                        <Badge variant={node.status === 'paused' || node.status === 'pending' || node.status === 'revoked' || node.failed ? 'warning' : connected && node.running ? 'success' : 'secondary'}>
                          {node.status === 'paused' ? t('授权额度不足，已暂停') : node.status === 'pending'
                            ? t('待审批')
                            : node.status === 'revoked'
                              ? t('已撤销')
                              : node.failed
                                ? t('启动失败')
                                : !connected
                                  ? t('离线')
                                  : node.running
                                    ? t('运行中')
                                    : t('等待配置生效')}
                        </Badge>
                        {editable && (
                          <div className="device-detail-actions">
                            {node.status === 'approved' && online(data,node) && <Button variant="secondary" size="sm" icon={<RefreshIcon />} disabled={busy} onClick={() => run(async () => {
                              await request(`retry/${node.id}`, {}); notify(t('下次心跳将重新下发配置。'))
                            })}>{t('重新下发配置')}</Button>}
                            {!expired && node.status !== 'approved' && (
                              <Button
                                icon={<CheckIcon />}
                                variant="primary"
                                disabled={busy}
                                onClick={() => change({ action: 'approve', id: node.id })}
                              >
                                {t('批准')}
                              </Button>
                            )}
                            {node.status === 'revoked' && (
                              <Button icon={<TrashIcon />} variant="secondary-destructive" disabled={busy}
                                onClick={async () => {
                                  if (await ask(t('移至已删除设备'), t('设备会移到「已删除设备」，虚拟地址会释放。设备重新连接后需要再次审批。'), (node.displayName || node.hostname) + ' · ' + node.ip))
                                    change({ action: 'delete_device', id: node.id, revision: net.revision })
                                }}>{t('移除设备')}</Button>
                            )}
                            {node.status !== 'revoked' && node.status !== 'pending' && (
                              <Button
                                icon={<UserXIcon />}
                                variant="secondary-destructive"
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
              </LayerCard></div>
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
        <div className="relay-page stack">
          <div className="page-heading">
            <h2>{t('中继监控')}</h2>
          </div>
          <Tabs className="relay-tabs" variant="underline" value={relayTab} onValueChange={value => setRelayTab(String(value))}
            aria-label={t('中继监控')} tabs={[
              { value: 'overview', label: t('状态总览') },
              { value: 'networks', label: t('网络与中继') },
              { value: 'settings', label: t('地址与验证') },
            ]} />
          {relayTab === 'overview' && (
            <RelayOverview data={data} request={request} locate={target => {
              setRelayTab('networks')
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
          )}
          {relayTab === 'networks' && <>
            <LayerCard className="p-4">
              <div className="relay-filter-row">
                <Input
                  className="relay-filter"
                  value={relayQuery}
                  onChange={(e) => filterRelays(e.target.value)}
                  aria-label={t('筛选网络或中继设备')}
                  placeholder={t('筛选网络或中继设备')}
                />
              </div>
            </LayerCard>
            {!data.networks.length && (
              <LayerCard className="empty-state p-5">
                <h3>{t('我的网络')}</h3>
                <p>{t('请让管理员设置中继地址。')}</p>
                <Button variant="secondary" onClick={() => navigate(pages[0])}>{t('新建网络')}</Button>
              </LayerCard>
            )}
            <div className="relay-networks stack">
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
                  <LayerCard className="relay-network p-5">
                    <div className="relay-network-head">
                      <h3>{item.name}</h3>
                      <Badge variant="outline">{item.embedded ? t('内置中继') : t('外部中继')}</Badge>
                    </div>
                    {item.embedded ? (
                      <RelayTraffic network={item.id} devices={data.devices}
                        time={data.now} count={data.peers[item.id]?.count} links={data.peers[item.id]?.connections} />
                    ) : (
                      <p className="relay-external">{t('外部节点 · 无本地运行数据')} · <Address>{item.peer}</Address></p>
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
                  </LayerCard>
                </article>
              ))}
            </div>
          </>}
          {relayTab === 'settings' && (
            <LayerCard className="p-5">
              <section className="stack relay-settings">
                <div className="section-head">
                  <h3>{t('中继域名或 IP 地址')}</h3>
                </div>
                {data.user.role === 'admin' ? (
                  <AddressEditor key={data.host} host={data.host}>
                    <form
                      className="relay-address"
                      onSubmit={(event) => saveRelayHost(String(form(event).host).trim())}
                    >
                      <Input
                        label={t('中继域名或 IP 地址')}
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
                      <div className="row wrap">
                        <Button variant="primary" type="submit" icon={<SaveIcon />} loading={busy}>
                          {t('保存地址')}
                        </Button>
                        {data.defaultHost && data.defaultHost !== data.host && (
                          <Button
                            type="button"
                            variant="secondary"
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
                  <p>{t('中继域名或 IP 地址')} · <Address>{data.host}</Address></p>
                ) : (
                  <p>{t('请让管理员设置中继地址。')}</p>
                )}
                <div className="relay-guide-card stack">
                  <h3>{t('外网验证')}</h3>
                  <p>{t('检查从服务器发起。回连成功不代表公网可达；路由器不支持 NAT 回环时，回连也可能失败。')}</p>
                  <p>{t('用手机热点连接电脑，在官方客户端填入配置地址。确认收到心跳后，在连接诊断中核对中继地址与传输协议。')}</p>
                </div>
              </section>
            </LayerCard>
          )}
        </div>
      )}
      {page === pages[4] && (
        <About renew={() => request('license/renewal', {})} version={data.version} license={data.license} lazycat={data.lazycat} install={async document => {
          await request('change', { action: 'license', document })
          setData(await request('overview'))
          notify(t('授权已更新'))
        }} />
      )}
      {page === pages[5] && (
        <div className="tool-page settings-page">
          <div className="page-heading">
            <h2>{t('个人设置')}</h2>
            <p>{t('管理账号资料、地址隐私与登录密码。')}</p>
          </div>
          <div className="settings-grid">
            <LayerCard className="p-5">
              <section className="stack">
                <div className="section-head">
                  <h3>{t('个人资料')}</h3>
                  <Badge variant="outline">{roles[data.user.role]}</Badge>
                </div>
                <Select label={t('显示时区')} value={zone} items={[
                  {value:'system',label:`${t('跟随系统')} · ${Intl.DateTimeFormat().resolvedOptions().timeZone}`},
                  ...zones.map(value => ({value, label:value})),
                ]} onValueChange={value => { if (value) { changeZone(value); setZone(value) } }} />
                <small>{date(data.now)}</small>
                <form className="stack" onSubmit={event => {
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
                  <Input label={t('昵称')} name="nickname" maxLength={32} defaultValue={data.user.nickname ?? ''} placeholder={t('留空时显示账号')} />
                  <Input label={t('账号')} name="name" defaultValue={data.user.name} required maxLength={48} pattern="[a-zA-Z0-9._\-]+" />
                  <small>{t('更改账号后，所有会话将退出。请用新账号重新登录。')}</small>
                  <div className="row"><Button variant="primary" icon={<SaveIcon />} type="submit" loading={busy}>{t('保存资料')}</Button></div>
                </form>
              </section>
            </LayerCard>
            <LayerCard className="p-5">
              <section className="stack">
                <div className="section-head">
                  <h3>{t('隐私与安全')}</h3>
                </div>
                <AddressPreference busy={busy} save={masked => run(async () => {
                  await request('address-privacy', { masked })
                  setData(await request('overview'))
                })} />
                <details className="settings-disclosure">
                  <summary>{t('修改我的密码')}</summary>
                  <form className="stack" onSubmit={(event) => {
                    const input = form(event)
                    run(async () => {
                      await request('password', input)
                      clear()
                      notify(t('密码已更新，请重新登录'))
                    })
                  }}>
                    <Input label={t('当前密码')} name="current" type="password" required autoComplete="current-password" />
                    <Input label={t('新密码')} name="replacement" type="password" required minLength={12} autoComplete="new-password" />
                    <div className="row"><Button icon={<KeyIcon />} variant="primary" type="submit" loading={busy}>
                      {t('更新密码并退出所有会话')}
                    </Button></div>
                  </form>
                </details>
              </section>
            </LayerCard>
          </div>
        </div>
      )}
      {page === pages[2] && (
        <div className="tool-page members-page">
          <div className="page-heading-row">
            <div className="page-heading">
              <h2>{t('工作区成员')}</h2>
              <p>{workspace} · {data.members.length}</p>
            </div>
            {canInvite && <Button icon={<UserPlusIcon />} variant="primary" onClick={() => setInviteOpen(true)}>{t('添加成员')}</Button>}
          </div>
          <LayerCard className="p-5">
            <section className="stack">
              <div className="section-head">
                <h3>{t('成员列表')}</h3>
                <Badge variant="outline">{data.members.length}</Badge>
              </div>
              <ul className="members">
              {data.members.map((member) => (
                <li key={member.name}>
                  <div className="identity">
                    <span className="member-avatar" aria-hidden="true">{(member.nickname || member.name).slice(0, 1).toUpperCase()}</span>
                    <div><strong>{member.nickname || member.name}</strong>
                      {member.nickname && <small>@{member.name}</small>}
                    </div>
                  </div>
                  <div className="member-tags">
                    <Badge variant={member.role === 'viewer' ? 'secondary' : 'success'}>{roles[member.role]}</Badge>
                    {member.name === data.user.name && <Badge variant="outline">{t('当前账号')}</Badge>}
                  </div>
                  {canInvite && member.name !== data.user.name ? (
                    <Button
                      icon={<UserMinusIcon />}
                      aria-label={`${t('移除')} ${member.name}`}
                      title={`${t('移除')} ${member.name}`}
                      variant="secondary-destructive"
                      shape="square"
                      size="sm"
                      onClick={async () =>
                        await ask(t('移除'), t('移除该成员？'), member.name) && change({ action: 'remove', name: member.name })
                      }
                    />
                  ) : <span />}
                </li>
              ))}
              </ul>
            </section>
          </LayerCard>
          {(canInvite || (data.user.role === 'admin' && data.files)) && <div className="settings-grid">
          {canInvite && <LayerCard className="p-5"><section className="stack">
            <div className="section-head">
              <h3>{t('工作区名称')}</h3>
            </div>
            <small>{t('所有成员可见，留空恢复默认名称。')}</small>
            <form className="stack" key={data.workspaceName} onSubmit={event => {
              const name = String(form(event).name).trim()
              run(async () => {
                await request('change', { action: 'workspace_name', name })
                setData(await request('overview'))
                notify(t('工作区名称已更新'))
              })
            }}>
              <Input label={t('显示名称')} name="name" maxLength={32} defaultValue={data.workspaceName ?? ''} placeholder={data.user.workspace === 'default' ? t('默认工作区') : data.user.workspace} />
              <div className="row"><Button variant="secondary" icon={<SaveIcon />} type="submit" disabled={busy}>{t('保存名称')}</Button></div>
            </form>
          </section></LayerCard>}
          {data.user.role === 'admin' && data.files && <LayerCard className="p-5"><section className="stack">
            <div className="section-head">
              <h3>{t('鸣台文件中转')}</h3>
              <Badge variant={data.files.mib ? 'info' : 'secondary'}>{data.files.mib ? fileCapacity(data.files.mib * 1024 ** 2) : t('已关闭')}</Badge>
            </div>
            <small>{t('可设为 1–8192，填 0 关闭。降低上限会取消超限传输。')}</small>
            {data.files.usage && <div className="file-usage">
              <span>{t('已预留')} <strong>{fileCapacity(data.files.usage.reserved)}</strong></span>
              <span>{t('可用')} <strong>{fileCapacity(data.files.usage.available)}</strong></span>
              <span>{t('总容量上限')} <strong>{fileCapacity(data.files.usage.capacity)}</strong></span>
            </div>}
            <form className="stack" key={data.files.revision} onSubmit={event => {
              const mib = Number(form(event).mib)
              run(async () => {
                await request('change', { action: 'file_limit', mib, revision: data.files!.revision })
                setData(await request('overview'))
                notify(t('文件中转设置已保存'))
              })
            }}>
              <Input label={t('单文件上限（MiB）')} name="mib" type="number" min={0} max={8192} step={1} required inputMode="numeric" defaultValue={String(data.files.mib)} />
              <div className="row"><Button variant="secondary" icon={<SaveIcon />} type="submit" disabled={busy}>{t('保存设置')}</Button></div>
            </form>
          </section></LayerCard>}
          </div>}
          {canInvite && (
            <Modal open={inviteOpen} onOpenChange={next => {
              setInviteOpen(next)
              if (!next) {
                inviteForm.current?.reset()
                setInviteError('')
                setRole('viewer')
              }
            }} title={t('添加成员')} size="sm" dismissDisabled={busy}
              footer={<div className="row end">
                <Button variant="secondary" type="button" disabled={busy} onClick={() => { setInviteOpen(false); inviteForm.current?.reset(); setInviteError(''); setRole('viewer') }}>{t('取消')}</Button>
                <Button icon={<UserPlusIcon />} variant="primary" type="submit" form="invite-form" loading={busy}>{t('添加成员')}</Button>
              </div>}>
            <form id="invite-form" ref={inviteForm} className="stack"
              onSubmit={async (event) => {
                const input = form(event)
                setBusy(true)
                setInviteError('')
                try {
                  await request('change', { action: 'invite', role, ...input })
                  setInviteOpen(false)
                  inviteForm.current?.reset()
                  setInviteError('')
                  setRole('viewer')
                  notify(t('成员已添加'))
                  setData(await request('overview'))
                } catch (cause) {
                  setInviteError(cause instanceof Error ? cause.message : t('操作失败'))
                } finally { setBusy(false) }
              }}
            >
              <Input label={t('账号')} required name="name" pattern="[a-zA-Z0-9._\-]+" maxLength={48} />
              <Input label={t('初始密码')} type="password" autoComplete="new-password" required name="password" minLength={12} />
              <Radio.Group
                legend={t('角色')}
                appearance="card"
                orientation="vertical"
                value={role}
                onValueChange={value => setRole(String(value))}
              >
                {Object.keys(roles)
                  .filter((key) => key !== 'admin' && (key !== 'owner' || data.user.role === 'admin'))
                  .map((key) => <Radio.Item key={key} value={key} label={roles[key]} />)}
              </Radio.Group>
              <small>{t('独立工作区账号只能管理自己的网络，不出现在本工作区成员列表。')}</small>
              {inviteError && <p role="alert">{inviteError}</p>}
            </form>
            </Modal>
          )}
        </div>
      )}
      {page === pages[3] && <AuditLog request={request} />}
        </div>
      </div>
    </main>
    </AddressPrivacy.Provider>
  )
}

createRoot(document.getElementById('root')!).render(
  <KumoLocaleProvider translations={{
    layerDialog: { close: t('关闭'), cancel: t('取消') },
    label: { optional: t('可选'), tooltip: t('说明') },
  }}>
    <Confirmations cancel={t('取消')}><App /></Confirmations>
  </KumoLocaleProvider>,
)
