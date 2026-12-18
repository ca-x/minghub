import { useEffect, useState } from 'react'
import { QRCodeCanvas } from 'qrcode.react'
import { Button } from '@cloudflare/kumo/components/button'
import { Address } from '../Address'
import { CopyIcon, QrCodeIcon } from '../icons'
import { t } from '../locale'

export function AccessCode({ endpoint }: { endpoint: string }) {
  const [shown, setShown] = useState(false)
  return <div className="access-code">
    <Button variant="secondary" icon={<QrCodeIcon />} aria-expanded={shown} onClick={() => setShown(!shown)}>
      {shown ? t('隐藏二维码') : t('显示二维码')}
    </Button>
    {shown && <div className="access-qr">
      <QRCodeCanvas value={endpoint} size={320} level="M" marginSize={4} role="img" aria-label={t('设备接入二维码')} />
      <small>{t('扫码获取配置服务器地址。二维码含接入密钥，请勿公开或分享截图。')}</small>
    </div>}
  </div>
}

export function MingInvite({ id, server, endpoint, copy, request, timedKey }: {
  timedKey?: string
  id: number
  server: string
  endpoint: string
  copy: (link: string) => void
  request: (path: string, body: object) => Promise<{ link: string, ttl: number }>
}) {
  const [link, setLink] = useState('')
  const [pending, setPending] = useState(false)
  const [failed, setFailed] = useState(false)
  const [deadline, setDeadline] = useState(0)
  const [seconds, setSeconds] = useState(0)
  useEffect(() => {
    if (!deadline) return
    function tick() {
      const left = Math.max(0, Math.ceil((deadline - Date.now()) / 1000))
      setSeconds(left)
      if (!left) { setLink(''); setDeadline(0) }
    }
    tick()
    const timer = window.setInterval(tick, 1000)
    return () => clearInterval(timer)
  }, [deadline])
  async function generate() {
    setFailed(false)
    setPending(true)
    setLink('')
    const start = Date.now()
    try {
      const result = await request(`ming/invite/${id}`, timedKey ? { timed_key: timedKey } : {})
      if (!result.link.startsWith('ming://join?')) throw Error()
      setDeadline(start + result.ttl * 1000)
      setLink(result.link)
    } catch { setFailed(true) }
    finally { setPending(false) }
  }
  return <div className="stack">
    <strong>{t('鸣台专用链接')}</strong>
    <small>{t('用鸣台扫码，或把链接粘贴到 CLI 或桌面端。也可以在此浏览器打开鸣台。链接仅能使用一次。')}</small>
    {link && seconds > 0 && <div className="access-qr">
      <QRCodeCanvas value={link} size={320} level="M" marginSize={4} role="img" aria-label={t('设备接入二维码')} />
      <Address>{link}</Address>
      <small>{seconds} s</small>
    </div>}
    {failed && <small className="form-error" role="alert">{t('无法生成接入码，请检查 MINGHUB_PUBLIC_URL 和配置服务器地址。')}</small>}
    <div className="row wrap">
      {link && <>
        <Button variant="primary" onClick={() => { if (Date.now() < deadline) location.assign(link) }}>{t('打开鸣台')}</Button>
        {navigator.clipboard && <Button variant="secondary" icon={<CopyIcon />} onClick={() => copy(link)}>{t('复制鸣台链接')}</Button>}
      </>}
      <Button variant="secondary" loading={pending} icon={<QrCodeIcon />} onClick={generate}>{t('生成鸣台链接')}</Button>
    </div>
    <details className="disclosure">
      <summary>{t('TCP 接入')}</summary>
      <div className="stack disclosure-body">
        <div className="address"><Address>{server}</Address></div>
        <small>{t('只需能访问配置端口，无需登录控制台。将完整链接粘贴到鸣台的「连接 → 接入链接」，或用鸣台扫码。')}</small>
        <div className="row wrap">
          {navigator.clipboard && <Button variant="secondary" icon={<CopyIcon />} onClick={() => copy(endpoint)}>{t('复制 TCP 接入链接')}</Button>}
          <AccessCode key={endpoint} endpoint={endpoint} />
        </div>
        <div className="address"><Address>{endpoint}</Address></div>
      </div>
    </details>
  </div>
}
