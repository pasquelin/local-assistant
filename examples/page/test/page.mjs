// The page in a real browser, the one of Electron, with the real service and the real model.
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import path from 'node:path'
import { createInterface } from 'node:readline'

import { BrowserWindow, app } from 'electron'

import { tryWindow } from '../../electron/test/steps.mjs'

const root = path.join(import.meta.dirname, '../../..')
const program = process.env.LOCAL_ASSISTANT ?? path.join(root, 'target/release/local-assistant')

async function start() {
  process.env.PORT = '0'
  const { server } = await import('../server.mjs')
  if (!server.listening) await once(server, 'listening')
  const address = `http://127.0.0.1:${server.address().port}/`
  const settings = process.env.SETTINGS ? ['--settings', process.env.SETTINGS] : []
  const service = spawn(program, [...settings, 'page', address], { stdio: ['ignore', 'pipe', 'inherit'] })
  app.once('quit', () => service.kill())
  let link = ''
  for await (const line of createInterface({ input: service.stdout })) {
    if (line.startsWith(address)) {
      link = line
      break
    }
  }
  const window = new BrowserWindow({ width: 520, height: 700 })
  window.webContents.on('console-message', ({ message }) => console.error(message))
  await window.loadURL(link)
  return window
}

app
  .whenReady()
  .then(start)
  .then(async window => {
    await tryWindow(window)
    // The link stays for this tab: a page loaded again finds the assistant.
    window.webContents.reload()
    await once(window.webContents, 'did-finish-load')
    await tryWindow(window)
  })
  .then(
    () => {
      console.log('page: passed')
      app.quit()
    },
    error => {
      console.error(error)
      app.exit(1)
    },
  )
