import { t, Preferences, auditEvent } from './locale'
import 'animal-island-ui/style'
import { Button, Card, Input, Select, Switch, Tag, Title } from 'animal-island-ui'
import { useEffect, useState, type FormEvent } from 'react'
import { createRoot } from 'react-dom/client'
import logo from '../../logo.png'
import './style.css'
import { Topology } from './Topology'

type Network = {
  id: number
  name: string
  subnet: string
  peer: string
  embedded: boolean
  no_tun: boolean
  disable_p2p: boolean
  revision: number
}
type Device = {
  id: string
  network: number
  hostname: string
  os: string
  version: string
  machine: string
  ip: string
  status: string
  seen: number
  running: boolean
  failed: boolean
}
type User = { name: string; role: string; workspace: string }
type Overview = {
  license: { used: number; plan: { tier: number; limit: number | null; expires_at: number | null; inactive: boolean } } | null
  user: User
  networks: Network[]
  devices: Device[]
  members: User[]
  audit: { id: number; actor: string; time: number; event: string }[]
  policies: { target: string; body: string }[]
  peers: Record<
    number,
    { count: number; connections: { peer: number; rx: number; tx: number; latency: number }[] }
  >
  host: string | null
  port: number
  now: number
}
const roles: Record<string, string> = {
  admin: t('管理员'),
  viewer: t('只读成员'),
  operator: t('运维成员'),
  owner: t('独立工作区'),
}
const date = (seconds: number) =>
  new Date(seconds * 1000).toLocaleString(document.documentElement.lang, { hour12: false })
const pages = [t('网络与设备'), t('中继监控'), t('工作区成员'), t('审计日志')]
const online = (data: Overview, node: Device) => data.now - node.seen < 20

