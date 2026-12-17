import { Button, Card, Checkbox, Input, Select, Tag } from 'animal-island-ui'
import { useEffect, useState } from 'react'
import { Address } from './Address'
import { useConfirmation } from './Confirmation'
import { t } from './locale'
import type { Snapshot } from './main'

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

function SidePicker({label, value, data, change}: {
  label: string; value: Side; data: Data; change: (side: Side) => void
}) {
  const [query, search] = useState('')
  const q = query.trim().toLowerCase()
  const nodes = data.devices.filter(node => node.network === value.network)
  const filtered = nodes.filter(node => `${node.displayName || node.hostname} ${node.ip}`.toLowerCase().includes(q))
  const selected = value.devices ?? []
  return <fieldset className="stack">
    <legend>{label}</legend>
    <Select aria-label={label} value={String(value.network)} onChange={(id) => {
      search('')
      change({network: Number(id), devices: null})
    }} options={[
      { key: '0', label: t('选择网络') },
      ...data.networks.filter(net => !net.no_tun).map(net => ({
        key: String(net.id), label: `${net.name} · ${net.subnet}.0/24`,
      })),
    ]} />
    {value.network !== 0 && <>
      <Select aria-label={label + ' ' + t('设备范围')} value={value.devices == null ? 'all' : 'selected'}
        onChange={scope => change({...value, devices: scope === 'all' ? null : []})}
        options={[{key:'all', label:t('全部鸣台设备')}, {key:'selected', label:t('指定设备')}]} />
      {value.devices == null
        ? <small>{t('后来批准且支持跨网的鸣台设备也会加入。')}</small>
        : <>
          <Input value={query} onChange={event => search(event.target.value)} placeholder={t('按名称或虚拟 IP 搜索')}
            aria-label={label + ' ' + t('按名称或虚拟 IP 搜索')} />
          {filtered.length > 0
            ? <Checkbox direction="vertical" options={filtered.map(node => ({
                value: node.id, label: <>{node.displayName || node.hostname} · <Address>{node.ip}</Address></>,
              }))} value={selected} onChange={values => {
                const shown = new Set(filtered.map(node => node.id))
                change({...value, devices: [...selected.filter(id => !shown.has(id)), ...values.map(String)]})
              }} />
            : <small>{t('没有可选鸣台设备')}</small>}
        </>}
    </>}
  </fieldset>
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

  return <Card>
    <div className="stack">
      <div className="row spread">
        <h2>{t('跨网互通')}</h2>
        <div className="row">
          <Button disabled={pending} onClick={() => void run(load)}>{t('刷新')}</Button>
          <Button type="primary" disabled={pending || !data} onClick={() => edit()}>{t('新建互通规则')}</Button>
        </div>
      </div>
      <p>{t('跨网规则只下发给支持此功能且已批准的鸣台设备。')}</p>
      {error && <small role="alert">{error}</small>}
      {!data && !error && <p>{t('加载中')}</p>}
      {draft && data && <form className="stack" onSubmit={(event) => {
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
        <h3>{editing ? t('编辑互通规则') : t('新建互通规则')}</h3>
        <div className="relay-fields">
          <SidePicker label={t('网络 A')} value={draft.left} data={data} change={left => patch({left})} />
          <SidePicker label={t('网络 B')} value={draft.right} data={data} change={right => patch({right})} />
        </div>
        <label>{t('连接方式')}
          <Select value={draft.mode} onChange={mode => patch({mode: mode as Mode})}
            options={Object.entries(modes).map(([key,label]) => ({key,label}))} />
        </label>
        <label>{t('指定鸣台中继')}
          <Select value={draft.relay} onChange={relay => patch({relay})}
            options={[{key:'', label:t('选择中继节点')}, ...data.relays.map(({node}) => ({key: node, label: nodeName(node)}))]} />
        </label>
        {!data.relays.length && <small>{t('请先在中继监控中配置一台已升级鸣台的自建中继。')}</small>}
        <label>{t('跨网 TCP 端口')}
          <Input type="number" value={String(draft.port || '')} min={1024} max={65535}
            required onChange={event => patch({port:Number(event.target.value)})} />
        </label>
        <small>{t('在所选中继主机放行此 TCP 端口。仅直连模式仍使用中继发现对端。')}</small>
        {preview && <section className="stack" aria-label={t('生效预览')}>
          <strong>{t('生效预览')} · <Address>{preview.relayAddress}</Address></strong>
          {([preview.left, preview.right]).map(side => <div className="stack" key={side.subnet}>
            <strong>{side.name} · <Address>{side.subnet + '.0/24'}</Address> · {side.devices.length}</strong>
            {side.devices.map(device => <small key={device.id}>{device.displayName || device.hostname} · <Address>{device.ip}</Address></small>)}
          </div>)}
        </section>}
        <div className="row">
          <Button htmlType="submit" type="primary" loading={pending}
            disabled={!draft.left.network || !draft.right.network || !draft.relay}>{t(preview ? '保存规则' : '预览互通范围')}</Button>
          <Button htmlType="button" disabled={pending} onClick={() => setDraft(undefined)}>{t('取消')}</Button>
        </div>
      </form>}
      {data && data.rules.length === 0 && <p>{t('暂无跨网互通规则')}</p>}
      {data?.rules.map(rule => {
        const title = networkName(rule.settings.left.network) + ' ↔ ' + networkName(rule.settings.right.network)
        return <article className="stack relay-site" key={rule.id}>
          <div className="row">
            <h3>{title}</h3>
            <Tag>{t(rule.enabled ? '已启用' : '已停用')}</Tag>
          </div>
          <small>{modes[rule.settings.mode]} · {nodeName(rule.relay)} · TCP {rule.port}</small>
          <div className="row">
            <Button disabled={pending} onClick={() => {setDetail(rule); setNode(''); setStatus(undefined)}}>{t('查看路径')}</Button>
            <Button disabled={pending} onClick={() => edit(rule)}>{t('编辑')}</Button>
            <Button disabled={pending} onClick={() => void run(async () => {
              const enabled = !rule.enabled
              if (!enabled && !await ask(t('停用'), t('跨网连接会在配置下发后停止。'), title)) return
              await request(`${path}/${rule.id}/enable`, {revision:rule.revision, enabled})
              setDetail(undefined)
              await load()
            })}>{t(rule.enabled ? '停用' : '启用')}</Button>
            <Button danger disabled={pending} onClick={() => void run(async () => {
              if (!await ask(t('删除'), t('删除此跨网规则并撤回已下发的跨网配置？'), title)) return
              await request(`${path}/${rule.id}/delete`, {revision:rule.revision})
              setDraft(undefined)
              setDetail(undefined)
              await load()
            })}>{t('删除')}</Button>
          </div>
        </article>
      })}
      {detail && <section className="stack">
        <h3>{t('实际路径')} · {networkName(detail.settings.left.network)} ↔ {networkName(detail.settings.right.network)}</h3>
        <div className="row">
          <Select aria-label={t('选择设备')} value={node} onChange={(value) => {setNode(value);setStatus(undefined)}}
            options={[{key:'',label:t('选择设备')}, ...choices.map(device => ({key: device.id, label: device.displayName || device.hostname}))]} />
          <Button disabled={pending || !node} onClick={() => void run(async () => {
            setStatus(await request(`${path}/${detail.id}/devices/${node}`))
          })}>{t('连接诊断')}</Button>
          <Button onClick={() => setDetail(undefined)}>{t('关闭')}</Button>
        </div>
        {status && <strong>{states[status.state]}</strong>}
        {status?.snapshot && <div className="stack">
          {!status.snapshot.routes.some(route => route.subnets.length) && <small>{t('尚无可用跨网路径')}</small>}
          {status.snapshot.routes.filter(route => route.subnets.length && route.peer !== status.snapshot?.peer).map(route => {
            const direct = route.peer === route.via
            const hop = status.snapshot?.routes.find(candidate => candidate.peer === route.via)
            const delay = status.snapshot?.links.find(link => link.peer === route.via && link.primary)?.latency
            return <div key={route.peer}>
              {route.host || `Peer ${route.peer}`} · <Address>{route.subnets.join(' · ')}</Address>
              {' · '}{direct ? t('直连') : detail.settings.mode === 'direct'
                ? t('尚未建立直连，已阻止经中继转发')
                : t('经中继') + ' ' + (hop?.host || nodeName(detail.relay))}
              {delay != null && ` · ${t('首跳延迟')} ${(delay / 1000).toFixed(1)} ms`}
            </div>
          })}
        </div>}
      </section>}
    </div>
  </Card>
}
