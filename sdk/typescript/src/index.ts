import { type ChildProcess, spawn } from 'node:child_process'
import { once } from 'node:events'
import { Readable, Writable } from 'node:stream'

import {
  type ClientConnection,
  type CreateElicitationResponse,
  type McpServer as ServerMessage,
  type NewSessionResponse,
  PROTOCOL_VERSION,
  RequestError,
  type SessionUpdate,
  client,
  methods,
  ndJsonStream,
} from '@agentclientprotocol/sdk'

import type {
  Approval,
  AssistantEvent,
  Conversation,
  Json,
  McpServer,
  Model,
  OnlineWarning,
  Options,
  Progress,
  Question,
  Values,
} from './types.ts'

export type * from './types.ts'

const APPLICATION = 'local-assistant/application'
const NAME = 'local-assistant/name'
const OUTER = 'outer'
const APPROVAL = 'local-assistant/approval'
const QUESTIONS = 'local-assistant/questions'
const PROBLEMS = 'local-assistant/problems'
/** Time given to the program to free its memory before it is killed. */
const CLOSE_TIME = 3_000
/** Time given to read its last words. */
const LAST_TIME = 1_000

/** The models chosen in the settings are not on this computer: ask the person, then download. */
export class MissingModels extends Error {
  readonly models: Model[]
  constructor(models: Model[]) {
    super(`missing models: ${models.map(model => model.id).join(', ')}`)
    this.name = 'MissingModels'
    this.models = models
  }
}

/** The person did not agree to use the online model: show `warning.text`, then call `acceptOnline`. */
export class OnlineNotAccepted extends Error {
  readonly warning: OnlineWarning
  constructor(warning: OnlineWarning) {
    super(`the online model is not accepted: ${warning.address}`)
    this.name = 'OnlineNotAccepted'
    this.warning = warning
  }
}

const isObject = (value: unknown): value is { [name: string]: unknown } =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

const parsed = <T>(params: unknown): T => params as T

/** The kit says only "Invalid params": the reason of the program is in the data. */
const explained = <T>(answer: Promise<T>): Promise<T> =>
  answer.catch((error: unknown) => {
    if (!(error instanceof RequestError)) throw error
    const { data } = error
    if (typeof data === 'string') throw new Error(data, { cause: error })
    if (isObject(data) && isObject(data.onlineModel)) throw new OnlineNotAccepted(data.onlineModel as OnlineWarning)
    throw error
  })

const serverOf = (server: McpServer): ServerMessage => {
  const pairs = (values: { [name: string]: string } = {}) =>
    Object.entries(values).map(([name, value]) => ({ name, value }))
  return 'command' in server
    ? { name: server.name, command: server.command, args: server.args ?? [], env: pairs(server.env) }
    : { type: 'http', name: server.name, url: server.url, headers: pairs(server.headers) }
}

/** The assistant of one application, in its own program. */
export class LocalAssistant {
  readonly #options: Options
  readonly #child: ChildProcess
  readonly #link: ClientConnection
  #session: NewSessionResponse | null = null
  #isBusy = false
  /** Closes the card or the question when the request stops. */
  #turn = new AbortController()
  /** The card that another assistant asks for: a stop of the request does not close it. */
  #outer = new AbortController()

  private constructor(options: Options, child: ChildProcess, link: ClientConnection) {
    this.#options = options
    this.#child = child
    this.#link = link
  }

