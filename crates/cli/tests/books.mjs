// A very small MCP server: one read, one change.
import { createInterface } from 'node:readline'

const schema = { type: 'object', properties: { title: { type: 'string' } } }
const tools = [
  { name: 'find', title: 'Find a book', inputSchema: schema, annotations: { readOnlyHint: true } },
  { name: 'burn', title: 'Burn a book', inputSchema: schema, annotations: { destructiveHint: true } },
]
const answers = {
  initialize: ({ protocolVersion }) => ({
    protocolVersion,
    capabilities: { tools: {} },
    serverInfo: { name: 'books', version: '1' },
  }),
  'tools/list': () => ({ tools }),
}
createInterface({ input: process.stdin }).on('line', line => {
  const { id, method, params } = JSON.parse(line)
  if (id === undefined) return
  const result = answers[method]?.(params)
  const answer = result ? { result } : { error: { code: -32601, message: `unknown: ${method}` } }
  process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', id, ...answer })}\n`)
})
