import { useEffect, useState } from 'react'
import { Button } from '@cloudflare/kumo/components/button'
import { Input } from '@cloudflare/kumo/components/input'
import { Address } from '../Address'
import { CopyIcon, KeyIcon } from '../icons'
import { t } from '../locale'

export function EmbeddedCredentials({ mesh, load, copy, busy }: {
  mesh: string
  load: (show: (value: string) => void) => void
  copy: (value: string) => void
  busy: boolean
}) {
  const [secret, setSecret] = useState('')
  useEffect(() => {
    if (!secret) return
    const hide = () => setSecret('')
    const timer = setTimeout(hide, 30000)
    document.addEventListener('visibilitychange', hide)
    return () => {
      clearTimeout(timer)
      document.removeEventListener('visibilitychange', hide)
    }
  }, [secret])
  return <div className="stack">
    <strong>{t('EasyTier 网络名')}</strong>
    <div className="row spread">
      <div className="address"><Address>{mesh}</Address></div>
      <Button variant="secondary" icon={<CopyIcon />} onClick={() => copy(mesh)}>{t('复制网络名')}</Button>
    </div>
    <small>{t('手动组网时使用这个网络名和密码。通过配置服务器接入时会自动下发。')}</small>
    <div className="row wrap">
      <Button variant="secondary" icon={<KeyIcon />} disabled={busy} onClick={() => secret ? setSecret('') : load(setSecret)}>
        {secret ? t('隐藏网络密码') : t('查看网络密码')}
      </Button>
      {secret && <Button variant="secondary" icon={<CopyIcon />} onClick={() => copy(secret)}>{t('复制网络密码')}</Button>}
    </div>
    {secret && <>
      <div className="address" style={{ whiteSpace: 'pre-wrap' }}>{secret}</div>
      <small>{t('30 秒后自动隐藏。持有网络凭据的设备可直接组网，请勿公开。')}</small>
    </>}
  </div>
}

export function NetworkCredentials({ external }: { external: boolean }) {
  const [networkName, setNetworkName] = useState('')
  const joining = external && networkName.length > 0
  return <>
    <Input
      label={t('EasyTier 网络名')}
      name="network_name"
      value={networkName}
      maxLength={128}
      pattern=".*\S.*"
      onChange={(event) => setNetworkName(event.target.value)}
      placeholder={t(external ? '接入已有网络时填写' : '留空自动生成')}
      description={external ? t('使用对方提供的网络名和密码。通过公共节点新建网络时，网络名可留空。') : undefined}
    />
    <Input
      label={joining ? t('网络密码') : t('网络密码（可选）')}
      name="network_secret"
      type="password"
      autoComplete="new-password"
      required={joining}
      maxLength={128}
      pattern=".*\S.*"
      placeholder={joining ? t('输入对方提供的网络密码') : t('留空自动生成')}
    />
  </>
}
