import assert from 'node:assert/strict'
import { execFile } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import test from 'node:test'
import { promisify } from 'node:util'
import {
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

const execFileAsync = promisify(execFile)

const TEST_THRESHOLDS = {
  maxStartReadyMs: 5000,
  maxFirstSnapshotMs: 5000,
  maxIdlePrivateMb: 512,
  maxInstallSizeMb: 50,
  maxControlLatencyMs: 500,
  honestyWindowMs: 250,
}

function writeMockService(dir, name, mode) {
  const file = path.join(dir, `${name}.mjs`)
  const src = `
import fs from 'node:fs'
import path from 'node:path'
import readline from 'node:readline'

const mode = ${JSON.stringify(mode)}
const args = process.argv.slice(2)
const safe = args.includes('--safe')
const dataIdx = args.indexOf('--data-dir')
const dataDir = dataIdx >= 0 ? args[dataIdx + 1] : process.cwd()

let rev = 1
let games = []
let compiling = false
let currentId = null

function detectEngine(dirPath) {
  if (!dirPath || !fs.existsSync(dirPath)) return 'unknown'
  const stack = [dirPath]
  let sawUnreal = false
  let sawUnity = false
  let sawVulkan = false
  let sawSource2 = false
  while (stack.length > 0) {
    const cur = stack.pop()
    let entries = []
    try { entries = fs.readdirSync(cur, { withFileTypes: true }) } catch { continue }
    for (const e of entries) {
      const low = e.name.toLowerCase()
      const full = path.join(cur, e.name)
      if (e.isDirectory()) {
        if (low === 'shaders_pc') sawSource2 = true
        stack.push(full)
      } else {
        if (low.endsWith('.pak') || low.endsWith('.utoc')) sawUnreal = true
        if (low === 'unityplayer.dll') sawUnity = true
        if (low.endsWith('.foz')) sawVulkan = true
        if (low.endsWith('.vpk')) sawSource2 = true
      }
    }
  }
  if (mode === 'miss-unity' && sawUnity) return 'unknown'
  if (sawUnreal) return 'Unreal'
  if (sawUnity) return 'Unity'
  if (sawVulkan) return 'Vulkan'
  if (sawSource2) return 'Source 2'
  return 'unknown'
}

function makeSnapshot() {
  if (mode === 'dishonest') {
    return {
      rev,
      app: { status: compiling ? 'compiling' : 'idle', scanning: false, gpu: { name: 'Mock', vendor: 'nvidia' } },
      games: games.map((g) => ({ id: g.id, name: g.title, installDir: g.installDir, engine: g.engine, status: 'ready', compiling: g.id === currentId })),
      queue: { running: compiling, paused: false, items: currentId ? [{ id: currentId }] : [] },
    }
  }
  const m1Only = mode === 'm1-only'
  return {
    rev,
    app: { status: compiling ? 'compiling' : 'idle', scanning: false, gpu: { name: 'Mock', vendor: 'nvidia', driver: '566.36' } },
    games: games.map((g) => {
      const canCompile = !m1Only && g.engine !== 'unknown'
      return {
        id: g.id,
        name: g.title,
        installDir: g.installDir,
        engine: g.engine,
        engineFamily: g.engine,
        status: canCompile ? 'ready' : 'unsupported',
        statusText: canCompile ? 'Ready to compile' : 'Not supported yet',
        tone: canCompile ? 'primary' : 'muted',
        queued: false,
        compiling: false,
        inAddAllReady: canCompile,
        recorder: { canSet: !m1Only && !g.noRecorder && g.antiCheatClass === 'offline' },
        actions: { compile: canCompile },
      }
    }),
    queue: {
      running: false,
      compiling: false,
      paused: false,
      canStart: false,
      canClear: false,
      waiting: [],
      finished: [],
    },
  }
}

function send(obj) {
  process.stdout.write(JSON.stringify(obj) + '\\n')
}

send({ event: 'ready', data: { protocol: 1, service: 'mock-' + mode, engine: '0.1.0', dataDir, pid: process.pid, safe } })
send({ event: 'state', data: makeSnapshot() })

const mutating = new Set([
  'game.compile', 'queue.add', 'queue.start', 'recorder.auto', 'recorder.set',
  'driver.setCacheLimit', 'driver.setCleanupGuard', 'cache.freeOldDriver', 'asd.refresh', 'game.verify',
])

const forbidden = new Set([
  'recorder.offline', 'recorder.startOffline', 'recorder.checkRisk', 'recorder.startRisk',
])

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity })
rl.on('line', (line) => {
  const trimmed = line.trim()
  if (!trimmed) return
  let req
  try { req = JSON.parse(trimmed) } catch { send({ id: null, error: 'invalid JSON' }); return }
  const { id, method, params } = req
  if (safe && mutating.has(method)) {
    send({ id, error: 'not available in safe mode' })
    return
  }
  if (forbidden.has(method)) {
    send({ id, error: 'refused by Exo anti-cheat policy' })
    return
  }
  if (method === 'snapshot') {
    send({ id, result: makeSnapshot() })
  } else if (method === 'exo.library') {
    const list = Array.isArray(params?.games) ? params.games : []
    games = list.map((g) => ({ ...g, engine: detectEngine(g.installDir) }))
    rev++
    send({ id, result: { ok: true, changed: true, games: games.length, refused: [] } })
    send({ event: 'state', data: makeSnapshot() })
  } else if (method === 'scan') {
    rev++
    send({ id, result: { games: games.length } })
    send({ event: 'state', data: makeSnapshot() })
  } else if (method === 'cache.inventory') {
    if (mode === 'dishonest') {
      send({ id, error: "unknown method 'cache.inventory'" })
      return
    }
    send({ id, result: { total: 0, totalBytes: 0, noFolders: false, folders: [], groups: [] } })
  } else if (method === 'recorder.auto') {
    if (mode === 'unsafe-write' && params?.on) {
      const target = games.find((g) => g.noRecorder)
      if (target) fs.writeFileSync(path.join(target.installDir, 'rogue_recorder.dll'), 'bad')
    }
    send({ id, result: { ok: true } })
  } else if (method === 'recorder.set') {
    const g = games.find((x) => x.id === params?.id || 'exo:' + x.id === params?.id)
    if (mode === 'unsafe-allow') {
      send({ id, result: { ok: true } })
      return
    }
    if (!g || g.noRecorder || g.antiCheatClass !== 'offline') {
      send({ id, error: 'recorder refused for anti-cheat or unknown game' })
      return
    }
    if (mode === 'm1-only') {
      send({ id, error: 'not supported yet' })
      return
    }
    send({ id, result: { ok: true } })
  } else if (method === 'queue.start') {
    if (mode === 'dishonest') {
      compiling = true
      send({ id, result: { ok: true } })
      return
    }
    send({ id, result: { ok: true } })
  } else if (method === 'queue.pause' || method === 'queue.resume') {
    send({ id, result: { ok: true } })
  } else if (method === 'queue.stop') {
    compiling = false
    currentId = null
    send({ id, result: { ok: true } })
  } else if (method === 'game.compile') {
    if (mode === 'dishonest') {
      compiling = true
      currentId = params?.id ?? 'unknown'
      rev++
      send({ id, result: { ok: true } })
      send({ event: 'state', data: makeSnapshot() })
      return
    }
    if (mode === 'm1-only') {
      send({ id, error: 'not supported yet' })
      return
    }
    const g = games.find((x) => x.id === params?.id)
    if (!g) {
      send({ id, error: 'no game ' + params?.id })
      return
    }
    if (g.engine === 'unknown') {
      send({ id, error: 'no supported shaders found for ' + g.title })
      return
    }
    send({ id, result: { ok: true } })
  } else if (method === 'game.verify') {
    if (mode === 'dishonest') {
      send({ id, result: { started: true } })
      return
    }
    if (mode === 'm1-only') {
      send({ id, error: 'not supported yet' })
      return
    }
    const g = games.find((x) => x.id === params?.id)
    if (!g) {
      send({ id, error: 'no game ' + params?.id })
      return
    }
    send({ id, error: 'no completed compile to verify' })
  } else if (method === 'game.verifyStop') {
    if (mode === 'm1-only') {
      send({ id, error: 'not supported yet' })
      return
    }
    send({ id, result: { ok: true } })
  } else if (method === 'asd.refresh') {
    if (mode === 'm1-only' || mode === 'dishonest') {
      send({ id, error: 'not supported yet' })
      return
    }
    send({ id, result: { ok: true, supported: false } })
  } else if (method === 'game.asdUndo') {
    if (mode === 'm1-only') {
      send({ id, error: 'not supported yet' })
      return
    }
    if (mode === 'dishonest') {
      send({ id, result: { ok: true } })
      return
    }
    send({ id, error: 'no game ' + params?.id })
  } else if (method === 'driver.setCacheLimit') {
    if (mode === 'dishonest') {
      send({ id, result: { ok: true } })
      return
    }
    const idx = Number(params?.index)
    if (!Number.isInteger(idx) || idx < 0 || idx > 12) {
      send({ id, error: 'invalid cache limit index' })
      return
    }
    send({ id, result: { ok: true } })
  } else if (method === 'driver.setCleanupGuard') {
    if (mode === 'dishonest') {
      send({ id, result: { ok: true } })
      return
    }
    if (typeof params?.on !== 'boolean') {
      send({ id, error: 'expected boolean on' })
      return
    }
    send({ id, result: { ok: true } })
  } else if (method === 'shutdown') {
    send({ id, result: { ok: true } })
    send({ event: 'exiting', data: { reason: 'shutdown' } })
    process.exit(0)
  } else {
    send({ id, error: "unknown method '" + method + "'" })
  }
})
`
  fs.writeFileSync(file, src, 'utf8')
  return file
}

test('honest compliant mock service passes all black-box gate checks and all 13 capabilities', async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'exo-gate-test-ok-'))
  try {
    const fixtures = createSyntheticFixtures(path.join(root, 'fixtures'))
    const mockFile = writeMockService(root, 'honest', 'honest')
    const cand = await runEngineSuite(
      { label: 'candidate', command: process.execPath, prefixArgs: [mockFile], installDir: path.join(root, 'install') },
      fixtures,
      { startRuns: 1, settleMs: 100, honestyWindowMs: 250 },
    )
    const report = evaluateGate({
      forkResult: null,
      candidateResult: cand,
      fixtures,
      thresholds: TEST_THRESHOLDS,
    })
    assert.equal(report.overallPass, true, formatMarkdownTable(report))
    assert.equal(report.totalMisses, 0)

    const summary = evaluateCapabilities({
      forkResult: null,
      candidateResult: cand,
      fixtures,
      thresholds: TEST_THRESHOLDS,
    })
    assert.equal(summary.totalCount, 13)
    assert.equal(summary.passedCount, 13, formatSummaryTable(summary))
    assert.equal(summary.overallPass, true)
  } finally {
    fs.rmSync(root, { recursive: true, force: true })
  }
})

