import { CherryPurchase } from "./CherryPurchase";
import { useEffect, useId, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { Badge } from '@cloudflare/kumo/components/badge'
import { Button } from '@cloudflare/kumo/components/button'
import { LayerCard } from '@cloudflare/kumo/components/layer-card'
import { Switch } from '@cloudflare/kumo/components/switch'
import {
  ArrowUpCircleIcon, CloseIcon, CrownIcon,
  FileLockIcon, InfoIcon, LeafIcon, ShieldCheckIcon, UploadIcon,
} from './icons'
import { brand, t } from './locale'
import logo from '../../logo.png'

export function NetworkOption({ label, help, value, toggle }: {
  label: string; help: string; value: boolean; toggle: (value: boolean) => void
}) {
  const [open, setOpen] = useState(false)
  const id = useId()
  return <div className="option">
    <div className="row spread">
      <div className="row">
        <strong>{label}</strong>
        <Button variant="ghost" shape="square" size="xs" icon={<InfoIcon />} aria-expanded={open} aria-controls={id}
          aria-label={`${label} · ${t('说明')}`} onClick={() => setOpen(!open)} />
      </div>
      <Switch aria-label={label} checked={value} onCheckedChange={toggle} />
    </div>
    <small id={id} hidden={!open}>{help}</small>
  </div>
}

export type License = {
  host: string | null
  used: number
  plan: { tier: number; limit: number | null; expires_at: number | null; inactive: boolean; subject: string | null }
}

export function About({ version, license, lazycat, install, renew }: {
  renew: () => Promise<unknown>; version: string; license: License | null; lazycat?: boolean; install: (document: string) => Promise<void>
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  const picker = useRef<HTMLInputElement>(null)
  const restorePage = useRef<() => void>(undefined)
  useEffect(() => () => restorePage.current?.(), [])
  const [file, choose] = useState<File>()
  const [error, report] = useState('')
  const [busy, setBusy] = useState(false)
  function openUpgrade(trigger: HTMLButtonElement) {
    const panel = dialog.current
    if (!panel || panel.open) return
    if (!lazycat) {
      panel.showModal()
      return
    }
    // The injected file picker is a document-level overlay, outside the native top layer.
    panel.show()
    const app = document.getElementById('root')
    const wasInert = app?.inert ?? false
    if (app) app.inert = true
    restorePage.current = () => {
      if (app) app.inert = wasInert
      trigger.focus()
      restorePage.current = undefined
    }
  }
  const plan = license?.plan
  const tier = plan?.tier ?? 1
  const Seal = [LeafIcon, ShieldCheckIcon, CrownIcon][tier - 1] ?? LeafIcon
  const title = ['', t('免费版'), t('专业版'), t('旗舰版')][tier]
  return <div className="tool-page about-page">
    <div className="page-heading">
      <h2>{t('关于')}</h2>
      <p>{t('实例版本与授权信息。')}</p>
    </div>
    <LayerCard className="p-5">
      <div className="about-brand">
        <div className="brand">
          <img src={logo} alt="" width="56" height="56" />
          <div><h3>{brand}</h3><small>{t('EasyTier 控制台')}</small></div>
        </div>
        <Badge variant="outline">v{version}</Badge>
      </div>
    </LayerCard>
      {license && plan ? <>
        <LayerCard className="p-5">
          <div className="stack">
            <div className="row spread license-heading">
              <div className="stack">
                <h3>{t('实例授权')}</h3>
                <small>{plan.inactive ? t('授权已失效，当前按免费额度运行') : t('同一机器加入多个网络只计一次。')}</small>
              </div>
              <Button variant="secondary" icon={<ArrowUpCircleIcon />} onClick={event => openUpgrade(event.currentTarget)}>{t('升级授权')}</Button>
            </div>
            <section className="plate" data-tier={tier} aria-label={title}>
              <div className="brand"><span className="seal"><Seal /></span><strong>{title}</strong></div>
              <dl>
                {plan.subject && <div><dt>{t('授权给')}</dt><dd className="license-subject">{plan.subject}</dd></div>}
                <div><dt>{t('已批准设备')}</dt><dd>{license.used} / {plan.limit ?? t('不限')}</dd></div>
                <div><dt>{t('授权期限')}</dt><dd>{plan.expires_at
                  ? new Date(plan.expires_at * 1000).toLocaleString(document.documentElement.lang, { dateStyle: 'medium', timeStyle: 'short', hour12: false })
                  : tier === 1 ? t('长期有效') : t('永久离线')}</dd></div>
              </dl>
            </section>
          </div>
        </LayerCard>
        {createPortal(<div className={lazycat ? 'lazycat-license-layer' : undefined}>
          <dialog ref={dialog} className="license-upgrade-dialog" aria-labelledby="upgrade-title" aria-modal={lazycat || undefined}
            onKeyDown={event => {
              if (lazycat && event.key === 'Escape' && !event.defaultPrevented) dialog.current?.close()
            }}
            onClose={() => {
              restorePage.current?.()
              choose(undefined)
              report('')
              if (picker.current) picker.current.value = ''
            }}>
            <div className="license-upgrade-heading">
              <h2 id="upgrade-title">{t('升级授权')}</h2>
              <Button variant="ghost" shape="square" type="button" icon={<CloseIcon />} autoFocus
                aria-label={t('关闭')} title={t('关闭')} onClick={() => dialog.current?.close()} />
            </div>
            <div className="license-upgrade-content">
              <CherryPurchase renew={renew} host={license.host || location.hostname} install={async body => { await install(body); dialog.current?.close() }} />
              <form onSubmit={async event => {
                event.preventDefault()
                if (!file || busy) return
                setBusy(true)
                try {
                  if (file.size > 8192) throw Error(t('授权文件过大'))
                  await install(await file.text())
                  dialog.current?.close()
                } catch (cause) {
                  report(cause instanceof Error ? cause.message : t('操作失败'))
                } finally { setBusy(false) }
              }}>
                <h3>{t('导入授权')}</h3>
                <p>{t('同一机器跨网络只计一次。导入签发给本机域名或 IPv4 的 .vk 文件。')}</p>
                <input hidden ref={picker} type="file" accept=".vk" onChange={event => {
                  choose(event.target.files?.[0]); report('')
                }} />
                <Button variant="outline" icon={<FileLockIcon />} disabled={busy} onClick={() => picker.current?.click()}>
                  {file?.name ?? t('选择授权文件')}
                </Button>
                {error && <p role="alert">{error}</p>}
                <div className="row spread">
                  <Button icon={<UploadIcon />} variant="primary" type="submit" loading={busy} disabled={!file || busy}>{t('导入授权')}</Button>
                </div>
              </form>
            </div>
          </dialog>
        </div>, document.body)}
      </> : <LayerCard className="p-5"><p>{t('请联系实例管理员查看设备额度或更换授权。')}</p></LayerCard>}
  </div>
}
