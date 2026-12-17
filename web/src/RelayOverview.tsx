import { useMemo, useState } from 'react'
import { Button, Card } from 'animal-island-ui'
import { t } from './locale'
import type { Overview } from './main'
import type { Endpoint, Protocol } from './RelayEndpoints'
import { results } from './NetworkActions'

type RelayTarget = {
  key: string
  network: number
  node: string
  name: string
  protocol: Protocol
  family: 'ipv4' | 'ipv6'
  port: string
  builtin: boolean
  enabled: boolean
  online: boolean
}
type Props = {
  data: Overview
  request: (path: string, body: object) => Promise<any>
  locate: (target: RelayTarget) => void
}
type Run = { done: number; total: number; errors: { key: string; label: string; reason: string }[]; active: string }
type Check = { status?: string; error?: string; checkedAt?: number }

function endpoints(network: Overview['networks'][number], site?: NonNullable<Overview['sites']>[number]): Endpoint[] {
  if (site) {
      if (site.endpoints) return site.endpoints
    return (['tcp', 'udp'] as const).filter(p => site[p]).map(p => ({
      protocol: p, listen: site[p], public: site[p === 'tcp' ? 'public_tcp' : 'public_udp'], enabled: true, clients: [],
    }))
  }
  const port = new URL(network.peer).port
  const host = network.peer ? new URL(network.peer).hostname : ''
  const families = network.ip_mode === 'ipv6' ? ['ipv6'] : network.ip_mode === 'dual_stack' ? ['ipv4', 'ipv6'] : ['ipv4']
  const base: Endpoint[] = families.flatMap(family => (['tcp', 'udp'] as const).map(protocol => ({
    protocol,
    listen: `${protocol}://${family === 'ipv6' ? '[::]' : '0.0.0.0'}:${port}`,
    public: `${protocol}://${host}:${port}`,
    enabled: true,
    clients: [],
  })))
  return [...base, ...(network.transports ?? [])]
}
function portOf(endpoint: string) {
  try { return new URL(endpoint).port || '' } catch { return '' }
}
function familyOf(endpoint: string): 'ipv4' | 'ipv6' {
  try { return new URL(endpoint).hostname.includes(':') ? 'ipv6' : 'ipv4' } catch { return 'ipv4' }
}

