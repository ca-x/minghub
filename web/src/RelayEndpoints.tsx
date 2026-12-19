import { Badge } from '@cloudflare/kumo/components/badge'
import { Button } from '@cloudflare/kumo/components/button'
import { Collapsible } from '@cloudflare/kumo/components/collapsible'
import { useRef, useState } from 'react'
import { Address } from './Address'
import { AddressChecks, results } from './NetworkActions'
import { date } from './utils'
import { t } from './locale'
import type { Network, Snapshot } from './types'

export function publicEndpoint(network: Network, endpoint: Endpoint): Endpoint {
  const address = endpoint.listen.includes('://[') ? network.relay_ipv6 : network.relay_ipv4
  if (!address) return endpoint
  const url = new URL(endpoint.public)
  url.hostname = address
  return { ...endpoint, public: url.href }
}

export const protocols = ['tcp', 'udp', 'wg', 'ws', 'wss', 'quic', 'faketcp'] as const
export type Protocol = (typeof protocols)[number]
export type Endpoint = {
  protocol: Protocol
  listen: string
  public: string
  enabled: boolean
  clients: string[]
}
export type Reports = Partial<Record<string, Result>>
type Result = {
  status: keyof typeof results
  checkedAt: number
  elapsedMs?: number
  bound?: boolean
  control?: boolean
  ip?: string
  error?: string
  reveal?: number
  families?: Parameters<typeof AddressChecks>[0]['families']
}

