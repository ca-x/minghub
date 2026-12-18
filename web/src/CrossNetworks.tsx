import { Badge } from '@cloudflare/kumo/components/badge'
import { Button } from '@cloudflare/kumo/components/button'
import { Checkbox } from '@cloudflare/kumo/components/checkbox'
import { Input } from '@cloudflare/kumo/components/input'
import { LayerCard } from '@cloudflare/kumo/components/layer-card'
import { Select } from '@cloudflare/kumo/components/select'
import { useEffect, useState } from 'react'
import { Address } from './Address'
import { useConfirmation } from './Confirmation'
import { ArrowLeftRightIcon, CloseIcon, PlusIcon, RefreshIcon } from './icons'
import { t } from './locale'
import type { Snapshot } from './types'

type Mode = 'relay' | 'direct' | 'prefer_direct'
type Side = { network: number; devices: string[] | null }
type Settings = { left: Side; right: Side; mode: Mode }
type Draft = Settings & { relay: string; port: number; enabled: boolean }
type Rule = { id: string; revision: number; settings: Settings; relay: string; port: number; enabled: boolean }
type Device = { id: string; network: number; hostname: string; displayName?: string; ip: string }
type PreviewSide = { name: string; subnet: string; devices: Device[] }
type Preview = { left: PreviewSide; right: PreviewSide; relayAddress: string }
type Data = {
  networks: { id: number; name: string; subnet: string; no_tun: boolean }[]
  devices: Device[]
  relays: { node: string }[]
  rules: Rule[]
}
type Status = { state: 'applied' | 'offline' | 'pending' | 'unassigned'; snapshot?: Snapshot }

const path = 'cross-network-rules'
const modes: Record<Mode, string> = {
  relay: t('仅经指定中继'),
  direct: t('仅 P2P 直连'),
  prefer_direct: t('优先直连，失败时走指定中继'),
}
const states: Record<Status['state'], string> = {
  applied: t('已下发'),
  pending: t('等待下发或启动'),
  offline: t('设备离线'),
  unassigned: t('未分配此规则'),
}
const emptySide = (): Side => ({network: 0, devices: null})
const emptyDraft = (): Draft => ({left: emptySide(), right: emptySide(), mode: 'prefer_direct', relay: '', port: 12020, enabled: true})

function SidePicker({label, side, value, data, change}: {
  label: string; side: 'a' | 'b'; value: Side; data: Data; change: (side: Side) => void
}) {
  const [query, search] = useState('')
  const q = query.trim().toLowerCase()
  const nodes = data.devices.filter(node => node.network === value.network)
  const filtered = nodes.filter(node => `${node.displayName || node.hostname} ${node.ip}`.toLowerCase().includes(q))
  const selected = value.devices ?? []
  return <div className="side-picker" data-side={side} role="group" aria-label={label}>
    <strong className="side-picker-title">{label}</strong>
    <div className="side-picker-body">
      <Select className="w-full" aria-label={label} value={String(value.network)} onValueChange={(id) => {
        search('')
        change({network: Number(id), devices: null})
      }} items={[
        { value: '0', label: t('选择网络') },
        ...data.networks.filter(net => !net.no_tun).map(net => ({
          value: String(net.id), label: `${net.name} · ${net.subnet}.0/24`,
        })),
      ]} />
      {value.network !== 0 && <>
        <Select className="w-full" aria-label={label + ' ' + t('设备范围')} value={value.devices == null ? 'all' : 'selected'}
          onValueChange={scope => change({...value, devices: scope === 'all' ? null : []})}
          items={[{value:'all', label:t('全部鸣台设备')}, {value:'selected', label:t('指定设备')}]} />
        {value.devices == null
          ? <small>{t('后来批准且支持跨网的鸣台设备也会加入。')}</small>
          : <>
            <div className="side-picker-search">
              <Input value={query} onChange={event => search(event.target.value)} placeholder={t('按名称或虚拟 IP 搜索')}
                aria-label={label + ' ' + t('按名称或虚拟 IP 搜索')} />
            </div>
            {filtered.length > 0
              ? <div className="side-picker-list">
                  {filtered.map(node => <Checkbox key={node.id} checked={selected.includes(node.id)}
                    label={<>{node.displayName || node.hostname} · <Address>{node.ip}</Address></>}
                    onCheckedChange={checked => change({...value, devices: checked
                      ? [...selected, node.id]
                      : selected.filter(id => id !== node.id)})} />)}
                </div>
              : <small>{t('没有可选鸣台设备')}</small>}
          </>}
      </>}
    </div>
  </div>
}

