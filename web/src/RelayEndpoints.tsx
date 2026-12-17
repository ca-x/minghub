import { Button, Tag } from 'animal-island-ui'
import { useState } from 'react'
import { Address } from './Address'
import { AddressChecks, results } from './NetworkActions'
import { t } from './locale'
import type { Snapshot } from './main'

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
        const start = performance.now()
        const result = await check(p, family).catch((cause) => ({
          error: cause.message,
          status: 'unsupported' as const,
          elapsedMs: undefined,
        }))
        const checkedAt = 'checkedAt' in result && result.checkedAt ? result.checkedAt : Date.now() / 1000
        const elapsedMs = result.elapsedMs ?? Math.round(performance.now() - start)
        setReports((old) => ({ ...old, [key]: { ...result, checkedAt, elapsedMs } }))
      }
    } finally {
      setPending('')
    }
  }
  return (
    <div className="stack relay-endpoints">
      <div className="row spread">
        <small>
          {t('监听状态与控制台自检独立。公网可达性需从外网验证。')}
        </small>
        {check && (
          <Button disabled={!!pending} onClick={() => probe(endpoints)}>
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
        const time = r ? new Date(r.checkedAt * 1000).toLocaleString() : ''
        const outcome =
          !ep.enabled || !r || r.error || r.status === 'unsupported' || r.status === 'restricted'
            ? 'unknown'
            : r.status === 'ok'
              ? 'ok'
              : 'failed'
        const live = (listeners ?? snapshot?.listeners)?.filter((l) => l.startsWith(p + '://'))
        const actual = <>{t('实际监听')} · {live?.length ? <Address>{live.join(' · ')}</Address> : t(live ? '未检测到监听' : '未知')}</>
        return (
          <details key={key} className="endpoint" id={idPrefix ? `${idPrefix}-${p}${family === 'ipv6' ? '-ipv6' : ''}` : undefined}>
            <summary>
              <Tag>{p === 'faketcp' ? 'FakeTCP' : p.toUpperCase()}</Tag> <Address>{ep.public}</Address>
              <small aria-live="polite" data-result={outcome}>
                {!ep.enabled
                  ? t('已停用')
                    : pending === key
                    ? t('检测中')
                    : r
                      ? (r.families
                          ? `IPv4 ${results[r.families.ipv4.status]} · IPv6 ${results[r.families.ipv6.status]}`
                          : r.error || results[r.status] || t('未知')) + ' · ' + time
                      : t('未知')}
              </small>
              {control !== undefined && ep.enabled && <small>{actual}</small>}
            </summary>
            <div className="stack">
              <div>
                {t('监听地址')} · <Address>{ep.listen}</Address>
              </div>
              {control === undefined && <div>{actual}{snapshot && ' · ' + new Date(snapshot.time * 1000).toLocaleString()}</div>}
              <div>
                {t('公网映射')} · <Address>{ep.public}</Address>
              </div>
              {r && (
                <small>
                  {t('控制台自检')} · {time} · {r.elapsedMs} ms · {r.error || results[r.status]}{' '}
                  {r.ip && <Address>{r.ip}</Address>}
                </small>
              )}
              {r?.families && <AddressChecks families={r.families} />}
              {control && (
                <small>
                  {t('配置回连')} · TCP {control} ·{' '}
                  {r?.control == null ? t('未知') : r.control ? t('通过') : t('未通过')}
                </small>
              )}
              {check && ep.enabled && (
                <Button disabled={!!pending} onClick={() => probe([ep])}>
                  {t('重新检查')} · {p.toUpperCase()} · {family === 'ipv4' ? 'IPv4' : 'IPv6'}
                </Button>
              )}
            </div>
          </details>
        )
      })}
      {inspect && (
        <div className="row">
          <Button disabled={!!pending} onClick={refresh}>
            {t('刷新实际监听')}
          </Button>
          {unavailable && <small>{t('未取得实例快照，请确认客户端已启动并保持连接后重试。')}</small>}
        </div>
      )}
    </div>
  )
}
