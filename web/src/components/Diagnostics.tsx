import { useEffect, useState } from 'react'
import { Badge } from '@cloudflare/kumo/components/badge'
import { Button } from '@cloudflare/kumo/components/button'
import { Address } from '../Address'
import { ActivityIcon } from '../icons'
import { t } from '../locale'
import type { Snapshot } from '../types'
import { date } from '../utils'

export function Diagnostics({ load, revision }: { load: () => Promise<Snapshot>; revision: number }) {
  const [snapshot, show] = useState<Snapshot>()
  const [busy, setBusy] = useState(false)
  const [error, warn] = useState('')
  async function refresh() {
    setBusy(true)
    warn('')
    try {
      show(await load())
    } catch {
      show(undefined)
      warn(t('未取得实例快照，请确认客户端已启动并保持连接后重试。'))
    } finally {
      setBusy(false)
    }
  }
  useEffect(() => { void refresh() }, [])
  return (
    <div className="stack">
      <div className="row wrap">
        <Button variant="secondary" icon={<ActivityIcon />} loading={busy} disabled={busy} onClick={refresh}>
          {snapshot ? t('刷新诊断') : t('连接诊断')}
        </Button>
        {snapshot && <Button variant="ghost" onClick={() => show(undefined)}>{t('收起')}</Button>}
        {error && <small className="form-error" role="alert">{error}</small>}
      </div>
      {snapshot && (
        <section className="snapshot stack" aria-label={t('实例快照')}>
          <strong>
            Peer {snapshot.peer} · {snapshot.running ? t('运行中') : t('未运行')} · {date(snapshot.time)}
          </strong>
          <small>
            {t('最近下发版本')} {snapshot.revision ?? '—'} {t('/ 目标版本')} {revision} · UDP NAT{' '}
            {snapshot.udp} · TCP NAT {snapshot.tcp}
          </small>
          <small>{t('虚拟 IPv6 地址')} · <Address>{snapshot.virtualIpv6 || t('未知')}</Address></small>
          <small>{t('探测到的公网 IPv6')} · <Address>{snapshot.publicIpv6 || t('未知')}</Address></small>
          <strong>
            {t('活动连接 ·')} {snapshot.links.length}
          </strong>
          {snapshot.links.map((link, index) => (
            <div key={index}>
              <Badge variant="teal-subtle">{link.protocol || t('未知协议')}</Badge> Peer {link.peer} · {link.addressFamily ?? t('地址族未知')} ·{' '}
              {link.latency ? `${(link.latency / 1000).toFixed(1)} ms` : t('延迟未知')} {t('· 丢包')}{' '}
              {link.loss == null ? '—' : `${(link.loss * 100).toFixed(1)}%`}
              <br />
              <small>
                {t('接收')} {link.rx?.toLocaleString() ?? '—'} {t('B · 发送')}{' '}
                {link.tx?.toLocaleString() ?? '—'} B
              </small>
            </div>
          ))}
          <strong>
            {t('路由 ·')} {snapshot.routes.length}
          </strong>
          {snapshot.routes.map((route, index) => (
            <div className="route" key={index}>
              <div>
                {route.host || `Peer ${route.peer}`} · {route.ip || t('无虚拟地址')}
                <br />
                <small>
                  Peer {route.peer} {route.subnets.join(' · ')}
                </small>
              </div>
              <strong>
                {route.peer === snapshot.peer
                  ? t('本机')
                  : !route.via
                    ? t('下一跳未知')
                    : route.peer === route.via
                      ? t('直连')
                      : `${t('经 Peer')} ${route.via} ${t('中转')}`}{' '}
                {t('· 开销')} {route.cost}
              </strong>
            </div>
          ))}
          <small>{t('来自客户端的瞬时快照，每项最多 512 条。路由可见不代表业务端口可达。')}</small>
        </section>
      )}
    </div>
  )
}
