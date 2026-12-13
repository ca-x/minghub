import { useEffect, useState } from 'react'
import { Button, Card, Input, Tag, Title } from 'animal-island-ui'
import { DownloadIcon, PlusIcon, QrCodeIcon, RefreshIcon, SearchIcon, TrashIcon } from 'naive-icons'
import { QRCodeCanvas } from 'qrcode.react'
import { auditEvent, t } from './locale'
import { Address } from './Address'
import type { Overview } from './main'

export function download(name: string, text: string) {
  const link = document.createElement('a')
  link.href = URL.createObjectURL(new Blob([text], { type: 'application/octet-stream' }))
  link.download = name
  link.click()
  setTimeout(() => URL.revokeObjectURL(link.href), 10000)
}

type Request = (path: string, body?: object) => Promise<any>
type Gateway = {
  port: number | null; suggested: number; active: boolean; online: string[]
  clients: { id: string; ip: string; name: string; paused: boolean }[]
}

export function WireGuard({ network, host, request }: { network: number; host: string; request: Request }) {
  const path = `wireguard/${network}`
  const [gateway, setGateway] = useState<Gateway>()
  const [profile, show] = useState<{ id: string; config: string }>()
  const [adding, add] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, report] = useState('')
  async function run(action?: { action: string; id?: string; name?: string; port?: number }) {
    report(''); setBusy(true); show(undefined)
    try {
      if (action) {
        const result = await request(path, action)
        if (action.id && result.config) { show({ id: action.id, config: result.config }); return }
        add(false)
      }
      setGateway(await request(path))
    } catch (problem) { report((problem as Error).message) }
    finally { setBusy(false) }
  }
  useEffect(() => { void run() }, [network, host])
  useEffect(() => {
    if (!profile) return
    const hide = () => show(undefined)
    const timer = setTimeout(hide, 60000)
    document.addEventListener('visibilitychange', hide)
    return () => { clearTimeout(timer); document.removeEventListener('visibilitychange', hide) }
  }, [profile])
  return <Card><section className="stack">
    <div className="row spread"><Title size="small">WireGuard</Title>
      <div className="row"><Button icon={<RefreshIcon />} aria-label={t('刷新')} disabled={busy} onClick={() => run()} />
        <Button type="primary" icon={<PlusIcon />} disabled={busy || !gateway || adding} onClick={() => { show(undefined); add(true) }}>{t('添加客户端')}</Button></div>
    </div>
    <p>{t('每个客户端占用一个设备名额。请将独立的 UDP 端口转发到鸣枢，撤销最后一个客户端后关闭监听。')}</p>
    {error && <strong role="alert">{error}</strong>}
    {gateway?.port && <div className="row"><Tag color={gateway.active ? 'app-green' : 'app-orange'}>{gateway.active ? t('监听中') : t('未监听')}</Tag>UDP · <Address>{`${host}:${gateway.port}`}</Address></div>}
    {adding && gateway && <form className="snapshot" onSubmit={event => {
      event.preventDefault()
      const fields = new FormData(event.currentTarget)
      void run({ action: 'add', name: String(fields.get('name')), port: gateway.port ?? Number(fields.get('port')) })
    }}>
      <label>{t('客户端名称')}<Input name="name" required maxLength={24} /></label>
      {!gateway.port && <label>{t('监听端口')} · UDP<Input name="port" type="number" required min={1024} max={65535} defaultValue={String(gateway.suggested)} /></label>}
      <div className="row"><Button htmlType="button" disabled={busy} onClick={() => add(false)}>{t('取消')}</Button>
        <Button htmlType="submit" type="primary" loading={busy}>{t('确认添加')}</Button></div>
    </form>}
    {gateway?.clients.map(row => <article key={row.id}>
      <div className="row spread"><div><strong>{row.name} · {row.ip}</strong> <Tag>{row.paused ? t('授权额度不足，已暂停') : gateway.online.includes(row.id) ? t('在线') : t('离线')}</Tag></div>
        <div className="row">{row.paused ? <Button icon={<RefreshIcon />} disabled={busy} onClick={() => run({ action: 'resume', id: row.id })}>{t('重新启用')}</Button> : <Button icon={<QrCodeIcon />} disabled={busy || !gateway.active} aria-expanded={profile?.id === row.id}
          onClick={() => profile?.id === row.id ? show(undefined) : run({ action: 'config', id: row.id })}>{profile?.id === row.id ? t('隐藏配置') : t('查看配置')}</Button>}
          <Button icon={<TrashIcon />} danger disabled={busy} onClick={() => confirm(t('撤销后，此配置将无法再连接。')) && run({ action: 'revoke', id: row.id })}>{t('撤销')}</Button></div>
      </div>
      {profile?.id === row.id && <div className="access-qr">
        <QRCodeCanvas value={profile.config} size={400} level="M" marginSize={4} role="img" aria-label={t('WireGuard 配置二维码')} />
        <small>{t('用 WireGuard 扫码导入。配置含私钥，请勿分享。二维码将在 60 秒后隐藏。')}</small>
        <Button icon={<DownloadIcon />} onClick={() => download(`wg-${row.id.slice(-10)}.conf`, profile.config + '\n')}>{t('下载配置')}</Button>
      </div>}
    </article>)}
  </section></Card>
}

