import { useState } from 'react'
import { Button } from 'animal-island-ui'
import { GlobeIcon, MonitorIcon, MoonIcon, SunIcon } from 'naive-icons'
import { messages } from './messages'

const english = (localStorage.getItem('language') ?? navigator.language).startsWith('en')
export const t = (key: keyof typeof messages) => (english ? messages[key] : key)
document.documentElement.lang = english ? 'en' : 'zh-CN'
export const brand = english ? 'MingHub' : '鸣枢'
document.title = `${brand} · ${english ? 'EasyTier console' : 'EasyTier 控制台'}`

const actions: Record<string, string> = {
  '添加 WireGuard 客户端': 'Added WireGuard client',
  '恢复 WireGuard 客户端': 'Resumed WireGuard client',
  '撤销 WireGuard 客户端': 'Revoked WireGuard client',
  '查看 WireGuard 配置': 'Viewed WireGuard configuration',
  重新下发配置: 'Resent configuration',
  '申请 SSH 会话': 'Requested SSH session',
  '批准 SSH 会话': 'Approved SSH session',
  '关闭 SSH 会话': 'Closed SSH session',
  '连接 SSH 会话': 'Connecting SSH session',
  '结束 SSH 会话': 'Ended SSH session',
  '回放 SSH 会话': 'Replayed SSH session',
  '签发 SSH 证书': 'Issued SSH certificate',
  启用服务穿透: 'Enabled service tunnel',
  停用服务穿透: 'Disabled service tunnel',
  删除服务穿透: 'Removed service tunnel',
  更新中继地址: 'Updated relay address',
  更新个人资料: 'Updated profile',
  导入授权: 'Imported license',
  '授权 Pro 客户端': 'Authorized Pro client',
  '拒绝 Pro 客户端': 'Denied Pro client',
  '查看 Pro 接入密钥': 'Viewed Pro enrollment key',
  '签发 Pro 接入密钥': 'Issued Pro enrollment key',
  'Pro 加入网络': 'Pro joined network',
  登录: 'Signed in',
  修改密码: 'Changed password',
  查看接入密钥: 'Viewed access key',
  创建网络: 'Created network',
  删除网络: 'Deleted network',
  分配地址: 'Assigned IP',
  批准设备: 'Approved device',
  更新设备备注: 'Updated device note',
  更新工作区名称: 'Updated workspace name',
  撤销设备: 'Revoked device',
  更新策略: 'Updated policy',
  更新配置: 'Updated configuration',
  轮换接入密钥: 'Rotated key',
  新建成员: 'Added member',
  移除成员: 'Removed member',
}
export function auditEvent(event: string) {
  if (!english) return event
  const [action, ...detail] = event.split('：')
  if (!Object.hasOwn(actions, action)) return event
  const value = detail.join('：')
  return (
    actions[action] +
    (value ? ': ' + (action === '更新策略' ? value.replace('版本', 'revision') : value) : '')
  )
}

const themes = ['system', 'light', 'dark']
const system = window.matchMedia('(prefers-color-scheme: dark)')
function applyTheme() {
  const preference = localStorage.getItem('theme')
  const dark = preference === 'dark' || (preference !== 'light' && system.matches)
  document.documentElement.dataset.theme = dark ? 'dark' : 'light'
}
applyTheme()
system.addEventListener('change', applyTheme)

export function Preferences() {
  const [theme, setTheme] = useState(
    Math.max(0, themes.indexOf(localStorage.getItem('theme') ?? 'system')),
  )
  const ThemeIcon = [MonitorIcon, SunIcon, MoonIcon][theme]
  const languageLabel = english ? '切换至简体中文' : 'Switch to English'
  const themeNames = english ? ['System', 'Light', 'Dark'] : ['跟随系统', '浅色', '深色']
  const next = themeNames[(theme + 1) % themes.length]
  const themeLabel = english ? `${themeNames[theme]} theme. Switch to ${next}` : `当前主题：${themeNames[theme]}，切换至${next}`
  return (
    <div className="row preferences">
      <Button
        icon={<GlobeIcon />}
        aria-label={languageLabel}
        title={languageLabel}
        onClick={() => {
          if (
            document.querySelector('textarea') &&
            !confirm(
              english
                ? 'Switching languages reloads the page and discards unsaved edits. Continue?'
                : '切换语言将重新加载页面，未保存的内容会丢失。继续？',
            )
          )
            return
          localStorage.setItem('language', english ? 'zh-CN' : 'en')
          location.reload()
        }}
      />
      <Button
        icon={<ThemeIcon />}
        aria-label={themeLabel}
        title={themeLabel}
        onClick={() => {
          const next = (theme + 1) % themes.length
          setTheme(next)
          localStorage.setItem('theme', themes[next])
          applyTheme()
        }}
      />
    </div>
  )
}