export function CrossNetworks({request}: {request: (path: string, body?: object) => Promise<any>}) {
  const ask = useConfirmation()
  const [data, setData] = useState<Data>()
  const [draft, setDraft] = useState<Draft>()
  const [editing, setEditing] = useState<Rule>()
  const [preview, setPreview] = useState<Preview>()
  const [detail, setDetail] = useState<Rule>()
  const [node, setNode] = useState('')
  const [status, setStatus] = useState<Status>()
  const [error, setError] = useState('')
  const [pending, setPending] = useState(false)

  async function load() { setData(await request(path)) }

  useEffect(() => {
    void load().catch((cause) => setError(cause instanceof Error ? cause.message : t('操作失败')))
  }, [])

  async function run(task: () => Promise<void>) {
    setPending(true)
    setError('')
    try { await task() }
    catch (cause) { setError(cause instanceof Error ? cause.message : t('操作失败')) }
    finally { setPending(false) }
  }

  function edit(rule?: Rule) {
    setEditing(rule)
    setPreview(undefined)
    setDraft(rule ? { ...rule.settings, relay: rule.relay, port: rule.port, enabled: rule.enabled } : emptyDraft())
  }

  function patch(fields: Partial<Draft>) {
    if (draft) setDraft({...draft, ...fields})
    setPreview(undefined)
  }

  const networkName = (id: number) => data?.networks.find(net => net.id === id)?.name ?? String(id)
  const nodeName = (id: string) => data?.devices.find(device => device.id === id)?.hostname ?? id
  const choices = detail && data ? data.devices.filter(device => [
    detail.settings.left, detail.settings.right,
  ].some(side => side.network === device.network && (side.devices == null || side.devices.includes(device.id))) || device.id === detail.relay) : []

  return <div className="tool-page cross-network-page">
    <div className="page-heading-row">
      <div className="page-heading">
        <h2>{t('跨网互通')}</h2>
        <p>{t('跨网规则只下发给支持此功能且已批准的鸣台设备。')}</p>
      </div>
      <div className="row wrap">
        <Button variant="secondary" icon={<RefreshIcon />} disabled={pending} onClick={() => void run(load)}>{t('刷新')}</Button>
        <Button variant="primary" icon={<PlusIcon />} disabled={pending || !data} onClick={() => edit()}>{t('新建互通规则')}</Button>
      </div>
    </div>
    {error && <div className="notice" role="alert"><strong>{error}</strong></div>}
    {!data && !error && <p>{t('加载中')}</p>}
    {draft && data && <LayerCard className="p-5 cross-rule-builder">
      <form className="stack rule-form" aria-label={editing ? t('编辑互通规则') : t('新建互通规则')} onSubmit={(event) => {
        event.preventDefault()
        if (pending) return
        const body = {...draft, id: editing?.id, revision: editing?.revision}
        void run(async () => {
          if (!preview) { setPreview(await request(path + '/preview', body)); return }
          await request(path, body)
          setDraft(undefined)
          setPreview(undefined)
          setDetail(undefined)
          await load()
        })
      }}>
        <div className="rule-form-head">
          <div className="stack">
            <h3>{editing ? t('编辑互通规则') : t('新建互通规则')}</h3>
            <small>{t('先预览互通范围，确认后再保存并下发。')}</small>
          </div>
        </div>
        <div className="rule-pair">
          <SidePicker label={t('网络 A')} side="a" value={draft.left} data={data} change={left => patch({left})} />
          <div className="rule-pair-link" aria-hidden="true"><span><ArrowLeftRightIcon /></span></div>
          <SidePicker label={t('网络 B')} side="b" value={draft.right} data={data} change={right => patch({right})} />
        </div>
        <section className="rule-config">
          <div className="rule-config-head">
            <strong>{t('连接设置')}</strong>
            <small>{t('在所选中继主机放行此 TCP 端口。仅直连模式仍使用中继发现对端。')}</small>
          </div>
          <div className="rule-options">
            <Select className="w-full" label={t('连接方式')} value={draft.mode} onValueChange={mode => patch({mode: mode as Mode})}
              items={Object.entries(modes).map(([value,label]) => ({value,label}))} />
            <Select className="w-full" label={t('指定鸣台中继')} value={draft.relay} onValueChange={relay => patch({relay: relay ?? ''})}
              items={[{value:'', label:t('选择中继节点')}, ...data.relays.map(({node}) => ({value: node, label: nodeName(node)}))]} />
            <Input label={t('跨网 TCP 端口')} type="number" value={String(draft.port || '')} min={1024} max={65535}
              required onChange={event => patch({port:Number(event.target.value)})} />
          </div>
          {!data.relays.length && <small className="rule-hint">{t('请先在中继监控中配置一台已升级鸣台的自建中继。')}</small>}
        </section>
        {preview && <section className="preview-panel stack" aria-label={t('生效预览')}>
          <div className="section-head">
            <strong>{t('生效预览')}</strong>
            <Address>{preview.relayAddress}</Address>
          </div>
          <div className="preview-sides">
            {([preview.left, preview.right]).map(side => <div className="preview-side stack" key={side.subnet}>
              <strong>{side.name}</strong>
              <small><Address>{side.subnet + '.0/24'}</Address> · {side.devices.length}</small>
              {side.devices.map(device => <small key={device.id}>{device.displayName || device.hostname} · <Address>{device.ip}</Address></small>)}
            </div>)}
          </div>
        </section>}
        <div className="row end wrap rule-actions">
          <Button variant="secondary" type="button" disabled={pending} onClick={() => setDraft(undefined)}>{t('取消')}</Button>
          <Button type="submit" variant="primary" loading={pending}
            disabled={!draft.left.network || !draft.right.network || !draft.relay}>{t(preview ? '保存规则' : '预览互通范围')}</Button>
        </div>
      </form>
    </LayerCard>}
    {data && <section className="rule-list stack" aria-label={t('跨网互通规则')}>
      <div className="section-head">
        <h3>{t('互通规则')}</h3>
        <Badge variant="outline">{data.rules.length}</Badge>
      </div>
      {data.rules.length === 0 && <LayerCard className="p-5"><div className="empty-state">
        <ArrowLeftRightIcon />
        <strong>{t('暂无跨网互通规则')}</strong>
        <Button variant="primary" icon={<PlusIcon />} disabled={pending} onClick={() => edit()}>{t('新建互通规则')}</Button>
      </div></LayerCard>}
      {data.rules.map(rule => {
        const title = networkName(rule.settings.left.network) + ' ↔ ' + networkName(rule.settings.right.network)
        const active = detail?.id === rule.id
        return <LayerCard key={rule.id} className="p-5 rule-card">
          <div className="rule-card-head">
            <div className="stack">
              <div className="row wrap">
                <h3>{title}</h3>
                <Badge variant={rule.enabled ? 'success' : 'secondary'}>{t(rule.enabled ? '已启用' : '已停用')}</Badge>
              </div>
              <small>{modes[rule.settings.mode]} · {nodeName(rule.relay)} · TCP {rule.port}</small>
            </div>
            <div className="row wrap">
              <Button variant={active ? 'secondary' : 'ghost'} size="sm" disabled={pending}
                onClick={() => {setDetail(rule); setNode(''); setStatus(undefined)}}>{t('查看路径')}</Button>
              <Button variant="ghost" size="sm" disabled={pending} onClick={() => edit(rule)}>{t('编辑')}</Button>
              <Button variant="ghost" size="sm" disabled={pending} onClick={() => void run(async () => {
                const enabled = !rule.enabled
                if (!enabled && !await ask(t('停用'), t('跨网连接会在配置下发后停止。'), title)) return
                await request(`${path}/${rule.id}/enable`, {revision:rule.revision, enabled})
                setDetail(undefined)
                await load()
              })}>{t(rule.enabled ? '停用' : '启用')}</Button>
              <Button variant="secondary-destructive" size="sm" disabled={pending} onClick={() => void run(async () => {
                if (!await ask(t('删除'), t('删除此跨网规则并撤回已下发的跨网配置？'), title)) return
                await request(`${path}/${rule.id}/delete`, {revision:rule.revision})
                setDraft(undefined)
                setDetail(undefined)
                await load()
              })}>{t('删除')}</Button>
            </div>
          </div>
        </LayerCard>
      })}
    </section>}
    {detail && <LayerCard className="p-5 diagnostics-card">
      <section className="stack">
        <div className="section-head">
          <h3>{t('实际路径')} · {networkName(detail.settings.left.network)} ↔ {networkName(detail.settings.right.network)}</h3>
          <Button variant="ghost" shape="square" size="sm" icon={<CloseIcon />} aria-label={t('关闭')} title={t('关闭')} onClick={() => setDetail(undefined)} />
        </div>
        <div className="row wrap">
          <Select aria-label={t('选择设备')} value={node} onValueChange={(value) => {setNode(value ?? '');setStatus(undefined)}}
            items={[{value:'',label:t('选择设备')}, ...choices.map(device => ({value: device.id, label: device.displayName || device.hostname}))]} />
          <Button variant="secondary" disabled={pending || !node} onClick={() => void run(async () => {
            setStatus(await request(`${path}/${detail.id}/devices/${node}`))
          })}>{t('连接诊断')}</Button>
        </div>
        {status && <div className="row wrap"><Badge variant={status.state === 'applied' ? 'success' : status.state === 'offline' ? 'secondary' : 'warning'}>{states[status.state]}</Badge></div>}
        {status?.snapshot && <div className="diagnostic-list">
          {!status.snapshot.routes.some(route => route.subnets.length) && <small>{t('尚无可用跨网路径')}</small>}
          {status.snapshot.routes.filter(route => route.subnets.length && route.peer !== status.snapshot?.peer).map(route => {
            const direct = route.peer === route.via
            const hop = status.snapshot?.routes.find(candidate => candidate.peer === route.via)
            const delay = status.snapshot?.links.find(link => link.peer === route.via && link.primary)?.latency
            return <div className="diagnostic-row" key={route.peer}>
              <strong>{route.host || `Peer ${route.peer}`} · <Address>{route.subnets.join(' · ')}</Address></strong>
              <small>{direct ? t('直连') : detail.settings.mode === 'direct'
                ? t('尚未建立直连，已阻止经中继转发')
                : t('经中继') + ' ' + (hop?.host || nodeName(detail.relay))}
                {delay != null && ` · ${t('首跳延迟')} ${(delay / 1000).toFixed(1)} ms`}</small>
            </div>
          })}
        </div>}
      </section>
    </LayerCard>}
  </div>
}
