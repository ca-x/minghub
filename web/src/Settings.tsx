import { useId, useRef, useState } from 'react'
import { Button, Card, Switch } from 'animal-island-ui'
import {
  ActivityIcon, AlertCircleIcon, ArrowUpCircleIcon, CheckCircleIcon, CrownIcon,
  FileLockIcon, InfoIcon, LeafIcon, ShieldCheckIcon, UploadIcon,
} from 'naive-icons'
import { brand, t } from './locale'
import { Address } from './Address'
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
        <Button type="text" icon={<InfoIcon />} aria-expanded={open} aria-controls={id}
          aria-label={`${label} · ${t('说明')}`} onClick={() => setOpen(!open)} />
      </div>
      <Switch aria-label={label} checked={value} onChange={toggle} />
    </div>
    <small id={id} hidden={!open}>{help}</small>
  </div>
}

export type License = {
  used: number
  plan: { tier: number; limit: number | null; expires_at: number | null; inactive: boolean; subject: string | null }
}

export function About({ version, license, install }: {
  version: string; license: License | null; install: (document: string) => Promise<void>
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  const picker = useRef<HTMLInputElement>(null)
  const [file, choose] = useState<File>()
  const [error, report] = useState('')
  const [busy, setBusy] = useState(false)
  const plan = license?.plan
  const tier = plan?.tier ?? 1
  const Seal = [LeafIcon, LeafIcon, ShieldCheckIcon, CrownIcon][tier]
  const title = ['', t('免费版'), t('专业版'), t('旗舰版')][tier]
  return <section className="about">
    <Card>
      <div className="brand">
        <img src={logo} alt="" width="64" height="64" />
        <div><h2>{brand}</h2><small>v{version}</small></div>
      </div>
      {license && plan ? <>
        <div className="row spread license-heading">
          <h3>{t('实例授权')}</h3>
          <Button icon={<ArrowUpCircleIcon />} onClick={() => dialog.current?.showModal()}>{t('升级授权')}</Button>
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
        <small>{plan.inactive ? t('授权已失效，当前按免费额度运行') : t('同一机器加入多个网络只计一次。')}</small>
        <dialog ref={dialog} aria-labelledby="upgrade-title" onClose={() => {
          choose(undefined)
          report('')
          if (picker.current) picker.current.value = ''
        }}>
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
            <h2 id="upgrade-title">{t('升级授权')}</h2>
            <p>{t('同一机器跨网络只计一次。导入签发给本机域名或 IPv4 的 .vk 文件。')}</p>
            <input hidden ref={picker} type="file" accept=".vk" onChange={event => {
              choose(event.target.files?.[0]); report('')
            }} />
            <Button type="dashed" icon={<FileLockIcon />} disabled={busy} onClick={() => picker.current?.click()}>
              {file?.name ?? t('选择授权文件')}
            </Button>
            {error && <p role="alert">{error}</p>}
            <div className="row spread">
              <Button disabled={busy} onClick={() => dialog.current?.close()}>{t('关闭')}</Button>
              <Button icon={<UploadIcon />} type="primary" htmlType="submit" loading={busy} disabled={!file || busy}>{t('导入授权')}</Button>
            </div>
          </form>
        </dialog>
      </> : <p>{t('请联系实例管理员查看设备额度或更换授权。')}</p>}
    </Card>
  </section>
}

type Result = { ip: string | null; port: number; tcpBound: boolean; udpBound: boolean; control?: boolean; tcp?: boolean; udp?: boolean }

export function RelayCheck({ name, peer, host, control, lazycat, check }: {
  name: string; peer: string; host: string; control: number; lazycat: boolean; check: () => Promise<Result>
}) {
  const [result, show] = useState<Result>()
  const [error, report] = useState('')
  const [busy, setBusy] = useState(false)
  const address = new URL(peer)
  const rows: [string, string, boolean | undefined][] = result ? [
    [t('本机监听'), `TCP ${result.port}`, result.tcpBound],
    [t('本机监听'), `UDP ${result.port}`, result.udpBound],
    [t('配置回连'), `TCP ${control}`, result.control],
    [t('中继回连'), `TCP ${result.port}`, result.tcp],
    [t('中继握手'), `UDP ${result.port}`, result.udp],
  ] : []
  return <article>
    <div className="row spread">
      <div><h3>{name}</h3><small><Address>{`${host}:${address.port}`}</Address></small></div>
      <Button type="primary" icon={<ActivityIcon />} loading={busy} disabled={busy} onClick={async () => {
        setBusy(true); report(''); show(undefined)
        try { show(await check()) }
        catch (cause) { report(cause instanceof Error ? cause.message : t('操作失败')) }
        finally { setBusy(false) }
      }}>{result ? t('重新检查') : t('开始检查')}</Button>
    </div>
    {address.hostname !== host.toLowerCase() && <p>{t('中继地址与当前主机不一致，请核对网络配置。')} <Address>{peer}</Address></p>}
    {lazycat && <details>
      <summary>{t('懒猫微服如何转发端口？')}</summary>
      <p>{t('打开「局域网端口转发工具」，入口选微服物理网卡，目标选鸣枢，启用以下三项：')}</p>
      <strong>TCP {control} · TCP {address.port} · UDP {address.port}</strong>
      <p>{t('配置端口只传配置和心跳。中继端口请同时开启 TCP 和 UDP，保持端口号不变。保存并运行转发应用。公网 IP 在路由器上时，路由器也要把这三项转到微服的局域网 IP。')}</p>
    </details>}
    <div aria-live="polite" aria-busy={busy}>
      {error || (result && <>
        <p>{result.ip ? <>IPv4 · <Address>{result.ip}</Address></> : t('域名未解析到 IPv4，请检查 A 记录和服务器 DNS。')}</p>
        {rows.map(([label, port, passed]) => <div key={label + port} className="probe">
          <span>{label}</span><strong>{port}</strong>
          <span>{passed === undefined ? t('未检测') : passed ? <><CheckCircleIcon color="currentColor" /> {t('通过')}</> : <><AlertCircleIcon color="currentColor" /> {t('未通过')}</>}</span>
        </div>)}
        {rows.some(row => row[2] === false) && <p>{t('检查容器和路由器的同端口映射，以及防火墙入站规则。')}</p>}
      </>)}
    </div>
  </article>
}
