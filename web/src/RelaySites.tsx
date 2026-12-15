import { Button, Input, Select, Tag } from 'animal-island-ui'
import { useState } from 'react'
import { t } from './locale'
import type { Overview, Snapshot } from './main'
import { Address } from './Address'

export type Site = {
  network: number
  node: string
  enabled: boolean
  priority: number
  dedicated: boolean
  tcp: string
  udp: string
  public_tcp: string
  public_udp: string
}
type Props = {
  data: Overview
  net: Overview['networks'][number]
  request: (path: string, body: object) => Promise<any>
  run: (task: () => Promise<void>) => void
  busy: boolean
  refresh: () => Promise<void>
  copy: (s: string) => void
}
function systemd(host: string, port: number, node: string, key: string) {
  if (!/^[a-z0-9.-]+$/i.test(host) || !/^site_[0-9a-f]{32}$/.test(key) || !/^[0-9a-f-]{36}$/.test(node))
    throw Error(t('操作失败'))
  const unit = 'ming-relay-' + node
  return `#!/bin/sh
set -eu
# EasyTier 2.7.1, Linux systemd. Install easytier-core before running as root.
test "$(id -u)" = 0
core=$(command -v easytier-core)
"$core" --version | grep -F '2.7.1'
case "$core" in /usr/bin/easytier-core|/usr/local/bin/easytier-core) ;; *) exit 1;; esac
umask 077
install -d -m 700 /etc/minghub
cat > /etc/minghub/${unit}.env <<'ENV'
CONFIG_SERVER=tcp://${host}:${port}/${key}
ENV
cat >/etc/systemd/system/${unit}.service <<UNIT
[Unit]
Description=MingHub relay
After=network-online.target
Wants=network-online.target
[Service]
EnvironmentFile=/etc/minghub/${unit}.env
ExecStart=$core --config-server \\$CONFIG_SERVER
Restart=always
RestartSec=5
[Install]
WantedBy=multi-user.target
UNIT
systemctl daemon-reload
systemctl enable ${unit}
systemctl restart ${unit}
systemctl status --no-pager ${unit}
ss -lntu
`
}
export function RelaySites({ data, net, request, refresh, busy, run, copy }: Props) {
  const [edit, setEdit] = useState<Site | null>()
  const [node, choose] = useState('new')
  const [script, setScript] = useState('')
  const [message, report] = useState('')
  const [snapshot, setSnapshot] = useState<Snapshot>()
  const [selected, select] = useState('')
  const sites = (data.sites ?? []).filter((s) => s.network === net.id)
  const nodes = data.devices.filter((d) => d.network === net.id && d.status === 'approved')
  const admin = data.user.role === 'admin'
  const host = data.host
  const available = nodes.filter((d) => !sites.some((s) => s.node === d.id))
  function act(op: string, id: string, fields: object = {}) {
    if ((op === 'revoke' || op === 'rotate') && !window.confirm(t('原部署凭据将失效，继续操作？'))) return
    run(async () => {
      const response = await request('sites', {
        network: net.id,
        revision: net.revision,
        node: id,
        op,
        ...fields,
      })
      if (op.startsWith('probe')) {
        report(
          [
            id.slice(0, 8),
            op.slice(6).toUpperCase(),
            new Date().toLocaleTimeString(),
            response.status,
            response.elapsedMs == null ? '—' : response.elapsedMs + ' ms',
          ].join(' · '),
        )
        return
      }
      setScript(
        response.credential && host ? systemd(host, data.port, response.node, response.credential) : '',
      )
      report(
        op === 'revoke'
          ? t('离线主机请停用并删除对应 systemd 服务及 /etc/minghub 下的凭据文件。') + ' ming-relay-' + id
          : '',
      )
      setEdit(undefined)
      setSnapshot(undefined)
      await refresh()
    })
  }
  return (
    <div className="stack relay-sites">
      <div className="row spread">
        <strong>
          {t('自建中继')} · {sites.length}
        </strong>
        {admin && (
          <Button
            disabled={busy}
            onClick={() => {
              choose(host ? 'new' : (available[0]?.id ?? ''))
              setEdit(null)
            }}
          >
            {t('添加中继')}
          </Button>
        )}
      </div>
      {edit !== undefined && (
        <form
          className="stack"
          key={edit?.node ?? 'new'}
          onSubmit={(event) => {
            event.preventDefault()
            const fields = Object.fromEntries(new FormData(event.currentTarget))
            act(edit ? 'update' : 'add', edit?.node ?? (node === 'new' ? '' : node), {
              ...fields,
              priority: Number(fields.priority),
            })
          }}
        >
          {!edit && (
            <Select
              aria-label={t('中继设备')}
              value={node}
              onChange={choose}
              options={[
                ...(host ? [{ key: 'new', label: t('部署新中继 · Linux') }] : []),
                ...available.map((d) => ({ key: d.id, label: d.hostname + ' · ' + d.ip })),
              ]}
            />
          )}
          <small>
            {t(
              '公网映射需转发至对应监听端口。按优先级从小到大下发，原节点保留兜底，实际选路由 EasyTier 决定。',
            )}
          </small>
          <div className="relay-fields">
            {(['tcp', 'udp', 'public_tcp', 'public_udp'] as const).map((k) => (
              <label key={k}>
                {k.startsWith('public') ? t('公网映射') : t('监听地址')} · {k.endsWith('tcp') ? 'TCP' : 'UDP'}
                <Input
                  name={k}
                  required
                  defaultValue={edit?.[k] ?? (k.startsWith('public') ? '' : k + '://0.0.0.0:11010')}
                  placeholder={
                    k.endsWith('tcp') ? 'tcp://relay.example.org:11010' : 'udp://relay.example.org:11010'
                  }
                />
              </label>
            ))}
          </div>
          <label>
            {t('优先级（0–999）')}
            <Input
              name="priority"
              inputMode="numeric"
              pattern="[0-9]{1,3}"
              required
              defaultValue={String(edit?.priority ?? 100)}
            />
          </label>
          <div className="row">
            <Button type="primary" htmlType="submit" disabled={busy || (!node && !edit)}>
              {t('保存设置')}
            </Button>
            <Button htmlType="button" onClick={() => setEdit(undefined)}>
              {t('取消')}
            </Button>
          </div>
        </form>
      )}
      {script && (
        <div className="stack">
          <small>
            {t(
              '脚本含专用密钥，仅显示一次。安装 EasyTier 2.7.1 后以 root 执行，再核对监听端口、心跳和实际路径。',
            )}
          </small>
          <div className="row">
            <Button onClick={() => copy(script)}>{t('复制部署脚本')}</Button>
            <Button onClick={() => setScript('')}>{t('关闭')}</Button>
          </div>
        </div>
      )}
      {message && <small role="status">{message}</small>}
      {sites.map((s) => {
        const device = nodes.find((n) => n.id === s.node)
        return (
          <div key={s.node} className="stack relay-site">
            <div className="row spread">
              <strong>
                {device?.hostname || s.node.slice(0, 8)} · #{s.priority}
              </strong>
              <Tag>
                {!s.enabled
                  ? t('已停用')
                  : device && data.now - device.seen < 20 && device.running && !device.failed
                    ? t('运行中')
                    : t('未就绪')}
              </Tag>
            </div>
            <Address>{s.tcp + ' ← ' + s.public_tcp}</Address>
            <Address>{s.udp + ' ← ' + s.public_udp}</Address>
            <small>
              {t('最后心跳')} · {device?.seen ? new Date(device.seen * 1000).toLocaleString() : '—'} ·{' '}
              {s.node.slice(0, 8)}
            </small>
            {admin && (
              <div className="row">
                <Button disabled={busy} onClick={() => setEdit(s)}>
                  {t('编辑')}
                </Button>
                <Button disabled={busy} onClick={() => act(s.enabled ? 'pause' : 'resume', s.node)}>
                  {s.enabled ? t('停用') : t('恢复')}
                </Button>
                {s.dedicated && (
                  <Button disabled={busy || !host} onClick={() => act('rotate', s.node)}>
                    {t('轮换密钥')}
                  </Button>
                )}
                <Button disabled={busy} onClick={() => act('probe_tcp', s.node)}>
                  TCP {t('自检')}
                </Button>
                <Button disabled={busy} onClick={() => act('probe_udp', s.node)}>
                  UDP {t('自检')}
                </Button>
                <Button disabled={busy} onClick={() => act('revoke', s.node)}>
                  {t('撤销中继')}
                </Button>
              </div>
            )}
          </div>
        )
      })}
      {!!nodes.length && (
        <details>
          <summary>{t('核对下发与实际路径')}</summary>
          <div className="stack">
            <Select
              value={selected}
              placeholder={t('选择设备')}
              aria-label={t('选择设备')}
              options={nodes.map((d) => ({ key: d.id, label: d.hostname + ' · ' + d.ip }))}
              onChange={(id) => {
                select(id)
                setSnapshot(undefined)
              }}
            />
            <Button
              disabled={!selected || busy}
              onClick={() =>
                run(async () => {
                  setSnapshot(undefined)
                  setSnapshot(await request('inspect/' + selected, {}))
                })
              }
            >
              {t('刷新')}
            </Button>
            {snapshot && (
              <>
                <strong>
                  {t('配置版本')} {snapshot.revision ?? '—'} / {net.revision} ·{' '}
                  {new Date(snapshot.time * 1000).toLocaleTimeString()}
                </strong>
                <Address>{snapshot.addresses?.join(' · ') || '—'}</Address>
                <div>
                  {t('实际监听')} · <Address>{snapshot.listeners?.join(' · ') || '—'}</Address>
                </div>
                <div>
                  {t('直连对端')} {new Set(snapshot.links.map((l) => l.peer)).size} · {t('活动连接')}{' '}
                  {snapshot.links.length}
                </div>
                {snapshot.routes.map((r) => (
                  <div key={r.peer}>
                    {r.host || r.peer} · {t('下一跳')} {r.via} · {r.cost}
                  </div>
                ))}
              </>
            )}
          </div>
        </details>
      )}
    </div>
  )
}
