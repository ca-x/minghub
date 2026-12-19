import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { Button } from '@cloudflare/kumo/components/button'
import { Badge } from '@cloudflare/kumo/components/badge'
import { LayerCard } from '@cloudflare/kumo/components/layer-card'
import { date } from './utils'
import { t } from './locale'
import type { Overview } from './types'
import type { Endpoint, Protocol } from './RelayEndpoints'
import { publicEndpoint } from './RelayEndpoints'
import { results } from './NetworkActions'
import { ArrowRightIcon, ChevronDownIcon, RouteIcon } from './icons'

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
type TornNote = { id: number; target: RelayTarget; status: 'normal' | 'error'; reason: string; tone: number }
type FlipNote = { id: number; target: RelayTarget; status: 'normal' | 'error' | 'unchecked'; reason: string; index: number; total: number; tone: number }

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
  return [...base, ...(network.transports ?? [])].map(endpoint => publicEndpoint(network, endpoint))
}
function portOf(endpoint: string) {
  try { return new URL(endpoint).port || '' } catch { return '' }
}
function familyOf(endpoint: string): 'ipv4' | 'ipv6' {
  try { return new URL(endpoint).hostname.includes(':') ? 'ipv6' : 'ipv4' } catch { return 'ipv4' }
}

function reasonOf(report?: Check) {
  if (!report || (report.status === 'ok' && !report.error)) return ''
  return report.error || results[report.status as keyof typeof results] || report.status || ''
}

function statusOf(report?: Check): 'normal' | 'error' | 'unchecked' {
  if (!report) return 'unchecked'
  return report.status === 'ok' && !report.error ? 'normal' : 'error'
}

function shortReason(report?: Check) {
  if (!report) return t('未检测')
  if (report.status === 'ok' && !report.error) return t('正常')
  if (report.error) return report.error
  const codes: Record<string, string> = {
    timeout: t('超时'),
    refused: t('拒绝连接'),
    unreachable: t('无法连接'),
    handshake: t('握手失败'),
    dns: t('解析失败'),
    missing_family: t('无记录'),
    unsupported: t('不支持'),
    unconfigured: t('未配置'),
    restricted: t('无地址'),
  }
  return codes[report.status ?? ''] ?? results[report.status as keyof typeof results] ?? report.status ?? t('异常')
}