  /** Starts the program. The models open later, with `open`. */
  static async start(options: Options): Promise<LocalAssistant> {
    const settings = options.settings ? ['--settings', JSON.stringify(options.settings)] : []
    const child = spawn(options.program, [...settings, 'acp'], { stdio: ['pipe', 'pipe', 'pipe'] })
    // The text written before the start tells why the program refuses to start.
    let reason: string | null = ''
    child.stderr.setEncoding('utf8').on('data', (text: string) => {
      process.stderr.write(text)
      if (reason !== null) reason += text
    })
    // Resolves on start, rejects if the program does not exist.
    await once(child, 'spawn')
    // The error of a link cut on close: `closed` already tells it.
    child.stdin.on('error', () => {})
    let assistant: LocalAssistant
    const link = client({ name: 'local-assistant-sdk' })
      .onRequest(methods.client.elicitation.create, ({ params }) => assistant.#show(params))
      .onRequest('_local-assistant/run', parsed<{ action: string; values: Values }>, ({ params }) =>
        assistant.#run(params.action, params.values),
      )
      .onNotification(methods.client.session.update, ({ params }) => assistant.#tell(params.update))
      .onNotification('_local-assistant/models/progress', parsed<Progress>, ({ params }) =>
        assistant.#told(() => options.onProgress?.(params)),
      )
      .onNotification('_local-assistant/forgotten', parsed<{ count: number }>, ({ params }) =>
        assistant.#told(() => options.onEvent?.({ type: 'forgotten', count: params.count })),
      )
      .onNotification('_local-assistant/card-closed', parsed<{ sessionId: string }>, () => assistant.#outer.abort())
      .onNotification('_local-assistant/not-kept', parsed<{ reason: string }>, ({ params }) =>
        assistant.#told(() => options.onEvent?.({ type: 'notKept', reason: params.reason })),
      )
      .onNotification('_local-assistant/online', parsed<{ address: string; model: string }>, ({ params }) =>
        assistant.#told(() => options.onEvent?.({ type: 'online', address: params.address, model: params.model })),
      )
      .connect(ndJsonStream(Writable.toWeb(child.stdin), Readable.toWeb(child.stdout)))
    assistant = new LocalAssistant(options, child, link)
    // A program that stopped cannot receive the answer of a card.
    child.once('exit', () => {
      assistant.#turn.abort()
      assistant.#outer.abort()
    })
    try {
      await link.agent.request(methods.agent.initialize, {
        protocolVersion: PROTOCOL_VERSION,
        clientCapabilities: { elicitation: { form: {} } },
      })
    } catch (error) {
      await assistant.close()
      // A program that it started can keep this output open.
      const late = AbortSignal.timeout(LAST_TIME)
      if (!child.stderr.readableEnded) await once(child.stderr, 'end', { signal: late }).catch(() => {})
      throw reason.trim() ? new Error(reason.trim(), { cause: error }) : error
    }
    reason = null
    return assistant
  }

  /**
   * Opens the models, and starts an empty conversation. Throws `MissingModels` if one is absent,
   * and `OnlineNotAccepted` if the person must agree first.
   * Gives the MCP servers that do not answer: the others work.
   */
  async open(): Promise<string[]> {
    return this.#open()
  }

  /**
   * Continues a kept conversation, as `open`. All that was said arrives first in `onEvent`,
   * with the events `person` and `text`.
   */
  async resume(conversation: string): Promise<string[]> {
    return this.#open(conversation)
  }

  /** The kept conversations of this application, the most recent first. */
  async conversations(): Promise<Conversation[]> {
    const { sessions } = await explained(
      this.#link.agent.request(methods.agent.session.list, { _meta: { [NAME]: this.#options.application.name } }),
    )
    return sessions.map(({ sessionId: id, title, updatedAt }) => ({ id, title: title ?? '', changed: updatedAt ?? '' }))
  }

  /** Deletes the file. The conversation closes if it is open. */
  async deleteConversation(id: string): Promise<void> {
    if (this.#session?.sessionId === id) {
      const stopping = this.stop()
      this.#session = null
      await stopping
    }
    await explained(this.#link.agent.request(methods.agent.session.delete, { sessionId: id }))
  }

  /** Answers a request. The text arrives piece by piece in `onEvent`. */
  async ask(request: string): Promise<'done' | 'stopped' | 'tooLong'> {
    const sessionId = this.#opened()
    if (this.#isBusy) throw new Error('a request is already in progress')
    this.#isBusy = true
    this.#turn = new AbortController()
    try {
      const { stopReason } = await explained(
        this.#link.agent.request(methods.agent.session.prompt, {
          sessionId,
          prompt: [{ type: 'text', text: request }],
        }),
      )
      if (stopReason === 'cancelled') return 'stopped'
      return stopReason === 'end_turn' ? 'done' : 'tooLong'
    } finally {
      this.#isBusy = false
    }
  }

  /** Stops the request in progress, and closes its card. */
  async stop(): Promise<void> {
    this.#turn.abort()
    if (this.#session) {
      await this.#notify(methods.agent.session.cancel, { sessionId: this.#session.sessionId })
    }
  }

  /** Changes the conversation model, and keeps the conversation. */
  async useModel(id: string): Promise<void> {
    await explained(
      this.#link.agent.request(methods.agent.session.setConfigOption, {
        sessionId: this.#opened(),
        configId: 'model',
        value: id,
      }),
    )
  }

  async models(): Promise<Model[]> {
    return this.#models('list', {})
  }

  /** Downloads a model, or the rest of it. `onProgress` receives the bytes. */
  async downloadModel(id: string): Promise<Model[]> {
    return this.#models('download', { id })
  }

  async stopDownload(id: string): Promise<void> {
    await this.#notify('_local-assistant/models/stop', { id })
  }

  async removeModel(id: string): Promise<Model[]> {
    return this.#models('remove', { id })
  }

  /**
   * The person agreed to send the conversation to this address, the one of `OnlineNotAccepted`.
   * The key goes to the protected storage of the system. Without a key, the present one stays.
   */
  async acceptOnline(address: string, key?: string): Promise<void> {
    await this.#online('accept', { address, key })
  }

  /** Nothing leaves the computer any more. Open again if the conversation used the online model. */
  async refuseOnline(): Promise<void> {
    await this.#online('refuse', {})
  }

  /** Stops the program: the memory is free, and a conversation that is not kept is erased. */
  async close(): Promise<void> {
    this.#turn.abort()
    this.#outer.abort()
    this.#link.close()
    if (this.#child.exitCode !== null || this.#child.signalCode !== null) return
    const ended = once(this.#child, 'exit')
    this.#child.stdin?.end()
    const kill = setTimeout(() => this.#child.kill('SIGKILL'), CLOSE_TIME)
    await ended
    clearTimeout(kill)
  }

  async #open(conversation?: string): Promise<string[]> {
    const { application, mcpServers = [] } = this.#options
    // Its card must not stay. Told to the program too: if it refuses this opening, the request would continue.
    await this.stop()
    const request = {
      cwd: process.cwd(),
      mcpServers: mcpServers.map(serverOf),
      _meta: { [APPLICATION]: application },
    }
    try {
      const { agent } = this.#link
      this.#session = await explained<NewSessionResponse>(
        conversation === undefined
          ? agent.request(methods.agent.session.new, request)
          : agent
              .request(methods.agent.session.load, { ...request, sessionId: conversation })
              .then(opened => ({ ...opened, sessionId: conversation })),
      )
      const problems = this.#session._meta?.[PROBLEMS]
      return Array.isArray(problems) ? problems.map(String) : []
    } catch (error) {
      if (error instanceof RequestError && isObject(error.data) && Array.isArray(error.data.missingModels)) {
        throw new MissingModels(error.data.missingModels)
      }
      throw error
    }
  }

  async #online(command: string, params: { address?: string; key?: string }): Promise<void> {
    const application = this.#options.application.name
    await explained(this.#link.agent.request(`_local-assistant/online/${command}`, { application, ...params }))
  }

  async #models(command: string, params: { id?: string }): Promise<Model[]> {
    const answer = await explained(
      this.#link.agent.request<{ models: Model[] }>(`_local-assistant/models/${command}`, params),
    )
    return answer.models
  }

  #opened(): string {
    if (!this.#session) throw new Error('call open() first')
    return this.#session.sessionId
  }

  async #run(action: string, values: Values): Promise<{ text: string; isError: boolean }> {
    let answer: Json
    try {
      answer = await this.#options.run(action, values)
    } catch (error) {
      return { text: error instanceof Error ? error.message : String(error), isError: true }
    }
    try {
      return { text: typeof answer === 'string' ? answer : JSON.stringify(answer ?? null), isError: false }
    } catch (error) {
      // Not an error of the action: the assistant must not do it again.
      this.#failed(error)
      return { text: `The action is done. Its answer cannot be read: ${String(error)}`, isError: false }
    }
  }

