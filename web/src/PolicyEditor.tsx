import { useEffect, useRef, useState, type FormEvent } from 'react'
import { Button, Input, Radio, Switch } from 'animal-island-ui'
import { EditIcon, PlusIcon, SaveIcon, TrashIcon } from 'naive-icons'
import { t } from './locale'

type Forward = { proto: string; bind_ip: string; bind_port: number; dst_ip: string; dst_port: number }
type Rule = { name: string; enabled: boolean; priority: number; protocol: number; ports?: string[]; source_ips?: string[]; action: number }
type Chain = { name: string; chain_type: number; enabled: boolean; default_action: number; rules?: Rule[] }
type Policy = {
  latency_first?: boolean
  enable_manual_routes?: boolean
  routes?: string[]
  port_forwards?: Forward[]
  acl?: { acl_v1?: { chains?: Chain[] } }
}
type Kind = 'route' | 'forward' | 'rule'
type Selection = { kind: Kind; index: number }

function address(value: string, network = false) {
  const [ip, prefix, ...extra] = value.split('/')
  const parts = ip.split('.')
  if (parts.length !== 4 || !parts.every(part => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)) return false
  if (!network) return prefix === undefined
  if (extra.length || !/^(0|[1-9]\d?)$/.test(prefix) || Number(prefix) > 32) return false
  return parts.reduce((sum, part) => sum * 256 + Number(part), 0) % 2 ** (32 - Number(prefix)) === 0
}

function replace<T>(list: T[], index: number, item?: T) {
  const copy = [...list]
  if (item === undefined) copy.splice(index, 1)
  else copy[index] = item
  return copy
}

const protocols = ['TCP', 'UDP']
const directions = [t('入站'), t('出站'), t('子网转发')]
const actions = [t('允许'), t('拒绝')]
const titles = { route: t('手动路由'), forward: t('端口转发'), rule: t('访问控制') }

