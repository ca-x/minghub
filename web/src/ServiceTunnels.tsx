import { useConfirmation } from './Confirmation'
import { useEffect, useState, type FormEvent } from 'react'
import { Button, Card, CodeBlock, Drawer, Input, Select, Switch, Tag, Title } from 'animal-island-ui'
import { ArrowRightIcon, CopyIcon, EditIcon, KeyIcon, MonitorIcon, PlusIcon, SaveIcon, ServerIcon, TerminalIcon, TrashIcon } from 'naive-icons'
import { t } from './locale'
import type { Overview } from './main'
import { download } from './NetworkTools'

export type Tunnel = {
  application: 'HTTP' | 'HTTPS' | 'RDP' | null
  id: number; revision: number; name: string; network: number
  source: string; destination: string; proto: 'tcp' | 'udp'
  local_port: number; service_port: number; enabled: boolean; ssh_user: string | null
}
type Props = { data: Overview; copy: (value: string) => void; save: (body: object) => Promise<void>; issue: (row: Tunnel) => void; open: (row: Tunnel) => void }
const presets = { SSH: [2222, 22], HTTP: [8080, 80], HTTPS: [8443, 443], RDP: [13389, 3389], TCP: [8080, 8080], UDP: [5354, 53] }
type Preset = keyof typeof presets
const loginPattern = '[a-zA-Z0-9_.][a-zA-Z0-9_.\\-]{0,47}'

function connection(row: Tunnel) {
  if (!row.ssh_user) {
    const address = `127.0.0.1:${row.local_port}`
    return row.application === 'HTTP' || row.application === 'HTTPS' ? `${row.application.toLowerCase()}://${address}` : address
  }
  if (!new RegExp(`^${loginPattern}$`).test(row.ssh_user) || !/^[a-f0-9-]{36}$/.test(row.destination)
    || !Number.isInteger(row.local_port) || row.local_port < 1024 || row.local_port > 65535) return ''
  return `ssh -F none -a -x -o PreferredAuthentications=publickey -o HostKeyAlias=minghub-${row.destination} -p ${row.local_port} -l ${row.ssh_user} 127.0.0.1`
}

