import { Button } from '@cloudflare/kumo/components/button'
import { Tabs } from '@cloudflare/kumo/components/tabs'
import { useEffect, useRef, useState } from 'react'
import { ArrowUpRightIcon, BookOpenIcon, CheckIcon, CopyIcon, DownloadIcon } from './icons'
import { t } from './locale'
import { Modal } from './ui'

async function writeClipboard(text: string) {
  if (navigator.clipboard?.writeText) {
    try { await navigator.clipboard.writeText(text); return true } catch { /* fall back below */ }
  }
  const area = document.createElement('textarea')
  area.value = text
  area.setAttribute('readonly', '')
  area.style.position = 'fixed'
  area.style.opacity = '0'
  document.body.appendChild(area)
  area.select()
  let ok = false
  try { ok = document.execCommand('copy') } catch { ok = false }
  area.remove()
  return ok
}

export function ClientGuide() {
  const [open, setOpen] = useState(false)
  const [tab, setTab] = useState('ming')
  const [copied, setCopied] = useState('')
  const timer = useRef<number | undefined>(undefined)
  const content = useRef<HTMLDivElement>(null)
  const title = t('客户端下载与接入')
  useEffect(() => () => clearTimeout(timer.current), [])

  function copyCommand(command: string, key: string) {
    void writeClipboard(command).then(ok => {
      if (!ok) return
      setCopied(key)
      clearTimeout(timer.current)
      timer.current = window.setTimeout(() => setCopied(''), 1600)
    })
  }

  const clients = [
    {
      key: 'ming',
      label: t('鸣台'),
      download: t('下载鸣台或 ming-cli'),
      href: 'https://github.com/ca-x/minghub/releases?q=ming-v',
      setup: t('在「鸣台」中生成接入链接。用鸣台扫码，或把链接导入桌面端或 ming-cli。'),
      fallback: t('设备无法访问控制台时，展开「TCP 接入」并导入完整链接。'),
    },
    {
      key: 'core',
      label: 'Core / GUI',
      download: t('下载 EasyTier Core 或 GUI'),
      href: 'https://github.com/EasyTier/EasyTier/releases',
      setup: t('选择「Core / GUI」，把完整链接填入「配置服务器」，或复制命令到终端运行。'),
    },
    {
      key: 'pro',
      label: 'EasyTier Pro',
      download: t('下载 EasyTier Pro'),
      href: 'https://github.com/EasyTier-Pro/easytier-pro-app/releases',
      setup: t('选择「EasyTier Pro」，分别填写配置服务器地址和 Token。'),
    },
  ]

  const active = clients.find(client => client.key === tab) ?? clients[0]
  return <>
    <Button className="client-guide-trigger" variant="ghost" shape="square" icon={<BookOpenIcon />}
      aria-label={title} title={title} onClick={() => setOpen(true)} />
    <Modal open={open} onOpenChange={setOpen} title={title} size="lg">
      <div className="client-guide">
        <Tabs className="client-guide-tabs" aria-label={t('客户端类型')} variant="segmented"
          tabs={clients.map(client => ({ value: client.key, label: client.label }))}
          value={active.key} onValueChange={value => { setTab(String(value)); content.current?.scrollTo({ top: 0 }) }} />
        <div className="client-guide-content" ref={content}>
            <section className="client-guide-install">
              <a className="client-guide-download" href={active.href} target="_blank" rel="noopener noreferrer">
                <DownloadIcon />
                {active.download}
                <ArrowUpRightIcon />
              </a>
              {active.key === 'ming' && <>
                <p>{t('在最新的 ming-v 发布中按系统和架构选包。Android 调试包和未签名的 iOS 包仅供测试。')}</p>
                <div className="client-guide-aur">
                  <h3>Arch Linux · AUR</h3>
                  <ul>
                    {[
                      { name: 'ming-bin', label: t('鸣台桌面版'), arch: 'x86_64' },
                      { name: 'ming-cli-bin', label: t('ming-cli 终端版'), arch: 'x86_64 / aarch64' },
                    ].map(pkg => <li key={pkg.name}>
                      <span>{pkg.label}<small>{pkg.arch}</small></span>
                      <div className="client-guide-cmd">
                        <code>yay -S {pkg.name}</code>
                        <Button variant="ghost" shape="square" size="xs"
                          icon={copied === pkg.name ? <CheckIcon /> : <CopyIcon />}
                          aria-label={copied === pkg.name ? t('已复制') : `${t('复制命令')} ${pkg.name}`}
                          title={copied === pkg.name ? t('已复制') : t('复制命令')}
                          onClick={() => copyCommand(`yay -S ${pkg.name}`, pkg.name)} />
                        <a href={`https://aur.archlinux.org/packages/${pkg.name}`} target="_blank" rel="noopener noreferrer"
                          aria-label={pkg.name} title="AUR">
                          <ArrowUpRightIcon />
                        </a>
                      </div>
                    </li>)}
                  </ul>
                  <p>{t('AUR 的版本可能晚于 GitHub Releases。')}</p>
                </div>
              </>}
              <span className="sr-only" aria-live="polite">{copied ? `${t('已复制')} ${copied}` : ''}</span>
            </section>
            <section className="client-guide-setup">
              <h3>{t('接入步骤')}</h3>
              <ol>
                <li>{t('选中目标网络，打开「接入设备」。请私下分享接入链接或 Token。')}</li>
                <li>{active.setup}{active.fallback && <p>{active.fallback}</p>}</li>
                <li>{t('启动客户端，在「设备列表」核对机器 ID 并批准。设备上线后，从另一台设备验证虚拟 IP 是否可达。')}</li>
              </ol>
              <p>{t('设备没有出现时，先检查设备能否访问配置服务器的 TCP 端口，默认是 22020。')}</p>
            </section>
          </div>
      </div>
    </Modal>
  </>
}
