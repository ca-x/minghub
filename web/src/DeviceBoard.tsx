import { useEffect, useId, useState } from 'react'
import { Button } from '@cloudflare/kumo/components/button'
import { Input } from '@cloudflare/kumo/components/input'
import { LayerCard } from '@cloudflare/kumo/components/layer-card'
import { Select } from '@cloudflare/kumo/components/select'
import { Tooltip, TooltipProvider } from '@cloudflare/kumo/components/tooltip'
import { ActivityIcon, MenuIcon, MonitorIcon, ServerIcon, ArrowLeftRightIcon } from './icons'
import { Address } from './Address'
import { t } from './locale'
import { date, online, relativeTime } from './utils'
import type { Device, DeviceView, HostLoad, Overview } from './types'

export const initialFilters = { query: '', network: '', os: '', status: '', sort: 'cpu', selected: '' }
type Filters = typeof initialFilters
type Sample = [number, HostLoad]
const missing = t('暂无数据')
export const percent = (value?: number | null) => value == null ? missing : `${value.toFixed(1)}%`
export const currentSample = (data: Overview, node: Device) => online(data, node) && node.metrics && data.now - node.metrics.time < 45 ? node.metrics : undefined
const title = (node: Device) => node.displayName || node.hostname || node.id
const resources = [
  ['cpu', 'CPU', MonitorIcon], ['memory', t('内存占用'), ActivityIcon], ['disk', t('系统盘'), ServerIcon],
] as const
const bytes = (value?: number | null) => {
  if (value == null) return missing
  const index = Math.min(5, Math.floor(Math.log2(Math.max(1, value)) / 10))
  return `${(value / 1024 ** index).toFixed(index ? 1 : 0)} ${['B','KiB','MiB','GiB','TiB','PiB'][index]}`
}
const rate = (value?: number | null) => value == null ? missing : `${bytes(value)}/s`

export function ViewSwitch({board, switchTo}: {board: boolean; switchTo: (board: boolean) => void}) {
  return <div className="board-switch"><TooltipProvider>
    {([[false, t('设备列表'), MenuIcon], [true, t('终端看板'), ActivityIcon]] as const).map(([mode, label, Icon]) =>
      <Tooltip key={label} content={label} delay={150} render={<Button shape="square" variant={board === mode ? 'secondary' : 'ghost'}
        aria-label={label} aria-pressed={board === mode} onClick={() => switchTo(mode)} icon={<Icon />} />} />)}
  </TooltipProvider></div>
}

function Trend({samples, field, now}: {samples: Sample[]; field: keyof HostLoad; now: number}) {
  const id = useId()
  const traffic = field === 'down' || field === 'up'
  const peak = traffic ? Math.max(1, ...samples.map(([,values]) => values[field] ?? 0)) : 100
  const segments: {stamp: number; x: number; y: number; value: number}[][] = []
  for (const [stamp, values] of samples) {
    const value = values[field]
    if (value == null || stamp < now - 3600) continue
    const previous = segments.at(-1)?.at(-1)
    if (!previous || stamp - previous.stamp > 45) segments.push([])
    segments.at(-1)!.push({stamp, x: 360 - (now - stamp) / 10, y: 76 - value / peak * 72, value})
  }
  if (!segments.length) return <div className="board-empty">{missing}</div>
  return <svg className="board-chart" viewBox="0 0 364 80" preserveAspectRatio="none" role="img" aria-label={`${field} · ${t('最近一小时')}`}>
    <defs><linearGradient id={id} x1="0" x2="0" y1="0" y2="1"><stop stopColor="currentColor" stopOpacity=".32"/><stop offset="1" stopColor="currentColor" stopOpacity=".02"/></linearGradient></defs>
    {segments.map(points => {
      const line = points.map(point => `${point.x},${point.y}`).join(' ')
      const end = points[points.length - 1]
      return <g key={points[0].stamp}>
        <polygon fill={`url(#${id})`} points={`${points[0].x},80 ${line} ${end.x},80`}/>
        <polyline points={line} stroke="currentColor" strokeWidth="2" vectorEffect="non-scaling-stroke" fill="none"/>
        <circle key={end.stamp} cx={end.x} cy={end.y} r="3" fill="currentColor"/>
        {points.map(point => <rect key={point.stamp} x={point.x - 1} width="2" height="80" fill="transparent"><title>{date(point.stamp)} · {traffic ? rate(point.value) : percent(point.value)}</title></rect>)}
      </g>
    })}
  </svg>
}

type Props = {
  data: Overview; filters: Filters; update: (next: Filters) => void
  request: (path: string, body?: object, signal?: AbortSignal) => Promise<unknown>
  open: (node: Device, view: DeviceView) => void
}