export function ServiceTunnels({ data, copy, save, issue, open }: Props) {
  const ask = useConfirmation()
  const [editing, edit] = useState<Tunnel | 'new'>()
  const [error, report] = useState('')
  const [busy, setBusy] = useState(false)
  const approved = data.devices.filter(node => node.status === 'approved')
  const networks = data.networks.filter(net => approved.filter(node => node.network === net.id).length >= 2)
  async function submit(body: object) {
    setBusy(true)
    report('')
    try { await save(body); edit(undefined) }
    catch (problem) { report((problem as Error).message) }
    finally { setBusy(false) }
  }
  return <Card><section className="stack">
    <div className="row spread">
      <Title size="small">{t('服务穿透')}</Title>
      <Button type="primary" icon={<PlusIcon />} disabled={!networks.length || busy}
        onClick={() => { report(''); edit('new') }}>{t('添加服务')}</Button>
    </div>
    <p>{t('仅在来源设备本机访问。变更在下次心跳同步，离线时不会立即生效。')}</p>
    {!networks.length && <p>{t('请先在同一网络批准两台设备。')}</p>}
    {!!networks.length && !data.tunnels.length && <Card pattern="app-green"><div className="row"><MonitorIcon /><ArrowRightIcon /><ServerIcon />{t('先选择来源设备，再选择要访问的服务。')}</div></Card>}
    {!editing && error && <p role="alert">{error}</p>}
    {data.tunnels.map(row => {
      const source = approved.find(node => node.id === row.source)
      const target = approved.find(node => node.id === row.destination)
      const details = connection(row)
      const status = !row.enabled ? t('已停用') : !source || !target || [source, target].some(node => data.now - node.seen >= 20)
        ? t('等待设备上线') : source.failed || target.failed ? t('客户端异常') : t('已启用')
      return <article key={row.id} className="policy-entry stack">
        <div className="row spread">
          <div className="row"><strong>{row.name}</strong><Tag color="app-teal">{row.ssh_user ? 'SSH' : row.application ?? row.proto.toUpperCase()}</Tag>
            <Tag variant="soft" color={!row.enabled ? 'default' : status === t('已启用') ? 'app-green' : 'app-orange'}>{status}</Tag></div>
          <div className="row">
            <Switch aria-label={row.name} checked={row.enabled} disabled={busy || (!row.enabled && (!source || !target))}
              onChange={enabled => submit({ ...row, action: 'service_tunnel', enabled })} />
            <Button icon={<EditIcon />} aria-label={`${t('编辑')} ${row.name}`} disabled={busy || !source || !target}
              onClick={() => { report(''); edit(row) }} />
            <Button icon={<TrashIcon />} aria-label={`${t('移除')} ${row.name}`} disabled={busy}
              onClick={async () => await ask(t('移除'), t('移除此服务穿透？'), row.name) && submit({ action: 'delete_tunnel', id: row.id, revision: row.revision })} />
          </div>
        </div>
        <div className="tunnel-path">
          <div><MonitorIcon /><span><small>{t('来源设备')} · {data.networks.find(net => net.id === row.network)?.name}</small>
            <strong>{source?.hostname || source?.ip || '—'}:{row.local_port}</strong></span></div>
          <ArrowRightIcon />
          <div><ServerIcon /><span><small>{t('目标设备')} · {target?.ip}</small>
            <strong>{target?.hostname || target?.ip || '—'}:{row.service_port}</strong></span></div>
        </div>
        {source && target && row.enabled && details && <>
          <CodeBlock className="tunnel-command" code={details} copyable={false} />
          <div className="row"><Button size="small" icon={<CopyIcon />} onClick={() => copy(details)}>{t('复制连接信息')}</Button>
            {row.application && <small>{t('请在来源设备上使用')} · {source.hostname || source.ip}</small>}
            {row.application === 'RDP' && <Button icon={<MonitorIcon />} onClick={() => download(`minghub-${row.id}.rdp`, `full address:s:${details}\r\nprompt for credentials:i:1\r\nauthentication level:i:2\r\nredirectclipboard:i:0\r\nredirectdrives:i:0\r\n`)}>{t('下载远程桌面文件')}</Button>}
            {(row.application === 'HTTP' || row.application === 'HTTPS') && <Button icon={<ServerIcon />} onClick={() => window.open(details, '_blank', 'noopener,noreferrer')}>{t('打开网页')}</Button>}
            {row.ssh_user && data.sshCa && <Button size="small" icon={<KeyIcon />} onClick={() => issue(row)}>{t('下载短期证书')}</Button>}
            {row.ssh_user && data.terminal && data.networks.some(net => net.id === row.network && net.embedded) &&
              <Button size="small" type="primary" icon={<TerminalIcon />} disabled={data.terminal.some(item => item.account === data.user.name && item.tunnel === row.id && item.status !== 'closed')}
                onClick={() => open(row)}>{t('申请网页终端')}</Button>}
            {row.ssh_user && <small>{t('仅使用公钥登录。首次连接前，请向管理员核对目标主机指纹。')}</small>}</div>
          {row.ssh_user && data.sshCa && <small>{t('证书最多有效 5 分钟。在来源设备的下载目录执行命令时，在 ssh 后加上 -o CertificateFile=./minghub-cert.pub。')}</small>}
        </>}
      </article>
    })}
    {editing && <TunnelForm initial={editing === 'new' ? undefined : editing} networks={networks} devices={approved}
      submit={submit} busy={busy} error={error} close={() => { report(''); edit(undefined) }} />}
  </section></Card>
}

