import { useConfirmation } from './Confirmation'
import { useState, type FormEvent } from 'react'
import { Badge } from '@cloudflare/kumo/components/badge'
import { Button } from '@cloudflare/kumo/components/button'
import { Input } from '@cloudflare/kumo/components/input'
import { LayerCard } from '@cloudflare/kumo/components/layer-card'
import { Select } from '@cloudflare/kumo/components/select'
import { Switch } from '@cloudflare/kumo/components/switch'
import { ArrowRightIcon, CopyIcon, EditIcon, KeyIcon, MonitorIcon, PlusIcon, SaveIcon, ServerIcon, TerminalIcon, TrashIcon } from './icons'
import { t } from './locale'
import type { Overview } from './types'
import { download } from './NetworkTools'
import { Modal } from './ui'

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

function FlowLink({ live }: { live: boolean }) {
  return <div className="tunnel-flow" data-live={live ? 'true' : 'false'} aria-hidden="true">
    <span className="tunnel-flow-tracks">
      <span className="tunnel-flow-track"><i /><i /></span>
      <span className="tunnel-flow-track"><i /><i /></span>
    </span>
    <ArrowRightIcon />
  </div>
}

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
  return <div className="tool-page tunnels-page">
    <div className="page-heading-row">
      <div className="page-heading">
        <h2>{t('服务穿透')}</h2>
        <p>{t('仅在来源设备本机访问。变更在下次心跳同步，离线时不会立即生效。')}</p>
      </div>
      <Button variant="primary" icon={<PlusIcon />} disabled={!networks.length || busy}
        onClick={() => { report(''); edit('new') }}>{t('添加服务')}</Button>
    </div>
    {!networks.length && <div className="notice">{t('请先在同一网络批准两台设备。')}</div>}
    {!!networks.length && !data.tunnels.length && <LayerCard className="p-5"><div className="empty-state">
      <div className="tunnel-empty-flow"><MonitorIcon /><FlowLink live /><ServerIcon /></div>
      <strong>{t('先选择来源设备，再选择要访问的服务。')}</strong>
      <Button variant="primary" icon={<PlusIcon />} disabled={busy} onClick={() => { report(''); edit('new') }}>{t('添加服务')}</Button>
    </div></LayerCard>}
    {!editing && error && <div className="notice" role="alert"><strong>{error}</strong></div>}
    <div className="tunnel-list">
      {data.tunnels.map(row => {
        const source = approved.find(node => node.id === row.source)
        const target = approved.find(node => node.id === row.destination)
        const details = connection(row)
        const status = !row.enabled ? t('已停用') : !source || !target || [source, target].some(node => data.now - node.seen >= 20)
          ? t('等待设备上线') : source.failed || target.failed ? t('客户端异常') : t('已启用')
        const kind = row.ssh_user ? 'SSH' : row.application ?? row.proto.toUpperCase()
        const active = row.enabled && status === t('已启用')
        return <LayerCard key={row.id} className="p-5 tunnel-card">
          <article className="stack">
            <div className="tunnel-card-head">
              <div className="row wrap">
                <h3>{row.name}</h3>
                <Badge variant="info">{kind}</Badge>
                <Badge variant={!row.enabled ? 'secondary' : status === t('已启用') ? 'success' : 'warning'}>{status}</Badge>
              </div>
              <div className="row">
                <Switch aria-label={row.name} checked={row.enabled} disabled={busy || (!row.enabled && (!source || !target))}
                  onCheckedChange={enabled => submit({ ...row, action: 'service_tunnel', enabled })} />
                <Button variant="ghost" shape="square" icon={<EditIcon />} aria-label={`${t('编辑')} ${row.name}`} disabled={busy || !source || !target}
                  onClick={() => { report(''); edit(row) }} />
                <Button variant="ghost" shape="square" icon={<TrashIcon />} aria-label={`${t('移除')} ${row.name}`} disabled={busy}
                  onClick={async () => await ask(t('移除'), t('移除此服务穿透？'), row.name) && submit({ action: 'delete_tunnel', id: row.id, revision: row.revision })} />
              </div>
            </div>
            <div className="tunnel-path" data-live={active ? 'true' : 'false'}>
              <div className="tunnel-node" data-side="source"><MonitorIcon /><span><small>{t('来源设备')} · {data.networks.find(net => net.id === row.network)?.name}</small>
                <strong>{source?.hostname || source?.ip || '—'}:{row.local_port}</strong></span></div>
              <FlowLink live />
              <div className="tunnel-node" data-side="destination"><ServerIcon /><span><small>{t('目标设备')} · {target?.ip}</small>
                <strong>{target?.hostname || target?.ip || '—'}:{row.service_port}</strong></span></div>
            </div>
            {source && target && row.enabled && details && (
              <details className="tunnel-details">
                <summary>{t('连接信息')}</summary>
                <div className="tunnel-details-body stack">
                  <pre className="tunnel-command"><code>{details}</code></pre>
                  <div className="row wrap">
                    <Button variant="secondary" size="sm" icon={<CopyIcon />} onClick={() => copy(details)}>{t('复制连接信息')}</Button>
                    {row.application && <small>{t('请在来源设备上使用')} · {source.hostname || source.ip}</small>}
                    {row.application === 'RDP' && <Button variant="secondary" size="sm" icon={<MonitorIcon />} onClick={() => download(`minghub-${row.id}.rdp`, `full address:s:${details}\r\nprompt for credentials:i:1\r\nauthentication level:i:2\r\nredirectclipboard:i:0\r\nredirectdrives:i:0\r\n`)}>{t('下载远程桌面文件')}</Button>}
                    {(row.application === 'HTTP' || row.application === 'HTTPS') && <Button variant="secondary" size="sm" icon={<ServerIcon />} onClick={() => window.open(details, '_blank', 'noopener,noreferrer')}>{t('打开网页')}</Button>}
                    {row.ssh_user && data.sshCa && <Button variant="secondary" size="sm" icon={<KeyIcon />} onClick={() => issue(row)}>{t('下载短期证书')}</Button>}
                    {row.ssh_user && data.terminal && data.networks.some(net => net.id === row.network && net.embedded) &&
                      <Button variant="primary" size="sm" icon={<TerminalIcon />} disabled={data.terminal.some(item => item.account === data.user.name && item.tunnel === row.id && item.status !== 'closed')}
                        onClick={() => open(row)}>{t('申请网页终端')}</Button>}
                  </div>
                  {row.ssh_user && <small>{t('仅使用公钥登录。首次连接前，请向管理员核对目标主机指纹。')}</small>}
                  {row.ssh_user && data.sshCa && <small>{t('证书最多有效 5 分钟。在来源设备的下载目录执行命令时，在 ssh 后加上 -o CertificateFile=./minghub-cert.pub。')}</small>}
                </div>
              </details>
            )}
          </article>
        </LayerCard>
      })}
    </div>
    <Modal open={!!editing} onOpenChange={next => { if (!next && !busy) { report(''); edit(undefined) } }}
      title={editing === 'new' ? t('添加服务') : editing ? `${t('编辑')} · ${editing.name}` : ''}
      size="xl" dismissDisabled={busy}>
      {editing && <TunnelForm initial={editing === 'new' ? undefined : editing} networks={networks} devices={approved}
        submit={submit} busy={busy} error={error} close={() => { report(''); edit(undefined) }} />}
    </Modal>
  </div>
}

