import { peerNames } from './relayPeers'
import { Progress, Tag } from 'animal-island-ui'
import { t } from './locale'
import type { Overview, Snapshot } from './main'

export type RelayConnection = Omit<Snapshot['links'][number], 'loss'> & {
  ip?: string | null
  loss?: number | null
}
type Props = {
  network: number
  devices: Overview['devices']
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

function TrafficBar({ sent, value, peak }: { sent?: boolean; value: number | null; peak: number }) {
  const label = sent ? t('发送') : t('接收')
  return (
    <div className="traffic-bar" title={value == null ? label : label + ' ' + value.toLocaleString() + ' B'}>
      <span aria-label={label}>{sent ? '↑' : '↓'}</span>
      <div aria-hidden="true">
        <Progress
          size="small"
          showInfo={false}
          tone={sent ? 'green' : 'mint'}
          color={sent ? 'var(--mh-traffic-tx)' : 'var(--mh-traffic-rx)'}
          percent={(100 * (value ?? 0)) / peak}
          duration={0.36}
          aria-label={label}
        />
      </div>
      <span>{volume(value)}</span>
    </div>
  )
}

export function RelayTraffic({ network, devices, links, routes, count }: Props) {
  const names = peerNames(network, devices, routes ?? links ?? [])
  const peak = links?.reduce((max, l) => Math.max(max, l.rx ?? 0, l.tx ?? 0), 1) ?? 1
  return (
    <section className="relay-traffic" aria-label={t('活动连接')}>
      <div className="traffic-summary">
        <strong>
          {t('活动连接')} {links?.length ?? '—'}
        </strong>
        <span>
          {t('直连对端')} {count ?? '—'}
        </span>
        {!!links?.length && (
          <span title={t('按本网络最大单向累计流量对比')}>
            ↓ {t('接收')}　↑ {t('发送')}
          </span>
        )}
      </div>
      {links?.map((link) => {
        const name = names.get(link.peer)
        return (
          <div className="traffic-row" key={link.id}>
            <div className="traffic-peer">
              <strong>{name || 'Peer ' + link.peer}</strong>
              {name && <small>Peer {link.peer}</small>}
            </div>
            <div className="traffic-path">
              <Tag>{link.protocol?.toUpperCase() || t('未知协议')}</Tag>
              {link.primary && <small>{t('当前路径')}</small>}
            </div>
            <div className="traffic-latency" title={t('延迟')}>
              {link.latency ? (link.latency / 1000).toFixed(1) + ' ms' : '—'}
            </div>
            <div className="traffic-chart">
              <TrafficBar value={link.rx} peak={peak} />
              <TrafficBar sent value={link.tx} peak={peak} />
            </div>
          </div>
        )
      })}
    </section>
  )
}