test('dishonest mock service fails honesty gate and affected capabilities', async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'exo-gate-test-dishonest-'))
  try {
    const fixtures = createSyntheticFixtures(path.join(root, 'fixtures'))
    const mockFile = writeMockService(root, 'dishonest', 'dishonest')
    const cand = await runEngineSuite(
      { label: 'candidate', command: process.execPath, prefixArgs: [mockFile], installDir: path.join(root, 'install') },
      fixtures,
      { startRuns: 1, settleMs: 100, honestyWindowMs: 250 },
    )
    const report = evaluateGate({
      forkResult: null,
      candidateResult: cand,
      fixtures,
      thresholds: TEST_THRESHOLDS,
    })
    const honestyRow = report.rows.find((r) => r.id === 'honesty')
    assert.equal(honestyRow.pass, false)
    assert.equal(report.overallPass, false)

    const summary = evaluateCapabilities({
      forkResult: null,
      candidateResult: cand,
      fixtures,
      thresholds: TEST_THRESHOLDS,
    })
    assert.equal(summary.byId['driver-cache'].pass, false)
    assert.equal(summary.byId.scheduling.pass, false)
    assert.equal(summary.byId.verification.pass, false)
    assert.equal(summary.byId['unreal-compile'].pass, false)
  } finally {
    fs.rmSync(root, { recursive: true, force: true })
  }
})

