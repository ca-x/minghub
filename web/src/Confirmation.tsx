import { Button, Modal } from 'animal-island-ui'
import { createContext, useContext, useRef, useState, type ReactNode } from 'react'

type Ask = (action: string, message: string, target?: string, danger?: boolean) => Promise<boolean>
type Request = {
  action: string
  message: string
  target?: string
  danger: boolean
  resolve: (accepted: boolean) => void
  trigger: Element | null
}
const Context = createContext<Ask>(async () => false)
export const useConfirmation = () => useContext(Context)

export function Confirmations({ children, cancel }: { children: ReactNode; cancel: string }) {
  const [current, show] = useState<Request>()
  const active = useRef<Request | null>(null)
  const ask: Ask = (action, message, target, danger = true) =>
    new Promise((resolve) => {
      if (active.current) return resolve(false)
      active.current = { action, message, target, danger, resolve, trigger: document.activeElement }
      show(active.current)
    })
  function finish(accepted: boolean) {
    if (!current || current !== active.current) return
    active.current = null
    show(undefined)
    current.resolve(accepted)
    const trigger = current.trigger
    if (trigger instanceof HTMLElement) requestAnimationFrame(() => trigger.focus())
  }
  return <Context.Provider value={ask}>
    {children}
    {current && <Modal open title={current.action} typewriter={false} width="min(440px, 92vw)"
      onClose={() => finish(false)} footer={<div className="row">
        <Button htmlType="button" autoFocus onClick={() => finish(false)}>{cancel}</Button>
        <Button htmlType="button" danger={current.danger} type={current.danger ? 'default' : 'primary'}
          onClick={() => finish(true)}>{current.action}</Button>
      </div>}>
      <div className="stack" style={{ overflowWrap: 'anywhere' }}>
        {current.target && <strong>{current.target}</strong>}
        <span>{current.message}</span>
      </div>
    </Modal>}
  </Context.Provider>
}
