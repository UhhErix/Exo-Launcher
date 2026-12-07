import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

export const APP_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
export const REPO_ROOT = path.resolve(APP_ROOT, '..', '..')
export const RATCHET_PATH = path.join(APP_ROOT, 'tools', 'agent-docs-ratchet.json')
const BT = String.fromCharCode(96)

const SEARCH_ROOTS = [
  '',
  'native-ui',
  'cloud',
  'docs',
  'capture',
  'relay',
  'shield',
  'ExoLauncher',
  'tools',
]

const PATH_EXTENSIONS = new Set([
  '.cs', '.rs', '.toml', '.json', '.md', '.mjs', '.cjs', '.js', '.ps1', '.psm1', '.psd1',
  '.csproj', '.sln', '.exe', '.txt', '.yml', '.yaml', '.nsi', '.props', '.targets', '.css',
  '.html', '.ts', '.tsx', '.png', '.ico', '.svg', '.jsonc', '.pubxml',
])

const UNCHECKED = /[<>*$%{}|"~\u2026]|:\/\//

export function skillFiles(root) {
  const base = path.join(APP_ROOT, root)
  if (!fs.existsSync(base)) return []
  const out = []
  const walk = dir => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name)
      if (entry.isDirectory()) walk(full)
      else if (entry.name === 'SKILL.md') out.push(path.relative(APP_ROOT, full).replaceAll('\\', '/'))
    }
  }
  walk(base)
  return out
}

export function backticked(text) {
  return text.split(BT)
    .filter((part, index) => index % 2 === 1)
    .map(part => part.trim())
    .filter(part => part && !UNCHECKED.test(part))
}

export function repoTokens(text) {
  const words = backticked(text).flatMap(token => token.split(/\s+/))
  const out = []
  for (const word of words) {
    const token = word.replace(/[.,;:)]+$/, '').replaceAll('\\', '/')
    if (!token.includes('/') || !/[a-z]/i.test(token)) continue
    if (token.endsWith('/')) out.push(token)
    else if (PATH_EXTENSIONS.has(path.extname(token).toLowerCase())) out.push(token)
  }
  return out
}

let suffixIndex = null

export function repoSuffixes() {
  if (suffixIndex) return suffixIndex
  const files = new Set()
  const dirs = new Set()
  const walk = dir => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      if (entry.name === '.git' || entry.name === 'node_modules' || entry.name === 'target' || entry.name === 'bin' || entry.name === 'obj') continue
      const full = path.join(dir, entry.name)
      if (entry.isDirectory()) {
        dirs.add(path.relative(REPO_ROOT, full).replaceAll('\\', '/') + '/')
        walk(full)
      } else files.add(path.relative(REPO_ROOT, full).replaceAll('\\', '/'))
    }
  }
  walk(REPO_ROOT)
  suffixIndex = { files, dirs }
  return suffixIndex
}

export function suffixMatch(token) {
  const { files, dirs } = repoSuffixes()
  const pool = token.endsWith('/') ? dirs : files
  return [...pool].some(entry => entry === token || entry.endsWith('/' + token))
}

export function resolves(token, dir) {
  const targets = [dir, ...SEARCH_ROOTS.map(root => path.join(APP_ROOT, root)), REPO_ROOT]
  return targets.some(target => fs.existsSync(path.resolve(target, token))) || suffixMatch(token)
}

