import { t } from './locale'
import type { Device, Network, Overview } from './types'

export const roles: Record<string, string> = {
  admin: t('管理员'),
  viewer: t('只读成员'),
  operator: t('运维成员'),
  owner: t('独立工作区'),
}
export function fileCapacity(size: number) {
  const GiB = 1024 ** 3
  return size >= GiB ? `${(size / GiB).toLocaleString(undefined, { maximumFractionDigits: 1 })} GiB`
    : `${Math.floor(size / 1024 ** 2).toLocaleString()} MiB`
}
export const zones = ['UTC', ...(Intl.supportedValuesOf?.('timeZone') ?? ['Asia/Shanghai','Asia/Tokyo','Europe/London','America/New_York'])]
let zone = localStorage.getItem('displayZone') ?? 'system'
if (!zones.includes(zone)) zone = 'system'
export const displayZone = () => zone
export function changeZone(value: string) {
  localStorage.setItem('displayZone', value)
  zone = value
}
export const date = (seconds: number, timeOnly = false) => {
  const value = new Date(seconds * 1000)
  const options = { hour12: false, timeZone: zone === 'system' ? undefined : zone }
  return timeOnly ? value.toLocaleTimeString(document.documentElement.lang, options) : value.toLocaleString(document.documentElement.lang, options)
}
const relativeFormat = new Intl.RelativeTimeFormat(document.documentElement.lang, { numeric: 'auto', style: 'short' })
export const relativeTime = (seconds: number, now: number) => {
  const diff = Math.max(0, now - seconds)
  if (diff < 60) return relativeFormat.format(-Math.round(diff), 'second')
  if (diff < 3600) return relativeFormat.format(-Math.round(diff / 60), 'minute')
  if (diff < 86400) return relativeFormat.format(-Math.round(diff / 3600), 'hour')
  return relativeFormat.format(-Math.round(diff / 86400), 'day')
}
export const pages = [t('网络与设备'), t('中继监控'), t('工作区成员'), t('审计日志'), t('关于'), t('个人设置'), t('服务穿透'), t('跨网互通')]
export const online = (data: Overview, node: Device) => data.now - node.seen < 20

export function numericIp(value: string): bigint | undefined {
  let address = value.split('%')[0]
  if (!address.includes(':')) {
    const parts = address.split('.')
    if (parts.length !== 4 || parts.some(part => !/^\d{1,3}$/.test(part) || Number(part) > 255)) return
    return parts.reduce((result, part) => (result << 8n) | BigInt(Number(part)), 0n)
  }
  if (address.includes('.')) {
    const split = address.lastIndexOf(':')
    const ipv4 = numericIp(address.slice(split + 1))
    if (ipv4 === undefined) return
    address = `${address.slice(0, split)}:${(ipv4 >> 16n).toString(16)}:${(ipv4 & 0xffffn).toString(16)}`
  }
  const halves = address.split('::')
  if (halves.length > 2) return
  const left = halves[0] ? halves[0].split(':') : []
  const right = halves[1] ? halves[1].split(':') : []
  const missing = 8 - left.length - right.length
  if ((halves.length === 1 && missing !== 0) || (halves.length === 2 && missing < 1)) return
  const parts = [...left, ...Array(halves.length === 2 ? missing : 0).fill('0'), ...right]
  if (parts.length !== 8 || parts.some(part => !/^[\da-f]{1,4}$/i.test(part))) return
  return parts.reduce((result, part) => (result << 16n) | BigInt(parseInt(part, 16)), 0n)
}

export function compareIp(left: string, right: string): number {
  const a = numericIp(left)
  const b = numericIp(right)
  if (a !== undefined && b !== undefined) return a < b ? -1 : a > b ? 1 : 0
  if (a !== undefined) return -1
  if (b !== undefined) return 1
  return left.localeCompare(right, undefined, { numeric: true })
}

export function dnsName(data: Overview, net: Network, node: Device) {
  if (data.tier < 2 || node.status !== 'approved') return ''
  const policy = (id: string) => JSON.parse(data.policies.find(row => row.target === id)?.body ?? '{}')
  const fields = { ...policy(String(net.id)), ...policy(node.id) }
  if (fields.enable_magic_dns !== true) return ''
  const domain = data.tier === 3 ? fields.dns?.domain || 'et.net' : 'et.net'
  const host = fields.hostname || node.hostname
  return host ? `${host}.${domain.replace(/\.$/, '')}` : ''
}
