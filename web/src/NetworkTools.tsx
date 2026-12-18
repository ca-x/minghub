import { useConfirmation } from './Confirmation'
import { useEffect, useRef, useState } from 'react'
import { Badge } from '@cloudflare/kumo/components/badge'
import { Button } from '@cloudflare/kumo/components/button'
import { Input } from '@cloudflare/kumo/components/input'
import { LayerCard } from '@cloudflare/kumo/components/layer-card'
import { Select } from '@cloudflare/kumo/components/select'
import { DownloadIcon, PlusIcon, QrCodeIcon, RefreshIcon, SearchIcon, TrashIcon } from './icons'
import { QRCodeCanvas } from 'qrcode.react'
import { auditEvent, t } from './locale'
import { Address } from './Address'
import type { Overview } from './types'
import { DataTable } from './ui'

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
  const ask = useConfirmation()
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
  return <LayerCard className="p-5"><section className="stack">
    <div className="row spread"><h2>WireGuard</h2>
      <div className="row"><Button variant="ghost" shape="square" icon={<RefreshIcon />} aria-label={t('刷新')} disabled={busy} onClick={() => run()} />
        <Button variant="primary" icon={<PlusIcon />} disabled={busy || !gateway || adding} onClick={() => { show(undefined); add(true) }}>{t('添加客户端')}</Button></div>
    </div>
    <p>{t('每个客户端占用一个设备名额。请将独立的 UDP 端口转发到鸣枢，撤销最后一个客户端后关闭监听。')}</p>
    {error && <strong role="alert">{error}</strong>}
    {gateway?.port && <div className="row"><Badge variant={gateway.active ? 'success' : 'warning'}>{gateway.active ? t('监听中') : t('未监听')}</Badge>UDP · <Address>{`${host}:${gateway.port}`}</Address></div>}
    {adding && gateway && <form className="snapshot" onSubmit={event => {
      event.preventDefault()
      const fields = new FormData(event.currentTarget)
      void run({ action: 'add', name: String(fields.get('name')), port: gateway.port ?? Number(fields.get('port')) })
    }}>
      <Input label={t('客户端名称')} name="name" required maxLength={24} />
      {!gateway.port && <Input label={`${t('监听端口')} · UDP`} name="port" type="number" required min={1024} max={65535} defaultValue={String(gateway.suggested)} />}
      <div className="row"><Button variant="secondary" type="button" disabled={busy} onClick={() => add(false)}>{t('取消')}</Button>
        <Button variant="primary" type="submit" loading={busy}>{t('确认添加')}</Button></div>
    </form>}
    {gateway?.clients.map(row => <article key={row.id}>
      <div className="row spread"><div><strong>{row.name} · {row.ip}</strong> <Badge variant={row.paused ? 'warning' : gateway.online.includes(row.id) ? 'success' : 'secondary'}>{row.paused ? t('授权额度不足，已暂停') : gateway.online.includes(row.id) ? t('在线') : t('离线')}</Badge></div>
        <div className="row">{row.paused ? <Button variant="secondary" size="sm" icon={<RefreshIcon />} disabled={busy} onClick={() => run({ action: 'resume', id: row.id })}>{t('重新启用')}</Button> : <Button variant="secondary" size="sm" icon={<QrCodeIcon />} disabled={busy || !gateway.active} aria-expanded={profile?.id === row.id}
          onClick={() => profile?.id === row.id ? show(undefined) : run({ action: 'config', id: row.id })}>{profile?.id === row.id ? t('隐藏配置') : t('查看配置')}</Button>}
          <Button variant="secondary-destructive" size="sm" icon={<TrashIcon />} disabled={busy} onClick={async () => await ask(t('撤销'), t('撤销后，此配置将无法再连接。'), row.name) && run({ action: 'revoke', id: row.id })}>{t('撤销')}</Button></div>
      </div>
      {profile?.id === row.id && <div className="access-qr">
        <QRCodeCanvas value={profile.config} size={400} level="M" marginSize={4} role="img" aria-label={t('WireGuard 配置二维码')} />
        <small>{t('用 WireGuard 扫码导入。配置含私钥，请勿分享。二维码将在 60 秒后隐藏。')}</small>
        <Button variant="secondary" icon={<DownloadIcon />} onClick={() => download(`wg-${row.id.slice(-10)}.conf`, profile.config + '\n')}>{t('下载配置')}</Button>
      </div>}
    </article>)}
  </section></LayerCard>
}

