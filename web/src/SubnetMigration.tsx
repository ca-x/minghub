import { Button, Input, Modal, Table } from 'animal-island-ui'
import { EditIcon, SearchIcon } from 'naive-icons'
import { useId, useState } from 'react'
import { t } from './locale'

type Move = { id: string; hostname: string; from: string; to: string; host: number }
type Rule = { target: string; field: string; from: string; to: string }
type Problem = { code: string; detail: string }
type Plan = {
  fingerprint: string
  preview: { from: string; to: string; external: boolean; moves: Move[]; rules: Rule[]; problems: Problem[] }
}
type InputPlan = { cidr: string; hosts: Record<string, number> }

const problems: Record<string, keyof typeof import('./messages').messages> = {
  same: '请选择不同的网段。',
  subnet_in_use: '网段已被其他网络使用或保留。',
  wireguard: '此网络有 WireGuard 配置。请先移除相关配置，再迁移网段。',
  unknown_device: '设备列表已变化，请重新打开迁移页面。',
  reserved: '目标地址已保留。',
  duplicate: '多台设备使用了同一个目标地址。',
  unmanaged_rule: '规则引用了未托管的旧网段地址，请先处理该规则。',
  route_overlap: '目标网段和已发布的子网路由重叠。',
}

export function SubnetMigration({ cidr, preview, apply }: {
  cidr: string
  preview: (input: InputPlan) => Promise<Plan>
  apply: (input: InputPlan & { fingerprint: string }) => Promise<void>
}) {
  const formId = useId()
  const [open, setOpen] = useState(false)
  const [next, setNext] = useState('')
  const [hosts, setHosts] = useState<Record<string, number>>({})
  const [plan, setPlan] = useState<Plan>()
  const [edited, setEdited] = useState(false)
  const [busy, setBusy] = useState(false)
  const [applying, setApplying] = useState(false)
  const [error, setError] = useState('')

  async function load() {
    if (Object.values(hosts).some(host => !Number.isInteger(host) || host < 2 || host > 254)) {
      setError(t('主机号须为 2–254 的整数。'))
      return
    }
    setBusy(true)
    setError('')
    try {
      setPlan(await preview({ cidr: next, hosts }))
      setEdited(false)
    } catch (cause) {
      setPlan(undefined)
      setError(cause instanceof Error ? cause.message : t('操作失败'))
    } finally {
      setBusy(false)
    }
  }
  async function save() {
    if (!plan || edited || plan.preview.problems.length) return
    setApplying(true)
    setError('')
    try {
      await apply({ cidr: next, hosts, fingerprint: plan.fingerprint })
      setOpen(false)
    } catch (cause) {
      setEdited(true)
      setError(cause instanceof Error ? cause.message : t('操作失败'))
    } finally {
      setApplying(false)
    }
  }
  const disabled = busy || applying
  const moves = plan?.preview.moves ?? []
  const deviceName = (id: string) => moves.find(row => row.id === id)?.hostname || id

  return <div className="row">
    <span>{t('当前虚拟网段')} · {cidr}</span>
    <Button icon={<EditIcon />} onClick={() => {
      setNext('')
      setHosts({})
      setPlan(undefined)
      setEdited(false)
      setError('')
      setOpen(true)
    }}>{t('修改网段')}</Button>
    <Modal open={open} title={t('修改虚拟网段')} typewriter={false} width="min(760px, 94vw)"
      maskClosable={!applying} onClose={() => { if (!applying) setOpen(false) }}
      footer={<div className="row">
        <Button disabled={applying} onClick={() => setOpen(false)}>{t('取消')}</Button>
        <Button icon={<SearchIcon />} form={formId} htmlType="submit" disabled={disabled} loading={busy}>{t('预览')}</Button>
        <Button type="primary" disabled={disabled || edited || !plan || !!plan.preview.problems.length}
          loading={applying} onClick={save}>{t('迁移网段')}</Button>
      </div>}>
      <section className="stack subnet-preview">
        <form id={formId} onSubmit={e => { e.preventDefault(); void load() }}>
          <label>{t('新网段')}<Input required disabled={disabled} value={next} placeholder="10.30.0.0/24"
            onChange={e => { setNext(e.target.value); setEdited(true) }} /></label>
        </form>
        <small>{t('在线设备可能短暂断开。离线设备重连后应用新地址。')}</small>
        {error && <p role="alert">{error}</p>}
        {plan?.preview.external && <small>{t('Hub 只会改址托管设备。请自行调整外部节点。')}</small>}
        {edited && plan && <small role="status">{t('地址已改动，请重新预览。')}</small>}
        {!!plan?.preview.problems.length && <ul role="alert">
          {plan.preview.problems.map((problem, i) => <li key={i}>
            {t(problems[problem.code] ?? '操作失败')}{problem.detail && ` ${problem.detail}`}
          </li>)}
        </ul>}
        {!!moves.length && <Table rowKey="id" striped={false} columns={[
          { title: t('设备'), dataIndex: 'device' },
          { title: t('原地址'), dataIndex: 'from' },
          { title: t('新地址'), dataIndex: 'to' },
          { title: t('主机号'), dataIndex: 'host' },
        ]} dataSource={moves.map(row => ({
          id: row.id, device: row.hostname || row.id, from: row.from, to: row.to,
          host: <Input type="number" min={2} max={254} size="small" disabled={disabled}
            aria-label={`${t('主机号')} ${row.hostname || row.id}`}
            value={hosts[row.id] ?? row.host} onChange={e => {
              setHosts(current => ({ ...current, [row.id]: Number(e.target.value) }))
              setEdited(true)
            }} />,
        }))} />}
        {!!plan?.preview.rules.length && <div className="stack">
          <strong>{t('受影响的规则')}</strong>
          <ul>{plan.preview.rules.map((rule, i) => <li key={i}>
            {deviceName(rule.target)} · {rule.field} · {rule.from} → {rule.to}
          </li>)}</ul>
        </div>}
      </section>
    </Modal>
  </div>
}