export function DeviceBoard({data, filters, update, request, open}: Props) {
  const [history, store] = useState<{id: string; samples: Sample[]}>()
  const networks = new Map(data.networks.map(network => [String(network.id), network.name]))
  const load = (node: Device) => currentSample(data, node)?.load
  const hot = (node: Device) => resources.some(([key]) => (load(node)?.[key] ?? -1) >= 85)
  const key = filters.sort as keyof HostLoad
  const rows = data.devices.filter(node => (!filters.network || String(node.network) === filters.network) && (!filters.os || node.os === filters.os)
    && (!filters.status || (filters.status === 'hot' ? hot(node) : online(data,node) === (filters.status === 'online')))
    && [title(node),node.hostname,node.ip,node.note].join(' ').toLowerCase().includes(filters.query.trim().toLowerCase()))
    .sort((left,right) => (load(right)?.[key] ?? -1) - (load(left)?.[key] ?? -1) || title(left).localeCompare(title(right)))
  const selected = rows.find(node => node.id === filters.selected) ?? rows[0]
  const id = selected?.id
  const stamp = selected?.metrics?.time
  const live = selected && load(selected)
  const samples = history?.id === id && selected?.metrics?.load ? history.samples : []
  useEffect(() => {
    if (!id || !stamp || !selected.metrics?.load) { store(undefined); return }
    const controller = new AbortController()
    request(`metrics/${id}`, {}, controller.signal).then(result => {
      if (!controller.signal.aborted && Array.isArray(result)) store({id, samples: result})
    }).catch(() => { if (!controller.signal.aborted) store(undefined) })
    return () => controller.abort()
  }, [id, stamp])
  const count = rows.filter(node => online(data,node)).length
  const pick = (field: keyof Filters, label: string, items: [string,string][]) => <Select label={label} value={filters[field] || 'all'}
    onValueChange={value => update({...filters, [field]:value === 'all' ? '' : value})} items={items.map(([value,label]) => ({value,label}))} />
  return <div className="device-board stack">
    <div className="row spread"><h2>{t('终端看板')}</h2><div className="row wrap"><span>{t('在线')} <b>{count}</b></span><span>{t('离线')} <b>{rows.length-count}</b></span><span title={t('CPU、内存或系统盘占用达到 85%')}>{t('高负载')} <b>{rows.filter(hot).length}</b></span></div></div>
    <div className="board-filters">
      <Input type="search" aria-label={t('搜索设备')} placeholder={t('搜索设备')} value={filters.query} onChange={event => update({...filters,query:event.target.value})}/>
      {pick('network',t('虚拟网络'),[['all',t('全部网络')], ...networks])}
      {pick('os',t('操作系统'),[['all',t('全部系统')], ...Array.from(new Set(data.devices.map(node => node.os).filter(Boolean)), os => [os,os] as [string,string])])}
      {pick('status',t('设备状态'),[['all',t('全部状态')],['online',t('在线')],['offline',t('离线')],['hot',t('高负载')]])}
      {pick('sort',t('设备排序'),resources.map(([value,label]) => [value,`${label} ↓`]))}
    </div>
    {selected ? <>
      <div className="row spread"><div><h3>{title(selected)}</h3><small>{t('最近一小时')} · {t('最后采样')} {stamp ? date(stamp) : missing}</small></div>
        <div className="row wrap"><Button variant="secondary" onClick={() => open(selected,'info')}>{t('设备详情')}</Button>
          <Button variant="secondary" disabled={!online(data,selected) || selected.status !== 'approved'} onClick={() => open(selected,'diagnostics')}>{t('连接诊断')}</Button>
          <Button variant="secondary" disabled={selected.status !== 'approved'} onClick={() => open(selected,'policy')}>{t('设备配置')}</Button></div>
      </div>
      <div className="board-deck" key={id}>
        {resources.map(([field,label,Icon]) => <article key={field} data-resource={field}>
          <h3><span><Icon/></span>{label}</h3>
          <strong key={live?.[field]}>{percent(live?.[field])}</strong>
          <div className="board-meter"><i style={{transform:`translateX(${(live?.[field] ?? 0)-100}%)`}} /></div>
          <Trend samples={samples} field={field} now={data.now}/>
        </article>)}
        <article data-resource="traffic"><h3><span><ArrowLeftRightIcon/></span>{t('整机流量')}</h3>
          <div className="board-traffic">{(['down','up'] as const).map(field => <div key={field}><b>{field === 'down' ? '↓' : '↑'} {rate(live?.[field])}</b><Trend samples={samples} field={field} now={data.now}/></div>)}</div>
          <small>{t('整机流量')} ↓ {bytes(live?.rx)} ↑ {bytes(live?.tx)} · {t('虚拟网络流量')} ↓ {bytes(live?.overlayRx)} ↑ {bytes(live?.overlayTx)}</small>
        </article>
      </div>
      {!stamp && <small>{t('在鸣台桌面端的隐私设置中开启实时负载上报。')}</small>}
      <LayerCard className="board-table"><table aria-label={t('终端看板')}><thead><tr>
        <th>{t('设备列表')}</th><th>{t('虚拟网络')}</th><th>{t('操作系统')}</th><th>{t('在线时长')}</th><th>CPU</th><th>{t('内存占用')}</th><th>{t('系统盘')}</th><th>{t('整机流量')}</th><th>{t('最后采样')}</th>
      </tr></thead><tbody>{rows.map(node => {
        const current = load(node)
        const connected = online(data,node)
        const latency = data.peers[node.network]?.latencies?.[node.ip]
        return <tr key={node.id} data-current={node.id === id}>
          <th scope="row"><button aria-pressed={node.id === id} onClick={() => update({...filters,selected:node.id})}>{title(node)}</button><small>{connected ? t('在线') : t('离线')} {connected && latency != null && `${(latency / 1000).toFixed(1)} ms`}</small></th>
          <td>{networks.get(String(node.network))}<small><Address>{node.ip.startsWith('pending:') ? '—' : node.ip}</Address></small></td>
          <td>{node.os}<small>{node.version}</small></td>
          <td>{connected && node.connectedSince ? `${Math.floor((data.now-node.connectedSince)/3600)}h ${Math.floor((data.now-node.connectedSince)/60)%60}m` : '—'}<small>{t('最后心跳')} {node.seen ? relativeTime(node.seen,data.now) : '—'}</small></td>
          {resources.map(([field]) => <td key={field} data-hot={(current?.[field] ?? 0) >= 85}>{percent(current?.[field])}</td>)}
          <td>↓ {rate(current?.down)}<small>↑ {rate(current?.up)}</small></td><td>{node.metrics ? date(node.metrics.time) : missing}</td>
        </tr>
      })}</tbody></table></LayerCard>
    </> : <p>{missing}</p>}
  </div>
}