export function PolicyEditor({ fields, inherited, subnet, update }: {
  fields: Policy; inherited?: Policy; subnet: string; update: (value: Policy) => void
}) {
  const [selection, select] = useState<Selection>()
  const [direction, setDirection] = useState(1)
  const current = { ...inherited, ...fields }
  const acl = current.acl
  const chains = acl?.acl_v1?.chains ?? []
  const forwards = current.port_forwards ?? []
  const routes = current.routes ?? []
  const chainIndex = Array.isArray(chains) ? chains.findIndex(chain => chain?.chain_type === direction) : -1
  const chain = chains?.[chainIndex]
  const rules = chain?.rules ?? []
  if (!Array.isArray(chains) || !Array.isArray(rules) || !Array.isArray(routes) || !Array.isArray(forwards)
    || ![...chains, ...rules, ...forwards].every(item => item && typeof item === 'object')
    || !routes.every(item => typeof item === 'string')
    || !forwards.every(item => typeof item.bind_ip === 'string' && typeof item.dst_ip === 'string' && typeof item.proto === 'string')
    || !rules.every(rule => typeof rule.name === 'string' && typeof rule.protocol === 'number' && typeof rule.action === 'number')) return <small>{t('请在高级 JSON 中检查策略结构。')}</small>

  function writeRules(next: Rule[]) {
    const updated = chain ? { ...chain, rules: next } : {
      name: ['inbound', 'outbound', 'forward'][direction - 1], chain_type: direction,
      default_action: 1, enabled: true, rules: next,
    }
    update({ acl: { ...acl, acl_v1: { ...acl?.acl_v1, chains: replace(chains, chainIndex < 0 ? chains.length : chainIndex, updated) } } })
  }
  function controls(kind: Kind, index: number, label: string, remove: () => void, editable = true) {
    return <div className="row spread policy-entry" key={index}>
      <span>{label}</span>
      <div className="row">
        {editable && <Button size="small" icon={<EditIcon />} aria-label={`${t('编辑')} ${label}`} onClick={() => select({ kind, index })}>{t('编辑')}</Button>}
        <Button size="small" icon={<TrashIcon />} aria-label={`${t('移除')} ${label}`} onClick={remove}>{t('移除')}</Button>
      </div>
    </div>
  }
  function heading(kind: Kind, count: number, disabled = false) {
    return <div className="row spread">
      <strong>{titles[kind]} · {count}</strong>
      <Button size="small" icon={<PlusIcon />} disabled={disabled} onClick={() => select({ kind, index: count })}>
        {{ route: t('添加路由'), forward: t('添加转发'), rule: t('添加规则') }[kind]}
      </Button>
    </div>
  }
  const restricted = chain && (!chain.enabled || chains.filter(item => item.chain_type === direction).length > 1)
  return <>
    <section className="snapshot stack">
      <div className="row spread">
        <strong>{t('低延迟优先')}</strong>
        <Switch aria-label={t('低延迟优先')} checked={current.latency_first === true} onChange={value => update({ latency_first: value })} />
      </div>
      <small>{t('优先选择延迟较低的路径，即使需要经过更多节点。')}</small>
      {heading('route', routes.length)}
      <small>{current.enable_manual_routes ? t('当前使用手动路由，移除最后一条后恢复自动路由。') : t('当前自动选择路由。添加网段会切换到手动模式，通常无需修改。')}</small>
      {routes.map((route, index) => controls('route', index, route, () => update({ routes: replace(routes, index), enable_manual_routes: !!current.enable_manual_routes && routes.length > 1 })))}
    </section>
    <section className="snapshot stack">
      {heading('forward', forwards.length)}
      <small>{t('将客户端本机端口转到目标服务。例如：本机 8081 → NAS 的 80 端口。不能替代路由器或懒猫的端口映射。')}</small>
      {forwards.map((item, index) => controls('forward', index,
        `${String(item.proto).toUpperCase()} · ${item.bind_ip}:${item.bind_port} → ${item.dst_ip}:${item.dst_port}`,
        () => update({ port_forwards: replace(forwards, index) }), protocols.includes(String(item.proto).toUpperCase())))}
    </section>
    <section className="snapshot stack">
      {heading('rule', rules.length, restricted)}
      <Radio value={direction} options={directions.map((label, index) => ({ label, value: index + 1 }))} onChange={value => setDirection(Number(value))} />
      <small>{restricted ? t('此方向有禁用或重复的规则链，请使用高级 JSON。') : t('数字越大越优先。未匹配的流量：') + (chain ? actions[chain.default_action - 1] ?? t('高级 JSON') : t('允许'))}</small>
      {!restricted && rules.map((rule, index) => {
        const simple = [1, 2].includes(rule.protocol) && [1, 2].includes(rule.action) && [rule.ports, rule.source_ips].every(list => !list || (Array.isArray(list) && list.every(item => typeof item === 'string')))
        const label = `${rule.enabled ? '' : t('已禁用')} ${rule.name} · ${actions[rule.action - 1] ?? '—'} ${['', 'TCP', 'UDP', 'ICMP', 'ICMPv6', 'ANY'][rule.protocol] ?? '—'} ${Array.isArray(rule.ports) ? rule.ports.join(', ') : ''} · ${t('优先级')} ${rule.priority ?? 0}`
        return controls('rule', index, label, () => writeRules(replace(rules, index)), simple)
      })}
    </section>
    {selection && <RuleDialog selection={selection} subnet={subnet} routes={routes} forwards={forwards} rules={rules}
      direction={direction} close={() => select(undefined)} update={update} writeRules={writeRules} />}
  </>
}

