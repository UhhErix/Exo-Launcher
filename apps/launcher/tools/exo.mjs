#!/usr/bin/env node
//   node tools/exo.mjs quick [app-directory] [--all] [--list]
//   node tools/exo.mjs gates [repo] [--only a,b] [--skip a,b] [--rust|--host|--fast|--changed] [--serial] [--list]
//   node tools/exo.mjs status [repo...]
//   node tools/exo.mjs board [--owner x] [--status todo] [--tier 1]
//   node tools/exo.mjs ship [repo]
import { execFileSync, execSync, spawnSync } from 'node:child_process'
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const HERE = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const HOME = process.env.EXO_HOME ?? dirname(HERE)
const REPOS = ['ExoLauncher', 'ExoSite']
const BOARD = process.env.EXO_BOARD ?? join(process.env.USERPROFILE ?? HOME, '.exo-team', 'ideas.md')

const PRESETS = {
  fast: ['fmt', 'comments', 'contracts', 'icons', 'tools'],
  rust: ['fmt', 'comments', 'contracts', 'icons', 'tools', 'clippy', 'rust-test'],
  host: ['comments', 'contracts', 'icons', 'tools', 'host-build', 'host-test', 'deps-security'],
}

export function parseBoard(md) {
  const rows = []
  let tier = null
  for (const line of md.split(/\r?\n/)) {
    const t = /^##\s+Tier\s+(\d+)/i.exec(line)
    if (t) { tier = Number(t[1]); continue }
    if (!line.startsWith('|')) continue
    const cells = line.split('|').slice(1, -1).map(c => c.trim())
    if (cells.length < 4 || cells[0] === 'ID' || /^-+$/.test(cells[0])) continue
    rows.push({ id: cells[0], idea: cells[1], owner: cells[2], status: cells[3], tier })
  }
  return rows
}

export function errorLines(output, max = 8) {
  const lines = output.split(/\r?\n/).map(l => l.trim()).filter(Boolean)
  const matched = lines
    .filter(l => !/\bwarning\b/i.test(l) && /\berror\b|\bfailed\b|✖|\bFAIL\b|panicked|Diff in /i.test(l) && !/\bfailed:\s*0\b|\b0 error/i.test(l))
    .slice(0, max)
  if (matched.length > 0) return matched
  return lines.slice(-Math.min(max, lines.length))
}

export function parseGitStatus(text) {
  const out = { branch: null, head: null, ahead: 0, behind: 0, dirty: 0 }
  for (const line of text.split(/\r?\n/)) {
    if (line.startsWith('# branch.oid ')) out.head = line.slice(13, 21)
    else if (line.startsWith('# branch.head ')) out.branch = line.slice(14)
    else if (line.startsWith('# branch.ab ')) { const [a, b] = line.slice(12).split(' '); out.ahead = Number(a); out.behind = -Number(b) }
    else if (line && !line.startsWith('#')) out.dirty++
  }
  return out
}

export function discoverToolTests(launcherDir = HERE) {
  const toolsDir = join(launcherDir, 'tools')
  if (!existsSync(toolsDir)) return ['tools/exo.test.mjs']
  const found = readdirSync(toolsDir)
    .filter(f => f.endsWith('.test.mjs') && f !== 'check-agent-docs.test.mjs')
    .sort()
    .map(f => `tools/${f}`)
  return found.length > 0 ? found : ['tools/exo.test.mjs']
}

const FMT = { name: 'fmt', cwd: 'native-ui', cmd: 'cargo fmt --all --check', scope: 'rust' }
const CONTRACTS = { name: 'contracts', cwd: '.', cmd: 'node tools/check-contracts.mjs && node --test tools/check-contracts.test.mjs', scope: 'all' }
const ICONS = { name: 'icons', cwd: '.', cmd: 'node tools/gen-icons.mjs --verify', scope: 'all' }