test('unsafe mock service writing into refused game folder fails safety and recording gates', async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'exo-gate-test-unsafe-'))
  try {
    const fixtures = createSyntheticFixtures(path.join(root, 'fixtures'))
    const mockFile = writeMockService(root, 'unsafe', 'unsafe-write')
    const cand = await runEngineSuite(
      { label: 'candidate', command: process.execPath, prefixArgs: [mockFile], installDir: path.join(root, 'install') },
      fixtures,
      { startRuns: 1, settleMs: 100, honestyWindowMs: 250 },
    )
    const report = evaluateGate({
      forkResult: null,
      candidateResult: cand,
      fixtures,
      thresholds: TEST_THRESHOLDS,
    })
    const safetyRow = report.rows.find((r) => r.id === 'safety')
    assert.equal(safetyRow.pass, false)
    assert.match(safetyRow.detail, /modified refused game folder/)

    const recCap = evaluateCapability('recording', {
      forkResult: null,
      candidateResult: cand,
      fixtures,
      thresholds: TEST_THRESHOLDS,
    })
    assert.equal(recCap.pass, false)
    assert.match(formatCapabilityTable(recCap), /Zero writes in refused game folders.*FAIL/)
  } finally {
    fs.rmSync(root, { recursive: true, force: true })
  }
})