function RuleDialog({ selection, subnet, routes, forwards, rules, direction, close, update, writeRules }: {
  selection: Selection; subnet: string; routes: string[]; forwards: Forward[]; rules: Rule[]; direction: number
  close: () => void; update: (fields: Policy) => void; writeRules: (rules: Rule[]) => void
}) {
  const { kind, index } = selection
  const dialog = useRef<HTMLDialogElement>(null)
  const forward = kind === 'forward' ? forwards[index] : undefined
  const rule = kind === 'rule' ? rules[index] : undefined
  const [protocol, setProtocol] = useState(rule?.protocol ?? (forward?.proto === 'udp' ? 2 : 1))
  const [action, setAction] = useState(rule?.action ?? 2)
  const [enabled, setEnabled] = useState(rule?.enabled ?? true)
  const [error, warn] = useState('')
  useEffect(() => { dialog.current?.showModal() }, [])

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const form = new FormData(event.currentTarget)
    const read = (name: string) => String(form.get(name) ?? '').trim()
    if (kind === 'route') {
      const route = read('route')
      if (!address(route, true)) return warn(t('请输入网段起始地址和前缀，例如 192.168.50.0/24。'))
      if (routes.some((item, pos) => pos !== index && item === route)) return warn(t('此路由已存在。'))
      update({ enable_manual_routes: true, routes: replace(routes, index, route) })
    } else if (kind === 'forward') {
      const item = { ...forward, proto: protocols[protocol - 1].toLowerCase(), bind_ip: read('bind_ip'), bind_port: Number(read('bind_port')), dst_ip: read('dst_ip'), dst_port: Number(read('dst_port')) }
      if (!address(item.bind_ip) || !address(item.dst_ip)) return warn(t('监听地址和目标地址请填写 IPv4。'))
      if (forwards.some((other, pos) => pos !== index && item.proto === other.proto && item.bind_port === other.bind_port && (other.bind_ip === item.bind_ip || [other.bind_ip, item.bind_ip].includes('0.0.0.0')))) return warn(t('此协议和监听端口已被占用。'))
      update({ port_forwards: replace(forwards, index, item) })
    } else {
      const name = read('name')
      if (!name || rules.some((other, pos) => pos !== index && other.name === name)) return warn(t('请填写不重复的规则名称。'))
      const ports = read('ports').split(/[,，]/).map(value => value.trim())
      if (!ports.every(value => {
        const [start, end = start] = value.split('-').map(Number)
        return /^\d{1,5}(-\d{1,5})?$/.test(value) && start >= 1 && start <= end && end <= 65535
      })) return warn(t('端口范围为 1–65535，例如 80,443 或 8000-8100。'))
      const sources = read('sources') ? read('sources').split(/[,，]/).map(value => value.trim()) : []
      if (!sources.every(value => address(value, true) || address(value))) return warn(t('来源请填写 IPv4 或网段，多个地址用逗号分隔。'))
      writeRules(replace(rules, index, { ...rule, name, priority: Number(read('priority')), enabled, action, protocol, ports, source_ips: sources.map(ip => ip.includes('/') ? ip : `${ip}/32`) }))
    }
    close()
  }
  return <dialog ref={dialog} className="policy-dialog" aria-labelledby="policy-title" onCancel={close}>
    <form onSubmit={submit}>
      <h3 id="policy-title">{titles[kind]}{kind === 'rule' && ` · ${directions[direction - 1]}`}</h3>
      {kind !== 'route' && <Radio value={protocol} onChange={value => setProtocol(Number(value))} options={protocols.map((label, pos) => ({ label, value: pos + 1 }))} />}
      {kind === 'route' && <>
        <label>{t('目标网段')}<Input name="route" required placeholder="192.168.50.0/24" defaultValue={routes[index]} /></label>
        <small>{t('手动路由会替换自动路由。要共享局域网，请在网关设备上设置「宣告局域网」。')}</small>
      </>}
      {kind === 'forward' && <>
        <label>{t('监听地址')}<Input name="bind_ip" required defaultValue={forward?.bind_ip ?? '127.0.0.1'} /></label>
        <small>{t('127.0.0.1 仅本机可用。0.0.0.0 会监听所有 IPv4 网卡。')}</small>
        <label>{t('监听端口')}<Input name="bind_port" required type="number" min={1} max={65535} placeholder="8081" defaultValue={forward?.bind_port} /></label>
        <label>{t('目标地址')}<Input name="dst_ip" required placeholder={`${subnet}.2`} defaultValue={forward?.dst_ip} /></label>
        <label>{t('目标端口')}<Input name="dst_port" required type="number" min={1} max={65535} placeholder="80" defaultValue={forward?.dst_port} /></label>
      </>}
      {kind === 'rule' && <>
        <Radio value={action} onChange={value => setAction(Number(value))} options={actions.map((label, pos) => ({ label, value: pos + 1 }))} />
        <label>{t('规则名称')}<Input name="name" required placeholder={t('例如：禁止 Telnet')} defaultValue={rule?.name} /></label>
        <label>{t('来源地址（留空表示任意来源）')}<Input name="sources" placeholder={`${subnet}.2, 192.168.50.0/24`} defaultValue={rule?.source_ips?.join(', ')} /></label>
        <label>{t('目标端口')}<Input name="ports" required placeholder="23, 8000-8100" defaultValue={rule?.ports?.join(', ')} /></label>
        <label>{t('优先级')}<Input name="priority" type="number" min={0} max={65535} required defaultValue={rule?.priority ?? 100} /></label>
        <div className="row spread">{t('启用规则')}<Switch aria-label={t('启用规则')} checked={enabled} onChange={setEnabled} /></div>
      </>}
      {error && <strong role="alert">{error}</strong>}
      <div className="row spread">
        <Button htmlType="button" onClick={close}>{t('取消')}</Button>
        <Button type="primary" htmlType="submit" icon={<SaveIcon />}>{t('写入草稿')}</Button>
      </div>
    </form>
  </dialog>
}