function TunnelForm({ initial, networks, devices, submit, busy, error, close }: Pick<Overview, 'networks' | 'devices'> & {
  initial?: Tunnel; submit: Props['save']; busy: boolean; error: string; close: () => void
}) {
  const [network, setNetwork] = useState(initial?.network ?? networks[0]?.id)
  const [source, setSource] = useState(initial?.source ?? '')
  const [destination, setDestination] = useState(initial?.destination ?? '')
  const [preset, setPreset] = useState<Preset>(initial?.application ?? (initial?.ssh_user ? 'SSH' : initial?.proto === 'udp' ? 'UDP' : 'TCP'))
  const [ports, setPorts] = useState<[string, string]>(initial
    ? [String(initial.local_port), String(initial.service_port)]
    : [String(presets[preset][0]), String(presets[preset][1])])
  const nodes = devices.filter(node => node.network === network)
  const options = nodes.map(node => ({ value: node.id, label: `${node.hostname} · ${node.ip}` }))
  const valid = nodes.some(node => node.id === source) && nodes.some(node => node.id === destination) && source !== destination
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!valid || busy) return
    const fields = new FormData(event.currentTarget)
    void submit({ ...initial, action: 'service_tunnel', name: fields.get('name'), network, source, destination,
      application: ['HTTP', 'HTTPS', 'RDP'].includes(preset) ? preset : null,
      enabled: initial?.enabled ?? true, proto: preset === 'UDP' ? 'udp' : 'tcp', ssh_user: fields.get('ssh_user'),
      local_port: Number(ports[0]), service_port: Number(ports[1]) })
  }
  return <form className="stack tunnel-form" onSubmit={save}>
      <div className="tunnel-form-meta">
        <Input label={t('服务名称')} required name="name" maxLength={64} defaultValue={initial?.name} />
        <Select label={t('虚拟网络')} disabled={!!initial} value={String(network)}
          placeholder={t('选择网络')} items={networks.map(net => ({ value: String(net.id), label: net.name }))}
          onValueChange={key => { setNetwork(Number(key ?? 0)); setSource(''); setDestination('') }} />
        <Select label={t('服务模板')} value={preset}
          items={Object.keys(presets).map(key => ({ value: key, label: key }))} onValueChange={key => {
            const next = (key ?? 'TCP') as Preset
            setPreset(next)
            setPorts([String(presets[next][0]), String(presets[next][1])])
          }} />
      </div>
      <div className="tunnel-form-route">
        <section className="tunnel-side" data-side="source" data-ready={valid ? 'true' : 'false'}>
          <header className="tunnel-side-head">
            <span className="tunnel-side-icon"><MonitorIcon /></span>
            <span><strong>{t('来源设备')}</strong><small>{t('本机监听')}</small></span>
          </header>
          <Select label={t('设备')} value={source} placeholder={t('选择设备')} items={options}
            onValueChange={key => { const next = key ?? ''; setSource(next); if (next === destination) setDestination('') }} />
          <Input label={t('监听端口')} required type="number" min={1024} max={65535} name="local_port" value={ports[0]}
            onChange={event => setPorts([event.currentTarget.value, ports[1]])} />
        </section>
        <div className="tunnel-form-flow" data-ready={valid ? 'true' : 'false'} aria-hidden="true">
          <FlowLink live />
          <small>{preset}</small>
        </div>
        <section className="tunnel-side" data-side="destination" data-ready={valid ? 'true' : 'false'}>
          <header className="tunnel-side-head">
            <span className="tunnel-side-icon"><ServerIcon /></span>
            <span><strong>{t('目标设备')}</strong><small>{t('目标服务')}</small></span>
          </header>
          <Select label={t('设备')} value={destination} placeholder={t('选择设备')}
            items={options.filter(item => item.value !== source)} onValueChange={key => setDestination(key ?? '')} />
          <Input label={t('目标端口')} required type="number" min={1} max={65535} name="service_port" value={ports[1]}
            onChange={event => setPorts([ports[0], event.currentTarget.value])} />
          {preset === 'SSH' && <Input label={t('目标系统账号')} required name="ssh_user" pattern={loginPattern} defaultValue={initial?.ssh_user ?? ''} />}
        </section>
      </div>
      {error && <p role="alert">{error}</p>}
      <div className="row end"><Button variant="secondary" type="button" onClick={close} disabled={busy}>{t('取消')}</Button>
        <Button variant="primary" type="submit" disabled={!valid} loading={busy} icon={<SaveIcon />}>{t('保存服务')}</Button></div>
    </form>
}
