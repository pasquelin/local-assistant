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

/** Folders whose content never reaches the program. */
const OUTSIDE = new Set(['.git', 'docs', 'examples', 'gguf-py', 'target', 'tests', 'tools', 'ui'])

const filesIn = folder =>
  readdirSync(folder, { withFileTypes: true }).flatMap(entry => {
    const file = path.join(folder, entry.name)
    if (entry.isDirectory()) return OUTSIDE.has(entry.name) ? [] : filesIn(file)
    return entry.isFile() ? [file] : []
  })

const read = file => readFileSync(file, 'utf8').trim()
const isLicence = file => LICENCE.test(path.basename(file)) && !/\.(cmake|json|py|rs)$/.test(file)

/** llama.cpp also copies code whose notice is only a comment in the source. */
const COPIES = ['ggml/src/ggml-cpu', 'ggml/src/ggml-metal', 'src', 'common', 'vendor']
const COMMENT = /\/\*[\s\S]*?\*\/|(?:^[ \t]*\/\/.*\n)+/gm
const noticesIn = llama => {
  const notices = COPIES.flatMap(folder => filesIn(path.join(llama, folder)))
    .filter(file => /\.(c|cpp|h|hpp|m|metal)$/.test(file))
    .flatMap(file => read(file).match(COMMENT) ?? [])
    .filter(comment => /copyright/i.test(comment))
    .map(comment => comment.trim())
  if (!notices.length) throw new Error('llama.cpp: no notice found in its sources')
  return notices
}

const textsOf = manifest => {
  const own = path.dirname(manifest)
  const llama = path.join(own, 'llama.cpp')
  // A crate of a git repository often keeps its licence at the root of the repository.
  const root = /^.*[\\/]git[\\/]checkouts[\\/][^\\/]+[\\/][^\\/]+/.exec(own)?.[0]
  const files = [...filesIn(own), ...(root ? readdirSync(root).map(name => path.join(root, name)) : [])]
  return new Set([...files.filter(isLicence).map(read), ...(existsSync(llama) ? noticesIn(llama) : [])])
}

const ours = new Set(metadata.workspace_members)
const libraries = metadata.packages
  .filter(({ id }) => !ours.has(id))
  .map(library => ({
    ...library,
    texts: [...textsOf(library.manifest_path)],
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
