import { useEffect, useId, useState, type FormEvent, type ReactNode } from 'react'
import { Button } from '@cloudflare/kumo/components/button'
import { Input } from '@cloudflare/kumo/components/input'
import { Radio } from '@cloudflare/kumo/components/radio'
import { Select } from '@cloudflare/kumo/components/select'
import { Switch } from '@cloudflare/kumo/components/switch'
import { Tabs } from '@cloudflare/kumo/components/tabs'
import { EditIcon, PlusIcon, SaveIcon, TrashIcon } from './icons'
import { t } from './locale'
import { Modal } from './ui'

type Forward = { proto: string; bind_ip: string; bind_port: number; dst_ip: string; dst_port: number; comment?: string }
type Rule = {
  name: string
  description?: string
  enabled: boolean
  priority: number
  protocol: number
  ports?: string[]
  source_ports?: string[]
  source_ips?: string[]
  destination_ips?: string[]
  source_groups?: string[]
  destination_groups?: string[]
  rate_limit?: number
  burst_limit?: number
  stateful?: boolean
  action: number
}
type Chain = { name: string; chain_type: number; enabled: boolean; default_action: number; rules?: Rule[] }
type GroupIdentity = { group_name: string; group_secret: string }
type GroupInfo = { declares?: GroupIdentity[]; members?: string[] }
type Policy = {
  hostname?: string
  enable_magic_dns?: boolean
  dns?: { domain?: string }
  dev_name?: string
  lazy_p2p?: boolean
  need_p2p?: boolean
  p2p_only?: boolean
  disable_udp_hole_punching?: boolean
  disable_tcp_hole_punching?: boolean
  disable_sym_hole_punching?: boolean
  prefer_peer_relay?: boolean
  latency_first?: boolean
  enable_private_mode?: boolean
  disable_relay_data?: boolean
  relay_all_peer_rpc?: boolean
  enable_relay_network_whitelist?: boolean
  relay_network_whitelist?: string[]
  disable_upnp?: boolean
  enable_udp_fec?: boolean
  enable_udp_fec_kcp?: boolean
  enable_udp_fec_quic?: boolean
  enable_udp_broadcast_relay?: boolean
  data_compress_algo?: number | string
  disable_encryption?: boolean
  encryption_algorithm?: string
  mtu?: number
  instance_recv_bps_limit?: number | null
  use_smoltcp?: boolean
  disable_ipv6?: boolean
  multi_thread?: boolean
  enable_kcp_proxy?: boolean
  disable_kcp_input?: boolean
  enable_quic_proxy?: boolean
  disable_quic_input?: boolean
  proxy_forward_by_system?: boolean
  enable_socks5?: boolean
  socks5_port?: number
  listener_urls?: string[]
  mapped_listeners?: string[]
  socket_mark?: number
  ipv6_public_addr_provider?: boolean
  ipv6_public_addr_auto?: boolean
  ipv6_public_addr_prefix?: string
  dhcpv6?: boolean
  dhcp_ipv6_cidr?: string
  enable_manual_routes?: boolean
  routes?: string[]
  port_forwards?: Forward[]
  acl?: { acl_v1?: { chains?: Chain[]; group?: GroupInfo } }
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

function aclAddress(value: string, protocol: number) {
  const [ip, prefix, ...extra] = value.split('/')
  const ipv6 = ip.includes(':')
  if ((protocol === 3 && ipv6) || (protocol === 4 && !ipv6)) return false
  if (extra.length || (prefix !== undefined && (!/^(0|[1-9]\d{0,2})$/.test(prefix) || Number(prefix) > (ipv6 ? 128 : 32)))) return false
  if (!ipv6) return address(ip)
  // Let the browser parse compressed IPv6 and embedded IPv4 literals.
  return /^[\da-f:.]+$/i.test(ip) && URL.canParse(`http://[${ip}]/`)
}

function aclCidr(ip: string) {
  return ip.includes('/') ? ip : `${ip}/${ip.includes(':') ? 128 : 32}`
}

function replace<T>(list: T[], index: number, item?: T) {
  const copy = [...list]
  if (item === undefined) copy.splice(index, 1)
  else copy[index] = item
  return copy
}

function splitList(value: string) {
  return value.split(/[\n,，]/).map(item => item.trim()).filter(Boolean)
}

function joinList(value: unknown) {
  return Array.isArray(value) ? value.join(', ') : ''
}

function validList(value: unknown) {
  return value === undefined || (Array.isArray(value) && value.every(item => typeof item === 'string'))
}

const protocols = ['TCP', 'UDP']
const ruleProtocols = [
  { label: 'TCP', value: 1 },
  { label: 'UDP', value: 2 },
  { label: 'ICMP', value: 3 },
  { label: 'ICMPv6', value: 4 },
  { label: 'ANY', value: 5 },
]
const directions = [t('入站'), t('出站'), t('子网转发')]
const actions = [t('允许'), t('拒绝')]
const titles = { route: t('手动路由'), forward: t('端口转发'), rule: t('访问控制') }

export function PolicyEditor({ gatewaySettings, fields, inherited, subnet, update, tier, relayOnly, deviceHost, hostError, devices }: {
  gatewaySettings?: ReactNode
  deviceHost?: string; hostError?: string
  tier: number; relayOnly: boolean
  devices?: { id: string; ip: string; name: string }[]
  fields: Policy; inherited?: Policy; subnet: string; update: (value: Policy) => void
}) {
  const [groupTab, setGroupTab] = useState('gateway')
  const [selection, select] = useState<Selection>()
  const [direction, setDirection] = useState(1)
  const [oneWayOpen, setOneWayOpen] = useState(false)
  const uid = useId()
  const fieldId = (name: string) => `${uid}-${name}`
  const current = { ...inherited, ...fields }
  const suffix = tier === 3 && typeof current.dns?.domain === 'string' ? current.dns.domain.replace(/\.$/, '') || 'et.net' : 'et.net'
  const fallback = inherited?.hostname || deviceHost || ''
  const hostname = typeof fields.hostname === 'string' ? fields.hostname : ''
  const acl = current.acl
  const group = acl?.acl_v1?.group
  const chains = acl?.acl_v1?.chains ?? []
  const declares = group?.declares ?? []
  const members = group?.members ?? []
  const forwards = current.port_forwards ?? []
  const routes = current.routes ?? []
  const whitelistValue = joinList(current.relay_network_whitelist)
  const listenersValue = joinList(current.listener_urls)
  const mappedListenersValue = joinList(current.mapped_listeners)
  const membersValue = joinList(members)
  const [whitelistText, setWhitelistText] = useState(whitelistValue)
  const [listenersText, setListenersText] = useState(listenersValue)
  const [mappedListenersText, setMappedListenersText] = useState(mappedListenersValue)
  const [membersText, setMembersText] = useState(membersValue)
  useEffect(() => { setWhitelistText(whitelistValue) }, [whitelistValue])
  useEffect(() => { setListenersText(listenersValue) }, [listenersValue])
  useEffect(() => { setMappedListenersText(mappedListenersValue) }, [mappedListenersValue])
  useEffect(() => { setMembersText(membersValue) }, [membersValue])
  const chainIndex = Array.isArray(chains) ? chains.findIndex(chain => chain?.chain_type === direction) : -1
  const chain = chains?.[chainIndex]
  const rules = chain?.rules ?? []
  const inboundRows = Array.isArray(chains) ? chains.filter(row => row?.chain_type === 1) : []
  const inboundChain = inboundRows[0]
  const inboundRules = inboundChain?.rules ?? []
  const inboundRestricted = !!inboundChain && (!inboundChain.enabled || inboundRows.length > 1)
  if (!Array.isArray(chains) || !Array.isArray(rules) || !Array.isArray(routes) || !Array.isArray(forwards)
    || ![...chains, ...rules, ...forwards].every(item => item && typeof item === 'object')
    || !routes.every(item => typeof item === 'string')
    || !forwards.every(item => typeof item.bind_ip === 'string' && typeof item.dst_ip === 'string' && typeof item.proto === 'string')
    || !rules.every(rule => typeof rule.name === 'string' && typeof rule.protocol === 'number' && typeof rule.action === 'number')
    || !Array.isArray(declares) || !declares.every(item => item && typeof item === 'object' && typeof item.group_name === 'string' && typeof item.group_secret === 'string')
    || !Array.isArray(members) || !members.every(item => typeof item === 'string')
    || !validList(current.relay_network_whitelist) || !validList(current.listener_urls)
    || !validList(current.mapped_listeners)) return <small>{t('请在高级 JSON 中检查策略结构。')}</small>

  function writeRules(next: Rule[], chainType = direction) {
    const rows = Array.isArray(acl?.acl_v1?.chains) ? acl.acl_v1.chains : []
    const existing = rows.find(row => row?.chain_type === chainType)
    const updated = existing ? { ...existing, rules: next } : {
      name: ['inbound', 'outbound', 'forward'][chainType - 1], chain_type: chainType,
      default_action: 1, enabled: true, rules: next,
    }
    const index = rows.findIndex(row => row?.chain_type === chainType)
    update({ acl: { ...acl, acl_v1: { ...acl?.acl_v1, chains: replace(rows, index < 0 ? rows.length : index, updated) } } })
  }
  function writeGroup(next: GroupInfo) {
    update({ acl: { ...acl, acl_v1: { ...acl?.acl_v1, group: next } } })
  }
  function controls(kind: Kind, index: number, label: string, remove: () => void, editable = true) {
    return <div className="row spread policy-entry" key={index}>
      <span>{label}</span>
      <div className="row">
        {editable && <Button variant="secondary" size="xs" icon={<EditIcon />} aria-label={`${t('编辑')} ${label}`} onClick={() => select({ kind, index })}>{t('编辑')}</Button>}
        <Button variant="secondary-destructive" size="xs" icon={<TrashIcon />} aria-label={`${t('移除')} ${label}`} onClick={remove}>{t('移除')}</Button>
      </div>
    </div>
  }
  function heading(kind: Kind, count: number, disabled = false) {
    return <div className="row spread">
      <strong>{titles[kind]} · {count}</strong>
      <Button variant="secondary" size="xs" icon={<PlusIcon />} disabled={disabled} onClick={() => select({ kind, index: count })}>
        {{ route: t('添加路由'), forward: t('添加转发'), rule: t('添加规则') }[kind]}
      </Button>
    </div>
  }
  const restricted = chain && (!chain.enabled || chains.filter(item => item.chain_type === direction).length > 1)
  function toggle(key: keyof Policy, label: string, reverse = false, disabled = false, defaultValue = false) {
    const id = fieldId(`toggle-${key}`)
    const value = current[key] === undefined ? defaultValue : current[key] === true
    return <div className="row spread"><strong id={id}>{label}</strong>
      <Switch aria-labelledby={id} disabled={disabled} checked={!disabled && value !== reverse}
        onCheckedChange={checked => update({ [key]: checked !== reverse })} /></div>
  }
  function numberValue(raw: string) {
    return raw === '' ? undefined : Number(raw)
  }
  const compressionValue = current.data_compress_algo === undefined || current.data_compress_algo === null
    ? 'default'
    : (({ None: '1', Zstd: '2', Lzo: '3' } as Record<string, string>)[String(current.data_compress_algo)]
      ?? (/^[123]$/.test(String(current.data_compress_algo)) ? String(current.data_compress_algo) : 'default'))
  const compressionOptions = [
    { value: 'default', label: t('内核默认') },
    { value: '1', label: t('不压缩') },
    { value: '2', label: 'Zstd' },
    { value: '3', label: t('Lzo（需内核支持）') },
  ]
  const encryptionValue = current.encryption_algorithm || 'default'
  const baseEncryptionOptions = [
    { value: 'default', label: t('内核默认') },
    { value: 'aes-gcm', label: 'aes-gcm' },
    { value: 'aes-256-gcm', label: 'aes-256-gcm' },
    { value: 'chacha20', label: 'chacha20' },
    { value: 'xor', label: t('xor') },
  ]
  const encryptionOptions = baseEncryptionOptions.some(option => option.value === encryptionValue)
    ? baseEncryptionOptions
    : [...baseEncryptionOptions, { value: encryptionValue, label: encryptionValue }]
  const dhcpv6Enabled = current.dhcpv6 === true
    || (current.dhcpv6 === undefined && typeof current.dhcp_ipv6_cidr === 'string' && current.dhcp_ipv6_cidr.length > 0)

  const connection = <>
    {tier >= 2 && <section className="snapshot stack">
      {toggle('enable_magic_dns', 'Magic DNS')}
      {current.enable_magic_dns && <>
        {tier === 3 && !inherited ? <Input label={t('域名后缀')} placeholder="et.net" value={current.dns?.domain ?? ''} maxLength={253}
          onChange={event => update({ dns: { ...current.dns, domain: event.target.value.trim().toLowerCase() || undefined } })} />
          : <strong>{t('域名后缀')} · {suffix}</strong>}
        {inherited ? <>
          <Input label={t('Magic DNS 主机名')} value={hostname} placeholder={fallback || 'nas'} maxLength={32} autoComplete="off" autoCapitalize="none" spellCheck={false}
            aria-invalid={!!hostError} onChange={event => update({ hostname: event.target.value.trim().toLowerCase() || undefined })} />
          <small>{t('只填前缀，留空恢复默认。不会修改系统主机名或设备备注。')}</small>
          {hostError ? <strong role="alert">{hostError}</strong> : (hostname || fallback) &&
            <div aria-live="polite">{t('预期域名')} · <strong>{hostname || fallback}.{suffix}</strong></div>}
          {fields.hostname !== undefined && <Button variant="secondary" size="xs" onClick={() => update({ hostname: undefined })}>{t('恢复默认主机名')}</Button>}
        </> : <small>{t('示例域名')} · nas.{suffix}</small>}
        <small>{t('需客户端支持系统 DNS 接管。')}</small>
      </>}
    </section>}
    <details className="snapshot"><summary>{t('直连与选路')}</summary><div className="stack">
      {relayOnly ? <small>{t('已启用仅中继。请先在高级配置中关闭，再调整直连。')}</small> : <>
        {toggle('lazy_p2p', t('按需直连'))}
        {toggle('need_p2p', t('请求其他节点主动直连'))}
        {toggle('p2p_only', t('仅 P2P'))}
        <small>{t('仅使用直连路径，无法直连的流量不会经其他节点中继。')}</small>
        {toggle('disable_udp_hole_punching', t('UDP 打洞'), true)}
        {toggle('disable_tcp_hole_punching', t('TCP 打洞'), true)}
        {toggle('disable_sym_hole_punching', t('对称 NAT 打洞'), true)}
      </>}
      {toggle('prefer_peer_relay', t('优先复用凭证节点的中继路径'))}
      {toggle('latency_first', t('低延迟优先'))}
      <small>{t('优先选择延迟较低的路径，即使需要经过更多节点。')}</small>
    </div></details>
    <details className="snapshot"><summary>{t('中继与安全')}</summary><div className="stack">
      {toggle('enable_private_mode', t('私有模式'), false, false, true)}
      <small>{t('拒绝网络密钥不一致的外部连接。')}</small>
      {toggle('disable_relay_data', t('禁止数据中继'))}
      <small>{t('不替其他节点转发数据。')}</small>
      {toggle('relay_all_peer_rpc', t('转发所有 Peer RPC'))}
      {toggle('disable_upnp', t('UPnP / NAT-PMP 端口映射'), true)}
      <div className="row spread">
        <strong id={fieldId('relay-whitelist-toggle')}>{t('仅中继白名单网络')}</strong>
        <Switch aria-labelledby={fieldId('relay-whitelist-toggle')} checked={current.enable_relay_network_whitelist === true}
          onCheckedChange={checked => update(checked ? { enable_relay_network_whitelist: true } : { enable_relay_network_whitelist: false, relay_network_whitelist: [] })} />
      </div>
      <small id={fieldId('relay-whitelist-help')}>{t('开启后只转发白名单中网络名的流量，支持 * 通配；留空表示拒绝所有其他网络。')}</small>
      {current.enable_relay_network_whitelist && <Input label={t('中继网络白名单')} id={fieldId('relay-whitelist-input')} aria-describedby={fieldId('relay-whitelist-help')} value={whitelistText} placeholder="home, office-*" autoComplete="off" autoCapitalize="none" autoCorrect="off" spellCheck={false}
          onChange={event => {
            const value = event.target.value
            setWhitelistText(value)
            const list = splitList(value)
            update({ enable_relay_network_whitelist: true, relay_network_whitelist: list })
          }} />}
    </div></details>
    <details className="snapshot"><summary>{t('弱网与传输')}</summary><div className="stack">
      {toggle('enable_udp_fec', t('UDP 前向纠错'))}
      <small>{t('通过冗余数据减少丢包影响，会增加流量。需要双方客户端支持。')}</small>
      {current.enable_udp_fec && <>{toggle('enable_udp_fec_kcp', t('包含 KCP 代理流量'))}{toggle('enable_udp_fec_quic', t('包含 QUIC 代理流量'))}</>}
      {toggle('enable_udp_broadcast_relay', t('UDP 广播中继'))}
      <Select label={t('数据压缩')} value={compressionValue} items={compressionOptions}
        onValueChange={key => update({ data_compress_algo: key === 'default' ? undefined : Number(key) })} />
      <div className="row spread">
        <strong id={fieldId('encryption-toggle')}>{t('数据面加密')}</strong>
        <Switch aria-labelledby={fieldId('encryption-toggle')} checked={current.disable_encryption !== true}
          onCheckedChange={checked => update({ disable_encryption: !checked })} />
      </div>
      {current.disable_encryption === true && <small>{t('已关闭数据面加密，仅限可信的隔离网络使用。')}</small>}
      <Select label={t('数据面加密算法')} value={encryptionValue} items={encryptionOptions} disabled={current.disable_encryption === true}
        onValueChange={key => update({ encryption_algorithm: !key || key === 'default' ? undefined : key })} />
    </div></details>
    <details className="snapshot"><summary>{t('传输协议与系统')}</summary><div className="stack">
      {toggle('use_smoltcp', 'smoltcp')}
      <small>{t('使用用户态 TCP/IP 协议栈，适用于无 TUN 或受限环境。')}</small>
      {toggle('disable_ipv6', t('启用 IPv6'), true)}
      {toggle('multi_thread', t('多线程'), false, false, true)}
      {toggle('proxy_forward_by_system', t('由系统转发代理流量'))}
      {toggle('enable_kcp_proxy', t('KCP 代理'))}
      {toggle('disable_kcp_input', t('接受 KCP 输入'), true)}
      {toggle('enable_quic_proxy', t('QUIC 代理'))}
      {toggle('disable_quic_input', t('接受 QUIC 输入'), true)}
      <div className="row spread">
        <strong id={fieldId('socks5-toggle')}>{t('SOCKS5 代理')}</strong>
        <Switch aria-labelledby={fieldId('socks5-toggle')} checked={current.enable_socks5 === true}
          onCheckedChange={checked => update(checked ? { enable_socks5: true, socks5_port: current.socks5_port ?? 1080 } : { enable_socks5: false })} />
      </div>
      <small>{t('在设备的 0.0.0.0 上开启无认证 SOCKS5 代理，其他可达主机可访问。仅在可信网络中启用。')}</small>
      {current.enable_socks5 && <Input label={t('SOCKS5 监听端口')} id={fieldId('socks5-port')} type="number" min={1} max={65535} placeholder="1080" value={current.socks5_port === undefined ? '' : String(current.socks5_port)}
          onChange={event => update({ socks5_port: numberValue(event.target.value) })} />}
      <Input label={t('TUN 设备名')} id={fieldId('dev-name')} value={current.dev_name ?? ''} maxLength={32} placeholder={t('留空使用默认名称')} autoComplete="off" autoCapitalize="none" autoCorrect="off" spellCheck={false}
          onChange={event => update({ dev_name: event.target.value.trim() || undefined })} />
      <Input label={t('Socket mark（仅 Linux）')} id={fieldId('socket-mark')} type="number" min={0} max={4294967295} placeholder={t('留空不设置')} value={current.socket_mark === undefined ? '' : String(current.socket_mark)}
          onChange={event => update({ socket_mark: numberValue(event.target.value) })} />
    </div></details>
    <details className="snapshot"><summary>{t('监听与 IPv6 公网地址')}</summary><div className="stack">
      <Input label={t('监听地址')} id={fieldId('listener-urls')} aria-describedby={fieldId('listener-urls-help')} value={listenersText} placeholder="tcp://0.0.0.0:11010, udp://0.0.0.0:11010" autoComplete="off" autoCapitalize="none" autoCorrect="off" spellCheck={false}
          onChange={event => {
            const value = event.target.value
            setListenersText(value)
            const list = splitList(value)
            update({ listener_urls: list })
          }} />
      <small id={fieldId('listener-urls-help')}>{t('留空表示不监听端口。多个地址用逗号分隔。')}</small>
      <Input label={t('对外映射监听地址')} id={fieldId('mapped-listeners')} aria-describedby={fieldId('mapped-listeners-help')} value={mappedListenersText} placeholder="tcp://203.0.113.10:11010" autoComplete="off" autoCapitalize="none" autoCorrect="off" spellCheck={false}
          onChange={event => {
            const value = event.target.value
            setMappedListenersText(value)
            const list = splitList(value)
            update({ mapped_listeners: list })
          }} />
      <small id={fieldId('mapped-listeners-help')}>{t('用于在 NAT 后声明公网地址，多个地址用逗号分隔。')}</small>
      {toggle('ipv6_public_addr_provider', t('共享公网 IPv6 子网'))}
      {toggle('ipv6_public_addr_auto', t('自动获取公网 IPv6 地址'))}
      <Input label={t('公网 IPv6 前缀')} id={fieldId('ipv6-public-prefix')} value={current.ipv6_public_addr_prefix ?? ''} placeholder="2001:db8::/64" autoComplete="off" autoCorrect="off" spellCheck={false}
          onChange={event => update({ ipv6_public_addr_prefix: event.target.value.trim() || undefined })} />
      <div className="row spread">
        <strong id={fieldId('dhcpv6-toggle')}>{t('IPv6 DHCP')}</strong>
        <Switch aria-labelledby={fieldId('dhcpv6-toggle')} checked={dhcpv6Enabled}
          onCheckedChange={checked => update(checked ? { dhcpv6: true } : { dhcpv6: false, dhcp_ipv6_cidr: undefined })} />
      </div>
      <small id={fieldId('dhcpv6-help')}>{t('自动分配 IPv6 虚拟地址，不与固定 IPv4 地址冲突。')}</small>
      {dhcpv6Enabled && <Input label={t('IPv6 DHCP 地址段')} id={fieldId('dhcp-ipv6-cidr')} aria-describedby={fieldId('dhcpv6-help')} value={current.dhcp_ipv6_cidr ?? ''} placeholder="fd00:1234::/64" autoComplete="off" autoCorrect="off" spellCheck={false}
          onChange={event => update({ dhcp_ipv6_cidr: event.target.value.trim() || undefined })} />}
    </div></details>
    <details className="snapshot"><summary>{t('网络与流量限制')}</summary><div className="stack">
      <Input label={t('MTU')} id={fieldId('mtu')} type="number" min={576} max={65535} placeholder="1380 / 1360" value={current.mtu === undefined ? '' : String(current.mtu)}
          onChange={event => update({ mtu: numberValue(event.target.value) })} />
      <Input label={t('实例入站限速（字节/秒）')} id={fieldId('instance-recv-limit')} type="number" min={0} placeholder={t('留空表示不限制')} value={current.instance_recv_bps_limit ?? ''}
          onChange={event => { const next = numberValue(event.target.value); update({ instance_recv_bps_limit: next === undefined || next === 0 ? null : next }) }} />
    </div></details>
  </>
  const routesAndForwards = <>
    <section className="snapshot stack">
      {heading('route', routes.length)}
      <small>{current.enable_manual_routes ? t('当前使用手动路由，移除最后一条后恢复自动路由。') : t('当前自动选择路由。添加网段会切换到手动模式，通常无需修改。')}</small>
      {routes.map((route, index) => controls('route', index, route, () => update({ routes: replace(routes, index), enable_manual_routes: !!current.enable_manual_routes && routes.length > 1 })))}
    </section>
    <section className="snapshot stack">
      {heading('forward', forwards.length)}
      <small>{t('将客户端本机端口转到目标服务。例如：本机 8081 → NAS 的 80 端口。不能替代路由器或懒猫的端口映射。')}</small>
      {forwards.map((item, index) => controls('forward', index,
        `${String(item.proto).toUpperCase()} · ${item.bind_ip}:${item.bind_port} → ${item.dst_ip}:${item.dst_port}${item.comment ? ` · ${item.comment}` : ''}`,
        () => update({ port_forwards: replace(forwards, index) }), protocols.includes(String(item.proto).toUpperCase())))}
    </section>
  </>
  const access = <>
    <section className="snapshot stack">
      {heading('rule', rules.length, restricted)}
      <Radio.Group<number> value={direction} onValueChange={value => setDirection(value)} appearance="segmented" orientation="horizontal" aria-label={t('访问控制')}>
        {directions.map((label, index) => <Radio.Item key={index + 1} label={label} value={index + 1} />)}
      </Radio.Group>
      <div className="row spread">
        <Button variant="secondary" size="xs" icon={<PlusIcon />} disabled={inboundRestricted} onClick={() => setOneWayOpen(true)}>
          {t('单向访问')}
        </Button>
        <small>{t('允许 A 访问 B，同时拒绝 B 主动访问 A。')}</small>
      </div>
      <small>{restricted ? t('此方向有禁用或重复的规则链，请使用高级 JSON。') : t('数字越大越优先。未匹配的流量：') + (chain ? actions[chain.default_action - 1] ?? t('高级 JSON') : t('允许'))}</small>
      {!restricted && rules.map((rule, index) => {
        const lists = [rule.ports, rule.source_ports, rule.source_ips, rule.destination_ips, rule.source_groups, rule.destination_groups]
        const simple = [1, 2, 3, 4, 5].includes(rule.protocol) && [1, 2].includes(rule.action)
          && lists.every(list => !list || (Array.isArray(list) && list.every(item => typeof item === 'string')))
          && [rule.rate_limit, rule.burst_limit].every(value => value === undefined || typeof value === 'number')
          && (rule.stateful === undefined || typeof rule.stateful === 'boolean')
          && (rule.description === undefined || typeof rule.description === 'string')
        const label = `${rule.enabled ? '' : t('已禁用')} ${rule.name} · ${actions[rule.action - 1] ?? '—'} ${['', 'TCP', 'UDP', 'ICMP', 'ICMPv6', 'ANY'][rule.protocol] ?? '—'} ${Array.isArray(rule.ports) ? rule.ports.join(', ') : ''} · ${t('优先级')} ${rule.priority ?? 0}`
        return controls('rule', index, label, () => writeRules(replace(rules, index)), simple)
      })}
    </section>
    <details className="snapshot"><summary>{t('访问控制 · 分组')} · {declares.length + members.length}</summary><div className="stack">
      <Input label={t('分组成员')} id={fieldId('group-members')} aria-describedby={fieldId('group-members-help')} value={membersText} placeholder="ops, guest" autoComplete="off" autoCorrect="off" spellCheck={false}
          onChange={event => {
            const value = event.target.value
            setMembersText(value)
            const list = splitList(value)
            writeGroup({ ...group, members: list })
          }} />
      <small id={fieldId('group-members-help')}>{t('填写已声明的分组名称；多个名称用逗号分隔。')}</small>
      {declares.map((item, index) => <div className="stack" key={index}>
        <Input label={t('分组名称')} id={fieldId(`group-name-${index}`)} value={item.group_name} placeholder="ops" autoComplete="off" autoCorrect="off" spellCheck={false}
            onChange={event => writeGroup({ ...group, declares: replace(declares, index, { ...item, group_name: event.target.value.trim() }) })} />
        <Input label={t('分组密钥')} id={fieldId(`group-secret-${index}`)} type="password" value={item.group_secret} autoComplete="off"
            onChange={event => writeGroup({ ...group, declares: replace(declares, index, { ...item, group_secret: event.target.value.trim() }) })} />
        <Button variant="secondary-destructive" size="xs" icon={<TrashIcon />} onClick={() => writeGroup({ ...group, declares: replace(declares, index) })}>{t('移除分组')}</Button>
      </div>)}
      <Button variant="secondary" size="xs" icon={<PlusIcon />} onClick={() => writeGroup({ ...group, declares: [...declares, { group_name: '', group_secret: '' }] })}>{t('添加分组')}</Button>
    </div></details>
  </>
  return <>
    {gatewaySettings ? <>
      <Tabs className="policy-tabs" variant="underline" value={groupTab} onValueChange={setGroupTab} aria-label={t('设备覆盖')}
        tabs={[
          { value: 'gateway', label: t('子网与出口') },
          { value: 'connection', label: t('连接设置') },
          { value: 'routes', label: t('路由与转发') },
          { value: 'access', label: t('访问控制') },
        ]} />
      {groupTab === 'gateway' && gatewaySettings}
      {groupTab === 'connection' && <div className="stack">{connection}</div>}
      {groupTab === 'routes' && <div className="stack">{routesAndForwards}</div>}
      {groupTab === 'access' && <div className="stack">{access}</div>}
    </> : <>{connection}{routesAndForwards}{access}</>}
    {hostError && groupTab !== 'connection' && current.enable_magic_dns && <strong role="alert">{t('连接设置')} · {hostError}</strong>}
    <RuleDialog selection={selection} subnet={subnet} routes={routes} forwards={forwards} rules={rules}
      direction={direction} close={() => select(undefined)} update={update} writeRules={writeRules} />
    <OneWayDialog open={oneWayOpen} close={() => setOneWayOpen(false)} devices={devices ?? []} rules={inboundRules}
      writeRules={next => writeRules(next, 1)} />
  </>
}

function OneWayDialog({ open, close, devices, rules, writeRules }: {
  open: boolean
  close: () => void
  devices: { id: string; ip: string; name: string }[]
  rules: Rule[]
  writeRules: (rules: Rule[]) => void
}) {
  const [source, setSource] = useState('')
  const [target, setTarget] = useState('')
  const [protocol, setProtocol] = useState('any')
  const [portText, setPortText] = useState('')
  const [error, warn] = useState('')
  const items = devices.map(device => ({ value: device.ip, label: `${device.name} · ${device.ip}` }))
  function reset() {
    setSource('')
    setTarget('')
    setProtocol('any')
    setPortText('')
    warn('')
  }
  useEffect(() => {
    if (open) reset()
  }, [open])
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!source || !target) return warn(t('请选择发起设备和目标设备。'))
    if (source === target) return warn(t('发起方和目标不能是同一台设备。'))
    const values = portText.split(/[\s,，]+/).map(value => value.trim()).filter(Boolean)
    const portsValid = values.every(value => {
      const [start, end = start] = value.split('-').map(Number)
      return /^\d{1,5}(-\d{1,5})?$/.test(value) && start >= 1 && start <= end && end <= 65535
    })
    if (!portsValid) return warn(t('端口范围为 1–65535，例如 80,443 或 8000-8100。'))
    const sourceName = devices.find(device => device.ip === source)?.name ?? source
    const targetName = devices.find(device => device.ip === target)?.name ?? target
    const names = new Set(rules.map(rule => rule.name))
    const uniqueName = (base: string) => {
      let name = base
      let index = 2
      while (names.has(name)) name = `${base} (${index++})`
      names.add(name)
      return name
    }
    const numericProtocol = protocol === 'tcp' ? 1 : protocol === 'udp' ? 2 : 5
    const priority = Math.max(0, ...rules.map(rule => rule.priority ?? 0))
    const cidr = (ip: string) => ip.includes('/') ? ip : `${ip}/32`
    const allow: Rule = {
      name: uniqueName(`单向访问 · ${sourceName} → ${targetName}`),
      description: t('允许 A 访问 B；已建立连接的回程流量自动放行。'),
      enabled: true,
      priority: priority + 10,
      protocol: numericProtocol,
      ports: numericProtocol !== 5 && values.length ? values : undefined,
      source_ips: [cidr(source)],
      destination_ips: [cidr(target)],
      stateful: true,
      action: 1,
    }
    const block: Rule = {
      name: uniqueName(`单向访问 · 禁止 ${targetName} → ${sourceName}`),
      description: t('阻止 B 主动访问 A；已允许连接的回程不受影响。'),
      enabled: true,
      priority: priority + 20,
      protocol: 5,
      source_ips: [cidr(target)],
      destination_ips: [cidr(source)],
      action: 2,
    }
    writeRules([...rules, allow, block])
    close()
  }
  return <Modal open={open} onOpenChange={next => { if (!next) close() }} title={t('单向访问')} size="base">
    <form className="stack policy-form" onSubmit={submit}>
      <p className="relay-external">{t('选择发起方 A 与目标 B。将生成两条入站规则：允许 A → B，并以更高优先级拒绝 B → A；已建立连接的回程流量会自动放行。')}</p>
      {!devices.length && <strong role="status">{t('当前网络没有可用设备，请先接入并批准设备。')}</strong>}
      <Select label={t('发起方可访问设备 A')} value={source} onValueChange={value => setSource(value ?? '')}
        items={items} placeholder={t('选择设备')} disabled={!devices.length} />
      <Select label={t('目标设备 B')} value={target} onValueChange={value => setTarget(value ?? '')}
        items={items} placeholder={t('选择设备')} disabled={!devices.length} />
      <Select label={t('协议与端口')} value={protocol} onValueChange={value => setProtocol(value ?? 'any')} items={[
        { value: 'any', label: t('任意协议') },
        { value: 'tcp', label: 'TCP' },
        { value: 'udp', label: 'UDP' },
      ]} />
      {protocol !== 'any' && <Input label={t('目标端口（留空表示所有端口）')} value={portText}
        placeholder="80, 443, 8000-8100" autoComplete="off" spellCheck={false}
        onChange={event => setPortText(event.target.value)} />}
      <small>{t('拒绝规则始终针对 B → A 的全部协议与端口，确保反向访问被阻断。')}</small>
      {error && <strong role="alert">{error}</strong>}
      <div className="row spread">
        <Button variant="secondary" type="button" onClick={close}>{t('取消')}</Button>
        <Button variant="primary" type="submit" icon={<SaveIcon />} disabled={!devices.length}>{t('写入草稿')}</Button>
      </div>
    </form>
  </Modal>
}

