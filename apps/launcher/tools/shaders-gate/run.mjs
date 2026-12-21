#!/usr/bin/env node
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import {
  DEFAULT_THRESHOLDS,
  evaluateCapabilities,
  evaluateCapability,
  evaluateGate,
  formatCapabilityTable,
  formatMarkdownTable,
  formatSummaryTable,
  loadCapabilities,
  runEngineSuite,
} from './checks.mjs'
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
    native: null,
    nativeInstallDir: null,
    fixturesDir: null,
    localGames: [],
    out: null,
    startRuns: 3,
    allowCompile: false,
    capability: null,
    summary: false,
    listCapabilities: false,
    capabilitiesPath: null,
    maxStartReadyMs: DEFAULT_THRESHOLDS.maxStartReadyMs,
    maxFirstSnapshotMs: DEFAULT_THRESHOLDS.maxFirstSnapshotMs,
    maxIdlePrivateMb: DEFAULT_THRESHOLDS.maxIdlePrivateMb,
    maxInstallSizeMb: DEFAULT_THRESHOLDS.maxInstallSizeMb,
    maxControlLatencyMs: DEFAULT_THRESHOLDS.maxControlLatencyMs,
  }
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i]
    const next = () => {
      if (i + 1 >= argv.length) throw new Error(`missing value for ${a}`)
      return argv[++i]
    }
    if (a === '--fork') opts.fork = path.resolve(next())
    else if (a === '--fork-install-dir') opts.forkInstallDir = path.resolve(next())
    else if (a === '--native' || a === '--candidate') opts.native = path.resolve(next())
    else if (a === '--native-install-dir' || a === '--candidate-install-dir') opts.nativeInstallDir = path.resolve(next())
    else if (a === '--fixtures-dir') opts.fixturesDir = path.resolve(next())
    else if (a === '--local-game') opts.localGames.push(parseLocalGame(next()))
    else if (a === '--out') opts.out = path.resolve(next())
    else if (a === '--start-runs') opts.startRuns = Math.max(1, Number.parseInt(next(), 10) || 3)
    else if (a === '--allow-compile') opts.allowCompile = true
    else if (a === '--capability') opts.capability = next().trim()
    else if (a === '--summary') opts.summary = true
    else if (a === '--list-capabilities') opts.listCapabilities = true
    else if (a === '--capabilities') opts.capabilitiesPath = path.resolve(next())
    else if (a === '--max-start-ms') opts.maxStartReadyMs = Number(next())
    else if (a === '--max-snapshot-ms') opts.maxFirstSnapshotMs = Number(next())
    else if (a === '--max-mem-mb') opts.maxIdlePrivateMb = Number(next())
    else if (a === '--max-size-mb') opts.maxInstallSizeMb = Number(next())
    else if (a === '--max-control-ms') opts.maxControlLatencyMs = Number(next())
    else if (a === '--help' || a === '-h') {
      process.stdout.write(
        'Usage: node run.mjs [--fork <exe>] [--native <adapter.exe>] [--capability <id|all|summary>] [--summary] [--list-capabilities] [--capabilities <json>] [--fork-install-dir <dir>] [--native-install-dir <dir>] [--fixtures-dir <dir>] [--local-game id=...,dir=...,family=...] [--allow-compile] [--start-runs N] [--out <report.json>]\n',
      )
      process.exit(0)
    } else {
      throw new Error(`unknown option: ${a}`)
    }
  }
  if (opts.capability === 'summary') {
    opts.summary = true
    opts.capability = null
  } else if (opts.capability === 'all') {
    opts.capability = null
  }
  if (!opts.listCapabilities && !opts.fork && !opts.native) {
    throw new Error('provide at least one of --fork <exe> or --native <adapter.exe>')
  }
  return opts
}

async function main() {
  const opts = parseArgs(process.argv.slice(2))
  const capabilities = opts.capabilitiesPath ? loadCapabilities(opts.capabilitiesPath) : loadCapabilities()

  if (opts.listCapabilities) {
    const lines = [
      '| Order | ID | Capability |',
      '| --- | --- | --- |',
    ]
    capabilities.forEach((c, idx) => {
      lines.push(`| ${idx + 1} | ${c.id} | ${c.label} |`)
    })
    process.stdout.write(lines.join('\n') + '\n')
    process.exit(0)
  }

  if (opts.capability && !capabilities.some((c) => c.id === opts.capability)) {
    const valid = capabilities.map((c) => c.id).join(', ')
    throw new Error(`unknown capability '${opts.capability}'. Valid capabilities: ${valid}`)
  }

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

    let nativeResult = null
    if (opts.native) {
      nativeResult = await runEngineSuite(
        { label: 'native', command: opts.native, installDir: opts.nativeInstallDir },
        fixtures,
        runOpts,
      )
    }

    const thresholds = {
      maxStartReadyMs: opts.maxStartReadyMs,
      maxFirstSnapshotMs: opts.maxFirstSnapshotMs,
      maxIdlePrivateMb: opts.maxIdlePrivateMb,
      maxInstallSizeMb: opts.maxInstallSizeMb,
      maxControlLatencyMs: opts.maxControlLatencyMs,
      honestyWindowMs: DEFAULT_THRESHOLDS.honestyWindowMs,
    }

    let outputText
    let jsonPayload
    let passed

    if (opts.summary) {
      const summary = evaluateCapabilities({ forkResult, candidateResult: nativeResult, fixtures, thresholds, capabilities })
      outputText = formatSummaryTable(summary)
      jsonPayload = summary
      passed = summary.overallPass
    } else if (opts.capability) {
      const capReport = evaluateCapability(opts.capability, { forkResult, candidateResult: nativeResult, fixtures, thresholds, capabilities })
      outputText = formatCapabilityTable(capReport)
      jsonPayload = capReport
      passed = capReport.pass
    } else {
      const report = evaluateGate({ forkResult, candidateResult: nativeResult, fixtures, thresholds })
      const summary = evaluateCapabilities({ forkResult, candidateResult: nativeResult, fixtures, thresholds, capabilities })
      outputText = formatMarkdownTable(report)
      jsonPayload = { ...report, progressSummary: summary }
      passed = report.overallPass
    }

    process.stdout.write(outputText + '\n')
    if (opts.out) {
      fs.mkdirSync(path.dirname(opts.out), { recursive: true })
      fs.writeFileSync(opts.out, JSON.stringify(jsonPayload, null, 2) + '\n')
    }
    process.exit(passed ? 0 : 1)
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
