import { createContext, useContext, useEffect, useState, type ReactNode } from 'react'
import { Button, Switch } from 'animal-island-ui'
import { EyeIcon, EyeOffIcon } from 'naive-icons'
import { t } from './locale'

const preference = 'maskAddresses'
const Privacy = createContext(false)
const read = () => localStorage.getItem(preference) === 'true'

export function AddressPrivacy({ children }: { children: ReactNode }) {
  const [masked, setMasked] = useState(read)
  useEffect(() => {
    const refresh = () => setMasked(read())
    window.addEventListener('storage', refresh)
    window.addEventListener('addressprivacy', refresh)
    return () => {
      window.removeEventListener('storage', refresh)
      window.removeEventListener('addressprivacy', refresh)
    }
  }, [])
  return <Privacy.Provider value={masked}>{children}</Privacy.Provider>
}

export function AddressPreference() {
  const masked = useContext(Privacy)
  return <div className="stack">
    <div className="row spread"><strong>{t('地址打码')}</strong>
      <Switch aria-label={t('地址打码')} checked={masked} onChange={value => {
        localStorage.setItem(preference, String(value))
        window.dispatchEvent(new Event('addressprivacy'))
      }} />
    </div>
    <small>{t('在此浏览器隐藏中继和接入地址。点击眼睛临时查看，不影响复制。')}</small>
  </div>
}

export function Address({ children }: { children: string }) {
  return useContext(Privacy) ? <Masked key={children} value={children} /> : <>{children}</>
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
    <Button htmlType="button" size="small" icon={visible ? <EyeOffIcon /> : <EyeIcon />} aria-label={label} title={label} onClick={() => reveal(!visible)} />
  </span>
}

export function AddressEditor({ host, children }: { host: string | null; children: ReactNode }) {
  const masked = useContext(Privacy)
  const [editing, edit] = useState(false)
  if (!masked || !host) return <>{children}</>
  return <div className="stack">
    <div className="row">{t('中继域名或 IPv4 地址')} · <Address>{host}</Address>
      <Button onClick={() => edit(!editing)}>{editing ? t('取消') : t('编辑')}</Button>
    </div>
    {editing && children}
  </div>
}
