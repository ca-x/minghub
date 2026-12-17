type Device = { network: number; status: string; hostname: string; displayName?: string; ip: string }
type Route = { peer: number; ip?: string | null }

export function peerNames(network: number, devices: Device[], routes: Route[]) {
  // A peer can have several transports. Resolve it once, never by its advertised hostname.
  const names = new Map<string, string>()
  for (const d of devices) {
    if (d.network === network && d.status === 'approved' && d.ip)
      names.set(d.ip, names.has(d.ip) ? '' : (d.displayName || d.hostname).trim())
  }
  const addresses = new Map<number, string>()
  for (const { peer, ip } of routes) {
    if (!ip) continue
    const address = ip.split('/')[0]
    addresses.set(peer, addresses.has(peer) && addresses.get(peer) !== address ? '' : address)
  }
  const peers = new Map<number, string>()
  for (const [peer, ip] of addresses) {
    const name = names.get(ip)
    if (name) peers.set(peer, name)
  }
  return peers
}
