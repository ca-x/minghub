import { createContext, useContext, useRef, useState, type ReactNode } from 'react'
import { Modal } from './ui'

type Ask = (action: string, message: string, target?: string, danger?: boolean) => Promise<boolean>
type Request = {
  action: string
  message: string
  target?: string
  danger: boolean
  resolve: (accepted: boolean) => void
}
const Context = createContext<Ask>(async () => false)
export const useConfirmation = () => useContext(Context)

export function Confirmations({ children, cancel }: { children: ReactNode; cancel: string }) {
  const [current, show] = useState<Request>()
  const active = useRef<Request | null>(null)
  const ask: Ask = (action, message, target, danger = true) =>
    new Promise((resolve) => {
      if (active.current) return resolve(false)
      active.current = { action, message, target, danger, resolve }
      show(active.current)
    })
  function finish(accepted: boolean) {
    if (!current || current !== active.current) return
    active.current = null
    show(undefined)
    current.resolve(accepted)
  }
  return (
    <Context.Provider value={ask}>
      {children}
      <Modal
        open={!!current}
        onOpenChange={(next) => {
          if (!next) finish(false)
        }}
        title={current?.action ?? ''}
        dismissLabel={cancel}
        action={current ? {
          label: current.action,
          variant: current.danger ? 'destructive' : 'primary',
          onClick: () => finish(true),
        } : undefined}
      >
        <div className="confirm-body">
          {current?.target ? <strong>{current.target}</strong> : null}
          <p>{current?.message ?? ''}</p>
        </div>
      </Modal>
    </Context.Provider>
  )
}
