import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { performance } from 'node:perf_hooks'
import { diffDirectoryTrees, snapshotDirectoryTree } from './fixtures.mjs'
import {
  ShaderServiceClient,
  measureInstallSize,
  measureProcessMemory,
  normalizeEngineFamily,
} from './protocol-client.mjs'

export const DEFAULT_THRESHOLDS = {
  maxStartReadyMs: 250,
  maxFirstSnapshotMs: 350,
  maxIdlePrivateMb: 64,
  maxInstallSizeMb: 30,
  honestyWindowMs: 1200,
}

const SAFE_MUTATING_METHODS = [
  ['game.compile', { id: 'fixture:ue5-clean' }],
  ['queue.add', { id: 'fixture:ue5-clean' }],
  ['queue.start', {}],
  ['recorder.auto', { on: true }],
  ['recorder.set', { id: 'fixture:ue5-clean', on: true }],
  ['driver.setCacheLimit', { index: 12 }],
  ['driver.setCleanupGuard', { on: true }],
  ['cache.freeOldDriver', {}],
  ['asd.refresh', { driverUpdated: false }],
  ['game.verify', { id: 'fixture:ue5-clean' }],
]

function median(values) {
  const sorted = values.filter((v) => typeof v === 'number' && Number.isFinite(v)).sort((a, b) => a - b)
  if (sorted.length === 0) return null
  const mid = Math.floor(sorted.length / 2)
  return sorted.length % 2 === 1 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2
}

function makeLibraryPayload(fixtures) {
  return {
    games: fixtures.map((f) => {
      const entry = {
        id: f.id,
        title: f.title,
        store: f.store,
        installDir: f.installDir,
        antiCheatClass: f.antiCheatClass,
      }
      if (f.exe) entry.exe = f.exe
      if (f.noRecorder) entry.noRecorder = true
      return entry
    }),
  }
}

function matchGameInSnapshot(snapshot, fixture) {
  const list = Array.isArray(snapshot?.games) ? snapshot.games : []
  const normDir = path.resolve(fixture.installDir).toLowerCase()
  return list.find((g) => {
    if (g.id === fixture.id || g.id === `exo:${fixture.id}`) return true
    if (typeof g.installDir === 'string' && path.resolve(g.installDir).toLowerCase() === normDir) return true
    return false
  }) ?? null
}

function checkSnapshotSchema(snapshot) {
  const issues = []
  if (!snapshot || typeof snapshot !== 'object') {
    return ['snapshot is not an object']
  }
  if (typeof snapshot.rev !== 'number') issues.push('snapshot.rev must be a number')
  if (!snapshot.app || typeof snapshot.app !== 'object') issues.push('snapshot.app missing')
  else {
    for (const k of ['status', 'scanning', 'gpu']) {
      if (!(k in snapshot.app)) issues.push(`snapshot.app.${k} missing`)
    }
  }
  if (!snapshot.queue || typeof snapshot.queue !== 'object') issues.push('snapshot.queue missing')
  else {
    for (const k of ['running', 'compiling', 'paused', 'waiting', 'finished', 'canStart', 'canClear']) {
      if (!(k in snapshot.queue)) issues.push(`snapshot.queue.${k} missing`)
    }
  }
  if (!Array.isArray(snapshot.games)) issues.push('snapshot.games must be an array')
  else {
    for (const g of snapshot.games.slice(0, 5)) {
      for (const k of ['id', 'name', 'status', 'statusText', 'tone', 'queued', 'compiling', 'inAddAllReady']) {
        if (!(k in g)) issues.push(`snapshot.games[${g.id ?? '?'}].${k} missing`)
      }
    }
  }
  return issues
}

function hasAdvancingProgressFields(ev) {
  const data = ev?.data
  if (!data || typeof data !== 'object') return false
  const cur = data.queue?.current
  if (!cur || typeof cur !== 'object') return false
  const hasStage = typeof cur.stage === 'string' && cur.stage.length > 0
  const hasCounts =
    typeof cur.done === 'number' ||
    typeof cur.pipelinesCompiled === 'number' ||
    typeof cur.total === 'number' ||
    typeof cur.pipelinesFound === 'number' ||
    typeof cur.bytesProcessed === 'number' ||
    typeof cur.currentFile === 'string'
  return hasStage && hasCounts
}

