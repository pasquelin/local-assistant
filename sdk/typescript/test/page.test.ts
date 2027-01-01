import assert from 'node:assert/strict'
import { test } from 'node:test'

import { LocalAssistant, NotLinked } from '../src/page.ts'

const options = {
  application: { name: 'Library', actions: [] },
  run: () => null,
  approve: async () => null,
  ask: async () => null,
}

test('a page without a service says it', async () => {
  // Nothing listens on this port.
  for (const link of ['1.token', 'wrong']) {
    await assert.rejects(LocalAssistant.connect({ ...options, link }), NotLinked)
  }
})
