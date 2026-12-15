import { Button, Checkbox, DatePicker, Input, TimePicker } from 'animal-island-ui'
import { KeyIcon } from 'naive-icons'
import { useState, type ReactNode } from 'react'
import { t } from './locale'

function localTime(date: Date) {
  return new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString().slice(0, 16)
}

type Limits = { join_until?: number; expires?: number }
type Props = {
  permanent: string
  issue: (limits: Limits) => Promise<string>
  children: (key: string, limited: boolean) => ReactNode
}

export function AccessOptions({ permanent, issue, children }: Props) {
  const [join, setJoin] = useState<string>()
  const [expiry, setExpiry] = useState<string>()
  const [key, setKey] = useState('')
  const [pending, setPending] = useState(false)
  const [error, setError] = useState('')
  const limited = join !== undefined || expiry !== undefined
  function field(label: string, help: string, value: string | undefined, set: (s?: string) => void) {
    function change(next?: string) {
      setKey('')
      setError('')
      set(next)
    }
    const [day, time] = value?.split('T') ?? []
    const dateLabel = label + ' · ' + t('日期')
    const timeLabel = label + ' · ' + t('时间')
    return <div className="access-limit">
      <div>
        <Checkbox options={[{ value: 'on', label }]} disabled={pending}
          value={value === undefined ? [] : ['on']}
          onChange={values => change(values.length ? localTime(new Date(Date.now() + 86400000)) : undefined)} />
        <small>{help}</small>
      </div>
      {value !== undefined && (
        // The 4.1.0 picker panels only support Chinese. Use the library's
        // localized browser input in English so its controls stay readable.
        document.documentElement.lang === 'en'
          ? <Input aria-label={label} type="datetime-local" value={value}
              disabled={pending} min={localTime(new Date())} required onChange={event => change(event.target.value)} />
          : <div className="access-time">
              <DatePicker aria-label={dateLabel} value={day} allowClear={false} disabled={pending}
                disabledDate={date => localTime(date).slice(0, 10) < localTime(new Date()).slice(0, 10)}
                onChange={v => { if (typeof v === 'string') change(v + 'T' + time) }} />
              <TimePicker aria-label={timeLabel} value={time + ':00'} format="HH:mm" allowClear={false} disabled={pending}
                onChange={v => { if (v) change(day + 'T' + v.slice(0, 5)) }} />
            </div>
      )}
    </div>
  }

  async function generate() {
    const limits: Limits = {}
    for (const [name, value] of [['join_until', join], ['expires', expiry]] as const) {
      if (value === undefined) continue
      const date = new Date(value)
      if (!(date.getTime() > Date.now()) || localTime(date) !== value) {
        setError(t('请选择有效的未来时间。'))
        return
      }
      limits[name] = date.getTime() / 1000
    }
    setPending(true)
    setError('')
    try {
      setKey(await issue(limits))
    } catch (err) {
      setError(err instanceof Error ? err.message : t('操作失败'))
    } finally {
      setPending(false)
    }
  }

  return <>
    <div className="access-limits">
      {field(t('加入截止时间'), t('截止后不再接受新设备，已登记的设备仍可重连。'), join, setJoin)}
      {field(t('设备自动失效'), t('到时撤销设备，断开在线连接并禁止重连。'), expiry, setExpiry)}
    </div>
    {limited && <div className="row spread">
      <small>{t('时间按本地时区显示')} · {Intl.DateTimeFormat().resolvedOptions().timeZone}</small>
      {!key && <Button type="primary" icon={<KeyIcon />} loading={pending} onClick={generate}>{t('生成限时接入链接')}</Button>}
    </div>}
    {error && <small role="alert">{error}</small>}
    {limited ? key && children(key, true) : children(permanent, false)}
  </>
}
