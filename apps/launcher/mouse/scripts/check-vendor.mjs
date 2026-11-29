import { execFileSync } from 'node:child_process'
import { cpSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const mouse = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const vendor = resolve(mouse, 'vendor/openmouse-protocol')
const patches = resolve(mouse, 'vendor/exo-patches')
const UPSTREAM = 'https://github.com/OpenMouse-Project/mouse-protocol.git'
const LEFT_OUT = ['.git', '.github', '.coderabbit.yaml', 'package-lock.json']
const NOT_SOURCE = new Set(['dist', 'node_modules'])

const version = JSON.parse(readFileSync(join(vendor, 'package.json'), 'utf8')).version
const base = /^(\d+\.\d+\.\d+)-exo\.\d+$/.exec(version)?.[1]
if (!base) throw new Error(`check-vendor: vendored version ${version} is not <upstream>-exo.<n>.`)

const arg = process.argv.indexOf('--source')
const work = mkdtempSync(join(tmpdir(), 'exo-openmouse-'))
const tree = join(work, 'tree')
const git = (args, cwd) => execFileSync('git', ['-c', 'core.autocrlf=false', '-c', 'advice.detachedHead=false', ...args], { cwd, stdio: ['ignore', 'pipe', 'inherit'] })

try {
  let source = arg > 0 ? resolve(process.argv[arg + 1]) : null
  if (!source) {
    source = join(work, 'upstream')
    git(['clone', '--quiet', '--depth', '1', '--branch', `v${base}`, UPSTREAM, source])
  }
  cpSync(source, tree, { recursive: true, filter: from => !LEFT_OUT.includes(relative(source, from).split(/[\\/]/)[0]) })

  for (const patch of readdirSync(patches).filter(name => name.endsWith('.patch')).sort()) {
    git(['apply', '--whitespace=nowarn', join(patches, patch)], tree)
    console.log(`check-vendor: applied ${patch}`)
  }

  const files = (root, dir = root) => readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
    const path = join(dir, entry.name)
    if (dir === root && NOT_SOURCE.has(entry.name)) return []
    return entry.isDirectory() ? files(root, path) : [relative(root, path).split('\\').join('/')]
  })
  const want = new Set(files(tree))
  const have = new Set(files(vendor))
  const differ = [
    ...[...want].filter(f => !have.has(f)).map(f => `missing from the vendored tree: ${f}`),
    ...[...have].filter(f => !want.has(f)).map(f => `not from upstream or a patch: ${f}`),
    ...[...want].filter(f => have.has(f) && (statSync(join(tree, f)).size !== statSync(join(vendor, f)).size
      || !readFileSync(join(tree, f)).equals(readFileSync(join(vendor, f))))).map(f => `differs: ${f}`),
  ]
  if (differ.length) {
    for (const line of differ) console.error(`check-vendor: ${line}`)
    process.exitCode = 1
  } else {
    console.log(`check-vendor: vendor/openmouse-protocol is upstream v${base} with ${readdirSync(patches).filter(n => n.endsWith('.patch')).length} patches, byte for byte.`)
  }
} finally {
  if (existsSync(work)) rmSync(work, { recursive: true, force: true })
}
