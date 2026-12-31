// A real link to the real program, without a model: `cargo build` first.
import assert from 'node:assert/strict'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { after, before, test } from 'node:test'

import { type Options, LocalAssistant, MissingModels } from '../src/index.ts'

const root = path.join(import.meta.dirname, '../../..')
const program = process.env.LOCAL_ASSISTANT ?? path.join(root, 'target/debug/local-assistant')
let folder = ''
let options: Options

before(async () => {
  folder = await mkdtemp(path.join(tmpdir(), 'local-assistant-'))
  options = {
    program,
    application: { name: 'Little Library' },
    settings: { models: { folder }, locked: ['models.folder'] },
    run: () => null,
    approve: async () => null,
    ask: async () => null,
  }
})
after(() => rm(folder, { recursive: true }))

test('lists the models, and tells which ones are missing', async () => {
  const assistant = await LocalAssistant.start(options)
  try {
    const models = await assistant.models()
    assert.ok(models.some(model => model.isChosen && !model.isPresent && model.bytes > 0))
    await assert.rejects(assistant.open(), (error: unknown) => {
      assert.ok(error instanceof MissingModels)
      assert.deepEqual(error.models.map(model => model.role).toSorted(), ['conversation', 'meaning'])
      return true
    })
    await assert.rejects(assistant.ask('Hello'), /open\(\) first/)
    await assert.rejects(assistant.downloadModel('unknown'))
  } finally {
    await assistant.close()
  }
})

test('tells that the program does not exist or refuses the settings', async () => {
  await assert.rejects(LocalAssistant.start({ ...options, program: path.join(folder, 'absent') }), /ENOENT/)
  await assert.rejects(LocalAssistant.start({ ...options, settings: { colour: 'red' } }))
})
