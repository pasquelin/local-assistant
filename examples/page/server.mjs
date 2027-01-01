// Gives the files of the page. The assistant is another service: see the README.
import { createHash } from 'node:crypto'
import { readFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import path from 'node:path'

const root = path.join(import.meta.dirname, '../..')
const MODULES = 'sdk/typescript/node_modules'
const PLACES = ['examples/', 'sdk/typescript/dist/', `${MODULES}/@agentclientprotocol/sdk/dist/`, `${MODULES}/zod/`]
const TYPES = {
  '.css': 'text/css',
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript',
  '.json': 'application/json',
  '.mjs': 'text/javascript',
}
const page = await readFile(path.join(import.meta.dirname, 'index.html'), 'utf8')
const imports = createHash('sha256').update(page.match(/<script type="importmap">(.*?)<\/script>/s)[1])
const POLICY = [
  "default-src 'none'",
  `script-src 'self' 'sha256-${imports.digest('base64')}'`,
  "style-src 'self'",
  // The data of the library, and the assistant of this computer.
  "connect-src 'self' ws://127.0.0.1:*",
].join('; ')

export const server = createServer(async (request, response) => {
  try {
    const { pathname } = new URL(request.url, 'http://localhost')
    const file = pathname === '/' ? 'examples/page/index.html' : pathname.slice(1)
    const type = TYPES[path.extname(file)]
    if (!type || !PLACES.some(place => file.startsWith(place))) throw new Error('not a file of the page')
    const content = await readFile(path.join(root, file))
    response.writeHead(200, { 'content-type': type, 'content-security-policy': POLICY }).end(content)
  } catch {
    response.writeHead(404).end()
  }
})

const { PORT = '8080' } = process.env
server.listen(Number(PORT), '127.0.0.1', () => console.log(`http://127.0.0.1:${server.address().port}/`))
