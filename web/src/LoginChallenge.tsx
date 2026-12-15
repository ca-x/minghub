import { useLayoutEffect, useRef, useState } from 'react'
import { ClawCaptcha, TOY_META, type ToyId } from 'playcaptcha'
import 'playcaptcha/clawcaptcha.css'
import { apiBase } from './endpoint'
import { t } from './locale'

const toys: Record<ToyId, string> = {
  duck: '小鸭', bear: '小熊', panda: '熊猫', bunny: '兔子',
  dino: '恐龙', penguin: '企鹅', fox: '狐狸', frog: '青蛙',
  whale: '鲸鱼', cat: '小猫', puppy: '小狗', unicorn: '独角兽',
}

export default function LoginChallenge({ done }: { done: () => void }) {
  const [target] = useState(() => {
    const ids = Object.keys(TOY_META) as ToyId[]
    return ids[Math.floor(Math.random() * ids.length)]
  })
  const zh = document.documentElement.lang === 'zh-CN'
  const container = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    // PlayCaptcha uses fixed coordinates in a 380px playfield.
    const root = container.current!
    const observer = new ResizeObserver(([entry]) => {
      root.style.setProperty('--machine-scale', String(Math.min(1, entry.contentRect.width / 396)))
    })
    observer.observe(root.querySelector('.clawcap')!)
    return () => observer.disconnect()
  }, [])
  return <div ref={container}><ClawCaptcha target={target} onVerify={done}
    assetBase={new URL('../toys/', apiBase).href}
    title={zh ? '请抓取' + toys[target] : t('登录验证')} /></div>
}
