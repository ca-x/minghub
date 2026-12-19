import { useState } from 'react'
import { Button } from '@cloudflare/kumo/components/button'
import { Input, Textarea } from '@cloudflare/kumo/components/input'
import { Select } from '@cloudflare/kumo/components/select'
import { Switch } from '@cloudflare/kumo/components/switch'
import { useConfirmation } from '../Confirmation'
import { FileClockIcon, RefreshIcon, SaveIcon } from '../icons'
import { t } from '../locale'
import { PolicyEditor } from '../PolicyEditor'
import { PolicyDiff } from '../PolicyDiff'
import type { Device, Network, Overview } from '../types'
import { date, online } from '../utils'

export function Policy({
  data,
  net,
  node,
  save,
  request,
  busy,
}: {
  data: Overview
  net: Network
  node?: Device
  save: (body: object, done: () => void) => void
  request: (
    path: string,
  ) => Promise<{ revision: number; time: number; replaced_by: string; body: string }[]>
  busy: boolean
}) {
  const ask = useConfirmation()
  const target = node?.id ?? String(net.id)
  const original = data.policies.find((row) => row.target === target)?.body ?? '{}'
  const [draft, edit] = useState<{ text: string; revision: number }>()
  const [advanced, showAdvanced] = useState(false)
  const [warning, warn] = useState('')
  const [versions, list] = useState<Awaited<ReturnType<typeof request>>>()
  const text = draft?.text ?? JSON.stringify(JSON.parse(original), null, 2)
  function set(value: string) {
    warn('')
    edit({ text: value, revision: draft?.revision ?? net.revision })
  }
  function parse() {
    const fields = JSON.parse(text)
    if (!fields || Array.isArray(fields) || typeof fields !== 'object') throw Error()
    return fields
  }
  function preset(value: object) {
    try {
      set(JSON.stringify({ ...parse(), ...value }, null, 2))
    } catch {
      warn(t('请先修正 JSON 格式'))
    }
  }
  function submit() {
    try {
      const fields = parse()
      save(
        {
          action: 'policy',
          id: net.id,
          device: node?.id,
          fields,
          revision: draft?.revision ?? net.revision,
        },
        () => {
          edit(undefined)
          list(undefined)
        },
      )
    } catch {
      warn(t('需要 JSON 对象，请检查字段、引号和逗号'))
    }
  }
  const gateways = data.devices.filter(
    (candidate) =>
      candidate.network === net.id &&
      candidate.id !== node?.id &&
      candidate.status === 'approved' &&
      JSON.parse(data.policies.find((row) => row.target === candidate.id)?.body ?? '{}')
        .enable_exit_node === true,
  )
  let fields
  try {
    fields = parse()
  } catch {
    fields = null
  }
  const exits = Array.isArray(fields?.exit_nodes) ? fields.exit_nodes : []
  const [lan, setLan] = useState('')
  const advertised = Array.isArray(fields?.proxy_cidrs) ? fields.proxy_cidrs.map(String) : []
  const inherited = node ? JSON.parse(data.policies.find(row => row.target === String(net.id))?.body ?? '{}') : undefined
  const aclDevices = data.devices
    .filter(candidate => candidate.network === net.id && candidate.status === 'approved' && !candidate.ip.startsWith('pending:'))
    .map(candidate => ({
      id: candidate.id,
      ip: candidate.ip,
      name: candidate.displayName || candidate.hostname || candidate.id.slice(0, 8),
    }))
  function hostnameError(fields: { hostname?: unknown } | null) {
    if (!node || !fields || !draft || data.tier < 2 || fields.hostname === JSON.parse(original).hostname) return ''
    if (fields.hostname !== undefined && (typeof fields.hostname !== 'string' || !/^[a-z0-9](?:[a-z0-9-]{0,30}[a-z0-9])?$/i.test(fields.hostname))) {
      return t('主机名限 1 至 32 个英文字母、数字或短横线，不能以短横线开头或结尾。')
    }
    const desired = fields.hostname ?? inherited.hostname ?? node.hostname
    const names = new Map(data.policies.map(row => [row.target, JSON.parse(row.body).hostname]))
    const conflict = data.devices.some(peer => peer.network === net.id && peer.id !== node.id && peer.status === 'approved' &&
      String(names.get(peer.id) ?? inherited.hostname ?? peer.hostname).toLowerCase() === String(desired).toLowerCase())
    return desired && conflict ? t('此网络已有设备使用该主机名，请换一个。') : ''
  }
  const hostError = hostnameError(fields)
  const gatewaySettings = node && fields && !advanced ? (
    <section className="snapshot stack">
      <strong>{t('宣告局域网 · Advertise routes')}</strong>
      <small>
        {t('仅在能访问目标局域网的设备上设置私有 IPv4 网段。应用前请检查访问权限和网段冲突。')}
      </small>
      <Input
        aria-label={t('局域网 CIDR')}
        placeholder="192.168.10.0/24"
        value={lan}
        onChange={(event) => setLan(event.target.value)}
      />
      <div className="row wrap">
        <Button
          variant="secondary"
          size="sm"
          disabled={!lan.trim()}
          onClick={() => {
            preset({ proxy_cidrs: [...new Set([...advertised, lan.trim()])] })
            setLan('')
          }}
        >
          {t('添加网段')}
        </Button>
        {advertised.map((cidr: string, index: number) => (
          <Button
            key={index}
            variant="outline"
            size="sm"
            onClick={() =>
              preset({
                proxy_cidrs: advertised.filter(
                  (_: string, position: number) => position !== index,
                ),
              })
            }
          >
            {cidr} ×
          </Button>
        ))}
      </div>
      <div className="row spread">
        <strong>{t('允许作为出口节点')}</strong>
        <Switch
          aria-label={t('允许作为出口节点')}
          checked={fields.enable_exit_node === true}
          disabled={exits.length > 0}
          onCheckedChange={(enabled) => preset({ enable_exit_node: enabled })}
        />
      </div>
      {!fields.enable_exit_node && (
        <>
          <strong>{t('使用出口节点 · Exit node')}</strong>
          <Select
            aria-label={t('使用出口节点')}
            value={exits.length ? String(exits[0]) : 'none'}
            onValueChange={(ip) => preset({ exit_nodes: ip === 'none' ? [] : [ip] })}
            items={[
              { value: 'none', label: t('不使用出口') },
              ...gateways.map((candidate) => ({
                value: candidate.ip,
                label: `${candidate.displayName || candidate.hostname} · ${candidate.ip}${online(data, candidate) ? '' : ' ' + t('· 离线')}`,
              })),
              ...(exits.length && !gateways.some((candidate) => candidate.ip === exits[0])
                ? [{ value: String(exits[0]), label: `${t('不可用 ·')} ${exits[0]}` }]
                : []),
            ]}
          />
          {exits.length > 1 && <small>{t('已设置多个出口，重新选择将替换整个列表。')}</small>}
        </>
      )}
      <small>
        {t(
          '出口能看到经它转发的流量。仅对进入 EasyTier 的流量生效，不会强制更改系统默认路由。修改后需在下方保存策略。',
        )}
      </small>
    </section>
  ) : null
  const editor = (
    <div className="stack">
      <small>
        {node ? t('同名字段优先使用设备值，列表整体替换。') : t('应用到本网络所有已批准设备。')}{' '}
        {t('修改先存入草稿，点击「保存策略」后才会下发。')}
      </small>
      {advanced ? (
        <Textarea label={t('策略 JSON')} rows={12} value={text} spellCheck={false} onChange={event => set(event.target.value)} />
      ) : fields && (
        <PolicyEditor gatewaySettings={gatewaySettings} fields={fields} subnet={net.subnet} tier={data.tier} relayOnly={net.disable_p2p}
          inherited={inherited} deviceHost={node?.hostname} hostError={hostError} devices={aclDevices}
          update={preset} />
      )}
      <div className="row spread">
        <Button variant="ghost" size="sm" onClick={() => {
          if (!fields) return warn(t('请先修正 JSON 格式'))
          warn('')
          showAdvanced(!advanced)
        }}>{advanced ? t('图形编辑') : t('高级 JSON')}</Button>
        {draft && <small>{t('草稿未保存')}</small>}
      </div>
      {warning && <strong role="alert">{warning}</strong>}
      {hostError && (advanced || !(fields?.enable_magic_dns ?? inherited?.enable_magic_dns)) && <strong role="alert">{hostError}</strong>}
      {draft && draft.revision !== net.revision && (
        <small>
          {t('服务器已更新至版本')} {net.revision}
          {t('，请重新载入后再编辑。')}
        </small>
      )}
      <div className="row wrap">
        <Button
          icon={<SaveIcon />}
          variant="primary"
          disabled={busy || !draft || !!hostError || draft.revision !== net.revision}
          onClick={submit}
        >
          {t('保存策略')}
        </Button>
        <Button
          icon={<RefreshIcon />}
          variant="secondary"
          onClick={() => {
            edit(undefined)
            warn('')
          }}
        >
          {t('重新载入')}
        </Button>
        <Button
          icon={<FileClockIcon />}
          variant="secondary"
          onClick={async () => {
            try {
              list(await request(`history/${net.id}/${target}`))
            } catch {
              warn(t('无法获取历史版本'))
            }
          }}
        >
          {t('历史版本')}
        </Button>
      </div>
      {versions && !versions.length && <small>{t('暂无历史版本')}</small>}
      {versions?.map((version) => (
        <div key={version.revision} className="stack version-row">
          <div className="row spread">
            <small>
              {t('版本')} {version.revision} · {date(version.time)} {t('由')} {version.replaced_by}{' '}
              {t('替换')}
            </small>
            <Button
              variant="secondary"
              size="sm"
              onClick={async () => {
                if (!draft || await ask(t('载入草稿'), t('用此版本替换当前草稿？保存后才会下发。'), String(version.revision), false))
                  set(JSON.stringify(JSON.parse(version.body), null, 2))
              }}
            >
              {t('载入草稿')}
            </Button>
          </div>
          {fields && <PolicyDiff current={fields} saved={JSON.parse(version.body)} update={preset} />}
        </div>
      ))}
    </div>
  )
  if (node) return editor
  return (
    <details className="policy-network">
      <summary>{t('网络策略')} {t('· ACL / 路由 / 端口转发')}</summary>
      {editor}
    </details>
  )
}