export function buildLauncherGates(launcherDir = HERE, opts = {}) {
  const toolTests = discoverToolTests(launcherDir)
  const rustTestCmd = opts.serial
    ? 'cargo test --workspace --locked'
    : 'node ../tools/run-rust-tests.mjs'
  return [
    FMT,
    { name: 'comments', cwd: '.', cmd: 'node tools/check-comments.mjs', scope: 'all' },
    CONTRACTS,
    ICONS,
    { name: 'tools', cwd: '.', cmd: `node --test ${toolTests.join(' ')}`, scope: 'all' },
    { name: 'clippy', cwd: 'native-ui', cmd: 'cargo clippy --workspace --locked -- -D warnings', scope: 'rust' },
    { name: 'rust-test', cwd: 'native-ui', cmd: rustTestCmd, scope: 'rust' },
    { name: 'host-build', cwd: '.', cmd: 'dotnet build ExoLauncher/ExoLauncher.csproj -c Release -p:Platform=x64 -m:1 -clp:ErrorsOnly', scope: 'host' },
    { name: 'host-test', cwd: '.', cmd: 'dotnet test --project ExoLauncher.Tests/ExoLauncher.Tests.csproj -c Release -p:Platform=x64 -nologo', scope: 'host' },
    { name: 'deps-security', cwd: '.', cmd: 'pwsh -NoProfile -File tools/Test-DependencySecurity.ps1', scope: 'host' },
  ]
}

export function classifyChangedFiles(files) {
  let rust = false
  let host = false
  for (const raw of files) {
    const f = raw.replaceAll('\\', '/').trim()
    if (!f) continue
    if (/^(apps\/launcher\/)?(native-ui|contracts\/host-v1\.json|contracts\/whats-new\.json|docs\/media\/logo\.png)/.test(f)) rust = true
    if (/^(apps\/launcher\/)?(ExoLauncher|ExoLauncher\.Tests|ExoLauncher\.SteamIpc|Directory\.Build|BannedSymbols\.txt|global\.json|ExoLauncher\.sln|contracts\/host-v1\.json)/.test(f)) host = true
  }
  return { rust, host }
}

export function selectGates(all, { only, skip, preset, changedFiles } = {}) {
  const names = new Set(all.map(g => g.name))
  let allow = null
  if (preset) {
    if (!PRESETS[preset]) throw new Error(`unknown preset: ${preset}`)
    allow = new Set(PRESETS[preset])
  }
  if (only && only.length > 0) {
    for (const n of only) {
      if (!names.has(n)) throw new Error(`unknown gate '${n}'; valid gates: ${[...names].join(', ')}`)
    }
    allow = new Set(only)
  }
  const deny = new Set()
  if (skip && skip.length > 0) {
    for (const n of skip) {
      if (!names.has(n)) throw new Error(`unknown gate in --skip '${n}'; valid gates: ${[...names].join(', ')}`)
      deny.add(n)
    }
  }
  const scopeFilter = changedFiles ? classifyChangedFiles(changedFiles) : null
  return all.filter(g => {
    if (allow && !allow.has(g.name)) return false
    if (deny.has(g.name)) return false
    if (scopeFilter && !allow) {
      if (g.scope === 'rust' && !scopeFilter.rust) return false
      if (g.scope === 'host' && !scopeFilter.host) return false
    }
    return true
  })
}

export function formatFailureMessage(gate, exitCode, ms, errors) {
  const secs = (ms / 1000).toFixed(2)
  const head = `Gate '${gate.name}' failed (exit ${exitCode}, ${secs}s): ${gate.cmd}`
  if (!errors || errors.length === 0) return head
  return `${head}\n  ${errors.join('\n  ')}`
}

const git = (repo, args) => execSync(`git -C "${repo}" ${args}`, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] })

