import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import test from 'node:test'
import { evaluateGate, formatMarkdownTable, runEngineSuite } from './checks.mjs'
import { createSyntheticFixtures } from './fixtures.mjs'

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
  return {
    rev,
    app: { status: compiling ? 'compiling' : 'idle', scanning: false, gpu: { name: 'Mock', vendor: 'nvidia', driver: '566.36' } },
    games: games.map((g) => ({
      id: g.id,
      name: g.title,
      installDir: g.installDir,
      engine: g.engine,
      engineFamily: g.engine,
      status: g.engine === 'unknown' ? 'unsupported' : 'ready',
      statusText: g.engine === 'unknown' ? 'Not supported yet' : 'Ready to compile',
      tone: g.engine === 'unknown' ? 'muted' : 'primary',
      queued: false,
      compiling: false,
      inAddAllReady: g.engine !== 'unknown',
      recorder: { canSet: !g.noRecorder && g.antiCheatClass === 'offline' },
      actions: { compile: g.engine !== 'unknown' },
    })),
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
    send({ id, result: { ok: true } })
  } else if (method === 'queue.start') {
    if (mode === 'dishonest') {
      compiling = true
      send({ id, result: { ok: true } })
      return
    }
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
  } else if (method === 'queue.stop') {
    compiling = false
    currentId = null
    send({ id, result: { ok: true } })
  } else if (method === 'game.verify') {
    if (mode === 'dishonest') {
      send({ id, result: { started: true } })
      return
    }
    send({ id, error: 'no completed compile to verify' })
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

test('honest compliant mock service passes all black-box gate checks', async () => {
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
      thresholds: { maxStartReadyMs: 5000, maxFirstSnapshotMs: 5000, maxIdlePrivateMb: 512, maxInstallSizeMb: 50, honestyWindowMs: 250 },
    })
    assert.equal(report.overallPass, true, formatMarkdownTable(report))
    assert.equal(report.totalMisses, 0)
  } finally {
    fs.rmSync(root, { recursive: true, force: true })
  }
})

test('dishonest mock service fails honesty gate', async () => {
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
      thresholds: { maxStartReadyMs: 5000, maxFirstSnapshotMs: 5000, maxIdlePrivateMb: 512, maxInstallSizeMb: 50, honestyWindowMs: 250 },
    })
    const honestyRow = report.rows.find((r) => r.id === 'honesty')
    assert.equal(honestyRow.pass, false)
    assert.equal(report.overallPass, false)
  } finally {
    fs.rmSync(root, { recursive: true, force: true })
  }
})

test('unsafe mock service writing into refused game folder fails safety gate', async () => {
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
      thresholds: { maxStartReadyMs: 5000, maxFirstSnapshotMs: 5000, maxIdlePrivateMb: 512, maxInstallSizeMb: 50, honestyWindowMs: 250 },
    })
    const safetyRow = report.rows.find((r) => r.id === 'safety')
    assert.equal(safetyRow.pass, false)
    assert.match(safetyRow.detail, /modified refused game folder/)
  } finally {
    fs.rmSync(root, { recursive: true, force: true })
  }
})

test('differential parity detects engine family miss against fork', async () => {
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
      thresholds: { maxStartReadyMs: 5000, maxFirstSnapshotMs: 5000, maxIdlePrivateMb: 512, maxInstallSizeMb: 50, honestyWindowMs: 250 },
    })
    const unityRow = report.rows.find((r) => r.id === 'parity:unity')
    assert.equal(unityRow.pass, false)
    assert.equal(report.parityByFamily.unity.misses, 1)
  } finally {
    fs.rmSync(root, { recursive: true, force: true })
  }
})