type RuleDialogProps = {
  selection?: Selection; subnet: string; routes: string[]; forwards: Forward[]; rules: Rule[]; direction: number
  close: () => void; update: (fields: Policy) => void; writeRules: (rules: Rule[]) => void
}

function RuleDialog(props: RuleDialogProps) {
  const selection = props.selection
  const title = selection
    ? `${titles[selection.kind]}${selection.kind === 'rule' ? ` · ${directions[props.direction - 1]}` : ''}`
    : t('策略规则')
  return <Modal open={!!selection} onOpenChange={next => { if (!next) props.close() }} title={title} size="lg">
    {selection && <RuleDialogBody key={`${selection.kind}-${selection.index}`} {...props} selection={selection} />}
  </Modal>
}

function RuleDialogBody({ selection, subnet, routes, forwards, rules, direction, close, update, writeRules }: RuleDialogProps & { selection: Selection }) {
  const { kind, index } = selection
  const uid = useId()
  const fieldId = (name: string) => `${uid}-${name}`
  const forward = kind === 'forward' ? forwards[index] : undefined
  const rule = kind === 'rule' ? rules[index] : undefined
  const [protocol, setProtocol] = useState(rule?.protocol ?? (forward?.proto === 'udp' ? 2 : 1))
  const addressExample = protocol === 4 ? '2001:db8::2, fd00::/64'
    : protocol === 3 ? `${subnet}.2, 192.168.50.0/24` : `${subnet}.2, fd00::/64`
  const [action, setAction] = useState(rule?.action ?? 2)
  const [enabled, setEnabled] = useState(rule?.enabled ?? true)
  const [stateful, setStateful] = useState(rule?.stateful ?? false)
  const [error, warn] = useState('')

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const form = new FormData(event.currentTarget)
    const read = (name: string) => String(form.get(name) ?? '').trim()
    const list = (name: string) => read(name) ? read(name).split(/[,，]/).map(value => value.trim()).filter(Boolean) : []
    const portsValid = (values: string[]) => values.every(value => {
      const [start, end = start] = value.split('-').map(Number)
      return /^\d{1,5}(-\d{1,5})?$/.test(value) && start >= 1 && start <= end && end <= 65535
    })
    if (kind === 'route') {
      const route = read('route')
      if (!address(route, true)) return warn(t('请输入网段起始地址和前缀，例如 192.168.50.0/24。'))
      if (routes.some((item, pos) => pos !== index && item === route)) return warn(t('此路由已存在。'))
      update({ enable_manual_routes: true, routes: replace(routes, index, route) })
    } else if (kind === 'forward') {
      const item = { ...forward, proto: protocols[protocol - 1].toLowerCase(), bind_ip: read('bind_ip'), bind_port: Number(read('bind_port')), dst_ip: read('dst_ip'), dst_port: Number(read('dst_port')), comment: read('comment') || undefined }
      if (!address(item.bind_ip) || !address(item.dst_ip)) return warn(t('监听地址和目标地址请填写 IPv4。'))
      if (forwards.some((other, pos) => pos !== index && item.proto === other.proto && item.bind_port === other.bind_port && (other.bind_ip === item.bind_ip || [other.bind_ip, item.bind_ip].includes('0.0.0.0')))) return warn(t('此协议和监听端口已被占用。'))
      update({ port_forwards: replace(forwards, index, item) })
    } else {
      const name = read('name')
      if (!name || rules.some((other, pos) => pos !== index && other.name === name)) return warn(t('请填写不重复的规则名称。'))
      const ports = list('ports')
      if ([1, 2].includes(protocol) && ports.length === 0) return warn(t('请至少填写一个目标端口。'))
      if (!portsValid(ports)) return warn(t('端口范围为 1–65535，例如 80,443 或 8000-8100。'))
      const sourcePorts = list('source_ports')
      if (!portsValid(sourcePorts)) return warn(t('端口范围为 1–65535，例如 80,443 或 8000-8100。'))
      const sources = list('sources')
      if (!sources.every(value => aclAddress(value, protocol))) return warn(t('来源请填写与协议匹配的 IP 地址或网段，多个地址用逗号分隔。'))
      const destinations = list('destinations')
      if (!destinations.every(value => aclAddress(value, protocol))) return warn(t('目标地址请填写与协议匹配的 IP 地址或网段，多个地址用逗号分隔。'))
      const rate = read('rate_limit')
      const burst = read('burst_limit')
      if ((rate && (!/^\d+$/.test(rate) || Number(rate) > 4294967295)) || (burst && (!/^\d+$/.test(burst) || Number(burst) > 4294967295))) return warn(t('限速请填写非负整数。'))
      writeRules(replace(rules, index, {
        ...rule, name, description: read('description') || undefined, priority: Number(read('priority')), enabled, action, protocol,
        ports: ports.length ? ports : undefined,
        source_ports: sourcePorts.length ? sourcePorts : undefined,
        source_ips: sources.length ? sources.map(aclCidr) : undefined,
        destination_ips: destinations.length ? destinations.map(aclCidr) : undefined,
        source_groups: list('source_groups').length ? list('source_groups') : undefined,
        destination_groups: list('destination_groups').length ? list('destination_groups') : undefined,
        rate_limit: rate ? Number(rate) : undefined,
        burst_limit: burst ? Number(burst) : undefined,
        stateful,
      }))
    }
    close()
  }
  return <form className="stack policy-form" onSubmit={submit}>
      {kind === 'forward' && <Radio.Group<number> value={protocol} onValueChange={setProtocol} appearance="segmented" orientation="horizontal" aria-label={t('协议')}>
        {protocols.map((label, pos) => <Radio.Item key={pos + 1} label={label} value={pos + 1} />)}
      </Radio.Group>}
      {kind === 'rule' && <Radio.Group<number> value={protocol} onValueChange={setProtocol} appearance="segmented" orientation="horizontal" aria-label={t('协议')}>
        {ruleProtocols.map(item => <Radio.Item key={item.value} label={item.label} value={item.value} />)}
      </Radio.Group>}
      {kind === 'route' && <>
        <Input label={t('目标网段')} name="route" required placeholder="192.168.50.0/24" defaultValue={routes[index]} />
        <small>{t('手动路由会替换自动路由。要共享局域网，请在网关设备上设置「宣告局域网」。')}</small>
      </>}
      {kind === 'forward' && <>
        <Input label={t('监听地址')} name="bind_ip" required defaultValue={forward?.bind_ip ?? '127.0.0.1'} />
        <small>{t('127.0.0.1 仅本机可用。0.0.0.0 会监听所有 IPv4 网卡。')}</small>
        <Input label={t('监听端口')} name="bind_port" required type="number" min={1} max={65535} placeholder="8081" defaultValue={forward?.bind_port} />
        <Input label={t('目标地址')} name="dst_ip" required placeholder={`${subnet}.2`} defaultValue={forward?.dst_ip} />
        <Input label={t('目标端口')} name="dst_port" required type="number" min={1} max={65535} placeholder="80" defaultValue={forward?.dst_port} />
        <Input label={t('备注（可选）')} id={fieldId('comment')} name="comment" maxLength={64} placeholder={t('例如：NAS 管理页')} defaultValue={forward?.comment} />
      </>}
      {kind === 'rule' && <>
        <Radio.Group<number> value={action} onValueChange={setAction} appearance="segmented" orientation="horizontal" aria-label={t('动作')}>
          {actions.map((label, pos) => <Radio.Item key={pos + 1} label={label} value={pos + 1} />)}
        </Radio.Group>
        <Input label={t('规则名称')} id={fieldId('rule-name')} name="name" required placeholder={t('例如：禁止 Telnet')} defaultValue={rule?.name} autoComplete="off" spellCheck={false} />
        <Input label={t('规则描述（可选）')} id={fieldId('description')} name="description" placeholder={t('说明用途')} defaultValue={rule?.description} />
        <Input label={t('来源地址（留空表示任意来源）')} id={fieldId('sources')} name="sources" placeholder={addressExample} defaultValue={rule?.source_ips?.join(', ')} autoComplete="off" autoCorrect="off" spellCheck={false} />
        <Input label={t('目标地址（留空表示任意目标）')} id={fieldId('destinations')} name="destinations" placeholder={addressExample} defaultValue={rule?.destination_ips?.join(', ')} autoComplete="off" autoCorrect="off" spellCheck={false} />
        <Input label={t('目标端口')} id={fieldId('ports')} name="ports" required={[1, 2].includes(protocol)} placeholder="23, 8000-8100" defaultValue={rule?.ports?.join(', ')} autoComplete="off" spellCheck={false} />
        <Input label={t('源端口（可选）')} id={fieldId('source-ports')} name="source_ports" placeholder="1024-65535" defaultValue={rule?.source_ports?.join(', ')} autoComplete="off" spellCheck={false} />
        <Input label={t('来源分组（可选）')} id={fieldId('source-groups')} name="source_groups" placeholder="ops, guest" defaultValue={rule?.source_groups?.join(', ')} autoComplete="off" autoCorrect="off" spellCheck={false} />
        <Input label={t('目标分组（可选）')} id={fieldId('destination-groups')} name="destination_groups" placeholder="servers" defaultValue={rule?.destination_groups?.join(', ')} autoComplete="off" autoCorrect="off" spellCheck={false} />
        <Input label={t('优先级')} id={fieldId('priority')} name="priority" type="number" min={0} max={65535} required defaultValue={rule?.priority ?? 100} />
        <Input label={t('速率限制（包/秒，0 表示不限制）')} id={fieldId('rate-limit')} name="rate_limit" type="number" min={0} max={4294967295} defaultValue={rule?.rate_limit ?? 0} />
        <Input label={t('突发限制')} id={fieldId('burst-limit')} name="burst_limit" type="number" min={0} max={4294967295} defaultValue={rule?.burst_limit ?? 0} />
        <div className="row spread"><strong id={fieldId('rule-enabled')}>{t('启用规则')}</strong><Switch aria-labelledby={fieldId('rule-enabled')} checked={enabled} onCheckedChange={setEnabled} /></div>
        <div className="row spread"><strong id={fieldId('rule-stateful')}>{t('有状态连接跟踪')}</strong><Switch aria-labelledby={fieldId('rule-stateful')} checked={stateful} onCheckedChange={setStateful} /></div>
      </>}
      {error && <strong role="alert">{error}</strong>}
      <div className="row spread">
        <Button variant="secondary" type="button" onClick={close}>{t('取消')}</Button>
        <Button variant="primary" type="submit" icon={<SaveIcon />}>{t('写入草稿')}</Button>
      </div>
    </form>
}