function TunnelForm({ initial, networks, devices, submit, busy, error, close }: Pick<Overview, 'networks' | 'devices'> & {
  initial?: Tunnel; submit: Props['save']; busy: boolean; error: string; close: () => void
}) {
  const [network, setNetwork] = useState(initial?.network ?? networks[0]?.id)
  useEffect(() => {
    document.querySelector('.tunnel-form')?.closest('[role="dialog"]')?.querySelector('button[aria-label="关闭"]')?.setAttribute('aria-label', t('关闭'))
  }, [])
  const [source, setSource] = useState(initial?.source ?? '')
  const [destination, setDestination] = useState(initial?.destination ?? '')
  const [preset, setPreset] = useState<Preset>(initial?.application ?? (initial?.ssh_user ? 'SSH' : initial?.proto === 'udp' ? 'UDP' : 'TCP'))
  const [ports, setPorts] = useState(initial ? [initial.local_port, initial.service_port] : presets[preset])
  const nodes = devices.filter(node => node.network === network)
  const options = nodes.map(node => ({ key: node.id, label: `${node.hostname} · ${node.ip}` }))
  const picker = { showSearch: true, placeholder: t('选择设备'), notFoundContent: t('没有匹配的设备') }
  const valid = nodes.some(node => node.id === source) && nodes.some(node => node.id === destination) && source !== destination
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!valid || busy) return
    const fields = new FormData(event.currentTarget)
    void submit({ ...initial, action: 'service_tunnel', name: fields.get('name'), network, source, destination,
      application: ['HTTP', 'HTTPS', 'RDP'].includes(preset) ? preset : null,
      enabled: initial?.enabled ?? true, proto: preset === 'UDP' ? 'udp' : 'tcp', ssh_user: fields.get('ssh_user'),
      local_port: Number(fields.get('local_port')), service_port: Number(fields.get('service_port')) })
  }
  return <Drawer open width="min(480px, 100vw)" title={initial ? `${t('编辑')} · ${initial.name}` : t('添加服务')}
    onClose={() => { if (!busy) close() }} maskClosable={!busy}>
    <form className="stack tunnel-form" onSubmit={save}>
      <label>{t('服务名称')}<Input required name="name" maxLength={64} defaultValue={initial?.name} /></label>
      <div><strong>{t('虚拟网络')}</strong><Select disabled={!!initial} value={String(network)} aria-label={t('虚拟网络')}
        placeholder={t('选择网络')} options={networks.map(net => ({ key: String(net.id), label: net.name }))}
        onChange={key => { setNetwork(Number(key)); setSource(''); setDestination('') }} /></div>
      <div><strong>{t('来源设备')}</strong><Select {...picker} value={source} aria-label={t('来源设备')} options={options}
        onChange={key => { setSource(key); if (key === destination) setDestination('') }} /></div>
      <div><strong>{t('目标设备')}</strong><Select {...picker} value={destination} aria-label={t('目标设备')}
        options={options.filter(item => item.key !== source)} onChange={setDestination} /></div>
      <div><strong>{t('服务模板')}</strong><Select aria-label={t('服务模板')} value={preset}
        options={Object.keys(presets).map(key => ({ key, label: key }))} onChange={key => {
        const next = key as Preset
        setPreset(next); setPorts(presets[next])
      }} /></div>
      <div className="tunnel-ports" key={preset}>
        <label>{t('监听端口')}<Input required type="number" min={1024} max={65535} name="local_port" defaultValue={ports[0]} /></label>
        <label>{t('目标端口')}<Input required type="number" min={1} max={65535} name="service_port" defaultValue={ports[1]} /></label>
      </div>
      {preset === 'SSH' && <label>{t('目标系统账号')}<Input required name="ssh_user" pattern={loginPattern} defaultValue={initial?.ssh_user ?? ''} /></label>}
      {error && <p role="alert">{error}</p>}
      <div className="row spread"><Button htmlType="button" onClick={close} disabled={busy}>{t('取消')}</Button>
        <Button type="primary" htmlType="submit" disabled={!valid} loading={busy} icon={<SaveIcon />}>{t('保存服务')}</Button></div>
    </form>
  </Drawer>
}