function NoteSheet({ target, status, reason, children }: {
  target: RelayTarget
  status: 'normal' | 'error' | 'unchecked'
  reason?: string
  children?: ReactNode
}) {
  const family = target.family === 'ipv4' ? 'IPv4' : 'IPv6'
  const label = status === 'error' ? t('异常') : status === 'normal' ? t('正常') : t('未检测')
  return <>
    <span className="relay-note-tape" aria-hidden="true" />
    <span className="relay-note-top">
      <span className="relay-note-tags">
        <Badge variant={target.protocol === 'tcp' ? 'info' : 'purple'}>{target.protocol.toUpperCase()}</Badge>
        <Badge variant="outline">{family}</Badge>
      </span>
      <Badge variant={status === 'error' ? 'error' : status === 'normal' ? 'success' : 'warning'}>{label}</Badge>
    </span>
    <strong className="relay-note-title">{target.name}</strong>
    <span className="relay-note-endpoint">{`${target.protocol.toUpperCase()} ${target.family.toUpperCase()}:${target.port}`}</span>
    {reason ? <span className="relay-note-reason">{reason}</span> : null}
    {children}
  </>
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
  const [noteKey, setNoteKey] = useState<string>()
  const [expanded, setExpanded] = useState<Record<string, boolean>>({})
  const [flipping, setFlipping] = useState<FlipNote>()
  const [torn, setTorn] = useState<TornNote[]>([])
  const flipSequence = useRef(0)
  const flipTimer = useRef<number | undefined>(undefined)
  const tearSequence = useRef(0)
  const tearTimers = useRef<number[]>([])
  useEffect(() => () => {
    clearTimeout(flipTimer.current)
    tearTimers.current.forEach(clearTimeout)
  }, [])
  const reports = (target: RelayTarget) => latest[target.key] ?? data.checks?.[target.network]?.[target.node]?.[`${target.protocol}/${target.family}`] ?? data.checks?.[target.network]?.[target.node]?.[target.protocol]
  const byNode = new Map<string, { key: string; node: string; name: string; builtin: boolean; online: boolean; rows: RelayTarget[] }>()
  for (const target of targets) {
    const key = target.builtin ? `builtin:${target.network}` : `site:${target.node}`
    const item = byNode.get(key) ?? { key, node: target.node, name: target.name, builtin: target.builtin, online: target.online, rows: [] }
    item.rows.push(target)
    item.online ||= target.online
    byNode.set(key, item)
  }
  const familyOrder: Record<string, number> = { ipv4: 0, ipv6: 1 }
  const protocolOrder: Record<string, number> = { tcp: 0, udp: 1, quic: 2, wg: 3, ws: 4, wss: 5, faketcp: 6 }
  const summary = [...byNode.values()].map(node => {
    const pairs = node.rows.map(target => ({ target, report: reports(target) }))
    const checked = pairs.filter(pair => pair.report)
    const okay = checked.filter(pair => pair.report?.status === 'ok' && !pair.report.error).length
    const failed = checked.filter(pair => pair.report && (pair.report.status !== 'ok' || pair.report.error)).length
    const state = !node.online ? 'offline'
      : checked.length === 0 ? 'unchecked'
      : failed > 0 ? 'partial'
      : checked.length === node.rows.length && okay === checked.length ? 'normal'
      : 'unchecked'
    const families = [...new Set(node.rows.map(target => target.family))].sort((a, b) => familyOrder[a] - familyOrder[b])
    const protocols = [...new Set(node.rows.map(target => target.protocol))].sort((a, b) => protocolOrder[a] - protocolOrder[b])
    const issues = pairs.filter(pair => !pair.report || pair.report.status !== 'ok' || pair.report.error)
    return {
      ...node, state, pairs, issues, families, protocols, okay,
      checkedAt: Math.max(0, ...checked.map(pair => pair.report?.checkedAt ?? 0)),
    }
  })
  const counts = Object.fromEntries(['normal', 'partial', 'offline', 'unchecked'].map(state => [state, summary.filter(row => row.state === state).length])) as Record<string, number>
  const abnormalities = targets.filter(target => {
    const report = reports(target)
    return !report || report.status !== 'ok' || !!report.error
  })
  const abnormalKeys = useRef<Set<string>>(new Set())
  abnormalKeys.current = new Set(abnormalities.map(target => target.key))
  const front = abnormalities.find(target => target.key === noteKey) ?? abnormalities[0]
  const frontIndex = front ? abnormalities.indexOf(front) : 0
  const frontKey = useRef('')
  frontKey.current = front?.key ?? ''

  function flipNote() {
    if (flipping || abnormalities.length < 2 || !front) return
    const index = abnormalities.indexOf(front)
    const next = abnormalities[(index + 1) % abnormalities.length]
    const report = reports(front)
    if (!window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      const id = ++flipSequence.current
      setFlipping({ id, target: front, status: statusOf(report), reason: reasonOf(report), index, total: abnormalities.length, tone: index % 4 })
      clearTimeout(flipTimer.current)
      flipTimer.current = window.setTimeout(() => setFlipping(undefined), 450)
    }
    setNoteKey(next.key)
  }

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
        let checked: Check | undefined
        let failure = ''
        try {
          const outcome: Check = target.builtin
            ? await request(`check/${target.network}/${target.protocol}/${target.family}`, {})
            : await request(`sites/check/${target.network}/${target.node}/${target.protocol}/${target.family}`, {})
          checked = outcome
          setLatest(old => ({ ...old, [target.key]: outcome }))
          if (outcome.status !== 'ok' || outcome.error) {
            const reason = outcome.error || results[outcome.status as keyof typeof results] || outcome.status || t('检查失败')
            throw Error(reason)
          }
        } catch (error) {
          failure = error instanceof Error ? error.message : t('检查失败')
          result.errors.push({ key: target.key, label: `${target.name} · ${target.protocol.toUpperCase()} ${target.family.toUpperCase()}:${target.port}`, reason: failure })
        } finally {
          const resolved = !!checked && checked.status === 'ok' && !checked.error
          if (abnormalKeys.current.has(target.key)) {
            if (!resolved && frontKey.current === target.key) {
              const index = abnormalities.findIndex(item => item.key === target.key)
              setNoteKey(abnormalities.length > 1 && index >= 0 ? abnormalities[(index + 1) % abnormalities.length].key : undefined)
            }
            if (!window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
              const id = ++tearSequence.current
              const noteIndex = abnormalities.findIndex(item => item.key === target.key)
              setTorn(old => [...old, { id, target, status: resolved ? 'normal' : 'error', reason: resolved ? '' : (failure || checked?.error || ''), tone: noteIndex >= 0 ? noteIndex % 4 : 0 }])
              const timer = window.setTimeout(() => {
                setTorn(old => old.filter(note => note.id !== id))
                tearTimers.current = tearTimers.current.filter(item => item !== timer)
              }, 630)
              tearTimers.current.push(timer)
            }
          }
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
  return <LayerCard className="relay-overview stack p-5">
    <div className="relay-overview-head">
      <div className="stack">
        <h3>{t('中继状态总览')}</h3>
        <p className="relay-overview-meta">
          {t('内置中继')} {summary.filter(item => item.builtin).length} · {t('自建中继')} {summary.filter(item => !item.builtin).length} · {t('合计')} {summary.length}
          {' · '}{t('最近检测')} {Math.max(0, ...summary.map(item => item.checkedAt)) ? date(Math.max(...summary.map(item => item.checkedAt))) : t('未检测')}
        </p>
      </div>
      <div className="row wrap">
        <Button variant="primary" loading={!!run && run.done < run.total} disabled={!targets.length || (!!run && run.done < run.total) || data.user.role !== 'admin'} onClick={() => void runChecks(targets)}>
          {run && run.done < run.total ? `${t('检查进度')} ${run.done}/${run.total}` : t('一键全自检')}
        </Button>
        {run && run.done === run.total && run.errors.length > 0 && <Button variant="ghost" onClick={() => void runChecks(retry)}>{t('重试失败项')} · {run.errors.length}</Button>}
      </div>
    </div>
    {run && run.done < run.total && (
      <div className="relay-check-progress" role="status" aria-live="polite">
        <div className="relay-check-progress-meta">
          <span>{t('检查进度')} {run.done} / {run.total}</span>
          {run.active && <small>{run.active}</small>}
        </div>
        <div className="relay-check-track" aria-hidden="true">
          <span style={{ transform: `scaleX(${run.total ? run.done / run.total : 0})` }} />
        </div>
      </div>
    )}
    <div className="relay-overview-counts">
      {(['normal', 'partial', 'offline', 'unchecked'] as const).map(state => <Button key={state} variant="ghost" type="button"
        className="relay-overview-count" data-state={state} onClick={() => {
          const target = summary.find(item => item.state === state)?.rows[0]
          if (target) locate(target)
        }}>
        <strong>{counts[state] ?? 0}</strong><span>{t(state === 'normal' ? '正常' : state === 'partial' ? '部分异常' : state === 'offline' ? '离线' : '未检测')}</span>
      </Button>)}
    </div>
    {run?.errors.length ? <ul className="relay-overview-errors" aria-live="polite">
      {run.errors.map((error) => <li key={error.key}><Button variant="ghost" size="xs" type="button" onClick={() => {
        const target = targets.find(item => item.key === error.key)
        if (target) locate(target)
      }}>{error.label}</Button> · {error.reason}</li>)}
    </ul> : null}
    {summary.length > 0 && <section className="relay-machines" aria-label={t('中继节点汇总')}>
      {summary.map(item => {
        const open = expanded[item.key] === true
        const stateLabel = t(item.state === 'normal' ? '正常' : item.state === 'partial' ? '部分异常' : item.state === 'offline' ? '离线' : '未检测')
        const badgeVariant = item.state === 'normal' ? 'success' : item.state === 'partial' ? 'error' : 'warning'
        return <article className="relay-machine" key={item.key} data-state={item.state}>
          <button type="button" className="relay-machine-head" aria-expanded={open}
            onClick={() => setExpanded(old => ({ ...old, [item.key]: !open }))}>
            <span className="relay-machine-title">
              <strong>{item.name}</strong>
              <Badge variant={badgeVariant}>{stateLabel}</Badge>
            </span>
            <span className="relay-machine-meta">
              <span>{item.families.map(family => family === 'ipv4' ? 'IPv4' : 'IPv6').join(' / ')}</span>
              <span className="relay-machine-sep" aria-hidden="true">｜</span>
              <span>{item.protocols.map(protocol => protocol === 'faketcp' ? 'FakeTCP' : protocol.toUpperCase()).join(' / ')}</span>
              <span className="relay-machine-sep" aria-hidden="true">｜</span>
              <span>{item.okay}/{item.rows.length} {t('正常')}</span>
            </span>
            <ChevronDownIcon className="relay-machine-chevron" size={16} />
          </button>
          {!open && item.issues.length > 0 && <div className="relay-machine-issues">
            {item.issues.map(({ target, report }) => <span className="relay-machine-issue" key={target.key}
              data-status={statusOf(report)}>
              {`${target.family === 'ipv4' ? 'IPv4' : 'IPv6'} ${target.protocol.toUpperCase()} ${shortReason(report)}`}
            </span>)}
          </div>}
          {open && <div className="relay-machine-details">
            {item.pairs.map(({ target, report }) => <div className="relay-machine-detail" key={target.key}>
              <span className="relay-machine-detail-name">
                {target.family === 'ipv4' ? 'IPv4' : 'IPv6'} {target.protocol.toUpperCase()}
                <small> · :{target.port || '—'}</small>
              </span>
              <Badge variant={statusOf(report) === 'normal' ? 'success' : statusOf(report) === 'error' ? 'error' : 'warning'}>
                {statusOf(report) === 'normal' ? t('正常') : statusOf(report) === 'error' ? t('异常') : t('未检测')}
              </Badge>
              <small className="relay-machine-detail-reason">{reasonOf(report) || shortReason(report)}</small>
              <Button variant="ghost" shape="square" size="xs" icon={<RouteIcon />}
                aria-label={t('查看路径')} title={t('查看路径')} onClick={() => locate(target)} />
            </div>)}
          </div>}
        </article>
      })}
    </section>}
    {(abnormalities.length > 0 || torn.length > 0) && <div className="relay-overview-abnormal stack">
      <div className="relay-abnormal-head">
        <strong>{t('待检测或异常项')}</strong>
        <Badge variant="outline">{abnormalities.length}</Badge>
      </div>
      <div className="relay-abnormal-body">
        <div className="relay-note-deck" role="group" aria-roledescription={t('便签堆叠')} aria-label={t('待检测或异常项')}>
          {abnormalities.length > 1 && <>
            <span className="relay-note-paper relay-note-back relay-note-back-2" data-tone="2" aria-hidden="true" />
            <span className="relay-note-paper relay-note-back relay-note-back-1" data-tone="1" aria-hidden="true" />
          </>}
          {front && <button key={front.key} type="button" className="relay-note-paper relay-note-front" data-tone={frontIndex % 4} onClick={flipNote}
            aria-label={`${front.name} · ${front.protocol.toUpperCase()} ${front.family.toUpperCase()}:${front.port} · ${frontIndex + 1} / ${abnormalities.length} · ${t('下一张便签')}`}>
            <NoteSheet target={front} status={statusOf(reports(front))} reason={reasonOf(reports(front))}>
              <span className="relay-note-foot">
                <span className="relay-note-count"><strong>{frontIndex + 1}</strong><small>/ {abnormalities.length}</small></span>
                {abnormalities.length > 1 && <ArrowRightIcon className="relay-note-next" size={15} />}
              </span>
            </NoteSheet>
          </button>}
          {front && <Button className="relay-note-locate" variant="ghost" shape="square" size="sm" icon={<RouteIcon />}
            aria-label={t('查看路径')} title={t('查看路径')} onClick={() => locate(front)} />}
          {flipping && <div key={flipping.id} className="relay-note-paper relay-note-flip" data-tone={flipping.tone} aria-hidden="true">
            <NoteSheet target={flipping.target} status={flipping.status} reason={flipping.reason}>
              <span className="relay-note-foot">
                <span className="relay-note-count"><strong>{flipping.index + 1}</strong><small>/ {flipping.total}</small></span>
              </span>
            </NoteSheet>
          </div>}
          {torn.map(note => <div key={note.id} className="relay-note-torn-wrap" aria-hidden="true">
            <div className="relay-note-paper relay-note-torn" data-tone={note.tone}>
              <NoteSheet target={note.target} status={note.status} reason={note.reason} />
            </div>
            <span className="relay-note-tear-scrap" data-tone={note.tone} />
          </div>)}
        </div>
        <div className="relay-abnormal-aside">
          <p>{t('逐一查看待检测或异常项。')}</p>
          <small>{t('检查完成后自动撕下。')}</small>
        </div>
      </div>
    </div>}
  </LayerCard>
}