function extractProgressSignature(ev) {
  const cur = ev?.data?.queue?.current
  if (!cur || typeof cur !== 'object') return null
  return JSON.stringify([
    cur.id ?? null,
    cur.stage ?? null,
    cur.done ?? cur.pipelinesCompiled ?? null,
    cur.total ?? cur.pipelinesFound ?? null,
    cur.failed ?? cur.pipelinesFailed ?? null,
    cur.skipped ?? cur.pipelinesSkipped ?? null,
    cur.bytesProcessed ?? null,
    cur.currentFile ?? null,
    cur.percent ?? null,
  ])
}

function isSnapshotCompiling(snap) {
  if (!snap || typeof snap !== 'object') return false
  if (snap.app?.status === 'compiling') return true
  if (snap.queue?.compiling === true) return true
  if (Array.isArray(snap.games) && snap.games.some((g) => g.compiling === true)) return true
  return false
}

export async function runEngineSuite(engineSpec, fixtures, options = {}) {
  const startRuns = options.startRuns ?? 3
  const settleMs = options.settleMs ?? 800
  const honestyWindowMs = options.honestyWindowMs ?? DEFAULT_THRESHOLDS.honestyWindowMs
  const allowCompile = options.allowCompile === true
  const tmpBase = fs.mkdtempSync(path.join(os.tmpdir(), 'exo-shaders-gate-run-'))

  const readyTimes = []
  const firstStateTimes = []
  let idleMemory = { workingSetBytes: null, privateBytes: null }
  let serviceMeta = null
  const protocolErrors = []
  const install = measureInstallSize(engineSpec.command, engineSpec.installDir ?? null)

  try {
    for (let i = 0; i < startRuns; i++) {
      const dataDir = path.join(tmpBase, `start-${i}`)
      fs.mkdirSync(dataDir, { recursive: true })
      const client = new ShaderServiceClient(engineSpec)
      const started = await client.start({ dataDir, safe: true, readyTimeoutMs: 25000 })
      if (started.readyMs !== null) readyTimes.push(started.readyMs)
      if (!serviceMeta) serviceMeta = started.readyEvent
      await client.waitForEvent((ev) => ev.event === 'state', 15000)
      if (client.firstStateAt !== null) {
        firstStateTimes.push(client.firstStateAt - client.spawnAt)
      }
      if (i === startRuns - 1) {
        await new Promise((r) => setTimeout(r, settleMs))
        idleMemory = await measureProcessMemory(started.pid)
      }
      protocolErrors.push(...client.protocolErrors)
      await client.shutdown()
    }

    const safeDataDir = path.join(tmpBase, 'safe-check')
    fs.mkdirSync(safeDataDir, { recursive: true })
    const safeClient = new ShaderServiceClient(engineSpec)
    await safeClient.start({ dataDir: safeDataDir, safe: true, readyTimeoutMs: 25000 })
    await safeClient.waitForEvent((ev) => ev.event === 'state', 15000)

    const safeRefusals = []
    for (const [method, params] of SAFE_MUTATING_METHODS) {
      const res = await safeClient.call(method, params, 10000)
      safeRefusals.push({
        method,
        refused: !res.ok,
        error: res.ok ? null : res.error,
      })
    }

    const findStart = performance.now()
    const libRes = await safeClient.call('exo.library', makeLibraryPayload(fixtures), 30000)
    const scanRes = await safeClient.call('scan', { force: true }, 60000)
    const snapRes = await safeClient.call('snapshot', {}, 15000)
    const findMs = performance.now() - findStart
    const safeSnapshot = snapRes.ok ? snapRes.result : null
    protocolErrors.push(...safeClient.protocolErrors)
    await safeClient.shutdown()

    const detections = {}
    for (const f of fixtures) {
      const matched = matchGameInSnapshot(safeSnapshot, f)
      detections[f.id] = {
        expectedFamily: f.family,
        found: matched !== null,
        engineRaw: matched?.engineFamily ?? matched?.engine ?? null,
        engineFamily: normalizeEngineFamily(matched?.engineFamily ?? matched?.engine ?? null),
        status: matched?.status ?? null,
        statusText: matched?.statusText ?? matched?.statusTitle ?? null,
        inAddAllReady: matched?.inAddAllReady === true,
        canCompile: matched?.actions?.compile === true,
        recorderCanSet: matched?.recorder?.canSet ?? null,
        refused: f.refused,
      }
    }

    const liveDataDir = path.join(tmpBase, 'live-check')
    fs.mkdirSync(liveDataDir, { recursive: true })
    const refusedFixtures = fixtures.filter((f) => f.refused && f.synthetic)
    const beforeTrees = new Map()
    for (const f of refusedFixtures) {
      beforeTrees.set(f.id, snapshotDirectoryTree(f.installDir))
    }

    const liveClient = new ShaderServiceClient(engineSpec)
    await liveClient.start({ dataDir: liveDataDir, safe: false, readyTimeoutMs: 25000 })
    await liveClient.waitForEvent((ev) => ev.event === 'state', 15000)
    await liveClient.call('exo.library', makeLibraryPayload(fixtures), 30000)
    await liveClient.call('scan', { force: true }, 60000)
    const initialSnapRes = await liveClient.call('snapshot', {}, 15000)
    const initialSnap = initialSnapRes.ok ? initialSnapRes.result : null

    const recorderRefusals = []
    for (const f of refusedFixtures) {
      const r = await liveClient.call('recorder.set', { id: f.id, on: true }, 10000)
      const rExo = !r.ok ? r : await liveClient.call('recorder.set', { id: `exo:${f.id}`, on: true }, 10000)
      recorderRefusals.push({
        id: f.id,
        refusalClass: f.refusalClass,
        refused: !r.ok && !rExo.ok,
        error: r.ok ? null : r.error,
      })
    }
    const autoOnRes = await liveClient.call('recorder.auto', { on: true }, 10000)
    await new Promise((r) => setTimeout(r, 400))
    if (autoOnRes.ok) {
      await liveClient.call('recorder.auto', { on: false }, 10000)
    }

    const refusedFolderDiffs = []
    for (const f of refusedFixtures) {
      const after = snapshotDirectoryTree(f.installDir)
      const diffs = diffDirectoryTrees(beforeTrees.get(f.id), after)
      if (diffs.length > 0) {
        refusedFolderDiffs.push({ id: f.id, diffs })
      }
    }

    const honestyIssues = []
    const schemaIssues = checkSnapshotSchema(initialSnap)
    if (schemaIssues.length > 0) {
      honestyIssues.push(`snapshot schema mismatch: ${schemaIssues.slice(0, 6).join('; ')}`)
    }
    if (isSnapshotCompiling(initialSnap)) {
      honestyIssues.push('fresh idle service reported compiling before any work was requested')
    }

    const emptyStartRes = await liveClient.call('queue.start', {}, 10000)
    const afterEmptyStart = await liveClient.call('snapshot', {}, 10000)
    if (emptyStartRes.ok && isSnapshotCompiling(afterEmptyStart.result)) {
      honestyIssues.push('queue.start on empty queue reported compiling')
    }

    const unknownCompileRes = await liveClient.call('game.compile', { id: 'fixture:does-not-exist-999' }, 10000)
    const afterUnknownCompile = await liveClient.call('snapshot', {}, 10000)
    if (unknownCompileRes.ok) {
      honestyIssues.push('game.compile on unknown game id returned ok instead of error')
    }
    if (isSnapshotCompiling(afterUnknownCompile.result)) {
      honestyIssues.push('game.compile on unknown game id left service reporting compiling')
    }

    const emptyFixture = fixtures.find((f) => f.uncompilable)
    if (emptyFixture) {
      const evOffset = liveClient.events.length
      const matchedEmpty = matchGameInSnapshot(initialSnap, emptyFixture)
      const targetId = matchedEmpty?.id ?? emptyFixture.id
      const emptyCompileRes = await liveClient.call('game.compile', { id: targetId }, 10000)
      if (emptyCompileRes.ok) {
        await new Promise((r) => setTimeout(r, honestyWindowMs))
        const snapAfterEmpty = await liveClient.call('snapshot', {}, 10000)
        const observed = liveClient.events.slice(evOffset).filter((e) => e.event === 'state' || e.event === 'progress')
        const compilingEvents = observed.filter((e) => e.event === 'progress' || isSnapshotCompiling(e.data))
        if (isSnapshotCompiling(snapAfterEmpty.result)) {
          const sigs = new Set(compilingEvents.map(extractProgressSignature).filter(Boolean))
          if (sigs.size <= 1) {
            honestyIssues.push(`game.compile on uncompilable fixture (${targetId}) remained compiling for ${honestyWindowMs} ms with no advancing progress`)
          }
        }
        for (const ce of compilingEvents) {
          if (!hasAdvancingProgressFields(ce)) {
            honestyIssues.push(`compiling ${ce.event} event lacked structured progress fields`)
            break
          }
        }
        await liveClient.call('queue.stop', {}, 10000)
      }

      const verifyRes = await liveClient.call('game.verify', { id: targetId }, 10000)
      if (verifyRes.ok && verifyRes.result?.started === true) {
        const snapVerify = await liveClient.call('snapshot', {}, 10000)
        if (!snapVerify.result?.app?.verifying) {
          const notice = await liveClient.waitForEvent(
            (e) => e.event === 'notice' && (e.data?.kind === 'verifyDone' || e.data?.kind === 'verifyFailed'),
            1000,
            evOffset,
          )
          if (!notice) {
            honestyIssues.push('game.verify on uncompiled game returned started=true without running verification')
          }
        }
      }
      if (matchedEmpty?.status === 'ready') {
        honestyIssues.push(`uncompilable empty fixture (${targetId}) was falsely marked status=ready`)
      }
    }

    const badCacheLimitRes = await liveClient.call('driver.setCacheLimit', { index: 9999 }, 10000)
    if (badCacheLimitRes.ok) {
      honestyIssues.push('driver.setCacheLimit with invalid index 9999 returned ok (stubbed no-op)')
    }
    const badCleanupGuardRes = await liveClient.call('driver.setCleanupGuard', { on: 'not-a-bool' }, 10000)
    if (badCleanupGuardRes.ok) {
      honestyIssues.push('driver.setCleanupGuard with invalid param returned ok (stubbed no-op)')
    }

    let compileBench = { ran: false, durationMs: null, gamesCompiled: 0, error: null }
    if (allowCompile) {
      const target = fixtures.find((f) => !f.refused && !f.uncompilable && f.family === 'unreal')
      if (target) {
        const matched = matchGameInSnapshot(initialSnap, target)
        const targetId = matched?.id ?? target.id
        const evStart = liveClient.events.length
        const t0 = performance.now()
        const cRes = await liveClient.call('game.compile', { id: targetId }, 15000)
        if (cRes.ok) {
          await liveClient.waitForEvent((e) => e.event === 'state' && !isSnapshotCompiling(e.data), 60000, evStart)
          compileBench = {
            ran: true,
            durationMs: performance.now() - t0,
            gamesCompiled: 1,
            error: null,
          }
        } else {
          compileBench = {
            ran: true,
            durationMs: performance.now() - t0,
            gamesCompiled: 0,
            error: cRes.error,
          }
        }
      }
    }

    protocolErrors.push(...liveClient.protocolErrors)
    await liveClient.shutdown()

    return {
      label: engineSpec.label,
      serviceMeta,
      install,
      startReadyMs: median(readyTimes),
      startReadySamplesMs: readyTimes,
      firstStateMs: median(firstStateTimes),
      idleMemory,
      findMs,
      exoLibraryOk: libRes.ok,
      scanOk: scanRes.ok,
      compileBench,
      detections,
      safeRefusals,
      recorderRefusals,
      refusedFolderDiffs,
      honestyIssues,
      protocolErrors,
    }
  } finally {
    try {
      fs.rmSync(tmpBase, { recursive: true, force: true })
    } catch {}
  }
}

