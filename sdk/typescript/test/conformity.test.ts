// Plays each case of `sdk/conformity`: `cargo build -p local-assistant-replay` first.
import assert from 'node:assert/strict'
import { once } from 'node:events'
import { mkdtemp, readFile, readdir, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { after, before, test } from 'node:test'

import {
  type Application,
  type Approval,
  type AssistantEvent,
  type Json,
  LocalAssistant,
  type McpServer,
  MissingModels,
  OnlineNotAccepted,
  type Progress,
  type Question,
  type Values,
} from '../src/index.ts'

type Call = { call: string; with?: string; gives?: Json; fails?: string; missing?: string[]; online?: Json; key?: string }
type Reply<T> = { during?: Call[]; gives?: T | null; fails?: string; waits?: boolean; isWrong?: boolean }
type Case = {
  about: string
  application: Application
  servers?: McpServer[]
  start?: { fails: string }
  calls: Call[]
  run?: { action: string; values: Values; gives?: Json; fails?: string }[]
  approve?: (Reply<Values> & { card: Approval })[]
  ask?: (Reply<string[][]> & { questions: Question[] })[]
  events?: AssistantEvent[]
  progress?: Progress[]
}

const root = path.join(import.meta.dirname, '../../..')
const suffix = process.platform === 'win32' ? '.exe' : ''
const program = path.join(root, `target/debug/local-assistant-replay${suffix}`)
const folder = path.join(root, 'sdk/conformity')
let reports = ''

before(async () => {
  reports = await mkdtemp(path.join(tmpdir(), 'local-assistant-'))
})
after(() => rm(reports, { recursive: true }))

const start = (own: Case, file: string, problems: unknown[]) => {
  const events: AssistantEvent[] = []
  const progress: Progress[] = []
  const errors: string[] = []
  // An assertion inside a card is only a no for the assistant: keep it for the end.
  const same = (given: unknown, expected: unknown) => {
    try {
      assert.deepEqual(given, expected)
    } catch (error) {
      problems.push(error)
    }
  }
  const next = <T>(list: T[] | undefined): T => {
    const first = list?.shift()
    if (!first) problems.push(new Error('a message that the case does not expect'))
    return first as T
  }
  let assistant: LocalAssistant
  const call = async ({ call: name, with: value = '', gives, fails, missing, online, key }: Call): Promise<void> => {
    const calls: { [name: string]: () => Promise<unknown> } = {
      open: () => assistant.open(),
      ask: () => assistant.ask(value),
      stop: () => assistant.stop(),
      close: () => assistant.close(),
      resume: () => assistant.resume(value),
      conversations: () => assistant.conversations(),
      deleteConversation: () => assistant.deleteConversation(value),
      useModel: () => assistant.useModel(value),
      models: () => assistant.models(),
      downloadModel: () => assistant.downloadModel(value),
      stopDownload: () => assistant.stopDownload(value),
      removeModel: () => assistant.removeModel(value),
      acceptOnline: () => assistant.acceptOnline(value, key),
      refuseOnline: () => assistant.refuseOnline(),
    }
    try {
      const given = await calls[name]?.()
      same(fails ?? missing ?? online, undefined)
      same(given ?? null, gives ?? null)
    } catch (error) {
      if (missing && error instanceof MissingModels) same(error.models.map(model => model.id), missing)
      else if (online && error instanceof OnlineNotAccepted) same(error.warning, online)
      else if (fails === undefined || !String(error).includes(fails)) problems.push(error)
    }
  }
  const reply = async <T>({ during = [], gives, fails, waits }: Reply<T>, signal: AbortSignal): Promise<T | null> => {
    for (const own of during) await call(own)
    if (waits && !signal.aborted) await once(signal, 'abort', { signal: AbortSignal.timeout(5_000) })
    if (fails) throw new Error(fails)
    return gives ?? null
  }
  const started = LocalAssistant.start({
    program,
    application: own.application,
    settings: { replay: file, report: path.join(reports, path.basename(file)) },
    ...(own.servers && { mcpServers: own.servers }),
    run: (action, values) => {
      const step = next(own.run)
      same({ action, values }, { action: step.action, values: step.values })
      if (step.fails) throw new Error(step.fails)
      return step.gives ?? null
    },
    approve: (approval, signal) => {
      const step = next(own.approve)
      same(approval, step.card)
      return reply(step, signal)
    },
    ask: (questions, signal) => {
      const step = next(own.ask)
      same(questions, step.questions)
      return reply(step, signal)
    },
    onEvent: event => events.push(event),
    onError: error => errors.push(String(error)),
    onProgress: step => progress.push(step),
  }).then(ready => (assistant = ready))
  return { started, call, same, events, progress, errors }
}

for (const name of (await readdir(folder)).filter(file => file.endsWith('.json'))) {
  const file = path.join(folder, name)
  const own: Case = JSON.parse(await readFile(file, 'utf8'))
  test(own.about, { timeout: 20_000 }, async () => {
    const problems: unknown[] = []
    const fails = [...(own.approve ?? []), ...(own.ask ?? [])].filter(step => step.fails || step.isWrong).length
    const expected = structuredClone(own)
    const { started, call, same, events, progress, errors } = start(own, file, problems)
    if (own.start) {
      const { fails } = own.start
      await assert.rejects(started, error => String(error).includes(fails))
    } else {
      const assistant = await started
      for (const step of own.calls) await call(step)
      await assistant.close()
    }
    same([...(own.run ?? []), ...(own.approve ?? []), ...(own.ask ?? [])], [])
    if (expected.events) same(events, expected.events)
    same(progress, expected.progress ?? [])
    same(errors.length, fails)
    same(await readFile(path.join(reports, name), 'utf8'), 'ok')
    assert.deepEqual(problems, [])
  })
}
