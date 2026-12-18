import { Button } from '@cloudflare/kumo/components/button'
import { t } from './locale'

type Fields = Record<string, unknown>

export function PolicyDiff({ current, saved, update }: { current: Fields; saved: Fields; update: (patch: Fields) => void }) {
  const keys = [...new Set([...Object.keys(current), ...Object.keys(saved)])].filter(key => JSON.stringify(current[key]) !== JSON.stringify(saved[key]))
  return <details className="field-diff disclosure">
    <summary>{t('字段差异')} · {keys.length}</summary>
    <div className="stack disclosure-body">
      {keys.map(key => <div className="snapshot stack" key={key}>
        <strong>{key}</strong><small>{t('当前值')} · {JSON.stringify(current[key]) ?? t('未设置')}</small>
        <small>{t('历史值')} · {JSON.stringify(saved[key]) ?? t('未设置')}</small>
        <Button variant="secondary" size="sm" onClick={() => update({ [key]: saved[key] })}>{t('仅将此字段载入草稿')}</Button>
      </div>)}
    </div>
  </details>
}