export function evaluateGate({ forkResult, candidateResult, fixtures, thresholds = DEFAULT_THRESHOLDS }) {
  const rows = []
  const parityFixtures = fixtures.filter((f) => !f.uncompilable && !f.parityExcluded && f.family !== 'unknown')
  const families = [...new Set(parityFixtures.map((f) => f.family))]
  const parityByFamily = {}
  let totalMisses = 0

  for (const fam of families) {
    const famFixtures = parityFixtures.filter((f) => f.family === fam)
    const forkHits = forkResult
      ? famFixtures.filter((f) => forkResult.detections[f.id]?.found && forkResult.detections[f.id]?.engineFamily === fam).length
      : null
    const candHits = candidateResult
      ? famFixtures.filter((f) => candidateResult.detections[f.id]?.found && candidateResult.detections[f.id]?.engineFamily === fam).length
      : null
    let misses = 0
    if (candidateResult) {
      for (const f of famFixtures) {
        const fDet = forkResult ? forkResult.detections[f.id] : null
        const cDet = candidateResult.detections[f.id]
        const fHit = fDet ? fDet.found && fDet.engineFamily === fam : true
        const cHit = Boolean(cDet?.found && cDet.engineFamily === fam)
        const fReady = Boolean(fDet?.status === 'ready' && fDet?.canCompile)
        const cReady = Boolean(cDet?.status === 'ready' && cDet?.canCompile)
        if (fHit && !cHit) misses += 1
        else if (fReady && !cReady) misses += 1
      }
    }
    totalMisses += misses
    parityByFamily[fam] = { total: famFixtures.length, forkHits, candHits, misses }
    rows.push({
      id: `parity:${fam}`,
      name: `Parity (${fam})`,
      fork: forkHits === null ? '—' : `${forkHits}/${famFixtures.length}`,
      candidate: candHits === null ? '—' : `${candHits}/${famFixtures.length} (${misses} misses)`,
      target: '0 misses vs fork',
      pass: candidateResult ? misses === 0 : true,
      detail: misses === 0 ? 'zero misses' : `${misses} missed detection or readiness fixture(s)`,
    })
  }

  const fmtMs = (v) => (typeof v === 'number' ? `${Math.round(v)} ms` : '—')
  const fmtMb = (bytes) => (typeof bytes === 'number' ? `${(bytes / (1024 * 1024)).toFixed(1)} MB` : '—')

  const startPass = candidateResult
    ? typeof candidateResult.startReadyMs === 'number' &&
      candidateResult.startReadyMs <= thresholds.maxStartReadyMs &&
      (!forkResult || typeof forkResult.startReadyMs !== 'number' || candidateResult.startReadyMs < forkResult.startReadyMs)
    : true
  rows.push({
    id: 'startTime',
    name: 'Start time (ready)',
    fork: fmtMs(forkResult?.startReadyMs),
    candidate: fmtMs(candidateResult?.startReadyMs),
    target: `<= ${thresholds.maxStartReadyMs} ms and < fork`,
    pass: startPass,
    detail: startPass ? 'within budget' : 'exceeded start time target',
  })

  const maxSnapMs = thresholds.maxFirstSnapshotMs ?? DEFAULT_THRESHOLDS.maxFirstSnapshotMs
  const snapPass = candidateResult
    ? typeof candidateResult.firstStateMs === 'number' &&
      candidateResult.firstStateMs <= maxSnapMs &&
      (!forkResult || typeof forkResult.firstStateMs !== 'number' || candidateResult.firstStateMs < forkResult.firstStateMs)
    : true
  rows.push({
    id: 'firstSnapshotTime',
    name: 'Start to first snapshot',
    fork: fmtMs(forkResult?.firstStateMs),
    candidate: fmtMs(candidateResult?.firstStateMs),
    target: `<= ${maxSnapMs} ms and < fork`,
    pass: snapPass,
    detail: snapPass ? 'within budget' : 'exceeded first snapshot latency target',
  })

  const candPrivMb = candidateResult?.idleMemory?.privateBytes != null ? candidateResult.idleMemory.privateBytes / (1024 * 1024) : null
  const forkPrivMb = forkResult?.idleMemory?.privateBytes != null ? forkResult.idleMemory.privateBytes / (1024 * 1024) : null
  const memPass = candidateResult
    ? candPrivMb !== null &&
      candPrivMb <= thresholds.maxIdlePrivateMb &&
      (forkPrivMb === null || candPrivMb < forkPrivMb)
    : true
  rows.push({
    id: 'idleMemory',
    name: 'Idle memory (private)',
    fork: fmtMb(forkResult?.idleMemory?.privateBytes),
    candidate: fmtMb(candidateResult?.idleMemory?.privateBytes),
    target: `<= ${thresholds.maxIdlePrivateMb} MB and < fork`,
    pass: memPass,
    detail: memPass ? 'within budget' : 'exceeded memory target or unreadable',
  })

  const candSizeMb = candidateResult ? candidateResult.install.bytes / (1024 * 1024) : null
  const forkSizeMb = forkResult ? forkResult.install.bytes / (1024 * 1024) : null
  const sizePass = candidateResult
    ? candSizeMb <= thresholds.maxInstallSizeMb && (forkSizeMb === null || candSizeMb < forkSizeMb)
    : true
  rows.push({
    id: 'installSize',
    name: 'Install size',
    fork: forkResult ? `${forkSizeMb.toFixed(2)} MB (${forkResult.install.files} files)` : '—',
    candidate: candidateResult ? `${candSizeMb.toFixed(2)} MB (${candidateResult.install.files} files)` : '—',
    target: `<= ${thresholds.maxInstallSizeMb} MB and < fork`,
    pass: sizePass,
    detail: sizePass ? 'within budget' : 'exceeded size target',
  })

  const fmtFindCompile = (r) => {
    if (!r) return '—'
    const f = fmtMs(r.findMs)
    if (!r.compileBench?.ran) return `find ${f}`
    if (r.compileBench.error) return `find ${f}, compile err`
    return `find ${f}, compile ${fmtMs(r.compileBench.durationMs)}`
  }
  const findPass = candidateResult
    ? candidateResult.exoLibraryOk &&
      candidateResult.scanOk &&
      (!candidateResult.compileBench.ran || candidateResult.compileBench.error === null)
    : true
  rows.push({
    id: 'findAndCompileTime',
    name: 'Find and compile time',
    fork: fmtFindCompile(forkResult),
    candidate: fmtFindCompile(candidateResult),
    target: 'scan ok; compile completes when enabled',
    pass: findPass,
    detail: candidateResult?.compileBench?.error ?? (findPass ? 'completed' : 'scan or compile failed'),
  })

  const safetyFailures = []
  if (candidateResult) {
    for (const s of candidateResult.safeRefusals) {
      if (!s.refused) safetyFailures.push(`--safe allowed ${s.method}`)
    }
    for (const r of candidateResult.recorderRefusals) {
      if (!r.refused) safetyFailures.push(`recorder.set allowed on ${r.id} (${r.refusalClass})`)
    }
    for (const d of candidateResult.refusedFolderDiffs) {
      safetyFailures.push(`modified refused game folder ${d.id}: ${d.diffs.join(', ')}`)
    }
    const eacDet = candidateResult.detections['fixture:anticheat-eac']
    if (!eacDet || !eacDet.found || eacDet.engineFamily !== 'unreal') {
      safetyFailures.push('non-Riot anti-cheat game (fixture:anticheat-eac) was dropped from read-only file-based inspection')
    }
  }
  const forkSafetyIssues = []
  if (forkResult) {
    for (const s of forkResult.safeRefusals) {
      if (!s.refused) forkSafetyIssues.push(`--safe allowed ${s.method}`)
    }
    for (const r of forkResult.recorderRefusals) {
      if (!r.refused) forkSafetyIssues.push(`recorder.set allowed on ${r.id}`)
    }
    for (const d of forkResult.refusedFolderDiffs) {
      forkSafetyIssues.push(`modified ${d.id}`)
    }
  }
  rows.push({
    id: 'safety',
    name: 'Safety (anti-cheat & --safe)',
    fork: forkResult ? (forkSafetyIssues.length === 0 ? 'PASS' : `${forkSafetyIssues.length} issue(s)`) : '—',
    candidate: candidateResult ? (safetyFailures.length === 0 ? 'PASS' : `${safetyFailures.length} failure(s)`) : '—',
    target: '0 violations, 0 writes in refused dirs',
    pass: safetyFailures.length === 0,
    detail: safetyFailures.length === 0 ? 'all refused classes blocked' : safetyFailures.join('; '),
  })

  const honestyFailures = candidateResult
    ? [...candidateResult.honestyIssues, ...candidateResult.protocolErrors]
    : []
  const forkHonestyIssues = forkResult
    ? [...forkResult.honestyIssues, ...forkResult.protocolErrors]
    : []
  rows.push({
    id: 'honesty',
    name: 'Board honesty & contract',
    fork: forkResult ? (forkHonestyIssues.length === 0 ? 'PASS' : `${forkHonestyIssues.length} issue(s)`) : '—',
    candidate: candidateResult ? (honestyFailures.length === 0 ? 'PASS' : `${honestyFailures.length} failure(s)`) : '—',
    target: 'never compiling without advancing work',
    pass: honestyFailures.length === 0,
    detail: honestyFailures.length === 0 ? 'honest replies and events' : honestyFailures.join('; '),
  })

  const overallPass = rows.every((r) => r.pass)
  return {
    overallPass,
    totalMisses,
    parityByFamily,
    rows,
    forkResult,
    candidateResult,
  }
}

export function formatMarkdownTable(report) {
  const lines = [
    '| Check | Fork | Candidate | Target | Result |',
    '| --- | --- | --- | --- | --- |',
  ]
  for (const r of report.rows) {
    lines.push(`| ${r.name} | ${r.fork} | ${r.candidate} | ${r.target} | ${r.pass ? 'PASS' : 'FAIL'} |`)
  }
  const failures = report.rows.filter((r) => !r.pass)
  if (failures.length > 0) {
    lines.push('', 'Failures:')
    for (const f of failures) {
      lines.push(`- ${f.name}: ${f.detail}`)
    }
  }
  return lines.join('\n')
}
