import type { AnyMessage } from '@agentclientprotocol/sdk'

import { Assistant } from './assistant.ts'
import type { PageOptions } from './types.ts'

export { MissingModels, OnlineNotAccepted } from './assistant.ts'
export type * from './types.ts'

// The types of a browser contradict those of Node.js: only what this file uses.
declare const location: { hash: string; pathname: string; search: string }
declare const history: { state: unknown; replaceState: (state: unknown, unused: string, url: string) => void }

const NAME = 'local-assistant'
const CLOSE_TIME = 3_000

/** The person must start `local-assistant page ADDRESS`, then open the link that it gives. */
export class NotLinked extends Error {
  constructor() {
    super('no assistant answers on this computer: start it for this page, then open its link')
    this.name = 'NotLinked'
  }
}

/** Port and token. Another form could lead to another computer, whose server would command the page. */
const LINK = /^(\d{1,5})\.([\da-f-]{36})$/

/** The link stays for this tab only, and leaves the address bar. */
const takeLink = (): string | null => {
  const given = new URLSearchParams(location.hash.slice(1)).get(NAME)
  if (given && LINK.test(given)) {
    sessionStorage.setItem(NAME, given)
    history.replaceState(history.state, '', location.pathname + location.search)
  }
  return given ?? sessionStorage.getItem(NAME)
}

/** The assistant of the computer, used by a web page. */
export class LocalAssistant extends Assistant {
  /** Joins the assistant. Throws `NotLinked` if it does not answer. */
  static async connect(options: PageOptions): Promise<LocalAssistant> {
    const [, port, token] = LINK.exec(options.link ?? takeLink() ?? '') ?? []
    if (!port || !token || Number(port) > 65_535) throw new NotLinked()
    const socket = new WebSocket(`ws://127.0.0.1:${port}`, [NAME, token])
    const ended = new Promise<void>(resolve => {
      socket.addEventListener('close', () => resolve(), { once: true })
    })
    const isOpen = await Promise.race([
      new Promise<boolean>(resolve => {
        socket.addEventListener('open', () => resolve(true), { once: true })
      }),
      ended.then(() => false),
    ])
    if (!isOpen) throw new NotLinked()
    const assistant = new LocalAssistant(options, {
      stream: {
        readable: new ReadableStream<AnyMessage>({
          start: messages => {
            socket.addEventListener('message', ({ data }) => messages.enqueue(JSON.parse(String(data))))
            void ended.then(() => messages.close())
          },
        }),
        writable: new WritableStream<AnyMessage>({
          write: message => socket.send(JSON.stringify(message)),
        }),
      },
      ended,
      folder: '/',
      close: async () => {
        socket.close()
        await Promise.race([ended, new Promise(resolve => setTimeout(resolve, CLOSE_TIME))])
      },
      // The service writes it in its own window.
      reason: async () => '',
    })
    await assistant.begin()
    return assistant
  }
}