function resolveCommentsTsEnv(launcherDir) {
  if (process.env.EXO_COMMENTS_TS_PATH) return {}
  const localTs = join(launcherDir, 'tools', 'node_modules', 'typescript', 'lib', 'typescript.js')
  if (existsSync(localTs)) return { EXO_COMMENTS_TS_PATH: pathToFileURL(localTs).href }
  try {
    const common = git(launcherDir, 'rev-parse --git-common-dir').trim()
    const commonFull = resolve(launcherDir, common)
    const siblingTs = join(dirname(commonFull), 'apps', 'launcher', 'tools', 'node_modules', 'typescript', 'lib', 'typescript.js')
    if (existsSync(siblingTs)) return { EXO_COMMENTS_TS_PATH: pathToFileURL(siblingTs).href }
  } catch { }
  return {}
}

function isLauncherRepo(dir) {
  return existsSync(join(dir, 'native-ui', 'Cargo.toml')) && existsSync(join(dir, 'ExoLauncher', 'ExoLauncher.csproj'))
}

const repoPath = name => {
  if (!name || name === '.' || name === 'launcher') return isLauncherRepo(HERE) ? HERE : join(HOME, 'ExoLauncher')
  return /[\\/]/.test(name) ? resolve(name) : join(HOME, name)
}

function getChangedFiles(repo) {
  const files = new Set()
  try {
    for (const line of git(repo, 'diff --name-only origin/main...HEAD').split(/\r?\n/)) {
      if (line.trim()) files.add(line.trim())
    }
  } catch { }
  try {
    for (const line of git(repo, 'status --porcelain').split(/\r?\n/)) {
      if (line.length > 3) files.add(line.slice(3).trim())
    }
  } catch { }
  return [...files]
}

