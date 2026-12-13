const base = document.querySelector<HTMLMetaElement>('meta[name="minghub-base"]')?.content || '/'

export const apiBase = new URL(`${base}api/`, location.origin)

export function apiUrl(path: string): string {
  return new URL(path, apiBase).href
}

export function terminalUrl(): string {
  const url = new URL('ssh/stream', apiBase)
  url.protocol = location.protocol === 'https:' ? 'wss:' : 'ws:'
  return url.href
}
