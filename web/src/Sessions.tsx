import { useConfirmation } from './Confirmation'
import { useEffect, useRef, useState } from 'react'
import { Badge } from '@cloudflare/kumo/components/badge'
import { Button } from '@cloudflare/kumo/components/button'
import { LayerCard } from '@cloudflare/kumo/components/layer-card'
import { ArrowRightIcon, CheckIcon, FileClockIcon, TerminalIcon, TrashIcon } from './icons'
import type { Overview } from './types'
import { t } from './locale'
import { terminalUrl } from './endpoint'
import { Modal } from './ui'

const labels = { pending: t('待审批'), ready: t('可连接'), active: t('会话中'), closed: t('已结束') }
export type Session = { id: string; account: string; tunnel: number; target: string; status: keyof typeof labels; expires: number; record: boolean }
type Frame = [number, string]
type View = { session: Session; frames?: Frame[] }

export function Sessions({ data, token, manage }: {
  data: Overview; token: string; manage: (id: string, action: string) => Promise<{ frames?: Frame[] }>
}) {
  const [view, display] = useState<View>()
  const ask = useConfirmation()
  const [error, report] = useState('')
  const admin = ['admin', 'owner'].includes(data.user.role)
  async function act(session: Session, action: string) {
    report('')
    try {
      const result = await manage(session.id, action)
      if (result.frames) display({ session, frames: result.frames })
    } catch (problem) { report((problem as Error).message) }
  }
  return <section className="sessions"><LayerCard className="p-5"><div className="stack">
    <div className="row spread"><h2>{t('网页终端')}</h2>
      {data.sshSubject && <small>{t('终端授权标识')} · <span className="identity">{data.sshSubject}</span></small>}</div>
    <small>{t('会话最长 15 分钟，空闲 5 分钟后断开。审批需要另一名管理员。')}</small>
    {error && <p role="alert">{error}</p>}
    {data.terminal?.map(session => <div key={session.id} className="row spread policy-entry">
      <div><strong className="row">{session.account}<ArrowRightIcon />{session.target}</strong>
        <div className="row wrap"><Badge variant={session.status === 'pending' ? 'warning' : session.status === 'closed' ? 'secondary' : 'success'}>{labels[session.status]}</Badge>
          <small>{t('到期')} · {new Date(session.expires * 1000).toLocaleTimeString(document.documentElement.lang)}</small>
          {session.record && <Badge variant="warning">{session.status === 'closed' ? t('已录制') : t('将录制终端输出')}</Badge>}</div>
        {session.record && <small>{t('仅管理员可以回放。录像可能包含终端显示的敏感信息。')}</small>}</div>
      <div className="row">
        {session.status === 'pending' && admin && session.account !== data.user.name &&
          <Button variant="secondary" size="sm" icon={<CheckIcon />} onClick={() => act(session, 'approve')}>{t('批准连接')}</Button>}
        {session.status === 'ready' && session.account === data.user.name &&
          <Button variant="primary" size="sm" icon={<TerminalIcon />} onClick={() => display({ session })}>{t('打开终端')}</Button>}
        {session.status !== 'closed' && <Button variant="secondary-destructive" size="sm" icon={<TrashIcon />} onClick={async () => await ask(t('结束会话'), t('确认结束此会话？'), session.target) && act(session, 'close')}>{t('结束会话')}</Button>}
        {session.status === 'closed' && admin && session.record && <Button variant="secondary" size="sm" icon={<FileClockIcon />} onClick={() => act(session, 'replay')}>{t('录像回放')}</Button>}
      </div>
    </div>)}
    <Console view={view} token={token} close={() => display(undefined)} />
  </div></LayerCard></section>
}

function Console({ view, token, close }: { view?: View; token: string; close: () => void }) {
  const screen = useRef<HTMLDivElement>(null)
  const [status, setStatus] = useState(view?.frames ? t('录像回放') : t('正在连接…'))
  useEffect(() => {
    if (!view) return
    const activeView = view
    setStatus(activeView.frames ? t('录像回放') : t('正在连接…'))
    let stopped = false
    let dispose: (() => void) | undefined
    async function start() {
      const [{ Terminal }, { FitAddon }] = await Promise.all([import('@xterm/xterm'), import('@xterm/addon-fit'), import('@xterm/xterm/css/xterm.css')])
      if (stopped || !screen.current) return
      const palette = getComputedStyle(screen.current)
      const color = (name: string, fallback: string) => palette.getPropertyValue(name).trim() || fallback
      const term = new Terminal({ disableStdin: !!activeView.frames, scrollback: 1500, fontSize: 14,
        theme: {
          background: color('--color-kumo-base', '#111111'),
          foreground: color('--text-color-kumo-default', '#eeeeee'),
          cursor: color('--color-kumo-brand', '#4f9d7a'),
        } })
      const fit = new FitAddon()
      term.loadAddon(fit)
      term.open(screen.current)
      term.parser.registerOscHandler(52, () => true)
      const observer = new ResizeObserver(() => fit.fit())
      observer.observe(screen.current)
      fit.fit()
      term.focus()
      let ws: WebSocket | undefined
      let timer = 0
      dispose = () => { observer.disconnect(); clearTimeout(timer); ws?.close(); term.dispose() }
      const frames = activeView.frames
      if (frames) {
        let index = 0
        const play = () => {
          if (stopped) return
          const frame = frames[index++]
          if (!frame) return setStatus(t('已结束'))
          term.write(Uint8Array.from(atob(frame[1]), char => char.charCodeAt(0)))
          timer = window.setTimeout(play, Math.min(2000, (frames[index]?.[0] ?? frame[0]) - frame[0]))
        }
        play()
        return
      }
      const socket = new WebSocket(terminalUrl())
      ws = socket
      socket.binaryType = 'arraybuffer'
      socket.onopen = () => socket.send(JSON.stringify({ id: activeView.session.id, token }))
      let ready = false
      const failure = t('无法建立连接或权限已失效。请核对中继、授权、主机指纹与 SSH 服务。')
      socket.onclose = () => { if (!stopped) setStatus(ready ? t('已结束') : failure) }
      socket.onmessage = event => {
        if (stopped) return
        if (event.data instanceof ArrayBuffer) return term.write(new Uint8Array(event.data))
        ready = event.data === 'ready'
        if (!ready) return setStatus(failure)
        setStatus(t('会话中'))
        const resize = () => { if (socket.readyState === WebSocket.OPEN) socket.send(JSON.stringify([term.cols, term.rows])) }
        resize()
        term.onResize(resize)
        term.onData(value => { if (socket.readyState === WebSocket.OPEN) socket.send(new TextEncoder().encode(value)) })
      }
    }
    start().catch(() => setStatus(t('无法建立连接或权限已失效。请核对中继、授权、主机指纹与 SSH 服务。')))
    return () => { stopped = true; dispose?.() }
  }, [view, token])
  return <Modal open={!!view} onOpenChange={next => { if (!next) close() }}
    title={view?.session.target ?? t('网页终端')} size="xl">
    <div className="terminal-dialog">
      <div className="row spread"><span role="status">{status}</span><Button variant="ghost" size="xs" onClick={close}>{t('关闭')}</Button></div>
      <div ref={screen} className="terminal-screen" />
    </div>
  </Modal>
}
