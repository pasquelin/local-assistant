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

/** A crate of a git repository often keeps its licence at the root of the repository. */
const foldersOf = manifest => {
  const own = path.dirname(manifest)
  const root = /^.*[\\/]git[\\/]checkouts[\\/][^\\/]+[\\/][^\\/]+/.exec(own)?.[0]
  // llama.cpp comes inside the crate that builds it.
  return [own, path.join(own, 'llama.cpp'), ...(root ? [root] : [])]
}

const ours = new Set(metadata.workspace_members)
const libraries = metadata.packages
  .filter(({ id }) => !ours.has(id))
  .map(library => ({
    ...library,
    texts: [...new Set(foldersOf(library.manifest_path).flatMap(textsIn))],
  }))

const every = libraries.flatMap(({ texts }) => texts)
const APACHE = every.find(text => /Apache License\s+Version 2\.0/.test(text) && text.includes('END OF TERMS'))
const PERMISSION = every
  .find(text => /^MIT License/.test(text) && text.includes('Permission is hereby granted'))
  ?.replace(/^[\s\S]*?(?=Permission is hereby granted)/, '')

/** The package names a licence but forgets its text: the standard one applies. */
const standard = ({ name, license, authors }) => {
  if (/\bMIT\b/.test(license ?? '') && PERMISSION)
    return `MIT License\n\nCopyright (c) ${authors.join(', ') || `the authors of ${name}`}\n\n${PERMISSION}`
  if (/Apache-2\.0/.test(license ?? '') && APACHE) return APACHE
  throw new Error(`${name}: no licence text (${license})`)
}

/** Libraries that share a text, by text: most of them carry the same one. */
const owners = new Map()
for (const library of libraries) {
  const { name, version, license, texts } = library
  for (const text of texts.length ? texts : [standard(library)])
    owners.set(text, [...(owners.get(text) ?? []), `- ${name} ${version} (${license ?? 'see below'})`])
}

const parts = [...owners].map(([text, names]) => `${names.sort().join('\n')}\n\n${text}`)
process.stdout.write(`# Licences of the libraries in this program\n\n${parts.join('\n\n---\n\n')}\n`)
