import { Button } from '@cloudflare/kumo/components/button'
import { Input } from '@cloudflare/kumo/components/input'
import { LayerCard } from '@cloudflare/kumo/components/layer-card'
import { useEffect, useRef, useState } from 'react'
import { useConfirmation } from './Confirmation'
import { SearchIcon, TrashIcon } from './icons'
import { t } from './locale'
import { DataTable } from './ui'

type Device = { id: string; machine: string; hostname: string }
type Page = { devices: Device[]; next: string | null }
type Props = {
  network: number
  request: (path: string, body?: object, signal?: AbortSignal) => Promise<unknown>
}

export function DeletedDevices({ network, request }: Props) {
  const ask = useConfirmation()
  const heading = useRef<HTMLHeadingElement>(null)
  const [page, setPage] = useState<Page>()
  const [query, setQuery] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [status, setStatus] = useState('')

  async function load(q: string, before?: string, signal?: AbortSignal) {
    setBusy(true)
    setError('')
    setStatus('')
    try {
      const params = new URLSearchParams({ q })
      if (before) params.set('before', before)
      const result = await request(`deleted-devices/${network}?${params}`, undefined, signal) as Page
      if (signal?.aborted) return
      setPage(previous => before && previous
        ? { devices: [...previous.devices, ...result.devices], next: result.next }
        : result)
      setQuery(q)
    } catch (problem) {
      if (!signal?.aborted) setError((problem as Error).message)
    } finally {
      if (!signal?.aborted) setBusy(false)
    }
  }

  useEffect(() => {
    const controller = new AbortController()
    void load('', undefined, controller.signal)
    return () => controller.abort()
  }, [network])

  async function purge(row: Device) {
    const action = t('永久删除')
    const target = row.hostname ? row.hostname + ' · ' + row.id : row.id
    if (!await ask(action, t('设备记录将永久删除。审计日志会保留。'), target)) return
    setError('')
    setStatus('')
    setBusy(true)
    try {
      await request('change', { action: 'purge_device', id: row.id })
      setPage(current => current && { ...current, devices: current.devices.filter(device => device.id !== row.id) })
      setStatus(t('设备已永久删除'))
      requestAnimationFrame(() => heading.current?.focus())
    } catch (problem) {
      setError((problem as Error).message)
    } finally {
      setBusy(false)
    }
  }

  const next = page?.next
  return <LayerCard className="p-5"><section className="stack" aria-labelledby="deleted-devices-heading" aria-busy={busy}>
    <h2 id="deleted-devices-heading" ref={heading} tabIndex={-1}>{t('已删除设备')}</h2>
    <form className="deleted-device-search" onSubmit={event => {
      event.preventDefault()
      if (!busy) void load(String(new FormData(event.currentTarget).get('q') ?? '').trim())
    }}>
      <Input type="search" name="q" maxLength={85} aria-label={t('设备名称或 ID')} placeholder={t('设备名称或 ID')} />
      <Button variant="secondary" icon={<SearchIcon />} type="submit" disabled={busy}>{t('查询')}</Button>
    </form>
    {error && <p role="alert">{error}</p>}
    {status && <p role="status">{status}</p>}
    {!busy && !error && page?.devices.length === 0 && <p className="muted">{t(query ? '没有匹配的记录' : '没有已删除的设备')}</p>}
    {!!page?.devices.length && <DataTable rows={page.devices} rowKey={row => row.id} columns={[
      { header: t('设备'), cell: row => <div className="deleted-device-meta">
        {row.hostname && <strong>{row.hostname}</strong>}
        <span>{t('设备 ID')} · {row.id}</span>
        <span>{t('机器 ID')} · {row.machine}</span>
      </div> },
      { header: t('操作'), align: 'right', cell: row => <Button variant="secondary-destructive" size="xs" icon={<TrashIcon />} disabled={busy}
        aria-label={t('永久删除') + ' ' + (row.hostname ? row.hostname + ' ' : '') + row.id}
        onClick={() => purge(row)}>{t('删除')}</Button> },
    ]} />}
    {next && <div className="row"><Button variant="ghost" disabled={busy} onClick={() => load(query, next)}>{t('加载更多')}</Button></div>}
  </section></LayerCard>
}
