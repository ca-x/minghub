import assert from 'node:assert/strict'
import test from 'node:test'
import { rate } from '../src/traffic.ts'

test('byte rates use elapsed seconds and keep idle distinct from missing samples', () => {
  assert.equal(rate(1124, 100, 4), 256)
  assert.equal(rate(5, 5, 5), 0)
  assert.equal(rate(null, 100, 5), null)
  assert.equal(rate(100, undefined, 5), null)
})

test('counter reset, stale data and invalid intervals need a new baseline', () => {
  assert.equal(rate(0, 100, 5), null)
  for (const elapsed of [-1, 0, 13]) assert.equal(rate(100, 0, elapsed), null)
})