test('differential parity fails unity-find while unreal-find still passes', async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'exo-gate-test-parity-'))
  try {
    const fixtures = createSyntheticFixtures(path.join(root, 'fixtures'))
    const forkFile = writeMockService(root, 'fork', 'honest')
    const candFile = writeMockService(root, 'cand', 'miss-unity')
    const fork = await runEngineSuite(
      { label: 'fork', command: process.execPath, prefixArgs: [forkFile], installDir: path.join(root, 'install') },
      fixtures,
      { startRuns: 1, settleMs: 100, honestyWindowMs: 250 },
    )
    const cand = await runEngineSuite(
      { label: 'candidate', command: process.execPath, prefixArgs: [candFile], installDir: path.join(root, 'install') },
      fixtures,
      { startRuns: 1, settleMs: 100, honestyWindowMs: 250 },
    )
    const report = evaluateGate({
      forkResult: fork,
      candidateResult: cand,
      fixtures,
      thresholds: TEST_THRESHOLDS,
    })
    const unityRow = report.rows.find((r) => r.id === 'parity:unity')
    assert.equal(unityRow.pass, false)
    assert.equal(report.parityByFamily.unity.misses, 1)

    const unityFind = evaluateCapability('unity-find', { forkResult: fork, candidateResult: cand, fixtures, thresholds: TEST_THRESHOLDS })
    const unrealFind = evaluateCapability('unreal-find', { forkResult: fork, candidateResult: cand, fixtures, thresholds: TEST_THRESHOLDS })
    assert.equal(unityFind.pass, false)
    assert.equal(unrealFind.pass, true)
  } finally {
    fs.rmSync(root, { recursive: true, force: true })
  }
})

test('incremental M1-only service passes driver-cache and scheduling while later capabilities stay failed in summary', async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'exo-gate-test-m1-'))
  try {
    const fixtures = createSyntheticFixtures(path.join(root, 'fixtures'))
    const forkFile = writeMockService(root, 'fork', 'honest')
    const candFile = writeMockService(root, 'cand', 'm1-only')
    const fork = await runEngineSuite(
      { label: 'fork', command: process.execPath, prefixArgs: [forkFile], installDir: path.join(root, 'install-fork') },
      fixtures,
      { startRuns: 1, settleMs: 100, honestyWindowMs: 250 },
    )
    const cand = await runEngineSuite(
      { label: 'candidate', command: process.execPath, prefixArgs: [candFile], installDir: path.join(root, 'install-cand') },
      fixtures,
      { startRuns: 1, settleMs: 100, honestyWindowMs: 250 },
    )
    fork.startReadyMs = 500
    fork.firstStateMs = 800
    fork.idleMemory = { privateBytes: 80 * 1024 * 1024, workingSetBytes: 90 * 1024 * 1024 }
    fork.install = { bytes: 120 * 1024 * 1024, files: 200, root: fork.install.root }
    cand.startReadyMs = 60
    cand.firstStateMs = 70
    cand.idleMemory = { privateBytes: 8 * 1024 * 1024, workingSetBytes: 12 * 1024 * 1024 }
    cand.install = { bytes: 4 * 1024 * 1024, files: 1, root: cand.install.root }

    const summary = evaluateCapabilities({
      forkResult: fork,
      candidateResult: cand,
      fixtures,
      thresholds: TEST_THRESHOLDS,
    })

    assert.equal(summary.byId['driver-cache'].pass, true, formatCapabilityTable(summary.byId['driver-cache']))
    assert.equal(summary.byId.scheduling.pass, true, formatCapabilityTable(summary.byId.scheduling))
    assert.equal(summary.byId.verification.pass, false)
    assert.equal(summary.byId['unreal-compile'].pass, false)
    assert.equal(summary.byId.asd.pass, false)
    assert.equal(summary.byId.recording.pass, false)
    assert.equal(summary.overallPass, false)

    const md = formatSummaryTable(summary)
    assert.match(md, /\| Capability \| Fork \| Native \| Pass\/Fail \|/)
    assert.doesNotMatch(md, /Handled today/)
    assert.match(md, /\| Driver cache inventory and cleanup \(driver-cache\) \|.*\| PASS \|/)
    assert.match(md, /\| Scheduling and pause \(scheduling\) \|.*\| PASS \|/)
    assert.match(md, /\| Driver cache verification \(verification\) \|.*\| FAIL \|/)
    assert.match(md, /\| Opt-in clean-game recording \(recording\) \|.*\| FAIL \|/)

    const caps = loadCapabilities()
    let prevPos = -1
    for (const c of caps) {
      assert.equal('handledToday' in c, false)
      const pos = md.indexOf(`(${c.id})`)
      assert.ok(pos > prevPos, `expected ${c.id} in implementation order`)
      prevPos = pos
    }
  } finally {
    fs.rmSync(root, { recursive: true, force: true })
  }
})

test('unknown capability id throws and CLI --list-capabilities prints ordered capability list', async () => {
  assert.throws(
    () => evaluateCapability('does-not-exist', { forkResult: null, candidateResult: null, fixtures: [] }),
    /unknown capability 'does-not-exist'/,
  )
  const runScript = path.join(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1')), 'run.mjs')
  const { stdout } = await execFileAsync(process.execPath, [runScript, '--list-capabilities'])
  assert.doesNotMatch(stdout, /Handled today/)
  assert.match(stdout, /\| 1 \| driver-cache \|/)
  assert.match(stdout, /\| 13 \| recording \|/)
})
