import assert from 'node:assert/strict'
import { test } from 'node:test'

import { LocalAssistant, NotLinked } from '../src/page.ts'

const TOKEN = '00000000-0000-4000-8000-000000000000'
const options = {
  application: { name: 'Library', actions: [] },
  run: () => null,
  approve: async () => null,
  ask: async () => null,
}

test('a page without a service says it', async () => {
  // Nothing listens on this port.
  await assert.rejects(LocalAssistant.connect({ ...options, link: `1.${TOKEN}` }), NotLinked)
})

test('a link never leads to another computer', async t => {
  const socket = t.mock.method(globalThis, 'WebSocket')
  for (const host of ['1@evil.test', '1@evil。test', '1@localhost:2', '1/', '99999', '', 'wrong']) {
    await assert.rejects(LocalAssistant.connect({ ...options, link: `${host}.${TOKEN}` }), NotLinked)
  }
  assert.equal(socket.mock.callCount(), 0)
})
