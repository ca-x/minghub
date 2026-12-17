import { useId, useState } from 'react'
import { Button, Input, Modal, Tag } from 'animal-island-ui'
import { ActivityIcon, EditIcon, TrashIcon } from 'naive-icons'
import { t } from './locale'
import { Address } from './Address'

export const results = {
  ok: t('EasyTier 握手成功'),
  dns: t('域名解析失败'),
  restricted: t('未找到可检查的地址'),
  missing_family: t('没有此地址类型的记录'),
  refused: t('节点拒绝连接'),
  unreachable: t('无法连接节点，请检查地址和端口'),
  timeout: t('节点连接超时'),
  handshake: t('EasyTier 握手失败，请核对节点和网络凭据'),
  unsupported: t('未知 · 控制台不支持此协议的握手'),
  unconfigured: t('未配置'),
}

type AddressCheck = { status: keyof typeof results; elapsedMs?: number; ip?: string }
type Check = AddressCheck & { families?: { ipv4: AddressCheck; ipv6: AddressCheck } }

export function AddressChecks({ families, protocol }: { families: NonNullable<Check['families']>; protocol?: string }) {
  return <div className="stack">
    {(['ipv4', 'ipv6'] as const).map((family) => {
      const check = families[family]
      return <small key={family}>
        {protocol && protocol + ' · '}{family === 'ipv4' ? 'IPv4' : 'IPv6'} · {results[check.status]}
        {check.ip && <> · <Address>{check.ip}</Address></>}
        {check.elapsedMs != null && ` · ${check.elapsedMs} ms`}
      </small>
    })}
  </div>
}

export function DeviceAddress({ address, subnet, editable, online, running, pending, requiresApply, save }: {
  address: string
  subnet: string
  editable: boolean
  online: boolean
  running: boolean
  pending: boolean
  requiresApply: boolean
  save: (ip: string) => Promise<void>
}) {
  const formId = useId()
  const [open, setOpen] = useState(false)
  const [busy, setBusy] = useState(false)
  const [last, setLast] = useState('')
  const [error, setError] = useState('')
  async function submit() {
    if (busy) return
    setBusy(true)
    setError('')
    try {
      await save(`${subnet}.${Number(last)}`)
      setOpen(false)
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : t('操作失败'))
    } finally {
      setBusy(false)
    }
  }
  return <div className="row">
    <span>{t('虚拟 IP')} · {address ? <Address>{address}</Address> : t('尚未分配')}</span>
    {editable && <Button size="small" icon={<EditIcon />} onClick={() => {
      setLast(address.split('.').at(-1) ?? '')
      setError('')
      setOpen(true)
    }}>{t(address ? '修改地址' : '指定地址')}</Button>}
    {pending && <small role="status">{online ? t('等待设备应用新地址') : t('设备重连后应用新地址')}</small>}
    {!pending && online && running && <small role="status">{t('地址已生效')}</small>}
    <Modal open={open} title={t('修改地址')} typewriter={false} width="min(440px, 92vw)"
      maskClosable={!busy} onClose={() => { if (!busy) setOpen(false) }} footer={<div className="row">
        <Button disabled={busy} onClick={() => setOpen(false)}>{t('取消')}</Button>
        <Button type="primary" htmlType="submit" form={formId} loading={busy} disabled={busy}>{t('保存地址')}</Button>
      </div>}>
      <form id={formId} className="device-address-form" onSubmit={event => { event.preventDefault(); void submit() }}>
        <label>
          {t('地址末段')} · {subnet}.
          <Input type="number" required min={2} max={254} autoFocus value={last}
            disabled={busy} onChange={event => setLast(event.target.value)} />
        </label>
        {requiresApply && <small>{online ? t('修改会重新下发配置，连接可能短暂中断。') : t('设备重连后应用新地址')}</small>}
        {error && <span role="alert">{error}</span>}
      </form>
    </Modal>
  </div>
}

export function PeerCheck({ check }: { check: () => Promise<Check> }) {
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<Check>()
  const [error, setError] = useState('')
  const [time, setTime] = useState('')
  async function probe() {
    setBusy(true)
    setError('')
    setResult(undefined)
    try {
      setResult(await check())
      setTime(new Date().toLocaleTimeString())
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : t('操作失败'))
    } finally {
      setBusy(false)
    }
  }
  return <div className="row" aria-live="polite">
    <Button icon={<ActivityIcon />} loading={busy} disabled={busy} onClick={probe}>
      {result ? t('重新检查') : t('检查节点')}
    </Button>
    {error || (result && <>
      <Tag color={result.status === 'ok' ? 'app-green' : 'app-orange'}>{results[result.status]}</Tag>
      <small>{t('服务器侧检查')} · {time}{result.elapsedMs != null && ` · ${result.elapsedMs} ms`}</small>
      {result.families && <AddressChecks families={result.families} />}
    </>)}
  </div>
}

export function DeleteNetwork({ name, embedded, blocked, busy, remove }: {
  name: string
  embedded: boolean
  blocked: boolean
  busy: boolean
  remove: () => Promise<void>
}) {
  const [open, setOpen] = useState(false)
  const [pending, setPending] = useState(false)
  const [error, setError] = useState('')
  const hint = t('请先撤销全部已批准设备，等待在线实例停止。')
  async function submit() {
    if (pending || blocked) return
    setPending(true)
    setError('')
    try {
      await remove()
      setOpen(false)
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : t('操作失败'))
    } finally {
      setPending(false)
    }
  }
  return <div className="row">
    <Button icon={<TrashIcon />} danger disabled={busy || blocked || pending}
      onClick={() => { setError(''); setOpen(true) }}>{t('删除网络')}</Button>
    {blocked && <small>{hint}</small>}
    <Modal open={open} title={t('删除网络')} typewriter={false} width="min(440px, 92vw)"
      maskClosable={!pending} onClose={() => { if (!pending) setOpen(false) }}
      footer={<div className="row">
        <Button disabled={pending} onClick={() => setOpen(false)}>{t('取消')}</Button>
        <Button danger disabled={pending || blocked} loading={pending} onClick={submit}>{t('确认删除')}</Button>
      </div>}>
      <div className="stack">
        <strong>{t('永久删除「')}{name}{t('」及其设备和策略？')}</strong>
        <span>{embedded ? t('内置中继将停止，离线设备上的配置不会自动清除。') : t('只删除鸣枢中的网络，不影响外部节点。')}</span>
        {(error || blocked) && <span role="alert">{error || hint}</span>}
      </div>
    </Modal>
  </div>
}
