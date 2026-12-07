import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gzipSync } from 'node:zlib'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const output = resolve(root, 'ExoLauncher/wwwroot')
const changelogPath = resolve(root, 'CHANGELOG.md')
const changelogOut = resolve(output, 'changelog.gz')

mkdirSync(output, { recursive: true })

const changelogRaw = readFileSync(changelogPath)
const changelogGz = gzipSync(changelogRaw, { level: 9 })
if (!existsSync(changelogOut) || !readFileSync(changelogOut).equals(changelogGz)) {
  writeFileSync(changelogOut, changelogGz)
}
