#!/usr/bin/env node
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { DEFAULT_THRESHOLDS, evaluateGate, formatMarkdownTable, runEngineSuite } from './checks.mjs'
import { createSyntheticFixtures } from './fixtures.mjs'

function parseLocalGame(raw) {
  const parts = {}
  for (const seg of raw.split(',')) {
    const eq = seg.indexOf('=')
    if (eq <= 0) continue
    parts[seg.slice(0, eq).trim()] = seg.slice(eq + 1).trim()
  }
  if (!parts.id || !parts.dir) {
    throw new Error(`--local-game requires id=<id>,dir=<path>[,name=<name>,family=<family>,noRecorder=true] (got: ${raw})`)
  }
  const noRec = parts.noRecorder !== 'false'
  return {
    id: parts.id,
    title: parts.name ?? parts.id,
    store: parts.store ?? 'Local Read-Only',
    installDir: path.resolve(parts.dir),
    exe: parts.exe ? path.resolve(parts.exe) : undefined,
    family: (parts.family ?? 'unreal').toLowerCase(),
    antiCheatClass: parts.antiCheatClass ?? (noRec ? 'unknown' : 'offline'),
    noRecorder: noRec,
    refused: noRec,
    refusalClass: noRec ? 'local-readonly' : undefined,
    uncompilable: false,
    synthetic: false,
  }
}

function parseArgs(argv) {
  const opts = {
    fork: null,
    forkInstallDir: null,
    candidate: null,
    candidateInstallDir: null,
    fixturesDir: null,
    localGames: [],
    out: null,
    startRuns: 3,
    allowCompile: false,
    maxStartReadyMs: DEFAULT_THRESHOLDS.maxStartReadyMs,
    maxFirstSnapshotMs: DEFAULT_THRESHOLDS.maxFirstSnapshotMs,
    maxIdlePrivateMb: DEFAULT_THRESHOLDS.maxIdlePrivateMb,
    maxInstallSizeMb: DEFAULT_THRESHOLDS.maxInstallSizeMb,
  }
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i]
    const next = () => {
      if (i + 1 >= argv.length) throw new Error(`missing value for ${a}`)
      return argv[++i]
    }
    if (a === '--fork') opts.fork = path.resolve(next())
    else if (a === '--fork-install-dir') opts.forkInstallDir = path.resolve(next())
    else if (a === '--candidate') opts.candidate = path.resolve(next())
    else if (a === '--candidate-install-dir') opts.candidateInstallDir = path.resolve(next())
    else if (a === '--fixtures-dir') opts.fixturesDir = path.resolve(next())
    else if (a === '--local-game') opts.localGames.push(parseLocalGame(next()))
    else if (a === '--out') opts.out = path.resolve(next())
    else if (a === '--start-runs') opts.startRuns = Math.max(1, Number.parseInt(next(), 10) || 3)
    else if (a === '--allow-compile') opts.allowCompile = true
    else if (a === '--max-start-ms') opts.maxStartReadyMs = Number(next())
    else if (a === '--max-snapshot-ms') opts.maxFirstSnapshotMs = Number(next())
    else if (a === '--max-mem-mb') opts.maxIdlePrivateMb = Number(next())
    else if (a === '--max-size-mb') opts.maxInstallSizeMb = Number(next())
    else if (a === '--help' || a === '-h') {
      process.stdout.write(
        'Usage: node run.mjs [--fork <exe>] [--candidate <exe>] [--fork-install-dir <dir>] [--candidate-install-dir <dir>] [--fixtures-dir <dir>] [--local-game id=...,dir=...,family=...] [--allow-compile] [--start-runs N] [--out <report.json>]\n',
      )
      process.exit(0)
    } else {
      throw new Error(`unknown option: ${a}`)
    }
  }
  if (!opts.fork && !opts.candidate) {
    throw new Error('provide at least one of --fork <exe> or --candidate <exe>')
  }
  return opts
}

async function main() {
  const opts = parseArgs(process.argv.slice(2))
  const ownedFixturesDir = !opts.fixturesDir
  const fixturesRoot = opts.fixturesDir ?? fs.mkdtempSync(path.join(os.tmpdir(), 'exo-shaders-fixtures-'))

  try {
    const synthetic = createSyntheticFixtures(fixturesRoot)
    const fixtures = [...synthetic, ...opts.localGames]
    const runOpts = {
      startRuns: opts.startRuns,
      allowCompile: opts.allowCompile,
    }

    let forkResult = null
    if (opts.fork) {
      forkResult = await runEngineSuite(
        { label: 'fork', command: opts.fork, installDir: opts.forkInstallDir },
        fixtures,
        runOpts,
      )
    }

    let candidateResult = null
    if (opts.candidate) {
      candidateResult = await runEngineSuite(
        { label: 'candidate', command: opts.candidate, installDir: opts.candidateInstallDir },
        fixtures,
        runOpts,
      )
    }

    const report = evaluateGate({
      forkResult,
      candidateResult,
      fixtures,
      thresholds: {
        maxStartReadyMs: opts.maxStartReadyMs,
        maxFirstSnapshotMs: opts.maxFirstSnapshotMs,
        maxIdlePrivateMb: opts.maxIdlePrivateMb,
        maxInstallSizeMb: opts.maxInstallSizeMb,
        honestyWindowMs: DEFAULT_THRESHOLDS.honestyWindowMs,
      },
    })

    process.stdout.write(formatMarkdownTable(report) + '\n')
    if (opts.out) {
      fs.mkdirSync(path.dirname(opts.out), { recursive: true })
      fs.writeFileSync(opts.out, JSON.stringify(report, null, 2) + '\n')
    }
    process.exit(report.overallPass ? 0 : 1)
  } finally {
    if (ownedFixturesDir) {
      try {
        fs.rmSync(fixturesRoot, { recursive: true, force: true })
      } catch {}
    }
  }
}

main().catch((err) => {
  process.stderr.write(`${err instanceof Error ? err.message : String(err)}\n`)
  process.exit(2)
})