export function enforcedRows(markdown) {
  const start = markdown.indexOf('## Enforced rules')
  if (start < 0) return []
  const rest = markdown.slice(start + '## Enforced rules'.length)
  const end = rest.search(/\n## /)
  const section = end < 0 ? rest : rest.slice(0, end)
  const rows = []
  for (const line of section.split('\n')) {
    const text = line.trim()
    if (!text.startsWith('|')) continue
    const cells = text.split('|').map(cell => cell.trim())
    const rule = cells[1]
    const check = cells[2]
    if (cells.length < 4 || !rule || !check) continue
    if (/^-+$/.test(rule) || /^-+$/.test(check)) continue
    if (rule === 'Rule' || check === 'Enforced by') continue
    rows.push({ rule, check })
  }
  return rows
}

export const GAP_PATTERN = /not enforced|no static Rust check|does not scan/i

export function gapRows(rows) {
  return rows.filter(row => GAP_PATTERN.test(row.check))
}

export function countHexLiterals(dir) {
  const base = path.join(APP_ROOT, dir)
  if (!fs.existsSync(base)) return 0
  let count = 0
  const walk = current => {
    for (const entry of fs.readdirSync(current, { withFileTypes: true })) {
      const full = path.join(current, entry.name)
      if (entry.isDirectory()) walk(full)
      else if (entry.name.endsWith('.rs')) count += (fs.readFileSync(full, 'utf8').match(/\bhex\(/g) ?? []).length
    }
  }
  walk(base)
  return count
}

export function skillBody(text) {
  const clean = text.replaceAll('\r\n', '\n')
  if (!clean.startsWith('---')) return clean.trim()
  const end = clean.indexOf('\n---', 3)
  return (end < 0 ? clean : clean.slice(end + 4)).trim()
}

export function duplicateSkillBodies(files) {
  const byBody = new Map()
  for (const file of files) {
    const body = skillBody(fs.readFileSync(path.join(APP_ROOT, file), 'utf8'))
    if (!body) continue
    byBody.set(body, [...(byBody.get(body) ?? []), file])
  }
  return [...byBody.values()].filter(copies => copies.length > 1)
}

export function stubTargets(files) {
  const problems = []
  for (const file of files) {
    const name = path.basename(path.dirname(file))
    const target = backticked(skillBody(fs.readFileSync(path.join(APP_ROOT, file), 'utf8')))
      .find(token => token.endsWith('/SKILL.md'))
    if (!target) continue
    const canonical = 'apps/launcher/.agents/skills/' + name + '/SKILL.md'
    if (target !== canonical) problems.push(file + ' points at ' + target + ', not ' + canonical)
    else if (!fs.existsSync(path.join(APP_ROOT, canonical))) problems.push(canonical + ' is missing')
  }
  return problems
}

export function bytesOf(files) {
  let total = 0
  const perFile = {}
  for (const file of files) {
    const full = path.join(APP_ROOT, file)
    const size = fs.existsSync(full) ? fs.statSync(full).size : 0
    perFile[file] = size
    total += size
  }
  return { total, perFile }
}

export function evaluate(actual, baseline) {
  const problems = []
  if (actual.notEnforcedRows > baseline.notEnforcedRows) {
    problems.push('not-enforced rows grew (' + baseline.notEnforcedRows + ' -> ' + actual.notEnforcedRows + '): enforce the row or remove it')
  }
  if (actual.hexLiterals > baseline.hexLiterals) {
    problems.push('hex() literals in native-ui/crates/exo-ui/src grew (' + baseline.hexLiterals + ' -> ' + actual.hexLiterals + '): add a token to exo-kit/src/tokens.rs')
  }
  for (const [file, size] of Object.entries(actual.bytes)) {
    const limit = baseline.bytes[file]
    if (limit != null && size > limit) problems.push(file + ' grew (' + limit + ' -> ' + size + ' bytes): delete prose, do not add')
  }
  if (actual.totalBytes > baseline.totalBytes) {
    problems.push('agent text grew (' + baseline.totalBytes + ' -> ' + actual.totalBytes + ' bytes)')
  }
  for (const file of Object.keys(baseline.bytes)) {
    if (actual.bytes[file] == null) problems.push(file + ' is in the ratchet but no longer exists: run --update')
  }
  return problems
}

export function tighten(actual, baseline) {
  const bytes = {}
  for (const [file, size] of Object.entries(actual.bytes)) {
    const limit = baseline.bytes[file]
    bytes[file] = limit == null ? size : Math.min(limit, size)
  }
  return {
    notEnforcedRows: Math.min(baseline.notEnforcedRows ?? actual.notEnforcedRows, actual.notEnforcedRows),
    hexLiterals: Math.min(baseline.hexLiterals ?? actual.hexLiterals, actual.hexLiterals),
    totalBytes: Math.min(baseline.totalBytes ?? actual.totalBytes, actual.totalBytes),
    bytes,
  }
}

function readRatchet(fallback) {
  if (!fs.existsSync(RATCHET_PATH)) return fallback
  return JSON.parse(fs.readFileSync(RATCHET_PATH, 'utf8'))
}

export function measure() {
  const docs = [...new Set([
    'AGENTS.md',
    'DESIGN.md',
    '../../AGENTS.md',
    '../../CLAUDE.md',
    ...skillFiles('.claude/skills'),
    ...skillFiles('.agents/skills'),
    ...skillFiles('apps/launcher/.agents/skills'),
  ])]
  const bytes = bytesOf(docs)
  return {
    docs,
    bytes,
    rows: enforcedRows(fs.readFileSync(path.join(APP_ROOT, 'AGENTS.md'), 'utf8').replaceAll('\r\n', '\n')),
    hexLiterals: countHexLiterals('native-ui/crates/exo-ui/src'),
  }
}

export function missingPaths(docs, ignore) {
  const problems = []
  for (const doc of docs) {
    const full = path.join(APP_ROOT, doc)
    if (!fs.existsSync(full)) {
      problems.push(doc + ' is missing')
      continue
    }
    const dir = path.dirname(full)
    for (const token of repoTokens(fs.readFileSync(full, 'utf8'))) {
      if (ignore.some(prefix => token === prefix || token.startsWith(prefix))) continue
      if (!resolves(token, dir)) problems.push(doc + ': ' + token + ' does not exist')
    }
  }
  return problems
}

export function runCli() {
  const args = process.argv.slice(2)
  const { docs, bytes, rows, hexLiterals } = measure()
  const gaps = gapRows(rows)
  const actual = { notEnforcedRows: gaps.length, hexLiterals, totalBytes: bytes.total, bytes: bytes.perFile }
  const previous = readRatchet({ ignore: [] })
  const ignore = args.includes('--update') ? (previous.ignore ?? []) : (previous.ignore ?? [])
  const problems = missingPaths(docs, ignore)
  const skills = docs.filter(file => file.endsWith('/SKILL.md'))
  const stubs = skillFiles('.claude/skills').length ? stubTargets(skillFiles('.claude/skills')) : []

  if (args.includes('--update')) {
    const base = Object.keys(previous.bytes ?? {}).length ? previous : { ...actual, bytes: {} }
    const next = tighten(actual, base)
    fs.writeFileSync(RATCHET_PATH, JSON.stringify({ ...next, ignore }, null, 2) + '\n', 'utf8')
    console.log('agent docs ratchet updated: ' + gaps.length + ' gap rows, ' + hexLiterals + ' hex() literals, ' + bytes.total + ' bytes')
    if (problems.length) {
      console.error(problems.join('\n'))
      process.exit(1)
    }
    return
  }

  const baseline = previous.notEnforcedRows == null ? actual : previous
  problems.push(...evaluate(actual, baseline))
  problems.push(...stubs)
  for (const copy of duplicateSkillBodies(skills)) {
    problems.push('duplicate skill body in ' + copy.join(' and ') + ': keep the body in apps/launcher/.agents/skills and a pointer elsewhere')
  }
  if (problems.length) {
    console.error(problems.join('\n'))
    process.exit(1)
  }
  console.log('Agent docs ok: ' + docs.length + ' files (' + bytes.total + ' bytes), ' + rows.length + ' rules (' + gaps.length + ' gaps ratcheted), ' + hexLiterals + ' hex() literals in exo-ui.')
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  runCli()
}