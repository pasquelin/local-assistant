// Uses the real window and the real model: a corrected card, a stop, then another request.
import assert from 'node:assert/strict'
import { setTimeout as wait } from 'node:timers/promises'
import { app } from 'electron'
import { started } from '../main.mjs'

const LONGEST = 120_000
const isIdle = "document.getElementById('stop').hidden"
const isAsking = "!document.getElementById('card').hidden"

async function tryWindow() {
  const { window } = await started
  const run = code => window.webContents.executeJavaScript(code)
  const text = () => run("document.getElementById('messages').innerText")
  const until = async code => {
    const end = Date.now() + LONGEST
    while (!(await run(code))) {
      if (Date.now() > end) throw new Error(`too long: ${code}\n${await run('document.body.innerText')}`)
      await wait(100)
    }
  }
  const ask = request =>
    run(`document.querySelector('[name=text]').value = ${JSON.stringify(request)}
      document.getElementById('request').requestSubmit()`)

  await until("document.body.dataset.ready === 'true'")

  await ask('Extend the loan of Dune for Marie Durand by 10 days')
  await until(isAsking)
  await run(`document.querySelector('[name=days]').value = '14'
    document.getElementById('card').requestSubmit()`)
  await until(isIdle)
  assert.match(await text(), /✓ Gives more days/)

  await ask('Extend the loan of Germinal for Paul Martin by 3 days')
  await until(isAsking)
  await run("document.getElementById('stop').click()")
  await until(isIdle)
  assert.equal(await run(isAsking), false, 'a stop closes the card')
  assert.match(await text(), /✗ Gives more days/)

  const before = (await text()).length
  await ask('Which loans are late?')
  await until(isIdle)
  assert.match((await text()).slice(before), /Germinal/)
}

// Without a top-level await: Electron is ready only after this module ends.
tryWindow().then(
  () => {
    console.log('window: passed')
    app.quit()
  },
  error => {
    console.error(error)
    app.exit(1)
  },
)
