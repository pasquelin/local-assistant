import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { Readable, Writable } from 'node:stream'

import { ndJsonStream } from '@agentclientprotocol/sdk'

import { Assistant } from './assistant.ts'
import type { Options } from './types.ts'

export { MissingModels, OnlineNotAccepted } from './assistant.ts'
export type * from './types.ts'

/** Time given to the program to free its memory before it is killed. */
const CLOSE_TIME = 3_000
/** Time given to read its last words. */
const LAST_TIME = 1_000

/** The assistant of one application, in its own program. */
export class LocalAssistant extends Assistant {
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
    const ended = once(child, 'exit')
    const assistant = new LocalAssistant(options, {
      stream: ndJsonStream(Writable.toWeb(child.stdin), Readable.toWeb(child.stdout)),
      ended,
      folder: process.cwd(),
      close: async () => {
        if (child.exitCode !== null || child.signalCode !== null) return
        child.stdin.end()
        const kill = setTimeout(() => child.kill('SIGKILL'), CLOSE_TIME)
        await ended
        clearTimeout(kill)
      },
      reason: async () => {
        // A program that it started can keep this output open.
        const late = AbortSignal.timeout(LAST_TIME)
        if (!child.stderr.readableEnded) await once(child.stderr, 'end', { signal: late }).catch(() => {})
        return reason?.trim() ?? ''
      },
    })
    await assistant.begin()
    reason = null
    return assistant
  }
}
