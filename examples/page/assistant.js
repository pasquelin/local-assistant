// The page executes the actions itself. Its interface is the one of the Electron example.
import { LocalAssistant, MissingModels } from 'local-assistant/page'

import { library } from '../library/actions.mjs'

const readJson = async file => (await fetch(`/examples/library/${file}`)).json()
const { application, actions } = library(await readJson('data.json'), await readJson('application.json'))

const listeners = {}
const listen = name => handler => {
  listeners[name] = handler
}
let reply = null
/** Shows a card or a form of questions, and waits. A stop is not a yes. */
const show = (name, value, signal) =>
  new Promise(resolve => {
    reply = answer => {
      signal.removeEventListener('abort', stop)
      listeners.closeCard()
      resolve(answer)
    }
    const stop = () => reply(null)
    signal.addEventListener('abort', stop, { once: true })
    listeners[name](value)
  })

let assistant = null
const open = async () => {
  assistant ??= await LocalAssistant.connect({
    application,
    run: (action, values) => actions[action](values),
    approve: (approval, signal) => show('approval', approval, signal),
    ask: (questions, signal) => show('questions', questions, signal),
    onError: console.error,
    onEvent: event => listeners.event(event),
    onProgress: progress => listeners.progress(progress),
  })
  try {
    for (const problem of await assistant.open()) console.error(problem)
    return { missing: [] }
  } catch (error) {
    if (error instanceof MissingModels) return { missing: error.models }
    throw error
  }
}

globalThis.assistant = {
  open,
  download: async () => {
    for (const { id } of (await open()).missing) await assistant.downloadModel(id)
    return open()
  },
  ask: request => assistant.ask(request),
  stop: () => assistant.stop(),
  reply: answer => reply(answer),
  onEvent: listen('event'),
  onProgress: listen('progress'),
  onApproval: listen('approval'),
  onQuestions: listen('questions'),
  onCloseCard: listen('closeCard'),
}

// It needs all that is above.
await import('../electron/page.js')
