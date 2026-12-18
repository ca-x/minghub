import { peerNames } from './relayPeers'
import { useState } from 'react'
import { Badge } from '@cloudflare/kumo/components/badge'
import { Button } from '@cloudflare/kumo/components/button'
import { Meter } from '@cloudflare/kumo/components/meter'
import { ArrowDownLeftIcon, ArrowUpRightIcon } from './icons'
import { rate } from './traffic'
import { t } from './locale'
import type { Overview, Snapshot } from './types'
import { DataTable } from './ui'

export type RelayConnection = Omit<Snapshot['links'][number], 'loss'> & {
  ip?: string | null
  loss?: number | null
  addressFamily?: 'IPv4' | 'IPv6' | null
}
type Props = {
  network: number
  devices: Overview['devices']
  time?: number
  count?: number
  links?: RelayConnection[]
  routes?: Snapshot['routes']
}

function volume(value: number | null) {
  if (value == null) return '—'
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB']
  let n = value,
    i = 0
  while (n >= 1024 && i < units.length - 1) {
    n /= 1024
    i++
  }
  return (i ? n.toFixed(1) : n) + ' ' + units[i]
}

function Direction({ sent }: { sent?: boolean }) {
  const Icon = sent ? ArrowUpRightIcon : ArrowDownLeftIcon
  return (
    <span className={sent ? 'traffic-direction tx-label' : 'traffic-direction rx-label'}>
      <Icon aria-hidden="true" size={15} />
      {t(sent ? '发送' : '接收')}
    </span>
  )
}

function TrafficBar({
  sent,
  value,
  peak,
  perSecond,
}: {
  sent?: boolean
  value: number | null
  peak: number
  perSecond: boolean
}) {
  const label = sent ? t('发送') : t('接收')
  const suffix = perSecond ? '/s' : ''
  return (
    <div
      className={`traffic-bar ${sent ? 'traffic-tx' : 'traffic-rx'}`}
      title={value == null ? label : label + ' ' + value.toLocaleString() + ' B' + suffix}
    >
      <Direction sent={sent} />
      <span>{value == null ? '—' : volume(value) + suffix}</span>
      <Meter
        className="traffic-meter"
        label={label}
        value={Math.min(peak, value ?? 0)}
        max={peak}
        showValue={false}
        aria-label={label}
        trackClassName="traffic-meter-track"
        indicatorClassName={sent ? 'traffic-meter-tx' : 'traffic-meter-rx'}
      />
    </div>
  )
}

type Sample = Pick<Props, 'network' | 'time' | 'links'>

export function RelayTraffic({ network, devices, links, routes, count, time }: Props) {
  const [mode, setMode] = useState('total')
  const [samples, setSamples] = useState<{ current: Sample; previous?: Sample }>({
    current: { network, time, links },
  })
  // Keep only consecutive overview samples. Changing views never triggers a request.
  if (time !== samples.current.time || network !== samples.current.network) {
    setSamples({
      current: { network, time, links },
      previous: network === samples.current.network ? samples.current : undefined,
    })
  }
  const perSecond = mode === 'rate' && time != null
  const previous = new Map(samples.previous?.links?.map((link) => [link.id, link]))
  const seconds = time && samples.previous?.time ? time - samples.previous.time : 0
  const names = peerNames(network, devices, routes ?? links ?? [])
  const rows = (links ?? []).map((link) => {
    const last = link.id && previous.get(link.id)
    const prior = last && last.peer === link.peer && last.protocol === link.protocol ? last : undefined
    return {
      ...link,
      name: names.get(link.peer),
      rx: perSecond ? rate(link.rx, prior?.rx, seconds) : link.rx,
      tx: perSecond ? rate(link.tx, prior?.tx, seconds) : link.tx,
    }
  })
  const peak = rows.reduce((max, l) => Math.max(max, l.rx ?? 0, l.tx ?? 0), 1)
  return (
    <section className="relay-traffic" aria-label={t('活动连接')}>
      <div className="traffic-summary">
        <strong>
          {t('活动连接')} {links?.length ?? '—'}
        </strong>
        <span>
          {t('直连对端')} {count ?? '—'}
        </span>
        {time != null && !!links?.length && (
          <div className="traffic-modes">
            {(['total', 'rate'] as const).map((value) => (
              <Button
                key={value}
                variant="ghost"
                size="xs"
                aria-pressed={mode === value}
                onClick={() => setMode(value)}
              >
                {t(value === 'rate' ? '速率' : '累计')}
              </Button>
            ))}
          </div>
        )}
      </div>
      {perSecond && !!rows.length && rows.every((row) => row.rx == null && row.tx == null) && (
        <small>{t('等待下一次采样')}</small>
      )}
      {!!rows.length && (
        <div
          className="traffic-scroll"
          tabIndex={rows.length > 8 ? 0 : undefined}
          role="region"
          aria-label={t('按本网络最大单向数值对比')}
        >
          <DataTable
            rows={rows}
            rowKey={link => link.id}
            columns={[
              { header: t('设备'), cell: link => (
                <div className="traffic-peer">
                  <strong>{link.name || 'Peer ' + link.peer}</strong>
                  {link.name && <small>Peer {link.peer}</small>}
                </div>
              ) },
              { header: t('协议'), cell: link => (
                <div className="traffic-path">
                  <Badge variant="outline">{link.protocol?.toUpperCase() || t('未知协议')}</Badge>
                  {link.addressFamily !== undefined && <small>{link.addressFamily ?? t('地址族未知')}</small>}
                  {link.primary && <small>{t('当前路径')}</small>}
                </div>
              ) },
              { header: t('延迟'), align: 'right', cell: link => (
                <span className="traffic-latency" title={t('延迟')}>
                  {link.latency ? (link.latency / 1000).toFixed(1) + ' ms' : '—'}
                </span>
              ) },
              { header: <Direction />, align: 'right', cell: link => <TrafficBar value={link.rx} peak={peak} perSecond={perSecond} /> },
              { header: <Direction sent />, align: 'right', cell: link => <TrafficBar sent value={link.tx} peak={peak} perSecond={perSecond} /> },
            ]}
          />
        </div>
      )}
    </section>
  )
}
