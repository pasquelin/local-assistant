// The main process starts the assistant, executes the actions and checks each message of the page.
import { readFile } from 'node:fs/promises'
import path from 'node:path'

import { BrowserWindow, app, ipcMain } from 'electron'
import { LocalAssistant, MissingModels } from 'local-assistant'

const here = import.meta.dirname
const program = process.env.LOCAL_ASSISTANT ?? path.join(here, '../../target/release/local-assistant')
const readJson = async file => JSON.parse(await readFile(path.join(here, '../library', file), 'utf8'))

const start = async () => {
  const data = await readJson('data.json')
  const whole = await readJson('application.json')
  // Four actions are enough for an example. The Rust example of the repository executes all of them.
  const find = (list, id) => {
    const found = data[list].find(record => record.id === id)
    if (!found) throw new Error(`${id} does not exist`)
    return found
  }
  const has = (text, query = '') => text.toLowerCase().includes(query.toLowerCase())
  const actions = {
    list_books: ({ query }) => data.books.filter(book => has(`${book.title} ${book.author}`, query)),
    list_members: ({ query }) => data.members.filter(member => has(member.name, query)),
    list_loans: ({ memberId, bookId, late }) =>
      data.loans
        .filter(loan => !memberId || loan.memberId === memberId)
        .filter(loan => !bookId || loan.bookId === bookId)
        .filter(loan => !late || loan.daysLeft < 0)
        .map(loan => ({
          ...loan,
          book: find('books', loan.bookId).title,
          member: find('members', loan.memberId).name,
        })),
    extend_loan: ({ loanId, days }) => {
      const loan = find('loans', loanId)
      loan.daysLeft += days
      return loan
    },
  }
  const application = { ...whole, actions: whole.actions.filter(({ id }) => id in actions) }

  const window = new BrowserWindow({
    width: 520,
    height: 720,
    webPreferences: { preload: path.join(here, 'preload.cjs') },
  })
  const send = (channel, value) => {
    if (!window.isDestroyed()) window.webContents.send(channel, value)
  }
  /** Shows a card or a form of questions, and waits. A closed window or a stop is not a yes. */
  const show = (channel, value, signal) =>
    new Promise(resolve => {
      const end = answer => {
        ipcMain.removeAllListeners('reply')
        signal.removeEventListener('abort', stop)
        window.removeListener('closed', stop)
        send('close-card')
        resolve(answer)
      }
      const stop = () => end(null)
      ipcMain.removeAllListeners('reply')
      ipcMain.once('reply', (_event, answer) => end(answer))
      signal.addEventListener('abort', stop, { once: true })
      window.once('closed', stop)
      send(channel, value)
    })

  const assistant = await LocalAssistant.start({
    program,
    application,
    run: (action, values) => actions[action](values),
    approve: (approval, signal) => show('approval', approval, signal),
    ask: (questions, signal) => show('questions', questions, signal),
    onError: console.error,
    onEvent: event => send('event', event),
    onProgress: progress => send('progress', progress),
  })
  const open = async () => {
    try {
      for (const problem of await assistant.open()) console.error(problem)
      return { missing: [] }
    } catch (error) {
      if (error instanceof MissingModels) return { missing: error.models }
      throw error
    }
  }
  ipcMain.handle('open', open)
  // The person accepted the download in the page.
  ipcMain.handle('download', async () => {
    for (const { id } of (await open()).missing) await assistant.downloadModel(id)
    return open()
  })
  ipcMain.handle('ask', (_event, request) => assistant.ask(String(request)))
  ipcMain.handle('stop', () => assistant.stop())
  window.on('closed', () => assistant.close())
  await window.loadFile(path.join(here, 'page.html'))
  return { window, assistant }
}

app.on('window-all-closed', () => app.quit())
const started = app.whenReady().then(start)
started.catch(error => {
  console.error(error)
  app.exit(1)
})

export { started }
