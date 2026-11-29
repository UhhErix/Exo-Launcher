import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { spawnSync } from 'node:child_process'
import { gzipSync } from 'node:zlib'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const output = resolve(root, 'ExoLauncher/wwwroot')
const mouseDir = resolve(root, 'mouse')
const mouseOut = resolve(output, 'mouse')
const changelogPath = resolve(root, 'CHANGELOG.md')
const changelogOut = resolve(output, 'changelog.gz')
const stamp = resolve(mouseDir, 'node_modules/.cache/exo-wwwroot-build.json')

function files(directory) {
  if (!existsSync(directory)) return []
  return readdirSync(directory, { withFileTypes: true }).flatMap(entry => {
    const full = resolve(directory, entry.name)
    return entry.isDirectory() ? files(full) : entry.isFile() ? [full] : []
  }).sort()
}

function digest(paths, base) {
  const hash = createHash('sha256')
  for (const full of paths) hash.update(relative(base, full)).update('\0').update(readFileSync(full)).update('\0')
  return hash.digest('hex')
}

mkdirSync(output, { recursive: true })

const changelogRaw = readFileSync(changelogPath)
const changelogGz = gzipSync(changelogRaw, { level: 9 })
if (!existsSync(changelogOut) || !readFileSync(changelogOut).equals(changelogGz)) {
  writeFileSync(changelogOut, changelogGz)
}

if (existsSync(resolve(mouseDir, 'package.json'))) {
  if (!existsSync(resolve(mouseDir, 'node_modules'))) {
    throw new Error('mouse/node_modules is missing. Run: npm ci --prefix mouse')
  }
  const mouseInputs = [
    ...files(resolve(mouseDir, 'src')),
    ...files(resolve(mouseDir, 'scripts')),
    ...['package.json', 'package-lock.json', 'tsconfig.json', 'vite.config.ts', 'index.html']
      .map(name => resolve(mouseDir, name))
      .filter(existsSync),
  ].sort()
  const fingerprint = digest(mouseInputs, mouseDir)
  let fresh = false
  try {
    const previous = JSON.parse(readFileSync(stamp, 'utf8'))
    fresh = previous.fingerprint === fingerprint
      && existsSync(resolve(mouseOut, 'index.html'))
      && previous.output === digest(files(mouseOut), mouseOut)
  } catch {}
  if (fresh) {
    console.log('Exo Mouse inputs and generated assets unchanged; reusing build.')
  } else {
    const result = spawnSync(process.platform === 'win32' ? 'npm.cmd' : 'npm', ['run', 'build'], {
      cwd: mouseDir,
      stdio: 'inherit',
      shell: process.platform === 'win32',
    })
    if (result.error) throw result.error
    if ((result.status ?? 1) !== 0) process.exit(result.status ?? 1)
    mkdirSync(dirname(stamp), { recursive: true })
    writeFileSync(stamp, JSON.stringify({ fingerprint, output: digest(files(mouseOut), mouseOut) }))
  }
}
