import { RelayTraffic } from './RelayTraffic'
import { useConfirmation } from './Confirmation'
import { Button, Input, Select, Switch, Tag } from 'animal-island-ui'
import { useState } from 'react'
import { t } from './locale'
import type { Overview, Snapshot } from './main'
import { RelayEndpoints, protocols, type Endpoint, type Protocol } from './RelayEndpoints'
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
  endpoints?: Endpoint[] | null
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
const basic = ['tcp', 'udp'] as const
function current(site: Site): Endpoint[] {
  return (
    site.endpoints ??
    basic
      .filter((p) => site[p])
      .map((p) => ({
        protocol: p,
        listen: site[p],
        public: site[p === 'tcp' ? 'public_tcp' : 'public_udp'],
        enabled: true,
        clients: [],
      }))
  )
}
function defaults(p: Protocol): Endpoint {
  return {
    protocol: p,
    enabled: true,
    clients: [],
    listen: p + '://0.0.0.0:' + (11010 + Math.max(0, protocols.indexOf(p) - 1)),
    public: '',
  }
}
function Guide() {
  return (
    <ol className="relay-guide">
      <li>{t('已有网关先接入本网络并通过审批，再从下方选择。保留虚拟地址、TUN 和共享网段。')}</li>
      <li>
        {t(
          '专用 Linux 主机需要 systemd、root 和一个设备名额，关闭 TUN。将 EasyTier 2.7.1 安装在 /usr/bin/easytier-core 或 /usr/local/bin/easytier-core。',
        )}
      </li>
      <li>
        {t('已有独立中继可先作为网关接入，或用专用脚本接管。先检查 ss -lntu，避免旧服务和新实例抢占端口。')}
      </li>
      <li>
        {t(
          '例如将 relay.example.org 的 43111 转到 192.168.1.10 的 11010。TCP 和 UDP 要分别转发，防火墙也要分别放行。',
        )}
      </li>
      <li>
        {t(
          '部署专用主机时，保存后复制一次性脚本，在目标机以 root 执行。核对服务、心跳、实际监听和自检，再从外网验证路径。',
        )}
      </li>
    </ol>
  )
}
export function RelaySites({ data, net, request, refresh, busy, run, copy }: Props) {
  const ask = useConfirmation()
  const [edit, setEdit] = useState<Site | null>()
  const [node, choose] = useState('new')
  const [isBuiltin, setBuiltin] = useState(false)
  const [revision, setRevision] = useState(net.revision)
  const [draft, setDraft] = useState<(Endpoint & { original?: Endpoint })[]>([])
  const [unit, setUnit] = useState('')
  const [script, setScript] = useState('')
  const [message, report] = useState('')
  const [snapshot, setSnapshot] = useState<Snapshot>()
  const [selected, select] = useState('')
  const sites = (data.sites ?? []).filter((s) => s.network === net.id)
  const nodes = data.devices.filter((d) => d.network === net.id && d.status === 'approved')
  const admin = data.user.role === 'admin'
  const host = data.host
  const port = net.embedded ? new URL(net.peer).port : ''
  const liveListeners = data.peers[net.id]?.listeners
  const status = liveListeners == null ? 'unknown' : liveListeners.length ? 'listening' : 'unbound'
  const statusLabel = t(status === 'listening' ? '监听中' : status === 'unbound' ? '未检测到监听' : '运行状态未知')
  const builtin: Endpoint[] = net.embedded
    ? basic.map((protocol) => ({
        ...defaults(protocol),
        listen: protocol + '://0.0.0.0:' + port,
        public: protocol + '://' + (host || new URL(net.peer).hostname) + ':' + port,
      }))
    : []
  builtin.push(...(net.transports ?? []))
  const target = isBuiltin ? '' : (edit?.node ?? node)
  function begin(s: Site | null, local = false) {
    setScript('')
    setTimeout(() => document.getElementById('relay-edit-' + net.id)?.scrollIntoView({ block: 'nearest' }), 0)
    setRevision(net.revision)
    setBuiltin(local)
    choose(host ? 'new' : (available[0]?.id ?? ''))
    setEdit(s)
    const saved = local ? (net.transports ?? []) : s ? current(s) : null
    setDraft(saved ? saved.map((original) => ({ ...original, original })) : basic.map(defaults))
  }
  function patch(p: Protocol, fields: Partial<Endpoint>) {
    setDraft((old) =>
      old.some((e) => e.protocol === p)
        ? old.map((e) => (e.protocol === p ? { ...e, ...fields } : e))
        : [
            ...old,
            {
              ...defaults(p),
              ...(isBuiltin
                ? {
                    listen: p + '://0.0.0.0:' + (Number(port) + protocols.indexOf(p)),
                    public: p + '://' + host + ':' + (Number(port) + protocols.indexOf(p)),
                  }
                : {}),
              ...fields,
            },
          ],
    )
  }
  const available = nodes.filter((d) => !sites.some((s) => s.node === d.id))
  async function act(op: string, id: string, fields: object = {}) {
    if ((op === 'revoke' || op === 'rotate') && !await ask(op === 'rotate' ? t('轮换密钥') : t('撤销'), t('原部署凭据将失效，继续操作？'), net.name)) return
    run(async () => {
      const response = await request('sites', {
        network: net.id,
        revision: op === 'add' || op === 'update' ? revision : net.revision,
        node: id,
        op,
        ...fields,
      })
      if (response.credential) setUnit('ming-relay-' + response.node)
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
      {net.embedded && (
        <>
          <div className="row spread">
            <div className="row">
              <span className="relay-status" data-state={status} role="img" aria-label={statusLabel} title={statusLabel}>
                <span aria-hidden="true">{status === 'unknown' ? '?' : status === 'unbound' ? '−' : ''}</span>
              </span>
              <strong>{t('内置中继')} · {net.shared ? t('共享端口') : t('独立端口')}</strong>
              <Tag>{t(liveListeners == null ? 'IPv6 状态未知' : liveListeners.some((url) => url.includes('://[')) ? 'IPv6 已监听' : 'IPv6 未启用')}</Tag>
            </div>
            {admin && host && (
              <div className="row">
                <Button disabled={busy} onClick={() => begin(null, true)}>
                  {t('配置内置协议')}
                </Button>
              </div>
            )}
          </div>
          <RelayEndpoints
            key={net.revision + JSON.stringify(builtin)}
            saved={data.checks?.[net.id]?.builtin}
            endpoints={builtin}
            listeners={liveListeners}
            control={data.port}
            check={
              host && data.user.role !== 'viewer'
                ? (p) => request('check/' + net.id + '/' + p, {})
                : undefined
            }
          />
          {!host && <small>{t('请让管理员设置中继地址。')}</small>}
          {data.lazycat && (
            <details>
              <summary>{t('懒猫微服如何转发端口？')}</summary>
              <p>{t('打开「局域网端口转发工具」，入口选微服物理网卡，目标选鸣枢，启用以下三项：')}</p>
              <strong>
                TCP {data.port} · TCP {port} · UDP {port}
              </strong>
              <p>
                {t(
                  '配置端口只传配置和心跳。中继端口请同时开启 TCP 和 UDP，保持端口号不变。保存并运行转发应用。公网 IP 在路由器上时，路由器也要把这三项转到微服的局域网 IP。',
                )}
              </p>
            </details>
          )}
        </>
      )}
      <div className="row spread">
        <strong>
          {t('自建中继')} · {sites.length}
        </strong>
        {admin && (
          <Button disabled={busy} onClick={() => begin(null)}>
            {t('添加中继')}
          </Button>
        )}
      </div>
      {edit !== undefined && (
        <form
          id={'relay-edit-' + net.id}
          className="stack"
          key={isBuiltin ? 'embedded' : (edit?.node ?? 'new')}
          onSubmit={async (event) => {
            event.preventDefault()
            const fields = Object.fromEntries(new FormData(event.currentTarget))
            const endpoints = draft
              .flatMap(({ original, ...ep }) => {
                if (ep.enabled) return [ep]
                // Keep saved settings on pause, but never persist an abandoned draft.
                return original ? [{ ...original, enabled: false }] : []
              })
              .map((ep) => ({
                ...ep,
                clients: ep.clients.filter((id) => id !== target && nodes.some((d) => d.id === id)),
              }))
            if (isBuiltin) {
              if (revision === net.revision && JSON.stringify(endpoints) === JSON.stringify(net.transports ?? [])) {
                setEdit(undefined)
                return
              }
              if (!await ask(t('保存设置'), t('连接可能短暂中断，保存并重启本网络中继？'), net.name, false)) return
              run(async () => {
                await request('embedded', { network: net.id, revision, endpoints })
                setEdit(undefined)
                await refresh()
              })
              return
            }
            const name = nodes.find((device) => device.id === target)?.hostname ?? t('部署新中继 · Linux')
            if (!await ask(t('保存设置'), t('确认更新此节点的中继监听和公网映射。'), net.name + ' · ' + name, false)) return
            act(edit ? 'update' : 'add', edit?.node ?? (node === 'new' ? '' : node), {
              endpoints,
              priority: Number(fields.priority),
            })
          }}
        >
          <strong>{isBuiltin ? t('配置内置协议') : edit ? t('编辑') : t('添加中继')}</strong>
          {isBuiltin && (
            <small>
              {t(
                '保留 TCP、UDP。扩展协议使用独立端口，监听 0.0.0.0，公网地址沿用中继域名。保存会重启本网络中继，连接可能短暂中断。',
              )}
            </small>
          )}
          {!isBuiltin && !edit && <Guide />}
          {!isBuiltin && !edit && node === 'new' && host && (
            <small>
              {t('主机必须能连接配置服务')} · <Address>{'tcp://' + host + ':' + data.port}</Address>
            </small>
          )}
          {!edit && !host && <small>{t('请让管理员设置中继地址。')}</small>}
          {!isBuiltin && !edit && (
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
          {!isBuiltin && (
            <small>
              {t(
                '公网映射需转发至对应监听端口。按优先级从小到大下发，原节点保留兜底，实际选路由 EasyTier 决定。',
              )}
            </small>
          )}
          {!isBuiltin && <small>{t('专用中继占用设备名额，建议为扩展协议保留 TCP 或 UDP 兜底。')}</small>}
          <small>
            {!isBuiltin && t('TCP、UDP 可单独启用。')}{' '}
            {t(
              'WG 是节点间传输，与 WireGuard 客户端接入分开。WS、WSS 使用 TCP，WG、QUIC 使用 UDP，同类端口不可冲突。',
            )}
          </small>
          <small>
            {t('鸣台 0.1.1 自动上报支持的协议。其他客户端请先核对核心编译特性与系统权限，再勾选兼容设备。')}
          </small>
          {!data.fakeTcp && (
            <small>{t('当前控制台缺少 Linux CAP_NET_RAW，无法启用或自检本机 FakeTCP。')}</small>
          )}
          {protocols
            .filter((p) => !isBuiltin || !(p === 'tcp' || p === 'udp'))
            .map((p) => {
              const ep = draft.find((e) => e.protocol === p)
              const reported = nodes
                .find((d) => d.id === target)
                ?.version.split(' ming/')[1]
                ?.split('+')[1]
                ?.split(',')
              const unavailable = reported && p !== 'tcp' && p !== 'udp' && !reported.includes(p)
              return (
                <div key={p} className="stack relay-protocol">
                  <div className="row">
                    <Switch
                      disabled={
                        !!(unavailable || (isBuiltin && p === 'faketcp' && !data.fakeTcp)) && !ep?.enabled
                      }
                      checked={!!ep?.enabled}
                      aria-label={p.toUpperCase()}
                      onChange={(enabled) => patch(p, { enabled })}
                    />
                    <strong>{p === 'faketcp' ? 'FakeTCP' : p.toUpperCase()}</strong>
                    {ep?.original && !ep.enabled && (
                      <Button
                        htmlType="button"
                        onClick={() => setDraft((old) => old.filter((e) => e.protocol !== p))}
                      >
                        {t('移除配置')}
                      </Button>
                    )}
                  </div>
                  {unavailable && <small>{t('中继已上报不支持该协议')}</small>}
                  {ep?.enabled && (
                    <>
                      <div className="relay-fields">
                        <label>
                          {t('监听地址')} · {p.toUpperCase()}
                          <Input
                            name={p}
                            required
                            value={ep.listen}
                            onChange={(e) => patch(p, { listen: e.target.value })}
                          />
                        </label>
                        <label>
                          {t('公网映射')} · {p.toUpperCase()}
                          <Input
                            name={'public_' + p}
                            required
                            value={ep.public}
                            placeholder={p + '://relay.example.org:43111'}
                            onChange={(e) => patch(p, { public: e.target.value })}
                          />
                        </label>
                      </div>
                      {p !== 'tcp' && p !== 'udp' && (
                        <details>
                          <summary>
                            {t('确认支持此协议的设备')} ·{' '}
                            {
                              nodes.filter(
                                (d) =>
                                  d.id !== target &&
                                  (d.version.split(' ming/')[1]?.split('+')[1]?.split(',').includes(p) ??
                                    ep.clients.includes(d.id)),
                              ).length
                            }
                          </summary>
                          {nodes
                            .filter((d) => d.id !== target)
                            .map((d) => {
                              const reported = d.version.split(' ming/')[1]?.split('+')[1]?.split(',')
                              return (
                                <div className="row" key={d.id}>
                                  <Switch
                                    disabled={!!reported}
                                    checked={reported ? reported.includes(p) : ep.clients.includes(d.id)}
                                    aria-label={p + ' ' + d.hostname}
                                    onChange={(enabled) =>
                                      patch(p, {
                                        clients: enabled
                                          ? [...ep.clients, d.id]
                                          : ep.clients.filter((id) => id !== d.id),
                                      })
                                    }
                                  />
                                  {d.hostname} · {d.os} · {d.version}
                                </div>
                              )
                            })}
                        </details>
                      )}
                    </>
                  )}
                </div>
              )
            })}
          {!isBuiltin && (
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
          )}
          <div className="stack">
            <strong>{t('待放行或映射的端口')}</strong>
            {draft.filter((ep) => ep.enabled).map((ep) => (
              <small key={ep.protocol}>
                {ep.protocol.toUpperCase()}{['wg', 'quic'].includes(ep.protocol) ? ' (UDP)' : ['ws', 'wss'].includes(ep.protocol) ? ' (TCP)' : ''}
                {' · '}<Address>{ep.listen}</Address>
                {ep.public && <> · {t('公网映射')} <Address>{ep.public}</Address></>}
              </small>
            ))}
          </div>
          <div className="row">
            <Button
              type="primary"
              htmlType="submit"
              disabled={busy || (!isBuiltin && ((!node && !edit) || !draft.some((ep) => ep.enabled)))}
            >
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
          <small>
            {t(
              '请将脚本保存在仅 root 可读的 relay.sh，检查后运行 sh relay.sh，随后删除。不要分享或写入日志。未上线时检查配置服务端口、防火墙和以下日志。',
            )}
          </small>
          <code>
            systemctl status {unit}
            <br />
            journalctl -u {unit} -n 50
          </code>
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
            <RelayEndpoints
              key={net.revision + JSON.stringify([current(s), s.enabled])}
              saved={data.checks?.[net.id]?.[s.node]}
              endpoints={current(s)}
              inspect={data.user.role !== 'viewer' ? () => request('inspect/' + s.node, {}) : undefined}
              check={
                admin && s.enabled
                  ? (p) =>
                      request('sites', {
                        network: net.id,
                        node: s.node,
                        revision: net.revision,
                        op: 'probe_' + p,
                      })
                  : undefined
              }
            />
            {s.dedicated && (
              <details>
                <summary>{t('服务状态与日志')}</summary>
                <code>
                  systemctl status ming-relay-{s.node}
                  <br />
                  journalctl -u ming-relay-{s.node} -n 50
                </code>
              </details>
            )}
            <small>
              {t('最后心跳')} · {device?.seen ? new Date(device.seen * 1000).toLocaleString() : '—'} ·{' '}
              {s.node.slice(0, 8)}
            </small>
            {admin && (
              <div className="row">
                <Button disabled={busy} onClick={() => begin(s)}>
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
                <small>{t('虚拟 IPv6 地址')} · <Address>{snapshot.virtualIpv6 || t('未知')}</Address></small>
                <small>{t('探测到的公网 IPv6')} · <Address>{snapshot.publicIpv6 || t('未知')}</Address></small>
                <div>
                  {t('实际监听')} · <Address>{snapshot.listeners?.join(' · ') || '—'}</Address>
                </div>
                <RelayTraffic network={net.id} devices={nodes} links={snapshot.links}
                  count={new Set(snapshot.links.map(link => link.peer)).size} routes={snapshot.routes} />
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
