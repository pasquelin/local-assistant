// Writes the licences of the libraries inside the program: their authors ask that each copy carries them.
import { execFileSync } from 'node:child_process'
import { existsSync, readFileSync, readdirSync } from 'node:fs'
import path from 'node:path'

const TARGET = 'aarch64-apple-darwin'
const LICENCE = /^(licen[cs]e|copying|notice)/i

const metadata = JSON.parse(
  execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', TARGET], {
    encoding: 'utf8',
    maxBuffer: 256 * 1024 * 1024,
  }),
)

const textsIn = folder =>
  existsSync(folder)
    ? readdirSync(folder, { withFileTypes: true })
        .filter(entry => entry.isFile() && LICENCE.test(entry.name))
        .map(entry => readFileSync(path.join(folder, entry.name), 'utf8').trim())
    : []

const ours = new Set(metadata.workspace_members)
/** Libraries that share a text, by text: most of them carry the same one. */
const owners = new Map()
for (const { id, name, version, license, manifest_path } of metadata.packages) {
  if (ours.has(id)) continue
  const folder = path.dirname(manifest_path)
  // llama.cpp comes inside the crate that builds it.
  const texts = [...textsIn(folder), ...textsIn(path.join(folder, 'llama.cpp'))]
  for (const text of new Set(texts.length ? texts : ['No text in the package.']))
    owners.set(text, [...(owners.get(text) ?? []), `- ${name} ${version} (${license ?? 'see below'})`])
}

const parts = [...owners].map(([text, names]) => `${names.sort().join('\n')}\n\n${text}`)
process.stdout.write(`# Licences of the libraries in this program\n\n${parts.join('\n\n---\n\n')}\n`)