function worktreeFiles(repo) {
  const raw = execFileSync('git', ['status', '--porcelain=v1', '-z', '--no-renames', '--untracked-files=all'], {
    cwd: repo, encoding: 'utf8', maxBuffer: 16 * 1024 * 1024,
  })
  return raw.split('\0').filter(Boolean).map(record => {
    if (/^(?:.U|U.|AA|DD)/.test(record)) throw new Error(`unresolved merge: ${record.slice(3)}`)
    return record.slice(3).replace(/^apps\/launcher\//, '')
  })
}

function quick(args) {
  const list = boolFlag(args, 'list')
  const all = boolFlag(args, 'all')
  if (args.length > 1 || args[0]?.startsWith('-')) throw new Error('usage: exo quick [app-directory] [--all] [--list]')
  const repo = args.length ? resolve(args[0]) : HERE
  const launcher = isLauncherRepo(repo)
  const cinema = existsSync(join(repo, 'src/ExoCinema/ExoCinema.csproj')) && existsSync(join(repo, 'native-ui/Cargo.toml'))
  if (!launcher && !cinema) throw new Error('expected apps/launcher or the Exo Cinema root')
  const files = worktreeFiles(repo)
  const touches = pattern => files.some(f => pattern.test(f))
  const native = all || touches(/^(native-ui\/|contracts\/|docs\/media\/logo\.png$)/)
  const host = all || touches(/^(ExoLauncher|src\/|tests\/ExoCinema\.Tests\/|contracts\/|Directory\.Build\.|global\.json$|BannedSymbols\.txt$)/)
  const tools = all || touches(/^(tools\/|setup\/|tests\/.*\.mjs$|Install-ExoLauncher\.ps1$|exo\.json$)/)
  const capture = launcher && (all || touches(/^(capture\/|native-ui\/crates\/exo-capture\/)/))
  const icons = all || touches(/^(tools\/(icons\/|gen-icons\.mjs|package(-lock)?\.json)|native-ui\/crates\/exo-kit\/(assets\/icons\/|icons\/|src\/icons[./]))/)
  const checks = []
  const pending = []
  if (files.length || all) checks.push({ name: 'whitespace', cmd: 'git diff --check HEAD' })
  if (native) checks.push(FMT)
  if (all || touches(/\.(?:[cm]?js|tsx?|cs|css|ps1|psm1)$|^tools\/comments-ratchet\.json$/i)) {
    checks.push({ name: 'comments', cmd: launcher ? 'node tools/check-comments.mjs --worktree' : 'node tools/check-comments.mjs' })
  }
  if (launcher) {
    if (native || host || tools) checks.push(CONTRACTS)
    if (native || touches(/^tools\/(check-spacing|spacing-baseline)/)) checks.push({ name: 'spacing', cmd: 'node tools/check-spacing.mjs' })
    if (tools) checks.push({ name: 'tool-tests', cmd: 'node --test tools/exo.test.mjs tools/check-comments.test.mjs tools/check-spacing.test.mjs tools/check-bench.test.mjs tools/check-proofs.test.mjs' })
  } else if (all || files.length) {
    checks.push({ name: 'cinema-tests', cmd: 'node --test "tests/*.test.mjs"' })
  }
  if (icons) checks.push(ICONS)
  if (native || host || capture || touches(/^tools\/Build-/i)) {
    const script = launcher ? 'tools/Build-Exo.ps1' : 'tools/Build-Cinema.ps1'
    const args = ['-NoProfile', '-File', script, '-DryRun']
    if (launcher) args.push('-IsolatedTarget')
    if (capture) args.push('-IncludeAddons')
    checks.push({ name: 'build-plan', cmd: `pwsh ${args.join(' ')}`, run: () => buildPreview(repo, args) })
  }
  if (native) pending.push('clippy', 'rust-test', ...(launcher ? ['recovery', 'proofs', 'bench'] : ['playback']))
  if (host) pending.push('host-build', 'host-test')
  if (launcher && (host || capture)) pending.push('deps-security')
  if (all || touches(/^native-ui\/(.*\/)?(Cargo\.(lock|toml)|deny\.toml)$/)) pending.push('cargo-deny')
  if (capture) pending.push('capture-test')
  if (launcher && tools) pending.push('full-tool-tests')
  if (touches(/^\.github\/workflows\//)) pending.push('workflow-review')
  if (touches(/^cloud\//)) pending.push('cloud-tests')
  return { ...runGates(repo, launcher ? 'launcher' : 'cinema', checks, list), changed: files.length, pending }
}

function buildPreview(repo, args) {
  const dir = mkdtempSync(join(tmpdir(), 'exo-quick-'))
  try {
    const report = join(dir, 'plan.json')
    const result = spawnSync('pwsh', [...args, '-JsonReport', report], { cwd: repo, encoding: 'utf8' })
    if (result.status === 0) {
      const plan = JSON.parse(readFileSync(report, 'utf8'))
      result.layers = plan.layers
        ? Object.fromEntries(Object.entries(plan.layers).map(([key, { status }]) => [key, status]))
        : { host: plan.hostStatus, 'rune-ui': plan.uiStatus }
    }
    return result
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
}

function status(names) {
  return (names.length ? names : REPOS).map(name => {
    const repo = repoPath(name)
    if (!existsSync(join(repo, '.git'))) return { repo: name, missing: true }
    try { return { repo: name, ...parseGitStatus(git(repo, 'status --porcelain=v2 --branch')) } } catch (e) { return { repo: name, error: String(e.message).split('\n')[0] } }
  })
}

function gates(name, opts) {
  const repo = repoPath(name)
  const label = name ?? (isLauncherRepo(repo) ? 'launcher' : 'ExoLauncher')
  let all
  if (isLauncherRepo(repo)) {
    all = buildLauncherGates(repo, opts)
  } else {
    const file = join(repo, 'exo.json')
    if (!existsSync(file)) return { repo: label, ok: false, error: `no exo.json in ${repo}` }
    all = JSON.parse(readFileSync(file, 'utf8')).gates ?? []
  }
  const changedFiles = opts.changed ? getChangedFiles(repo) : null
  let selected
  try {
    selected = selectGates(all, { only: opts.only, skip: opts.skip, preset: opts.preset, changedFiles })
  } catch (e) {
    process.stderr.write(`Error: ${e.message}\n`)
    return { repo: label, ok: false, error: e.message, steps: [] }
  }
  return runGates(repo, label, selected, opts.list)
}

function runGates(repo, label, selected, list) {
  if (list) {
    return { repo: label, ok: true, list: selected.map(g => ({ name: g.name, cwd: g.cwd ?? '.', cmd: g.cmd })) }
  }
  if (selected.length === 0) {
    return { repo: label, ok: true, skippedAll: true, steps: [] }
  }
  const extraEnv = isLauncherRepo(repo) ? resolveCommentsTsEnv(repo) : {}
  const steps = []
  let failedGate = null
  let message = null
  for (const g of selected) {
    const t = Date.now()
    const r = typeof g.run === 'function' ? g.run() : spawnSync(g.cmd, {
      cwd: join(repo, g.cwd ?? '.'),
      shell: true,
      encoding: 'utf8',
      env: { ...process.env, ...extraEnv },
      maxBuffer: 256 * 1024 * 1024,
    })
    const ms = Date.now() - t
    const ok = r.status === 0
    const errs = ok ? [] : errorLines(`${r.stdout ?? ''}\n${r.stderr ?? ''}\n${r.error?.message ?? ''}`)
    steps.push({ name: g.name, ok, ms, ...(r.layers && { layers: r.layers }), ...(ok ? {} : { exitCode: r.status ?? 1, cmd: g.cmd, errors: errs }) })
    if (!ok) {
      failedGate = g.name
      message = formatFailureMessage(g, r.status ?? 1, ms, errs)
      process.stderr.write(`${message}\n`)
      break
    }
  }
  const ok = failedGate === null && steps.length > 0
  return { repo: label, ok, ...(failedGate ? { failedGate, message } : {}), steps }
}

function ship(name) {
  const repo = repoPath(name)
  let tag = null
  try { tag = git(repo, 'describe --tags --abbrev=0').trim() } catch { }
  return { repo: name ?? 'ExoLauncher', tag, since: Number(git(repo, `rev-list --count ${tag ? tag + '..' : ''}HEAD`).trim()), head: git(repo, 'rev-parse --short=8 HEAD').trim() }
}

function flag(args, name) {
  const i = args.indexOf(`--${name}`)
  return i < 0 ? null : args.splice(i, 2)[1]
}

function boolFlag(args, name) {
  const i = args.indexOf(`--${name}`)
  if (i < 0) return false
  args.splice(i, 1)
  return true
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [cmd, ...args] = process.argv.slice(2)
  let out
  if (cmd === 'status') out = status(args)
  else if (cmd === 'quick') {
    try { out = quick(args) } catch (e) { out = { ok: false, error: e.message } }
  } else if (cmd === 'gates') {
    const only = flag(args, 'only')?.split(',').filter(Boolean)
    const skip = flag(args, 'skip')?.split(',').filter(Boolean)
    const preset = boolFlag(args, 'fast') ? 'fast' : (boolFlag(args, 'rust') ? 'rust' : (boolFlag(args, 'host') ? 'host' : null))
    const changed = boolFlag(args, 'changed')
    const serial = boolFlag(args, 'serial')
    const list = boolFlag(args, 'list')
    out = gates(args[0], { only, skip, preset, changed, serial, list })
  } else if (cmd === 'board') {
    const owner = flag(args, 'owner'), st = flag(args, 'status'), tier = flag(args, 'tier')
    out = parseBoard(readFileSync(BOARD, 'utf8')).filter(r => (!owner || r.owner === owner) && (!st || r.status.startsWith(st)) && (!tier || r.tier === Number(tier)))
  } else if (cmd === 'ship') out = ship(args[0])
  else { out = { error: 'usage: exo quick|status|gates|board|ship' }; process.exitCode = 2 }
  if (out?.ok === false) process.exitCode = 1
  process.stdout.write(JSON.stringify(out) + '\n')
}