type Fields = Record<string, unknown>
export function PolicyDiff({ current, saved, update }: { current: Fields; saved: Fields; update: (patch: Fields) => void }) {
  const keys = [...new Set([...Object.keys(current), ...Object.keys(saved)])].filter(key => JSON.stringify(current[key]) !== JSON.stringify(saved[key]))
  return <details className="field-diff"><summary>{t('字段差异')} · {keys.length}</summary>
    {keys.map(key => <div className="snapshot stack" key={key}>
      <strong>{key}</strong><small>{t('当前值')} · {JSON.stringify(current[key]) ?? t('未设置')}</small>
      <small>{t('历史值')} · {JSON.stringify(saved[key]) ?? t('未设置')}</small>
      <Button onClick={() => update({ [key]: saved[key] })}>{t('仅将此字段载入草稿')}</Button>
    </div>)}
  </details>
}

export function AuditLog({ request }: { request: Request }) {
  const [page, setPage] = useState<{ rows: Overview['audit']; more: boolean }>({ rows: [], more: false })
  const [filter, setFilter] = useState({ actor: '', keyword: '' })
  const [cursors, setCursors] = useState<number[]>([])
  const [busy, setBusy] = useState(false)
  const [error, report] = useState('')
  async function load(next: number[], query = filter) {
    report(''); setBusy(true)
    try {
      const result = await request('audit', { ...query, before: next.at(-1) })
      setPage(result); setCursors(next); setFilter(query)
    } catch (problem) { report((problem as Error).message) }
    finally { setBusy(false) }
  }
  useEffect(() => { void load([]) }, [])
  return <Card><section className="stack">
    <div className="row spread"><Title size="small">{t('审计日志')}</Title>
      <Button icon={<DownloadIcon />} disabled={busy || !page.rows.length} onClick={() => download('audit.json', JSON.stringify(page.rows, null, 2))}>{t('导出本页')}</Button></div>
    <form className="audit-search" onSubmit={event => {
      event.preventDefault()
      const fields = new FormData(event.currentTarget)
      void load([], { actor: String(fields.get('actor')), keyword: String(fields.get('keyword')) })
    }}>
      <label>{t('账号')}<Input name="actor" /></label><label>{t('事件关键词')}<Input name="keyword" /></label>
      <Button type="primary" loading={busy} htmlType="submit" icon={<SearchIcon />}>{t('查询')}</Button>
    </form>
    {error && <strong role="alert">{error}</strong>}
    {!busy && !page.rows.length && <p>{t('没有匹配的记录')}</p>}
    {page.rows.map(entry => <article key={entry.id} className="row spread"><strong>{entry.actor} · {entry.event.startsWith('更新中继地址：')
      ? <>{auditEvent('更新中继地址')} · <Address>{entry.event.slice('更新中继地址：'.length)}</Address></> : auditEvent(entry.event)}</strong>
      <small>{new Date(entry.time * 1000).toLocaleString(document.documentElement.lang)}</small></article>)}
    <div className="row spread"><Button disabled={!cursors.length || busy} onClick={() => load(cursors.slice(0, -1))}>{t('上一页')}</Button>
      {cursors.length + 1}<Button disabled={!page.more || busy} onClick={() => load([...cursors, page.rows[page.rows.length - 1].id])}>{t('下一页')}</Button></div>
  </section></Card>
}
