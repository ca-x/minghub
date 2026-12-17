import { Card } from 'animal-island-ui'
import { t } from './locale'

export function ClientGuide() {
  return <Card>
    <details>
      <summary>{t('客户端下载与接入')}</summary>
      <div className="stack">
        <ul>
          <li><a href="https://github.com/ca-x/minghub/releases?q=ming-v" target="_blank" rel="noopener noreferrer">{t('下载鸣台或 ming-cli')}</a>{t('。打开最新的 ming-v 发布，按设备系统和 CPU 架构选择附件。Android 调试包和未签名的 iOS 包仅供测试。')}</li>
          <li><a href="https://github.com/EasyTier/EasyTier/releases" target="_blank" rel="noopener noreferrer">{t('下载 EasyTier Core 或 GUI')}</a>{' · '}<a href="https://github.com/EasyTier-Pro/easytier-pro-app/releases" target="_blank" rel="noopener noreferrer">{t('下载 EasyTier Pro')}</a></li>
        </ul>
        <div>
          <strong>Arch Linux · AUR</strong>
          <ul>
            <li><a href="https://aur.archlinux.org/packages/ming-bin" target="_blank" rel="noopener noreferrer"><code>yay -S ming-bin</code></a>{' · '}{t('鸣台桌面版')} · x86_64</li>
            <li><a href="https://aur.archlinux.org/packages/ming-cli-bin" target="_blank" rel="noopener noreferrer"><code>yay -S ming-cli-bin</code></a>{' · '}{t('ming-cli 终端版')} · x86_64 / aarch64</li>
          </ul>
          <small>{t('AUR 的版本可能晚于 GitHub Releases。')}</small>
        </div>
        <ol>
          <li>{t('选中目标网络，打开「接入设备」。请有权限的成员把接入链接或 Token 私下发给设备使用者。')}</li>
          <li>{t('按客户端类型填写：')}
            <ul>
              <li><strong>{t('鸣台')}</strong>{t('。选择「鸣台 → 生成鸣台链接」，扫码或导入链接。设备无法访问控制台时，展开「TCP 接入」并导入完整链接。')}</li>
              <li><strong>Core / GUI</strong>{t('。选择「Core / GUI」，把完整链接填入「配置服务器」，或复制命令到终端运行。')}</li>
              <li><strong>EasyTier Pro</strong>{t('。选择「EasyTier Pro」，分别填写配置服务器地址和 Token。')}</li>
            </ul>
          </li>
          <li>{t('启动客户端后，在「设备列表」核对机器 ID 并批准。设备上线后，用另一台设备访问它的虚拟 IP，确认组网连通。')}</li>
        </ol>
        <small>{t('设备没有出现时，先检查设备能否访问配置服务器的 TCP 端口，默认是 22020。')}</small>
      </div>
    </details>
  </Card>
}