export function RelayOverview({ data, request, locate }: Props) {
  const targets = useMemo(() => {
    const rows: RelayTarget[] = []
    for (const network of data.networks) {
      if (network.embedded) {
        for (const ep of endpoints(network).filter(item => item.enabled)) rows.push({
        key: `builtin:${network.id}:${ep.protocol}:${familyOf(ep.listen)}`, network: network.id, node: 'builtin',
          name: `${network.name} · ${t('内置中继')}`, protocol: ep.protocol,
        family: familyOf(ep.listen), port: portOf(ep.public), builtin: true, enabled: true,
          online: (data.peers[network.id]?.listeners ?? []).some(url => url.startsWith(`${ep.protocol}://`) && familyOf(url) === familyOf(ep.listen)),
        })
      }
      for (const site of (data.sites ?? []).filter(row => row.network === network.id && row.enabled)) {
        const device = data.devices.find(row => row.id === site.node)
        for (const ep of endpoints(network, site).filter(item => item.enabled)) rows.push({
          key: `site:${network.id}:${site.node}:${ep.protocol}:${familyOf(ep.listen)}`, network: network.id, node: site.node,
          name: device?.displayName || device?.hostname || site.node.slice(0, 8), protocol: ep.protocol,
          family: familyOf(ep.listen), port: portOf(ep.public), builtin: false, enabled: true,
          online: !!device && data.now - device.seen < 20 && device.running && !device.failed,
        })
      }
    }
    return rows
  }, [data])
  const [run, setRun] = useState<Run>()
  const [retry, setRetry] = useState<RelayTarget[]>([])
  const [latest, setLatest] = useState<Record<string, Check>>({})
  const reports = (target: RelayTarget) => latest[target.key] ?? data.checks?.[target.network]?.[target.node]?.[`${target.protocol}/${target.family}`] ?? data.checks?.[target.network]?.[target.node]?.[target.protocol]
  const byNode = new Map<string, { node: string; name: string; builtin: boolean; online: boolean; rows: RelayTarget[] }>()
  for (const target of targets) {
    const key = target.builtin ? `builtin:${target.network}` : `site:${target.node}`
    const item = byNode.get(key) ?? { node: target.node, name: target.name, builtin: target.builtin, online: target.online, rows: [] }
    item.rows.push(target)
    item.online ||= target.online
    byNode.set(key, item)
  }
  const summary = [...byNode.values()].map(node => {
    const results = node.rows.map(reports)
    const checked = results.filter(Boolean)
    const okay = checked.filter(result => result?.status === 'ok' && !result.error).length
    const failed = checked.filter(result => result && (result.status !== 'ok' || result.error)).length
    const state = !node.online ? 'offline'
      : checked.length === 0 ? 'unchecked'
      : failed > 0 ? 'partial'
      : checked.length === node.rows.length && okay === checked.length ? 'normal'
      : 'unchecked'
    return { ...node, state, checkedAt: Math.max(0, ...checked.map(result => result?.checkedAt ?? 0)) }
  })
  const counts = Object.fromEntries(['normal', 'partial', 'offline', 'unchecked'].map(state => [state, summary.filter(row => row.state === state).length])) as Record<string, number>

  async function runChecks(list: RelayTarget[]) {
    if (run && run.done < run.total) return
    const jobs = list.filter(target => target.enabled)
    const result: Run = { done: 0, total: jobs.length, errors: [], active: '' }
    setRetry(jobs)
    setRun({ ...result, active: t('正在准备检查') })
    let cursor = 0
    const worker = async () => {
      while (cursor < jobs.length) {
        const target = jobs[cursor++]
        result.active = `${target.name} · ${target.protocol.toUpperCase()} ${target.family.toUpperCase()}:${target.port}`
        setRun({ ...result, errors: [...result.errors] })
        try {
          const checked: Check = target.builtin
            ? await request(`check/${target.network}/${target.protocol}/${target.family}`, {})
            : await request(`sites/check/${target.network}/${target.node}/${target.protocol}/${target.family}`, {})
          setLatest(old => ({ ...old, [target.key]: checked }))
          if (checked.status !== 'ok' || checked.error) {
            const reason = checked.error || results[checked.status as keyof typeof results] || checked.status || t('检查失败')
            throw Error(reason)
          }
        } catch (error) {
          const reason = error instanceof Error ? error.message : t('检查失败')
          result.errors.push({ key: target.key, label: `${target.name} · ${target.protocol.toUpperCase()} ${target.family.toUpperCase()}:${target.port}`, reason })
        } finally {
          result.done++
          setRun({ ...result, errors: [...result.errors] })
        }
      }
    }
    await Promise.all([worker(), worker()])
    result.active = ''
    setRun({ ...result })
    setRetry(result.errors.map(error => jobs.find(target => target.key === error.key)).filter((target): target is RelayTarget => !!target))
  }
  const abnormalities = targets.filter(target => {
    const report = reports(target)
    return !report || report.status !== 'ok' || !!report.error
  })
  return <Card className="relay-overview">
    <h3>{t('中继状态总览')}</h3>
    <div className="relay-overview-counts">
      {(['normal', 'partial', 'offline', 'unchecked'] as const).map(state => <Button key={state} type="text" htmlType="button"
        className="relay-overview-count" data-state={state} onClick={() => {
          const target = summary.find(item => item.state === state)?.rows[0]
          if (target) locate(target)
        }}>
        <strong>{counts[state] ?? 0}</strong><span>{t(state === 'normal' ? '正常' : state === 'partial' ? '部分异常' : state === 'offline' ? '离线' : '未检测')}</span>
      </Button>)}
    </div>
    <p>{t('内置中继')} {summary.filter(item => item.builtin).length} · {t('自建中继')} {summary.filter(item => !item.builtin).length} · {t('合计')} {summary.length}
      {' · '}{t('最近检测')} {Math.max(0, ...summary.map(item => item.checkedAt)) ? new Date(Math.max(...summary.map(item => item.checkedAt)) * 1000).toLocaleString() : t('未检测')}</p>
    <div className="row">
      <Button disabled={!targets.length || !!run && run.done < run.total || data.user.role !== 'admin'} onClick={() => void runChecks(targets)}>
        {run && run.done < run.total ? `${t('检查进度')} ${run.done}/${run.total}` : t('一键全自检')}
      </Button>
      {run && run.done === run.total && run.errors.length > 0 && <Button type="text" onClick={() => void runChecks(retry)}>{t('重试失败项')} · {run.errors.length}</Button>}
      {run?.active && <span aria-live="polite">{run.active}</span>}
    </div>
    {run?.errors.length ? <ul className="relay-overview-errors" aria-live="polite">
      {run.errors.map((error, i) => <li key={error.key}><Button type="text" htmlType="button" onClick={() => {
        const target = targets.find(item => item.key === error.key)
        if (target) locate(target)
      }}>{error.label}</Button> · {error.reason}</li>)}
    </ul> : null}
    {abnormalities.length > 0 && <div className="relay-overview-abnormal">
      {abnormalities.slice(0, 8).map(target => <Button key={target.key} type="text" htmlType="button" onClick={() => locate(target)}>
        {target.name} · {target.protocol.toUpperCase()} {target.family.toUpperCase()}:{target.port}
      </Button>)}
    </div>}
  </Card>
}
