import { app } from 'electron'

import { started } from '../main.mjs'
import { tryWindow } from './steps.mjs'

// Without a top-level await: Electron is ready only after this module ends.
started
  .then(({ window }) => tryWindow(window))
  .then(
  () => {
    console.log('window: passed')
    app.quit()
  },
  error => {
    console.error(error)
    app.exit(1)
  },
)