export function RelayEndpoints({
  endpoints,
  check,
  inspect,
  control,
  listeners,
  saved,
  idPrefix,
}: {
  saved?: Reports
  endpoints: Endpoint[]
  check?: (p: Protocol, family: 'ipv4' | 'ipv6') => Promise<Result>
  inspect?: () => Promise<Snapshot>
  listeners?: string[]
  control?: number
  idPrefix?: string
}) {
  const cards = useRef<HTMLDivElement>(null)
  const checkSequence = useRef(0)
  const [reports, setReports] = useState<Reports>({})
  const [pending, setPending] = useState('')
  const [snapshot, setSnapshot] = useState<Snapshot>()
  const [unavailable, fail] = useState(false)
  async function refresh() {
    if (!inspect) return
    fail(false)
    try {
      setSnapshot(await inspect())
    } catch {
      setSnapshot(undefined)
      fail(true)
    }
  }
  async function probe(list: Endpoint[]) {
    if (!check) return
    setPending('all')
    try {
      await refresh()
      for (const ep of list.filter((ep) => ep.enabled)) {
        const p = ep.protocol
        const family = ep.listen.includes('://[') ? 'ipv6' : 'ipv4'
        const key = `${p}/${family}`
        setPending(key)
        cards.current?.querySelector<HTMLButtonElement>(
          `[data-endpoint="${key}"] .endpoint > button[aria-expanded="false"]`,
        )?.click()
        const reveal = ++checkSequence.current
        const start = performance.now()
        const result = await check(p, family).catch((cause) => ({
          error: cause.message,
          status: 'unsupported' as const,
          elapsedMs: undefined,
        }))
        const checkedAt = 'checkedAt' in result && result.checkedAt ? result.checkedAt : Date.now() / 1000
        const elapsedMs = result.elapsedMs ?? Math.round(performance.now() - start)
        setReports((old) => ({ ...old, [key]: { ...result, checkedAt, elapsedMs, reveal } }))
      }
    } finally {
      setPending('')
    }
  }
  return (
    <div className="stack relay-endpoints" ref={cards}>
      <div className="row spread">
        <small>
          {t('监听状态与控制台自检独立。公网可达性需从外网验证。')}
        </small>
        {check && (
          <Button variant="secondary" size="sm" disabled={!!pending} onClick={() => probe(endpoints)}>
            {pending ? pending.toUpperCase() + '…' : t('自检')}
          </Button>
        )}
      </div>
      {endpoints.map((ep) => {
        const p = ep.protocol,
          family = ep.listen.includes('://[') ? 'ipv6' : 'ipv4',
          key = `${p}/${family}`,
          previous = saved?.[key] ?? saved?.[p],
          recent = reports[key]
        const r = previous && (!recent || previous.checkedAt > recent.checkedAt) ? previous : recent
        const time = r ? date(r.checkedAt) : ''
        const outcome =
          !ep.enabled || !r || r.error || r.status === 'unsupported' || r.status === 'restricted'
            ? 'unknown'
            : r.status === 'ok'
              ? 'ok'
              : 'failed'
        const live = (listeners ?? snapshot?.listeners)?.filter((l) => l.startsWith(p + '://'))
        const actual = <>{t('实际监听')} · {live?.length ? <Address>{live.join(' · ')}</Address> : t(live ? '未检测到监听' : '未知')}</>
        const protocol = p === 'faketcp' ? 'FakeTCP' : p.toUpperCase()
        const addressFamily = family === 'ipv4' ? 'IPv4' : 'IPv6'
        const checking = pending === key
        return (
          <div key={key} className="endpoint-wrap" data-endpoint={key} data-checking={checking || undefined} data-state={outcome}
            id={idPrefix ? `${idPrefix}-${p}${family === 'ipv6' ? '-ipv6' : ''}` : undefined}>
            <Collapsible.Root className="endpoint">
              <Collapsible.Trigger className="endpoint-trigger">
                <span className="endpoint-summary">
                  <Badge variant="outline">{protocol} · {addressFamily}</Badge>
                  <small aria-live="polite" data-result={checking ? 'unknown' : outcome}>
                    {!ep.enabled
                      ? t('已停用')
                      : checking
                        ? t('检测中')
                        : r?.error || (r ? results[r.status] : t('未知'))}
                  </small>
                </span>
              </Collapsible.Trigger>
              <Collapsible.Panel className="stack endpoint-details" aria-busy={checking}>
                  <div className="stack">
                    <div>{t('监听地址')} · <Address>{ep.listen}</Address></div>
                    {ep.enabled && <div>{actual}{snapshot && ' · ' + date(snapshot.time)}</div>}
                    <div>{t('公网映射')} · <Address>{ep.public}</Address></div>
                  </div>
                  {r && !checking && (
                    <div className="stack endpoint-results" key={r.reveal ?? r.checkedAt}
                      data-fresh={r.reveal != null || undefined}>
                      <small className="endpoint-check-meta">
                        {protocol} · {t('控制台自检')} · {time}{r.elapsedMs != null && ` · ${r.elapsedMs} ms`}
                      </small>
                      {r.bound != null && (
                        <small className="endpoint-check-bound">{t('监听检查')} · {r.bound ? t('通过') : t('未检测到监听')}</small>
                      )}
                      {r.families && !r.error ? <AddressChecks families={r.families} protocol={protocol} /> : (
                        <small className="endpoint-check-result">
                          {r.error || results[r.status]}{r.ip && <> · <Address>{r.ip}</Address></>}
                        </small>
                      )}
                      {p === 'tcp' && control != null && r.control != null && (
                        <small className="endpoint-check-control">
                          {t('配置服务端口检查')} · TCP {control} · {r.control ? t('通过') : t('未通过')}
                        </small>
                      )}
                    </div>
                  )}
                  {check && ep.enabled && (
                    <div>
                      <Button variant="secondary" size="sm" disabled={!!pending} onClick={() => probe([ep])}>
                        {t('重新检查')} · {protocol} · {addressFamily}
                      </Button>
                    </div>
                  )}
              </Collapsible.Panel>
            </Collapsible.Root>
          </div>
        )
      })}
      {inspect && (
        <div className="row">
          <Button variant="secondary" size="sm" disabled={!!pending} onClick={refresh}>
            {t('刷新实际监听')}
          </Button>
          {unavailable && <small>{t('未取得实例快照，请确认客户端已启动并保持连接后重试。')}</small>}
        </div>
      )}
    </div>
  )
}
