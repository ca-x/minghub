import { useEffect, useState } from 'react'
import { apiBase } from './endpoint'

const key = 'retry:' + apiBase.href
export function useLoginGuard() {
  const [until, setUntil] = useState(() => Number(sessionStorage.getItem(key)) || 0)
  const [verified, verify] = useState(false)
  const [now, tick] = useState(Date.now)
  const remaining = Math.ceil((until - now) / 1000)
  // PlayCaptcha is local UI friction. The server always enforces Retry-After.
  // Allow keyboard and assistive technology users to wait instead.
  const challenge = !verified && remaining > -30
  const blocked = challenge || remaining > 0
  useEffect(() => {
    if (!blocked) {
      sessionStorage.removeItem(key)
      return
    }
    const timer = setInterval(() => tick(Date.now()), 500)
    return () => clearInterval(timer)
  }, [blocked])
  function start(seconds: number) {
    const time = Date.now()
    const deadline = time + seconds * 1000
    sessionStorage.setItem(key, String(deadline))
    tick(time)
    verify(false)
    setUntil(deadline)
  }
  return { challenge, blocked, remaining, start, done: () => verify(true) }
}
