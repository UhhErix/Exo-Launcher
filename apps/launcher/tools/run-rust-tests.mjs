#!/usr/bin/env node
import { spawn, spawnSync } from 'node:child_process'
import { availableParallelism } from 'node:os'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const LAUNCHER_DIR = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const NATIVE_UI_DIR = resolve(LAUNCHER_DIR, 'native-ui')
const RECOVERY_MODEL_DIR = resolve(NATIVE_UI_DIR, 'recovery-model')

function packageLabel(packageId, targetName) {
  if (typeof packageId === 'string' && packageId.length > 0) {
    const hashMatch = /([^/#@\\]+)#/.exec(packageId)
    if (hashMatch) return `${hashMatch[1]}:${targetName ?? 'bin'}`
    const spaceMatch = /^([^\s]+)/.exec(packageId)
    if (spaceMatch && !spaceMatch[1].includes('://')) return `${spaceMatch[1]}:${targetName ?? 'bin'}`
  }
  return targetName ?? 'test'
}

export function parseCompiledTestExecutables(stdout) {
  const binaries = []
  const seen = new Set()
  for (const raw of stdout.split(/\r?\n/)) {
    const line = raw.trim()
    if (!line.startsWith('{')) continue
    let msg
    try {
      msg = JSON.parse(line)
    } catch {
      continue
    }
    if (msg.reason === 'compiler-artifact' && msg.profile?.test === true && typeof msg.executable === 'string' && msg.executable.length > 0) {
      if (!seen.has(msg.executable)) {
        seen.add(msg.executable)
        binaries.push({
          name: packageLabel(msg.package_id, msg.target?.name),
          target: msg.target?.name ?? 'test',
          kind: Array.isArray(msg.target?.kind) ? msg.target.kind[0] : 'test',
          executable: msg.executable,
        })
      }
    }
  }
  return binaries
}

export function parseTestSummary(output) {
  let passed = 0
  let failed = 0
  let ignored = 0
  for (const line of output.split(/\r?\n/)) {
    const m = /^test result:\s+\w+\.\s+(\d+)\s+passed;\s+(\d+)\s+failed;\s+(\d+)\s+ignored/.exec(line.trim())
    if (m) {
      passed += Number(m[1])
      failed += Number(m[2])
      ignored += Number(m[3])
    }
  }
  return { passed, failed, ignored }
}

function runExecutable(bin, testArgs, cwd) {
  return new Promise(resolvePromise => {
    const started = Date.now()
    const child = spawn(bin.executable, testArgs, { cwd, stdio: ['ignore', 'pipe', 'pipe'] })
    let out = ''
    let err = ''
    child.stdout.on('data', chunk => { out += chunk.toString('utf8') })
    child.stderr.on('data', chunk => { err += chunk.toString('utf8') })
    child.on('error', e => {
      resolvePromise({ ...bin, ok: false, code: 1, ms: Date.now() - started, stdout: out, stderr: `${err}\n${e.message}`, summary: { passed: 0, failed: 1, ignored: 0 } })
    })
    child.on('close', code => {
      const combined = `${out}\n${err}`
      resolvePromise({ ...bin, ok: code === 0, code: code ?? 1, ms: Date.now() - started, stdout: out, stderr: err, summary: parseTestSummary(combined) })
    })
  })
}

export async function runPool(items, concurrency, worker) {
  const limit = Math.max(1, Math.min(concurrency, items.length || 1))
  const results = new Array(items.length)
  let next = 0
  async function loop() {
    while (next < items.length) {
      const idx = next++
      results[idx] = await worker(items[idx], idx)
    }
  }
  await Promise.all(Array.from({ length: limit }, () => loop()))
  return results
}

function runRecoveryModel(opts) {
  const started = Date.now()
  const result = spawnSync('cargo', ['test', '--manifest-path', resolve(RECOVERY_MODEL_DIR, 'Cargo.toml'), '--locked'], {
    cwd: opts.cwd,
    encoding: 'utf8',
    maxBuffer: 256 * 1024 * 1024,
  })
  const output = `${result.stdout ?? ''}\n${result.stderr ?? ''}`
  return {
    ok: result.status === 0,
    code: result.status ?? 1,
    ms: Date.now() - started,
    output,
    summary: parseTestSummary(output),
  }
}

function parseCli(argv) {
  const opts = { jobs: Math.max(1, Math.min(4, Math.floor(availableParallelism() / 2) || 2)), cwd: NATIVE_UI_DIR, json: false, cargoArgs: [], testArgs: [] }
  const sep = argv.indexOf('--')
  const own = sep >= 0 ? argv.slice(0, sep) : argv
  if (sep >= 0) opts.testArgs = argv.slice(sep + 1)
  for (let i = 0; i < own.length; i++) {
    const a = own[i]
    if (a === '--jobs' || a === '-j') opts.jobs = Math.max(1, Number(own[++i] ?? 2))
    else if (a === '--cwd') opts.cwd = resolve(own[++i])
    else if (a === '--json') opts.json = true
    else opts.cargoArgs.push(a)
  }
  return opts
}

async function main() {
  const opts = parseCli(process.argv.slice(2))
  const compileStart = Date.now()
  const buildArgs = ['test', '--workspace', '--locked', '--no-run', '--message-format=json', ...opts.cargoArgs]
  const build = spawnSync('cargo', buildArgs, { cwd: opts.cwd, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 })
  const compileMs = Date.now() - compileStart
  if (build.status !== 0) {
    if (build.stderr) process.stderr.write(build.stderr)
    process.exitCode = build.status ?? 1
    return
  }
  const binaries = parseCompiledTestExecutables(build.stdout)
  binaries.sort((a, b) => (b.target === 'exo-ui' ? 1 : 0) - (a.target === 'exo-ui' ? 1 : 0))
  const runStart = Date.now()
  const results = await runPool(binaries, opts.jobs, bin => runExecutable(bin, opts.testArgs, opts.cwd))
  const runMs = Date.now() - runStart
  const model = runRecoveryModel(opts)
  const totals = [...results.map(r => r.summary), model.summary].reduce((acc, s) => ({
    passed: acc.passed + s.passed,
    failed: acc.failed + s.failed,
    ignored: acc.ignored + s.ignored,
  }), { passed: 0, failed: 0, ignored: 0 })
  const failedBins = results.filter(r => !r.ok)
  const ok = failedBins.length === 0 && model.ok
  if (opts.json) {
    process.stdout.write(JSON.stringify({ ok, binaries: binaries.length, jobs: opts.jobs, compileMs, runMs, totals, failed: failedBins.map(f => ({ name: f.name, code: f.code })), recoveryModel: { ok: model.ok, code: model.code, totals: model.summary } }) + '\n')
  } else {
    process.stdout.write(`Rust tests: ${totals.passed} passed, ${totals.failed} failed, ${totals.ignored} ignored across ${binaries.length} binaries (compile ${(compileMs / 1000).toFixed(2)}s, run ${(runMs / 1000).toFixed(2)}s, jobs=${opts.jobs})\n`)
    process.stdout.write(`Recovery model: ${model.summary.passed} passed, ${model.summary.failed} failed (${(model.ms / 1000).toFixed(2)}s)\n`)
  }
  if (!ok) {
    for (const f of failedBins) {
      process.stderr.write(`\n--- FAILED ${f.name} (exit ${f.code}, ${f.ms}ms) ---\n`)
      if (f.stdout) process.stderr.write(f.stdout)
      if (f.stderr) process.stderr.write(f.stderr)
    }
    if (!model.ok) process.stderr.write(`\n--- FAILED recovery-model (exit ${model.code}, ${model.ms}ms) ---\n${model.output}\n`)
    process.exitCode = 1
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await main()
}