export { PolicyDiff } from './PolicyDiff'

export function AuditLog({ request }: { request: Request }) {
  const [page, setPage] = useState<{ rows: Overview['audit']; more: boolean }>({ rows: [], more: false })
  const [filter, setFilter] = useState({ actor: '', keyword: '', limit: 20 })
  const [through, setThrough] = useState<number>()
  const [cursors, setCursors] = useState<number[]>([])
  const [busy, setBusy] = useState(false)
  const [error, report] = useState('')
  const top = useRef<HTMLDivElement>(null)
  async function load(next: number[], query = filter, reset = false, returnToTop = false) {
    if (busy) return
    report(''); setBusy(true)
    try {
      const result = await request('audit', { ...query, before: next.at(-1), through: reset ? undefined : through })
      if (reset) setThrough(result.rows[0]?.id)
      setPage(result); setCursors(next); setFilter(query)
      if (returnToTop) top.current?.focus()
    } catch (problem) { report((problem as Error).message) }
    finally { setBusy(false) }
  }
  useEffect(() => { void load([], filter, true) }, [])
  function pager(bottom = false) {
    return <div className="audit-pager">
      <Button variant="ghost" size="sm" disabled={!cursors.length || busy} onClick={() => load(cursors.slice(0, -1), filter, false, bottom)}>{t('上一页')}</Button>
      <span role={bottom ? undefined : 'status'}>{t('页码')} {cursors.length + 1}</span>
      <Button variant="ghost" size="sm" disabled={!page.more || busy} onClick={() => load([...cursors, page.rows[page.rows.length - 1].id], filter, false, bottom)}>{t('下一页')}</Button>
    </div>
  }
  return <div className="tool-page audit-log" aria-busy={busy}>
    <div className="page-heading-row">
      <div className="page-heading">
        <h2>{t('审计日志')}</h2>
        <p>{t('筛选、分页查看工作区内的管理操作记录。')}</p>
      </div>
      <Button variant="secondary" size="sm" icon={<DownloadIcon />} disabled={busy || !page.rows.length}
        onClick={() => download('audit.json', JSON.stringify(page.rows, null, 2))}>{t('导出本页')}</Button>
    </div>
    <LayerCard className="p-5">
      <form className="audit-search" onSubmit={event => {
        event.preventDefault()
        const fields = new FormData(event.currentTarget)
        void load([], { ...filter, actor: String(fields.get('actor')), keyword: String(fields.get('keyword')) }, true)
      }}>
        <Input label={t('账号')} name="actor" /><Input label={t('事件关键词')} name="keyword" />
        <Button variant="primary" loading={busy} type="submit" icon={<SearchIcon />}>{t('查询')}</Button>
      </form>
    </LayerCard>
    <LayerCard className="p-5">
      <section className="stack audit-results">
        <div className="row spread audit-toolbar" tabIndex={-1} ref={top}>
          <div className="audit-limit"><Select label={t('每页条数')} disabled={busy} value={String(filter.limit)}
              items={[10, 20, 50, 100].map(size => ({ value: String(size), label: String(size) }))}
              onValueChange={value => load([], { ...filter, limit: Number(value) }, true)} /></div>
          {pager()}
        </div>
        {error && <div className="notice" role="alert"><strong>{error}</strong></div>}
        {!busy && !error && !page.rows.length && <div className="empty-state">
          <strong>{t('没有匹配的记录')}</strong>
        </div>}
        {!!page.rows.length && <DataTable rows={page.rows} rowKey={row => String(row.id)} columns={[
          { header: t('账号'), cell: row => row.actor },
          { header: t('事件'), cell: row => {
            const event = row.event
            return event.startsWith('更新中继地址：')
              ? <>{auditEvent('更新中继地址')} · <Address>{event.slice('更新中继地址：'.length)}</Address></>
              : auditEvent(event)
          } },
          { header: t('时间'), cell: row => {
            const date = new Date(row.time * 1000)
            return <time dateTime={date.toISOString()}>{date.toLocaleString(document.documentElement.lang, { hour12: false })}</time>
          } },
        ]} />}
        {(page.more || cursors.length > 0) && pager(true)}
      </section>
    </LayerCard>
  </div>
}