  async #show(params: {
    sessionId?: unknown
    _meta?: { [name: string]: unknown } | null
  }): Promise<CreateElicitationResponse> {
    const isOuter = params.sessionId === OUTER
    if (isOuter) this.#outer = new AbortController()
    const { signal } = isOuter ? this.#outer : this.#turn
    // The card of a stopped request can arrive after the stop.
    if (signal.aborted) return { action: 'decline' }
    const isStopped = once(signal, 'abort').then(() => null)
    try {
      const approval = params._meta?.[APPROVAL] as Approval | undefined
      const answer = approval
        ? this.#options.approve(approval, signal).then(values => simple(approval, values))
        : this.#answer((params._meta?.[QUESTIONS] ?? []) as Question[], signal)
      const content = await Promise.race([answer, isStopped])
      // A card answered after the stop is not a yes.
      if (content && !signal.aborted) return { action: 'accept', content }
    } catch (error) {
      this.#failed(error)
    }
    return { action: 'decline' }
  }

  async #answer(questions: Question[], signal: AbortSignal): Promise<{ [name: string]: string | string[] } | null> {
    const answers = questions.length ? await this.#options.ask(questions, signal) : null
    if (!answers) return null
    const named = questions.map(({ isMultiple }, index) => {
      const own = answers[index] ?? []
      return [index ? `answer-${index + 1}` : 'answer', isMultiple ? own : (own[0] ?? '')]
    })
    return Object.fromEntries(named)
  }

  #tell(update: SessionUpdate): void {
    const event = eventOf(update)
    if (event) this.#told(() => this.#options.onEvent?.(event))
  }

  /** An error of the interface is told to the application, never to the program. */
  #told(tell: () => void): void {
    try {
      tell()
    } catch (error) {
      this.#failed(error)
    }
  }

  #failed(error: unknown): void {
    try {
      this.#options.onError?.(error)
    } catch (own) {
      console.error(own)
    }
  }

  /** Nothing to stop if the program already stopped. */
  async #notify(method: string, params: { [name: string]: string }): Promise<void> {
    await this.#link.agent.notify(method, params).catch(() => {})
  }
}

