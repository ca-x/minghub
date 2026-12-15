import test from 'node:test'
import assert from 'node:assert/strict'
import { peerNames } from '../src/relayPeers.ts'

const device = { network: 1, hostname: '办公电脑', status: 'approved', ip: '10.1.1.5' }
const route = { peer: 123456, ip: device.ip }

test('multiple transports resolve to the same device and CIDR routes also match', () => {
  const links = ['tcp', 'udp'].map((protocol) => ({ ...route, protocol }))
  const names = peerNames(1, [device], links)
  assert.deepEqual(
    links.map((link) => names.get(link.peer)),
    ['办公电脑', '办公电脑'],
  )
  assert.equal(peerNames(1, [device], [{ ...route, ip: device.ip + '/24' }]).get(route.peer), device.hostname)
})

test('incomplete or ambiguous data never labels an unrelated peer', () => {
  for (const devices of [
    [{ ...device, network: 2 }],
    [{ ...device, status: 'revoked' }],
    [device, device],
    [{ ...device, hostname: ' ' }],
  ])
    assert.equal(peerNames(1, devices, [route]).size, 0)
  assert.equal(peerNames(1, [device], [{ peer: 1 }, { peer: 2, ip: null }]).size, 0)
  assert.equal(peerNames(1, [device], [route, { ...route, ip: '10.1.1.6' }]).size, 0)
})
