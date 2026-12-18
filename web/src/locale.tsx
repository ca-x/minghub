import { useConfirmation } from './Confirmation'
import { useEffect, useState } from 'react'
import { Button } from '@cloudflare/kumo/components/button'
import { Radio } from '@cloudflare/kumo/components/radio'
import { GlobeIcon, MonitorIcon, MoonIcon, PaletteIcon, SunIcon } from './icons'
import { messages } from './messages'
import { Modal } from './ui'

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
  删除设备: 'Moved device to deleted devices',
  更新策略: 'Updated policy',
  更新配置: 'Updated configuration',
  轮换接入密钥: 'Rotated key',
  新建成员: 'Added member',
  移除成员: 'Removed member',
  永久删除设备: 'Permanently deleted device',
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

const themes = ['system', 'light', 'dark'] as const
type ThemePreference = (typeof themes)[number]
const palettes = [
  { id: 'forest', label: '原版', hint: '柔和森林绿' },
  { id: 'kumo', label: 'Kumo 默认', hint: '官方中性灰与品牌蓝' },
  { id: 'fedramp', label: 'FedRAMP', hint: '高对比石板蓝与浅色边框' },
  { id: 'geek', label: '极客', hint: '深墨终端绿' },
  { id: 'industrial', label: '工业', hint: '石墨钢灰与警示橙' },
  { id: 'quiet', label: '素雅', hint: '冷灰瓷白低饱和' },
  { id: 'calm', label: '静谧', hint: '深海墨蓝与雾蓝' },
] as const
type PaletteId = (typeof palettes)[number]['id']
const paletteIds = palettes.map((item) => item.id)
const system = window.matchMedia('(prefers-color-scheme: dark)')

function storedTheme(): ThemePreference {
  const value = localStorage.getItem('theme')
  return themes.includes(value as ThemePreference) ? (value as ThemePreference) : 'system'
}

function storedPalette(): PaletteId {
  const value = localStorage.getItem('palette')
  return paletteIds.includes(value as PaletteId) ? (value as PaletteId) : 'forest'
}

function applyTheme() {
  const preference = storedTheme()
  const dark = preference === 'dark' || (preference !== 'light' && system.matches)
  const palette = storedPalette()
  const root = document.documentElement
  root.dataset.theme = palette === 'fedramp' ? 'fedramp' : 'kumo'
  root.dataset.mode = dark ? 'dark' : 'light'
  root.dataset.palette = palette
  const meta = document.querySelector<HTMLMetaElement>('meta[name="color-scheme"]')
  if (meta) meta.content = preference === 'dark' ? 'dark' : preference === 'light' ? 'light' : 'light dark'
}
applyTheme()
system.addEventListener('change', applyTheme)
window.addEventListener('storage', applyTheme)

export function Preferences() {
  const ask = useConfirmation()
  const [open, setOpen] = useState(false)
  const [theme, setTheme] = useState<ThemePreference>(storedTheme)
  const [palette, setPalette] = useState<PaletteId>(storedPalette)
  useEffect(() => {
    const sync = () => {
      setTheme(storedTheme())
      setPalette(storedPalette())
      applyTheme()
    }
    window.addEventListener('storage', sync)
    return () => window.removeEventListener('storage', sync)
  }, [])
  const languageLabel = english ? '切换至简体中文' : 'Switch to English'
  const chooseTheme = (next: ThemePreference) => {
    setTheme(next)
    localStorage.setItem('theme', next)
    applyTheme()
  }
  const choosePalette = (next: PaletteId) => {
    setPalette(next)
    localStorage.setItem('palette', next)
    applyTheme()
  }
  return (
    <div className="preferences">
      <Button
        variant="ghost"
        shape="square"
        icon={<GlobeIcon />}
        aria-label={languageLabel}
        title={languageLabel}
        onClick={async () => {
          if (
            document.querySelector('textarea') &&
            !await ask(languageLabel,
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
        variant="ghost"
        shape="square"
        icon={<PaletteIcon />}
        aria-label={t('外观设置')}
        title={t('外观设置')}
        onClick={() => setOpen(true)}
      />
      <Modal
        open={open}
        onOpenChange={setOpen}
        title={t('外观')}
        size="sm"
        footer={
          <div className="row spread appearance-footer">
            <small>{t('主题和明暗模式保存在此浏览器中。')}</small>
            <Button variant="secondary" onClick={() => setOpen(false)}>{t('关闭')}</Button>
          </div>
        }
      >
        <div className="appearance-body">
          <Radio.Group
            legend={t('配色主题')}
            orientation="vertical"
            appearance="card"
            value={palette}
            onValueChange={(value) => choosePalette(value as PaletteId)}
          >
            {palettes.map((item) => (
              <Radio.Item
                key={item.id}
                value={item.id}
                label={
                  <span className="theme-choice">
                    <span className="theme-swatch" data-palette={item.id} aria-hidden="true" />
                    <span>{t(item.label)}</span>
                  </span>
                }
                description={t(item.hint)}
              />
            ))}
          </Radio.Group>
          <Radio.Group
            legend={t('明暗模式')}
            orientation="horizontal"
            appearance="segmented"
            value={theme}
            onValueChange={(value) => chooseTheme(value as ThemePreference)}
          >
            <Radio.Item value="system" label={<span className="mode-choice"><MonitorIcon />{t('跟随系统')}</span>} />
            <Radio.Item value="light" label={<span className="mode-choice"><SunIcon />{t('浅色')}</span>} />
            <Radio.Item value="dark" label={<span className="mode-choice"><MoonIcon />{t('深色')}</span>} />
          </Radio.Group>
        </div>
      </Modal>
    </div>
  )
}