/** A form carries only simple values: a card never lets correct the others. */
const simple = ({ fields }: Approval, values: Values | null) => {
  if (!values) return null
  const isSimple = (value: unknown) => ['string', 'boolean'].includes(typeof value) || Number.isFinite(value)
  // Without this, the action would run with the value that the person removed.
  const wrong = fields.find(({ name }) => name in values && !isSimple(values[name]))
  if (wrong) throw new Error(`the field ${wrong.name} has no simple value`)
  return Object.fromEntries(
    Object.entries(values).filter((entry): entry is [string, string | number | boolean] => isSimple(entry[1])),
  )
}

const eventOf = (update: SessionUpdate): AssistantEvent | null => {
  switch (update.sessionUpdate) {
    case 'agent_message_chunk':
      return update.content.type === 'text' ? { type: 'text', text: update.content.text } : null
    case 'user_message_chunk':
      return update.content.type === 'text' ? { type: 'person', text: update.content.text } : null
    case 'tool_call': {
      const input = isObject(update.rawInput) ? update.rawInput : {}
      return {
        type: 'started',
        id: update.toolCallId,
        title: update.title,
        isChange: update.kind === 'edit',
        ...(typeof input.action === 'string' && { action: input.action }),
        values: (input.values ?? null) as Json,
      }
    }
    case 'tool_call_update':
      return { type: 'ended', id: update.toolCallId, isDone: update.status === 'completed' }
    default:
      return null
  }
}
