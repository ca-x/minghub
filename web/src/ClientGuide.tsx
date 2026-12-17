import { Button, Modal, Tabs } from 'animal-island-ui'
import { ArrowUpRightIcon, BookOpenIcon, DownloadIcon } from 'naive-icons'
import { useState } from 'react'
import { t } from './locale'

export function ClientGuide() {
  const [open, setOpen] = useState(false)
  const title = t('客户端下载与接入')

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

  return <>
    <Button className="client-guide-trigger" type="text" icon={<BookOpenIcon aria-hidden="true" />}
      aria-label={title} aria-haspopup="dialog" title={title} onClick={() => setOpen(true)} />
    <Modal open={open} onClose={() => setOpen(false)} className="client-guide" variant="default"
      title={title} width={680} typewriter={false}
      footer={<Button onClick={() => setOpen(false)}>{t('关闭')}</Button>}>
      <Tabs className="client-guide-tabs" aria-label={t('客户端类型')} shadow={false}
        items={clients.map(client => ({
          key: client.key,
          label: client.label,
          children: <div className="client-guide-content">
            <section className="client-guide-install">
              <a className="client-guide-download" href={client.href} target="_blank" rel="noopener noreferrer">
                <DownloadIcon aria-hidden="true" />
                {client.download}
                <ArrowUpRightIcon aria-hidden="true" />
              </a>
              {client.key === 'ming' && <>
                <p>{t('在最新的 ming-v 发布中按系统和架构选包。Android 调试包和未签名的 iOS 包仅供测试。')}</p>
                <div className="client-guide-aur">
                  <h3>Arch Linux · AUR</h3>
                  <ul>
                    {[
                      { name: 'ming-bin', label: t('鸣台桌面版'), arch: 'x86_64' },
                      { name: 'ming-cli-bin', label: t('ming-cli 终端版'), arch: 'x86_64 / aarch64' },
                    ].map(pkg => <li key={pkg.name}>
                      <span>{pkg.label}<small>{pkg.arch}</small></span>
                      <a href={`https://aur.archlinux.org/packages/${pkg.name}`} target="_blank" rel="noopener noreferrer">
                        <code>yay -S {pkg.name}</code>
                        <ArrowUpRightIcon aria-hidden="true" />
                      </a>
                    </li>)}
                  </ul>
                  <p>{t('AUR 的版本可能晚于 GitHub Releases。')}</p>
                </div>
              </>}
            </section>
            <section className="client-guide-setup">
              <h3>{t('接入步骤')}</h3>
              <ol>
                <li>{t('选中目标网络，打开「接入设备」。请私下分享接入链接或 Token。')}</li>
                <li>{client.setup}{client.fallback && <p>{client.fallback}</p>}</li>
                <li>{t('启动客户端，在「设备列表」核对机器 ID 并批准。设备上线后，从另一台设备验证虚拟 IP 是否可达。')}</li>
              </ol>
              <p>{t('设备没有出现时，先检查设备能否访问配置服务器的 TCP 端口，默认是 22020。')}</p>
            </section>
          </div>,
        }))} />
    </Modal>
  </>
}
