import { t } from './locale'
import { Button, Card, Select, Tag } from 'animal-island-ui'
import { useEffect, useEffectEvent, useState } from 'react'
import type { Snapshot } from './main'

type Device = { id: string; hostname: string; ip: string }
type Link = Snapshot['links'][number]

function rate(current: number | null, previous: number | null | undefined, seconds: number) {
  if (previous == null || current == null || current < previous || seconds <= 0 || seconds > 12)
    return null
  return (current - previous) / seconds
}

function speed(value: number | null) {
  if (value === null) return '—'
  if (value < 1024) return `${Math.ceil(value)} B/s`
  return value < 1048576 ? `${(value / 1024).toFixed(1)} KiB/s` : `${(value / 1048576).toFixed(1)} MiB/s`
}

function Lane({ link, previous, seconds }: { link: Link; previous?: Link; seconds: number }) {
  const tx = rate(link.tx, previous?.tx, seconds)
  const rx = rate(link.rx, previous?.rx, seconds)
  return (
    <div className="lane">
      <small>
        {link.protocol || t('隧道')} ·{' '}
        {link.latency ? `${(link.latency / 1000).toFixed(1)} ms` : t('延迟未知')}
      </small>
      <div className="tx">
        {t('发送 →')} {speed(tx)}
        <div className="track">{!!tx && <i />}</div>
      </div>
      <div className="rx">
        <div className="track">{!!rx && <i />}</div>
        {t('接收 ←')} {speed(rx)}
      </div>
    </div>
  )
}

export function Topology({
  devices,
  load,
}: {
  devices: Device[]
  load: (id: string) => Promise<Snapshot>
}) {
  const [chosen, choose] = useState('')
  const [active, toggle] = useState(false)
  const [samples, update] = useState<{ id: string; current: Snapshot; previous?: Snapshot }>()
  const [error, warn] = useState(false)
  const candidates = [...devices].sort((left, right) =>
    left.ip.localeCompare(right.ip, 'en', { numeric: true }),
  )
  const source = candidates.find((node) => node.id === chosen) ?? candidates[0]
  const id = source?.id
  const query = useEffectEvent(load)
  useEffect(() => {
    if (!id || !active) return
    let stopped = false
    let timer: number
    let previous: Snapshot | undefined
    async function poll() {
      if (!document.hidden) {
        try {
          const current = await query(id)
          if (stopped) return
          update({ id, current, previous: current.peer === previous?.peer ? previous : undefined })
          previous = current
          warn(false)
        } catch {
          if (stopped) return
          previous = undefined
          update(undefined)
          warn(true)
        }
      } else {
        previous = undefined
        update(undefined)
      }
      timer = window.setTimeout(poll, 4000)
    }
    poll()
    return () => {
      stopped = true
      clearTimeout(timer)
    }
  }, [active, id])
  const current = samples?.id === id ? samples?.current : undefined
  const previous = samples?.previous
  const peers = [...new Set(current?.links.map((link) => link.peer))]
  return (
    <Card>
      <div className="stack">
        <div className="row spread">
          <h2>{t('网络拓扑')}</h2>
          <Button
            disabled={!source}
            onClick={() => {
              toggle(!active)
              update(undefined)
              warn(false)
            }}
          >
            {active ? t('停止采样') : t('查看流向')}
          </Button>
        </div>
        {!source ? (
          <small>{t('批准设备并等待上线后，可在这里查看连接和下一跳。')}</small>
        ) : (
          <>
            <label>
              {t('观察设备')}
              <Select
                value={id}
                onChange={(value) => {
                  choose(value)
                  update(undefined)
                  warn(false)
                }}
                options={candidates.map((node) => ({
                  key: node.id,
                  label: `${node.hostname} · ${node.ip}`,
                }))}
              />
            </label>
            {active && !current && (
              <small role="status">
                {error ? t('暂时无法读取实例，正在重试…') : t('正在读取连接…')}
              </small>
            )}
            {current && (
              <div className="fabric stack">
                <div className="row spread">
                  <Tag color="app-teal">Peer {current.peer}</Tag>
                  <small>
                    {peers.length} {t('个直连对端 ·')}{' '}
                    {new Date(current.time * 1000).toLocaleTimeString()}
                  </small>
                </div>
                {!peers.length && <p>{t('尚无活动隧道，请检查共享节点与防火墙。')}</p>}
                {peers.map((peer) => {
                  const destination = current.routes.find((route) => route.peer === peer)
                  const onward = current.routes.filter(
                    (route) => route.via === peer && route.peer !== peer && route.peer !== current.peer,
                  )
                  return (
                    <div className="branch" key={peer}>
                      <div className="station">
                        <strong>{source.hostname || t('观察设备')}</strong>
                        <small>{source.ip}</small>
                      </div>
                      <div>
                        {current.links
                          .filter((link) => link.peer === peer)
                          .map((link, index) => (
                            <Lane
                              key={link.id || index}
                              link={link}
                              previous={
                                link.id
                                  ? previous?.links.find(
                                      (old) => old.peer === peer && old.id === link.id,
                                    )
                                  : undefined
                              }
                              seconds={current.time - (previous?.time ?? current.time)}
                            />
                          ))}
                      </div>
                      <div className="station neighbor">
                        <strong>{destination?.host || `Peer ${peer}`}</strong>
                        <small>{destination?.ip || `Peer ${peer}`}</small>
                        {destination?.subnets.map((subnet) => (
                          <small key={subnet}>{subnet}</small>
                        ))}
                      </div>
                      {!!onward.length && (
                        <div className="onward">
                          <small>
                            {t('经 Peer')} {peer} {t('可达 ·')} {onward.length}
                          </small>
                          {onward.map((route) => (
                            <div className="next-hop" key={route.peer}>
                              <strong>{route.host || `Peer ${route.peer}`}</strong>
                              <span>{route.ip || t('无虚拟 IP')}</span>
                              {!!route.subnets.length && (
                                <div>
                                  {route.subnets.map((cidr) => <span key={cidr}>{cidr}</span>)}
                                </div>
                              )}
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  )
                })}
              </div>
            )}
            <small>
              {t(
                '每 4 秒采样一次。绿线发送，蓝线接收；第二次采样起显示隧道速率，含心跳。虚线仅表示下一跳路由，不能据此判断最终流量归属。',
              )}
            </small>
          </>
        )}
      </div>
    </Card>
  )
}
