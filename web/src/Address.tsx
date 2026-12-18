import { createContext, useContext, useEffect, useId, useState, type ReactNode } from 'react'
import { Button } from '@cloudflare/kumo/components/button'
import { Switch } from '@cloudflare/kumo/components/switch'
import { EyeIcon, EyeOffIcon } from './icons'
import { t } from './locale'

export const AddressPrivacy = createContext(false)

export function AddressPreference({ busy, save }: { busy: boolean; save: (value: boolean) => void }) {
  const masked = useContext(AddressPrivacy)
  const labelId = useId()
  return <div className="stack">
    <div className="row spread">
      <strong id={labelId}>{t('地址打码')}</strong>
      <Switch aria-labelledby={labelId} checked={masked} disabled={busy} onCheckedChange={save} />
    </div>
    <small>{t('在此账号的所有设备上隐藏中继地址、接入地址和 Token。临时查看不影响复制。')}</small>
  </div>
}

export function Address({ children }: { children: string }) {
  return useContext(AddressPrivacy) ? <Masked key={children} value={children} /> : <>{children}</>
}

function Masked({ value }: { value: string }) {
  const [visible, reveal] = useState(false)
  useEffect(() => {
    if (!visible) return
    const hide = () => reveal(false)
    const timer = setTimeout(hide, 30000)
    document.addEventListener('visibilitychange', hide)
    return () => { clearTimeout(timer); document.removeEventListener('visibilitychange', hide) }
  }, [visible])
  const label = visible ? t('隐藏地址') : t('显示地址')
  return <span className="masked-address">{visible ? value : '••••••••'}{' '}
    <Button variant="ghost" size="xs" shape="square" icon={visible ? <EyeOffIcon /> : <EyeIcon />}
      aria-label={label} title={label} onClick={() => reveal(!visible)} />
  </span>
}

export function AddressEditor({ host, children }: { host: string | null; children: ReactNode }) {
  const masked = useContext(AddressPrivacy)
  const [editing, edit] = useState(false)
  if (!masked || !host) return <>{children}</>
  return <div className="stack">
    <div className="row">{t('中继域名或 IP 地址')} · <Address>{host}</Address>
      <Button variant="ghost" size="sm" onClick={() => edit(!editing)}>{editing ? t('取消') : t('编辑')}</Button>
    </div>
    {editing && children}
  </div>
}