export type Snapshot = {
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
  return (
    <div className="stack">
      <div className="row">
        <Button loading={busy} disabled={busy} onClick={refresh}>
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
          <strong>
            {t('活动连接 ·')} {snapshot.links.length}
          </strong>
          {snapshot.links.map((link, index) => (
            <div key={index}>
              <Tag color="app-green">{link.protocol || t('未知协议')}</Tag> Peer {link.peer} ·{' '}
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
  const target = node?.id ?? String(net.id)
  const original = data.policies.find((row) => row.target === target)?.body ?? '{}'
  const [draft, edit] = useState<{ text: string; revision: number }>()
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
  return (
    <details>
      <summary>
        {node ? t('设备覆盖 · 子网与出口节点') : t('网络策略')} {t('· ACL / 路由 / 端口转发')}
      </summary>
      <div className="stack">
        <small>
          {node ? t('同名字段优先使用设备值，列表整体替换。') : t('应用到本网络所有已批准设备。')}{' '}
          {t('使用官方 NetworkConfig 字段，保存空对象可清除。以下示例只写入草稿。')}
        </small>
        {node && fields && (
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
                      label: `${candidate.hostname} · ${candidate.ip}${online(data, candidate) ? '' : ' ' + t('· 离线')}`,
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
        )}
        <div className="row">
          <Button size="small" onClick={() => preset({ latency_first: true })}>
            {t('低延迟优先')}
          </Button>
          <Button
            size="small"
            onClick={() =>
              preset({
                port_forwards: [
                  {
                    proto: 'tcp',
                    bind_ip: '127.0.0.1',
                    bind_port: 8081,
                    dst_ip: net.subnet + '.2',
                    dst_port: 80,
                  },
                ],
              })
            }
          >
            {t('TCP 转发')}
          </Button>
          <Button
            size="small"
            onClick={() =>
              preset({
                acl: {
                  acl_v1: {
                    chains: [
                      {
                        name: 'inbound',
                        chain_type: 1,
                        enabled: true,
                        default_action: 1,
                        rules: [
                          {
                            name: 'block-telnet',
                            priority: 100,
                            enabled: true,
                            protocol: 1,
                            ports: ['23'],
                            action: 2,
                          },
                        ],
                      },
                    ],
                  },
                },
              })
            }
          >
            {t('入站 ACL')}
          </Button>
        </div>
        <textarea
          aria-label={t('策略 JSON')}
          rows={8}
          value={text}
          spellCheck={false}
          onChange={(event) => set(event.target.value)}
        />
        {warning && <strong role="alert">{warning}</strong>}
        {draft && draft.revision !== net.revision && (
          <small>
            {t('服务器已更新至版本')} {net.revision}
            {t('，请重新载入后再编辑。')}
          </small>
        )}
        <div className="row">
          <Button
            type="primary"
            disabled={busy || !draft || draft.revision !== net.revision}
            onClick={submit}
          >
            {t('保存策略')}
          </Button>
          <Button
            onClick={() => {
              edit(undefined)
              warn('')
            }}
          >
            {t('重新载入')}
          </Button>
          <Button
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
              onClick={() => {
                if (!draft || confirm(t('用此版本替换当前草稿？保存后才会下发。')))
                  set(JSON.stringify(JSON.parse(version.body), null, 2))
              }}
            >
              {t('载入草稿')}
            </Button>
          </div>
        ))}
      </div>
    </details>
  )
}

function App() {
  const [deviceCode, setDeviceCode] = useState(new URLSearchParams(location.search).get('device'))
  const [token, setToken] = useState(sessionStorage.getItem('session') ?? '')
  const [data, setData] = useState<Overview>()
  const [page, setPage] = useState(pages[0])
  const [selected, select] = useState(0)
  const [query, search] = useState('')
  const [filter, setFilter] = useState('all')
  const [key, setKey] = useState('')
  const [busy, setBusy] = useState(false)
  const [notice, notify] = useState('')
  const [role, setRole] = useState('viewer')
  const [create, setCreate] = useState(false)
  const [noTun, setNoTun] = useState(false)
  const [relayOnly, setRelayOnly] = useState(false)
  const [external, setExternal] = useState(false)

  function clear() {
    sessionStorage.removeItem('session')
    setData(undefined)
    setToken('')
    setKey('')
    select(0)
    search('')
    setFilter('all')
    setPage(pages[0])
    setCreate(false)
  }
  async function request(path: string, body?: object) {
    const response = await fetch('/api/' + path, {
      method: body ? 'POST' : 'GET',
      headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${token}` },
      body: JSON.stringify(body),
      cache: 'no-store',
    })
    if (response.status === 401) {
      clear()
      throw Error(path === 'login' ? t('账号或密码不正确') : t('登录已过期，请重新登录'))
    }
    if (response.status === 403 && path === 'password')
      throw Error(t('当前密码不正确，或新密码与原密码相同'))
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
        const value = await request('overview')
        if (current) setData(value)
      } catch {
        if (current) notify(t('无法刷新，请检查网络或重新登录'))
      }
    }
    refresh()
    const timer = setInterval(refresh, 5000)
    return () => {
      current = false
      clearInterval(timer)
    }
  }, [token])
  function change(body: object, success?: () => void) {
    run(async () => {
      const { created } = await request('change', body)
      if (created) select(created)
      success?.()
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
  if (!data)
    return (
      <main className="login">
        <Preferences />
        <Card pattern="app-green">
          <form
            onSubmit={(event) => {
              const credentials = form(event)
              run(async () => {
                const result = await request('login', credentials)
                sessionStorage.setItem('session', result.token)
                setToken(result.token)
              })
            }}
          >
            <img width="116" height="116" src={logo} alt="" />
            <h1>MingHub</h1>
            <Title color="app-teal">{t('EasyTier 私有控制台')}</Title>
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
            <Button type="primary" htmlType="submit" block loading={busy}>
              {t('进入工作区')}
            </Button>
            {message}
          </form>
        </Card>
      </main>
    )

  const net = data.networks.find((item) => item.id === selected) ?? data.networks[0]
  const devices = data.devices.filter((node) => node.network === net?.id)
  const visible = devices.filter((node) => {
    const matches =
      filter === 'all' ||
      node.status === filter ||
      (filter === 'online' && online(data, node)) ||
      (filter === 'offline' && !online(data, node)) ||
      (filter === 'failed' && node.failed)
    return (
      matches &&
      [node.hostname, node.os, node.ip, node.machine, node.version].some((value) =>
        value.toLowerCase().includes(query.trim().toLowerCase()),
      )
    )
  })
  const editable = data.user.role !== 'viewer'
  const canInvite = ['admin', 'owner'].includes(data.user.role)
  const endpoint = `tcp://${data.host || location.hostname}:${data.port}/${key}`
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
    <div className="row">
      <span>
        {t('无 TUN')} <Switch aria-label={t('无 TUN')} checked={noTun} onChange={onTun} />
      </span>
      <span>
        {t('仅中继')} <Switch aria-label={t('仅中继')} checked={relayOnly} onChange={onRelay} />
      </span>
    </div>
  )
  return (
    <main>
      <header>
        <div className="brand">
          <img width="58" height="58" src={logo} alt="" />
          <div>
            <h1>MingHub</h1>
            <small>{data.user.workspace} · EasyTier</small>
          </div>
        </div>
        <div className="row">
          <Preferences />
          <strong>{data.user.name}</strong>
          <Tag color="app-green">{roles[data.user.role]}</Tag>
          <Button
            onClick={() => {
              request('logout', {}).catch(() => {})
              clear()
            }}
          >
            {t('退出')}
          </Button>
        </div>
      </header>
      <nav>
        {pages.map((item) => (
          <Button
            key={item}
            type={page === item ? 'primary' : 'text'}
            onClick={() => {
              setPage(item)
              setKey('')
              notify('')
            }}
          >
            {item}
          </Button>
        ))}
      </nav>
      {message}
      {deviceCode !== null && (
        <Card pattern="app-green">
          <h2>{t('授权 Pro 客户端')}</h2>
          <p>{t('请核对客户端上的设备码。仅允许本人发起的请求，授权后客户端可以使用当前账号的网络管理权限。')}</p>
          <form onSubmit={(event) => {
            const { code } = form(event)
            const approve = (event.nativeEvent as SubmitEvent).submitter?.getAttribute('value') === 'yes'
            run(async () => {
              await request('v1/auth/device/confirm', { code, approve })
              history.replaceState(null, '', location.pathname)
              setDeviceCode(null)
              notify(approve ? t('已授权，请返回 Pro 客户端') : t('已拒绝授权'))
            })
          }}>
            <Input name="code" required defaultValue={deviceCode} autoComplete="off" aria-label={t('设备码')} />
            <div className="row">
              <Button htmlType="submit" value="no" disabled={busy}>{t('拒绝')}</Button>
              <Button htmlType="submit" value="yes" type="primary" disabled={busy}>{t('确认授权')}</Button>
            </div>
          </form>
        </Card>
      )}
      <section className="stats">
        {[
          [t('虚拟网络'), data.networks.length],
          [t('在线设备'), data.devices.filter((node) => online(data, node)).length],
          [t('待审批'), data.devices.filter((node) => node.status === 'pending').length],
          [t('内置中继'), Object.keys(data.peers).length],
        ].map(([name, count]) => (
          <div key={name}>
            <strong>{count}</strong>
            {name}
          </div>
        ))}
      </section>
      {page === pages[0] && (
        <section className="layout">
          <aside>
            <Card>
              <div className="stack">
                <Title size="small">{t('我的网络')}</Title>
                {data.networks.map((item) => (
                  <Button
                    key={item.id}
                    type={item === net && !create ? 'primary' : 'default'}
                    onClick={() => {
                      select(item.id)
                      setCreate(false)
                      setKey('')
                    }}
                  >
                    {item.name}
                  </Button>
                ))}
                {editable && (
                  <Button
                    type="dashed"
                    onClick={() => {
                      setCreate(true)
                      setKey('')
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
                      { action: 'create', peer: '', ...values, no_tun: noTun, disable_p2p: relayOnly },
                      () => setCreate(false),
                    )
                  }}
                >
                  <h2>{t('创建虚拟网络')}</h2>
                  <label>
                    {t('网络名称')}
                    <Input name="name" required maxLength={40} placeholder={t('例如：家庭实验室')} />
                  </label>
                  {data.host && (
                    <div className="row">
                      {t('使用外部中继')}
                      <Switch aria-label={t('使用外部中继')} checked={external} onChange={setExternal} />
                    </div>
                  )}
                  {external || !data.host ? (
                    <label>
                      {t('外部共享节点地址')}
                      <Input name="peer" required placeholder="tcp://relay.example.com:11010" />
                    </label>
                  ) : (
                    <p>
                      {t('将在')} {data.host} {t('启动独立中继，请在创建后查看需映射的端口。')}
                    </p>
                  )}
                  {settings(noTun, relayOnly, setNoTun, setRelayOnly)}
                  <small>{t('普通客户端建议保留默认值。无 TUN 不创建虚拟网卡；仅中继关闭 P2P。')}</small>
                  <Button htmlType="submit" type="primary" loading={busy}>
                    {t('创建网络')}
                  </Button>
                </form>
              </Card>
            ) : (
              <Card>{t('请联系管理员创建网络。')}</Card>
            )
          ) : (
            <div className="stack">
              <Card pattern="app-green">
                <div className="stack">
                  <div className="row spread">
                    <h2>{net.name}</h2>
                    <Tag color="app-teal">{net.subnet}.0/24</Tag>
                  </div>
                  <div>
                    {t('中继节点 ·')} {net.peer}
                  </div>
                  {editable && (
                    <>
                      <div className="row">
                        <Button
                          type="primary"
                          loading={busy}
                          onClick={() =>
                            key
                              ? setKey('')
                              : run(async () => setKey((await request(`access/${net.id}`, {})).key))
                          }
                        >
                          {key ? t('隐藏密钥') : t('接入设备')}
                        </Button>
                        <Button
                          danger
                          onClick={() =>
                            confirm(
                              t('旧接入地址将失效，已有设备需更换地址。不会清除已保存的网络配置。'),
                            ) && change({ action: 'rotate', id: net.id }, () => setKey(''))
                          }
                        >
                          {t('轮换密钥')}
                        </Button>
                      </div>
                      {key && (
                        <div className="stack">
                          <strong>{t('官方 GUI · 配置服务器地址')}</strong>
                          <div className="address">{endpoint}</div>
                          <div className="row">
                            <Button onClick={() => copy(endpoint)}>{t('复制地址')}</Button>
                            <Button onClick={() => copy(`easytier-core --config-server '${endpoint}'`)}>
                              {t('复制 CLI 命令')}
                            </Button>
                          </div>
                          <small>
                            {t(
                              '不要填入「公共服务器」。启动客户端后，在下方核对机器 ID 并审批。地址包含接入密钥，请勿公开。',
                            )}
                          </small>
                        </div>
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
                        {canInvite && (
                          <div className="row">
                            <Button
                              danger
                              disabled={
                                busy ||
                                devices.some(
                                  (node) =>
                                    node.status === 'approved' || (node.running && online(data, node)),
                                )
                              }
                              onClick={() => {
                                if (
                                  confirm(
                                    `${t('永久删除「')}${net.name}${t('」及其设备和策略？内置中继将停止，离线设备上的配置不会自动清除。')}`,
                                  )
                                ) {
                                  change({ action: 'delete_network', id: net.id }, () => {
                                    setKey('')
                                    select(0)
                                  })
                                }
                              }}
                            >
                              {t('删除网络')}
                            </Button>
                            <small>{t('请先撤销全部已批准设备，等待在线实例停止。')}</small>
                          </div>
                        )}
                      </details>
                      <Policy
                        key={net.id}
                        data={data}
                        net={net}
                        save={change}
                        request={request}
                        busy={busy}
                      />
                    </>
                  )}
                </div>
              </Card>
              <Topology
                key={net.id}
                devices={devices.filter((node) => node.status === 'approved' && online(data, node))}
                load={(id) => request(`inspect/${id}`, {})}
              />
              <Card>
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
                    placeholder={t('搜索主机名、虚拟 IP、系统、版本或机器 ID')}
                    value={query}
                    onChange={(event) => search(event.target.value)}
                  />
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
                  {visible.map((node) => (
                    <article key={node.id}>
                      <div className="row spread">
                        <strong>
                          {node.hostname || t('未命名设备')} · {node.ip}
                        </strong>
                        <Tag color={online(data, node) ? 'app-green' : 'default'}>
                          {online(data, node) ? t('在线') : t('离线')}
                        </Tag>
                      </div>
                      <small>
                        {node.os} · {node.version} {t('· 最后心跳')} {date(node.seen)}
                        <br />
                        {t('机器 ID：')}
                        {node.machine}
                      </small>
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
                            {node.status !== 'approved' && (
                              <Button
                                type="primary"
                                disabled={busy}
                                onClick={() => change({ action: 'approve', id: node.id })}
                              >
                                {t('批准')}
                              </Button>
                            )}
                            {node.status !== 'revoked' && (
                              <Button
                                danger
                                disabled={busy}
                                onClick={() =>
                                  confirm(
                                    t('撤销后将在下次有效心跳移除托管实例，离线设备不能立即回收。'),
                                  ) && change({ action: 'revoke', id: node.id })
                                }
                              >
                                {t('撤销')}
                              </Button>
                            )}
                          </div>
                        )}
                      </div>
                      {node.status === 'approved' && online(data, node) && (
                        <Diagnostics
                          revision={net.revision}
                          load={() => request(`inspect/${node.id}`, {})}
                        />
                      )}
                      {editable && node.status !== 'approved' && !node.running && (
                        <details>
                          <summary>{t('分配固定 IP')}</summary>
                          <form
                            key={node.ip}
                            onSubmit={(event) => {
                              const { last } = form(event)
                              change({
                                action: 'assign',
                                id: node.id,
                                ip: `${net.subnet}.${Number(last)}`,
                                revision: net.revision,
                              })
                            }}
                          >
                            <label>
                              {net.subnet}
                              {t('.（可选 2–254）')}
                              <Input
                                name="last"
                                type="number"
                                required
                                min={2}
                                max={254}
                                defaultValue={node.ip.split('.').pop()}
                              />
                            </label>
                            <Button htmlType="submit" disabled={busy}>
                              {t('保存地址')}
                            </Button>
                          </form>
                        </details>
                      )}
                      {editable && (
                        <Policy
                          data={data}
                          net={net}
                          node={node}
                          save={change}
                          request={request}
                          busy={busy}
                        />
                      )}
                    </article>
                  ))}
                </div>
              </Card>
            </div>
          )}
        </section>
      )}
      {page === pages[1] && (
        <Card>
          <h2>{t('中继监控')}</h2>
          <p>
            {t('配置服务 TCP')} {data.port} {t('· 中继连接数不是转发流量。')}
          </p>
          {data.networks.map((item) => (
            <article key={item.id}>
              <strong>
                {item.name} · {item.peer}
              </strong>
              {item.embedded ? (
                <div>
                  {t('已绑定 TCP / UDP')} {new URL(item.peer).port} · {data.peers[item.id]?.count ?? 0}{' '}
                  {t('个对端。请在防火墙、Docker 和路由器上保持端口一致。')}
                  {data.peers[item.id]?.connections.map((conn, index) => (
                    <div key={index}>
                      Peer {conn.peer} {t('· 接收')} {(conn.rx / 1024).toFixed(1)} {t('KiB · 发送')}{' '}
                      {(conn.tx / 1024).toFixed(1)} {t('KiB · 延迟')} {(conn.latency / 1000).toFixed(1)}{' '}
                      ms
                    </div>
                  ))}
                </div>
              ) : (
                <div>{t('外部节点 · 无本地运行数据')}</div>
              )}
            </article>
          ))}
        </Card>
      )}
      {page === pages[2] && (
        <Card>
          <h2>{t('工作区成员')}</h2>
          {data.license && (
            <details>
              <summary>{t('实例授权')} · {[null, t('免费版'), t('专业版'), t('旗舰版')][data.license.plan.tier]} · {data.license.used} / {data.license.plan.limit ?? t('不限')}</summary>
              <p>{data.license.plan.inactive ? t('授权已失效，当前按免费额度运行') : data.license.plan.expires_at ? `${t('有效期至')} ${date(data.license.plan.expires_at)}` : t('永久离线')}</p>
              <p>{t('同一机器跨网络只计一次。导入签发给本机域名或 IPv4 的 .vk 文件。')}</p>
              <form onSubmit={(event) => {
                const { file } = form(event)
                run(async () => {
                  if (!(file instanceof File) || file.size > 8192) throw Error(t('授权文件过大'))
                  await request('change', { action: 'license', document: await file.text() })
                  setData(await request('overview'))
                  notify(t('授权已更新'))
                })
              }}>
                <input name="file" type="file" accept=".vk" required aria-label={t('导入授权')} />
                <Button htmlType="submit" disabled={busy}>{t('导入授权')}</Button>
              </form>
            </details>
          )}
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
              <Button type="primary" htmlType="submit" loading={busy}>
                {t('更新密码并退出所有会话')}
              </Button>
            </form>
          </details>
          {data.members.map((member) => (
            <article key={member.name} className="row spread">
              <strong>
                {member.name} · {roles[member.role]}
              </strong>
              {canInvite && member.name !== data.user.name && (
                <Button
                  danger
                  onClick={() =>
                    confirm(t('移除该成员？')) && change({ action: 'remove', name: member.name })
                  }
                >
                  {t('移除')}
                </Button>
              )}
            </article>
          ))}
          {canInvite && (
            <form
              onSubmit={(event) => {
                const element = event.currentTarget
                change({ action: 'invite', role, ...form(event) }, () => element.reset())
              }}
            >
              <h3>{t('添加成员')}</h3>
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
              <Select
                aria-label={t('角色')}
                value={role}
                onChange={setRole}
                options={Object.keys(roles)
                  .filter((key) => key !== 'admin' && (key !== 'owner' || data.user.role === 'admin'))
                  .map((key) => ({ key, label: roles[key] }))}
              />
              <small>{t('独立工作区账号只能管理自己的网络，不出现在本工作区成员列表。')}</small>
              <Button type="primary" htmlType="submit" loading={busy}>
                {t('添加成员')}
              </Button>
            </form>
          )}
        </Card>
      )}
      {page === pages[3] && (
        <Card>
          <h2>{t('最近 100 条操作')}</h2>
          {data.audit.map((entry) => (
            <article key={entry.id} className="row spread">
              <strong>
                {entry.actor} · {auditEvent(entry.event)}
              </strong>
              <small>{date(entry.time)}</small>
            </article>
          ))}
        </Card>
      )}
    </main>
  )
}

createRoot(document.getElementById('root')!).render(<App />)
