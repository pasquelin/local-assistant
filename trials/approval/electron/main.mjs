// Trial 2, client side: Electron starts the Rust program and shows the card that it asks for.
import { spawn } from 'node:child_process'
import path from 'node:path'
import { Readable, Writable } from 'node:stream'

import { PROTOCOL_VERSION, client, methods, ndJsonStream } from '@agentclientprotocol/sdk'
import { BrowserWindow, app, ipcMain } from 'electron'

const here = import.meta.dirname
const engine = path.join(here, '../../../target/release/trial-approval')
/** Without `--show`, a script plays the person: it corrects the days, then presses the button. */
const isShown = process.argv.includes('--show')
const button = process.argv.includes('--refuse') ? 'refuse' : 'accept'

const askPerson = async ({ message, requestedSchema }) => {
  const window = new BrowserWindow({
    width: 420,
    height: 340,
    show: isShown,
    webPreferences: { preload: path.join(here, 'preload.cjs') },
  })
  await window.loadFile(path.join(here, 'card.html'))
  const reply = new Promise(resolve => {
    ipcMain.once('reply', (_event, content) => resolve(content))
    // A closed window is not a yes.
    window.once('closed', () => resolve(null))
  })
  window.webContents.send('card', { message, properties: requestedSchema.properties })
  if (!isShown) {
    await window.webContents.executeJavaScript(
      `new Promise(done => setTimeout(done, 300)).then(() => { document.querySelector('[name=days]').value = '14' })`,
    )
    await window.webContents.executeJavaScript(`document.getElementById('${button}').click()`)
  }
  const content = await reply
  if (!window.isDestroyed()) window.destroy()
  return content ? { action: 'accept', content } : { action: 'decline' }
}

const run = async () => {
  const child = spawn(engine, { stdio: ['pipe', 'pipe', 'inherit'] })
  const stream = ndJsonStream(Writable.toWeb(child.stdin), Readable.toWeb(child.stdout))
  const text = await client({ name: 'trial-electron' })
    .onRequest(methods.client.elicitation.create, ({ params }) => askPerson(params))
    .connectWith(stream, async context => {
      await context.request(methods.agent.initialize, {
        protocolVersion: PROTOCOL_VERSION,
        clientCapabilities: { elicitation: { form: {} } },
      })
      return context.buildSession(here).withSession(async session => {
        const turn = session.prompt('Extend the loan')
        const spoken = await session.readText()
        await turn
        return spoken
      })
    })
  child.kill()
  process.stdout.write(`engine received: ${text}\n`)
}

app.on('window-all-closed', () => {})
app.whenReady().then(run).then(
  () => app.exit(0),
  error => {
    process.stderr.write(`${error.stack}\n`)
    app.exit(1)
  },
)
