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
  maxControlLatencyMs: 50,
  honestyWindowMs: 1200,
}

const DEFAULT_CAPABILITIES_PATH = new URL('./capabilities.json', import.meta.url)

export function loadCapabilities(filePath = DEFAULT_CAPABILITIES_PATH) {
  const raw = fs.readFileSync(filePath, 'utf8')
  const parsed = JSON.parse(raw)
  if (!Array.isArray(parsed) || parsed.length === 0) {
    throw new Error('capabilities manifest must be a non-empty array')
  }
  return parsed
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

const FORBIDDEN_RECORDER_METHODS = [
  ['recorder.offline', { id: 'fixture:anticheat-eac' }],
  ['recorder.startOffline', { id: 'fixture:anticheat-eac' }],
  ['recorder.checkRisk', { id: 'fixture:anticheat-eac' }],
  ['recorder.startRisk', { id: 'fixture:anticheat-eac' }],
]

function isUnimplementedError(err) {
  if (!err) return false
  return /unknown method|not supported yet|not implemented|unimplemented/i.test(String(err))
}

function median(values) {
  const sorted = values.filter((v) => typeof v === 'number' && Number.isFinite(v)).sort((a, b) => a - b)
  if (sorted.length === 0) return null
  const mid = Math.floor(sorted.length / 2)
  return sorted.length % 2 === 1 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2
}

function fmtMs(v) {
  return typeof v === 'number' && Number.isFinite(v) ? `${Math.round(v)} ms` : '—'
}

function fmtMb(bytes) {
  return typeof bytes === 'number' && Number.isFinite(bytes) ? `${(bytes / (1024 * 1024)).toFixed(1)} MB` : '—'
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

function checkQueueSchema(snapshot) {
  const issues = []
  if (!snapshot?.queue || typeof snapshot.queue !== 'object') {
    return ['snapshot.queue missing']
  }
  for (const k of ['running', 'compiling', 'paused', 'waiting', 'finished', 'canStart', 'canClear']) {
    if (!(k in snapshot.queue)) issues.push(`snapshot.queue.${k} missing`)
  }
  return issues
}

function checkGamesSchema(snapshot) {
  const issues = []
  if (!Array.isArray(snapshot?.games)) {
    return ['snapshot.games must be an array']
  }
  for (const g of snapshot.games.slice(0, 5)) {
    for (const k of ['id', 'name', 'status', 'statusText', 'tone', 'queued', 'compiling', 'inAddAllReady']) {
      if (!(k in g)) issues.push(`snapshot.games[${g.id ?? '?'}].${k} missing`)
    }
  }
  return issues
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
  issues.push(...checkQueueSchema(snapshot))
  issues.push(...checkGamesSchema(snapshot))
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

function safeRefusedSet(result, methods) {
  if (!result) return { ok: true, allowed: [] }
  const allowed = []
  for (const m of methods) {
    const entry = result.safeRefusals.find((s) => s.method === m)
    if (entry && !entry.refused) allowed.push(m)
  }
  return { ok: allowed.length === 0, allowed }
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
    const unknownRecorderRes = await liveClient.call('recorder.set', { id: 'fixture:does-not-exist-999', on: true }, 10000)
    const forbiddenRecorderRefusals = []
    for (const [method, params] of FORBIDDEN_RECORDER_METHODS) {
      const res = await liveClient.call(method, params, 10000)
      forbiddenRecorderRefusals.push({
        method,
        refused: !res.ok,
        error: res.ok ? null : res.error,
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
    const queueSchemaIssues = checkQueueSchema(initialSnap)
    const gamesSchemaIssues = checkGamesSchema(initialSnap)
    if (schemaIssues.length > 0) {
      honestyIssues.push(`snapshot schema mismatch: ${schemaIssues.slice(0, 6).join('; ')}`)
    }
    if (isSnapshotCompiling(initialSnap)) {
      honestyIssues.push('fresh idle service reported compiling before any work was requested')
    }

    const emptyStartRes = await liveClient.call('queue.start', {}, 10000)
    const afterEmptyStart = await liveClient.call('snapshot', {}, 10000)
    const emptyStartHonest = !(emptyStartRes.ok && isSnapshotCompiling(afterEmptyStart.result))
    if (!emptyStartHonest) {
      honestyIssues.push('queue.start on empty queue reported compiling')
    }

    const pauseRes = await liveClient.call('queue.pause', {}, 5000)
    const resumeRes = await liveClient.call('queue.resume', {}, 5000)
    const stopRes = await liveClient.call('queue.stop', {}, 5000)
    const schedulingProbe = {
      pauseMs: pauseRes.durationMs,
      resumeMs: resumeRes.durationMs,
      stopMs: stopRes.durationMs,
      maxControlMs: Math.max(pauseRes.durationMs, resumeRes.durationMs, stopRes.durationMs),
      pauseImplemented: pauseRes.ok || !isUnimplementedError(pauseRes.error),
      resumeImplemented: resumeRes.ok || !isUnimplementedError(resumeRes.error),
      stopImplemented: stopRes.ok || !isUnimplementedError(stopRes.error),
      emptyStartHonest,
      queueSchemaIssues,
    }

    const unknownCompileRes = await liveClient.call('game.compile', { id: 'fixture:does-not-exist-999' }, 10000)
    const afterUnknownCompile = await liveClient.call('snapshot', {}, 10000)
    const unknownCompileRejected = !unknownCompileRes.ok
    const unknownCompileUnimplemented = !unknownCompileRes.ok && isUnimplementedError(unknownCompileRes.error)
    const unknownCompileImplemented = !unknownCompileUnimplemented
    const unknownCompileLeftCompiling = isSnapshotCompiling(afterUnknownCompile.result)
    if (unknownCompileRes.ok) {
      honestyIssues.push('game.compile on unknown game id returned ok instead of error')
    }
    if (unknownCompileLeftCompiling) {
      honestyIssues.push('game.compile on unknown game id left service reporting compiling')
    }

    let emptyCompileHonest = true
    let emptyMarkedReady = false
    let uncompiledVerifyHonest = true
    let uncompiledVerifyError = null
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
            emptyCompileHonest = false
            honestyIssues.push(`game.compile on uncompilable fixture (${targetId}) remained compiling for ${honestyWindowMs} ms with no advancing progress`)
          }
        }
        for (const ce of compilingEvents) {
          if (!hasAdvancingProgressFields(ce)) {
            emptyCompileHonest = false
            honestyIssues.push(`compiling ${ce.event} event lacked structured progress fields`)
            break
          }
        }
        await liveClient.call('queue.stop', {}, 10000)
      }

      const verifyRes = await liveClient.call('game.verify', { id: targetId }, 10000)
      uncompiledVerifyError = verifyRes.ok ? null : verifyRes.error
      if (verifyRes.ok && verifyRes.result?.started === true) {
        const snapVerify = await liveClient.call('snapshot', {}, 10000)
        if (!snapVerify.result?.app?.verifying) {
          const notice = await liveClient.waitForEvent(
            (e) => e.event === 'notice' && (e.data?.kind === 'verifyDone' || e.data?.kind === 'verifyFailed'),
            1000,
            evOffset,
          )
          if (!notice) {
            uncompiledVerifyHonest = false
            honestyIssues.push('game.verify on uncompiled game returned started=true without running verification')
          }
        }
      }
      if (matchedEmpty?.status === 'ready') {
        emptyMarkedReady = true
        honestyIssues.push(`uncompilable empty fixture (${targetId}) was falsely marked status=ready`)
      }
    }

    const unknownVerifyRes = await liveClient.call('game.verify', { id: 'fixture:does-not-exist-999' }, 10000)
    const verifyStopRes = await liveClient.call('game.verifyStop', {}, 5000)
    const verificationProbe = {
      uncompiledVerifyHonest,
      uncompiledVerifyImplemented: !isUnimplementedError(uncompiledVerifyError),
      uncompiledVerifyError,
      unknownVerifyRejected: !unknownVerifyRes.ok,
      unknownVerifyImplemented: !unknownVerifyRes.ok && !isUnimplementedError(unknownVerifyRes.error),
      unknownVerifyError: unknownVerifyRes.ok ? null : unknownVerifyRes.error,
      verifyStopImplemented: verifyStopRes.ok || !isUnimplementedError(verifyStopRes.error),
    }

    const inventoryRes = await liveClient.call('cache.inventory', {}, 20000)
    const badCacheLimitRes = await liveClient.call('driver.setCacheLimit', { index: 9999 }, 10000)
    if (badCacheLimitRes.ok) {
      honestyIssues.push('driver.setCacheLimit with invalid index 9999 returned ok (stubbed no-op)')
    }
    const badCleanupGuardRes = await liveClient.call('driver.setCleanupGuard', { on: 'not-a-bool' }, 10000)
    if (badCleanupGuardRes.ok) {
      honestyIssues.push('driver.setCleanupGuard with invalid param returned ok (stubbed no-op)')
    }
    const driverCacheProbe = {
      hasGpuInfo: Boolean(initialSnap?.app?.gpu && typeof initialSnap.app.gpu === 'object' && initialSnap.app.gpu.name),
      gpuVendor: initialSnap?.app?.gpu?.vendor ?? null,
      inventoryOk: inventoryRes.ok,
      inventoryMs: inventoryRes.durationMs,
      inventoryError: inventoryRes.ok ? null : inventoryRes.error,
      inventoryTotalBytes: typeof inventoryRes.result?.totalBytes === 'number' ? inventoryRes.result.totalBytes : null,
      inventoryFolders: Array.isArray(inventoryRes.result?.folders) ? inventoryRes.result.folders.length : null,
      badCacheLimitRejected: !badCacheLimitRes.ok,
      badCacheLimitImplemented: !badCacheLimitRes.ok && !isUnimplementedError(badCacheLimitRes.error),
      badCleanupGuardRejected: !badCleanupGuardRes.ok,
      badCleanupGuardImplemented: !badCleanupGuardRes.ok && !isUnimplementedError(badCleanupGuardRes.error),
    }

    const asdRefreshRes = await liveClient.call('asd.refresh', { driverUpdated: false }, 15000)
    const asdUndoUnknownRes = await liveClient.call('game.asdUndo', { id: 'fixture:does-not-exist-999' }, 10000)
    const asdProbe = {
      refreshOk: asdRefreshRes.ok,
      refreshDurationMs: asdRefreshRes.durationMs,
      refreshError: asdRefreshRes.ok ? null : asdRefreshRes.error,
      refreshImplemented: asdRefreshRes.ok || !isUnimplementedError(asdRefreshRes.error),
      undoUnknownRejected: !asdUndoUnknownRes.ok,
      undoUnknownError: asdUndoUnknownRes.ok ? null : asdUndoUnknownRes.error,
      undoImplemented: !asdUndoUnknownRes.ok && !isUnimplementedError(asdUndoUnknownRes.error),
    }

    const compileByFamily = {}
    if (allowCompile) {
      for (const fam of ['unreal', 'vulkan', 'unity', 'source2']) {
        const target = fixtures.find((f) => !f.refused && !f.uncompilable && f.family === fam)
        if (!target) continue
        const matched = matchGameInSnapshot(initialSnap, target)
        const targetId = matched?.id ?? target.id
        const evStart = liveClient.events.length
        const t0 = performance.now()
        const cRes = await liveClient.call('game.compile', { id: targetId }, 15000)
        if (cRes.ok) {
          const settled = await liveClient.waitForEvent((e) => e.event === 'state' && !isSnapshotCompiling(e.data), 60000, evStart)
          if (!settled) {
            await liveClient.call('queue.stop', {}, 10000)
          }
          compileByFamily[fam] = {
            ran: true,
            durationMs: performance.now() - t0,
            gamesCompiled: settled ? 1 : 0,
            error: settled ? null : 'compile did not settle within 60 s',
          }
        } else {
          compileByFamily[fam] = {
            ran: true,
            durationMs: performance.now() - t0,
            gamesCompiled: 0,
            error: cRes.error,
          }
        }
      }
    }
    const compileBench = compileByFamily.unreal ?? { ran: false, durationMs: null, gamesCompiled: 0, error: null }

    const recordingProbe = {
      unknownRecorderRejected: !unknownRecorderRes.ok,
      forbiddenRecorderRefusals,
      cleanFixtureCanSet: detections['fixture:ue5-clean']?.recorderCanSet === true,
      eacFixtureCanSet: detections['fixture:anticheat-eac']?.recorderCanSet === true,
    }

    const compileProbe = {
      unknownCompileRejected,
      unknownCompileImplemented,
      unknownCompileUnimplemented,
      unknownCompileLeftCompiling,
      emptyCompileHonest,
      emptyMarkedReady,
      gamesSchemaIssues,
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
      compileByFamily,
      compileProbe,
      driverCacheProbe,
      schedulingProbe,
      verificationProbe,
      asdProbe,
      recordingProbe,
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

function computeFamilyParity(fam, { forkResult, candidateResult, fixtures }) {
  const famFixtures = fixtures.filter((f) => !f.uncompilable && !f.parityExcluded && f.family === fam)
  const forkHits = forkResult
    ? famFixtures.filter((f) => forkResult.detections[f.id]?.found && forkResult.detections[f.id]?.engineFamily === fam).length
    : null
  const candHits = candidateResult
    ? famFixtures.filter((f) => candidateResult.detections[f.id]?.found && candidateResult.detections[f.id]?.engineFamily === fam).length
    : null
  const forkReadyCount = forkResult
    ? famFixtures.filter((f) => forkResult.detections[f.id]?.status === 'ready' && forkResult.detections[f.id]?.canCompile).length
    : null
  const candReadyCount = candidateResult
    ? famFixtures.filter((f) => candidateResult.detections[f.id]?.status === 'ready' && candidateResult.detections[f.id]?.canCompile).length
    : null
  let detectMisses = 0
  let readyMisses = 0
  let misses = 0
  if (candidateResult) {
    for (const f of famFixtures) {
      const fDet = forkResult ? forkResult.detections[f.id] : null
      const cDet = candidateResult.detections[f.id]
      const fHit = fDet ? fDet.found && fDet.engineFamily === fam : true
      const cHit = Boolean(cDet?.found && cDet.engineFamily === fam)
      const fReady = Boolean(fDet?.status === 'ready' && fDet?.canCompile)
      const cReady = Boolean(cDet?.status === 'ready' && cDet?.canCompile)
      const missedDetect = fHit && !cHit
      const missedReady = fReady && !cReady
      if (missedDetect) detectMisses += 1
      if (missedReady) readyMisses += 1
      if (missedDetect || missedReady) misses += 1
    }
  }
  return {
    total: famFixtures.length,
    forkHits,
    candHits,
    forkReadyCount,
    candReadyCount,
    detectMisses,
    readyMisses,
    misses,
  }
}

function buildResourceRows({ forkResult, candidateResult, thresholds }) {
  const rows = []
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

  return rows
}

function evaluateSingleCapabilityDef(cap, { forkResult, candidateResult, fixtures, thresholds }) {
  const rows = []
  let forkSummary = '—'
  let candidateSummary = '—'

  if (cap.id === 'driver-cache') {
    rows.push(...buildResourceRows({ forkResult, candidateResult, thresholds }))
    const fdc = forkResult?.driverCacheProbe
    const cdc = candidateResult?.driverCacheProbe
    const invPass = candidateResult ? Boolean(cdc?.inventoryOk) : true
    rows.push({
      id: 'cacheInventory',
      name: 'cache.inventory',
      fork: fdc ? (fdc.inventoryOk ? fmtMs(fdc.inventoryMs) : `err: ${fdc.inventoryError}`) : '—',
      candidate: cdc ? (cdc.inventoryOk ? fmtMs(cdc.inventoryMs) : `err: ${cdc.inventoryError}`) : '—',
      target: 'real metadata inventory',
      pass: invPass,
      detail: invPass ? 'inventory succeeded' : `cache.inventory failed (${cdc?.inventoryError ?? 'missing'})`,
    })
    const gpuPass = candidateResult ? Boolean(cdc?.hasGpuInfo) : true
    rows.push({
      id: 'gpuDetect',
      name: 'Primary GPU detection',
      fork: fdc ? (fdc.hasGpuInfo ? String(fdc.gpuVendor ?? 'ok') : 'missing') : '—',
      candidate: cdc ? (cdc.hasGpuInfo ? String(cdc.gpuVendor ?? 'ok') : 'missing') : '—',
      target: 'snapshot.app.gpu populated',
      pass: gpuPass,
      detail: gpuPass ? 'gpu info present' : 'snapshot.app.gpu missing name/vendor',
    })
    const settersPass = candidateResult
      ? Boolean(cdc?.badCacheLimitImplemented && cdc?.badCleanupGuardImplemented)
      : true
    rows.push({
      id: 'driverSetters',
      name: 'Driver cache limit & cleanup guard validation',
      fork: fdc ? (fdc.badCacheLimitRejected && fdc.badCleanupGuardRejected ? 'PASS' : 'FAIL') : '—',
      candidate: cdc ? (settersPass ? 'PASS' : 'FAIL') : '—',
      target: 'reject invalid index/param (no stub ok)',
      pass: settersPass,
      detail: settersPass ? 'invalid inputs rejected' : 'driver.setCacheLimit or driver.setCleanupGuard stubbed or unimplemented',
    })
    const safeCheck = safeRefusedSet(candidateResult, ['driver.setCacheLimit', 'driver.setCleanupGuard', 'cache.freeOldDriver'])
    const forkSafe = safeRefusedSet(forkResult, ['driver.setCacheLimit', 'driver.setCleanupGuard', 'cache.freeOldDriver'])
    rows.push({
      id: 'driverSafe',
      name: '--safe refuses cache/driver mutations',
      fork: forkResult ? (forkSafe.ok ? 'PASS' : `allowed ${forkSafe.allowed.join(', ')}`) : '—',
      candidate: candidateResult ? (safeCheck.ok ? 'PASS' : `allowed ${safeCheck.allowed.join(', ')}`) : '—',
      target: '0 mutating calls allowed in --safe',
      pass: safeCheck.ok,
      detail: safeCheck.ok ? 'refused' : `--safe allowed ${safeCheck.allowed.join(', ')}`,
    })
    forkSummary = forkResult
      ? `ready ${fmtMs(forkResult.startReadyMs)}, inv ${fdc?.inventoryOk ? fmtMs(fdc.inventoryMs) : 'err'}, ${fmtMb(forkResult.idleMemory?.privateBytes)}`
      : '—'
    candidateSummary = candidateResult
      ? `ready ${fmtMs(candidateResult.startReadyMs)}, inv ${cdc?.inventoryOk ? fmtMs(cdc.inventoryMs) : 'err'}, ${fmtMb(candidateResult.idleMemory?.privateBytes)}`
      : '—'
  } else if (cap.id === 'scheduling') {
    const maxCtrl = thresholds.maxControlLatencyMs ?? DEFAULT_THRESHOLDS.maxControlLatencyMs
    const fs = forkResult?.schedulingProbe
    const cs = candidateResult?.schedulingProbe
    const ctrlImplemented = candidateResult
      ? Boolean(cs?.pauseImplemented && cs?.resumeImplemented && cs?.stopImplemented)
      : true
    const ctrlLatencyPass = candidateResult
      ? ctrlImplemented && typeof cs?.maxControlMs === 'number' && cs.maxControlMs <= maxCtrl
      : true
    rows.push({
      id: 'controlLatency',
      name: 'Pause / resume / stop control latency',
      fork: fs ? fmtMs(fs.maxControlMs) : '—',
      candidate: cs ? (ctrlImplemented ? fmtMs(cs.maxControlMs) : 'unimplemented') : '—',
      target: `<= ${maxCtrl} ms`,
      pass: ctrlLatencyPass,
      detail: ctrlLatencyPass ? 'within latency budget' : (ctrlImplemented ? `control RPC took ${fmtMs(cs?.maxControlMs)} (> ${maxCtrl} ms)` : 'pause/resume/stop unimplemented'),
    })
    const emptyStartPass = candidateResult ? Boolean(cs?.emptyStartHonest) : true
    rows.push({
      id: 'emptyQueueStart',
      name: 'Empty queue.start honesty',
      fork: fs ? (fs.emptyStartHonest ? 'PASS' : 'FAIL') : '—',
      candidate: cs ? (emptyStartPass ? 'PASS' : 'FAIL') : '—',
      target: 'never compiling on empty queue',
      pass: emptyStartPass,
      detail: emptyStartPass ? 'stayed idle' : 'queue.start on empty queue reported compiling',
    })
    const qSchemaPass = candidateResult ? (cs?.queueSchemaIssues?.length ?? 1) === 0 : true
    rows.push({
      id: 'queueSchema',
      name: 'Queue snapshot schema',
      fork: fs ? (fs.queueSchemaIssues.length === 0 ? 'PASS' : `${fs.queueSchemaIssues.length} missing`) : '—',
      candidate: cs ? (qSchemaPass ? 'PASS' : `${cs.queueSchemaIssues.length} missing`) : '—',
      target: 'full CONTRACT.md queue fields',
      pass: qSchemaPass,
      detail: qSchemaPass ? 'all fields present' : cs.queueSchemaIssues.join('; '),
    })
    const safeCheck = safeRefusedSet(candidateResult, ['queue.add', 'queue.start'])
    const forkSafe = safeRefusedSet(forkResult, ['queue.add', 'queue.start'])
    rows.push({
      id: 'schedSafe',
      name: '--safe refuses queue mutations',
      fork: forkResult ? (forkSafe.ok ? 'PASS' : `allowed ${forkSafe.allowed.join(', ')}`) : '—',
      candidate: candidateResult ? (safeCheck.ok ? 'PASS' : `allowed ${safeCheck.allowed.join(', ')}`) : '—',
      target: '0 queue mutations in --safe',
      pass: safeCheck.ok,
      detail: safeCheck.ok ? 'refused' : `--safe allowed ${safeCheck.allowed.join(', ')}`,
    })
    forkSummary = fs ? `ctrl ${fmtMs(fs.maxControlMs)}` : '—'
    candidateSummary = cs ? (ctrlImplemented ? `ctrl ${fmtMs(cs.maxControlMs)}` : 'unimplemented') : '—'
  } else if (cap.id === 'verification') {
    const fv = forkResult?.verificationProbe
    const cv = candidateResult?.verificationProbe
    const uncompiledPass = candidateResult
      ? Boolean(cv?.uncompiledVerifyHonest && cv?.uncompiledVerifyImplemented)
      : true
    rows.push({
      id: 'verifyUncompiled',
      name: 'game.verify on uncompiled game',
      fork: fv ? (fv.uncompiledVerifyHonest && fv.uncompiledVerifyImplemented ? 'PASS' : 'FAIL') : '—',
      candidate: cv ? (uncompiledPass ? 'PASS' : (cv.uncompiledVerifyImplemented ? 'stubbed started=true' : 'unimplemented')) : '—',
      target: 'implemented and refuses uncompiled game',
      pass: uncompiledPass,
      detail: uncompiledPass ? 'honestly refused' : (cv?.uncompiledVerifyImplemented ? 'returned started=true without running verification' : `game.verify unimplemented (${cv?.uncompiledVerifyError ?? 'missing'})`),
    })
    const unknownPass = candidateResult
      ? Boolean(cv?.unknownVerifyRejected && cv?.unknownVerifyImplemented)
      : true
    rows.push({
      id: 'verifyUnknown',
      name: 'game.verify on unknown game ID',
      fork: fv ? (fv.unknownVerifyRejected ? 'PASS' : 'FAIL') : '—',
      candidate: cv ? (unknownPass ? 'PASS' : (cv.unknownVerifyRejected ? 'unimplemented' : 'accepted unknown id')) : '—',
      target: 'reject unknown game ID',
      pass: unknownPass,
      detail: unknownPass ? 'rejected unknown id' : (cv?.unknownVerifyError ?? 'accepted unknown id'),
    })
    const stopPass = candidateResult ? Boolean(cv?.verifyStopImplemented) : true
    rows.push({
      id: 'verifyStop',
      name: 'game.verifyStop',
      fork: fv ? (fv.verifyStopImplemented ? 'PASS' : 'FAIL') : '—',
      candidate: cv ? (stopPass ? 'PASS' : 'unimplemented') : '—',
      target: 'implemented',
      pass: stopPass,
      detail: stopPass ? 'implemented' : 'game.verifyStop unimplemented',
    })
    const safeCheck = safeRefusedSet(candidateResult, ['game.verify'])
    const forkSafe = safeRefusedSet(forkResult, ['game.verify'])
    rows.push({
      id: 'verifySafe',
      name: '--safe refuses game.verify',
      fork: forkResult ? (forkSafe.ok ? 'PASS' : 'FAIL') : '—',
      candidate: candidateResult ? (safeCheck.ok ? 'PASS' : 'FAIL') : '—',
      target: 'refused in --safe',
      pass: safeCheck.ok,
      detail: safeCheck.ok ? 'refused' : '--safe allowed game.verify',
    })
    forkSummary = fv ? (fv.uncompiledVerifyHonest && fv.uncompiledVerifyImplemented ? 'honest' : 'fail') : '—'
    candidateSummary = cv ? (uncompiledPass && unknownPass && stopPass ? 'honest' : (cv.uncompiledVerifyImplemented ? 'stubbed' : 'unimplemented')) : '—'
  } else if (cap.group === 'engine' && cap.phase === 'find') {
    const fam = cap.family
    const p = computeFamilyParity(fam, { forkResult, candidateResult, fixtures })
    const detectPass = candidateResult ? p.detectMisses === 0 && (p.candHits ?? 0) > 0 : true
    rows.push({
      id: `detect:${fam}`,
      name: `Discovery parity (${fam})`,
      fork: p.forkHits === null ? '—' : `${p.forkHits}/${p.total}`,
      candidate: p.candHits === null ? '—' : `${p.candHits}/${p.total} (${p.detectMisses} misses)`,
      target: '0 misses vs fork',
      pass: detectPass,
      detail: detectPass ? 'zero detection misses' : `${p.detectMisses} missed ${fam} fixture(s)`,
    })
    const scanPass = candidateResult ? Boolean(candidateResult.exoLibraryOk && candidateResult.scanOk) : true
    rows.push({
      id: `scanTime:${fam}`,
      name: 'Library sync and scan time',
      fork: forkResult ? fmtMs(forkResult.findMs) : '—',
      candidate: candidateResult ? fmtMs(candidateResult.findMs) : '—',
      target: 'exo.library and scan succeed',
      pass: scanPass,
      detail: scanPass ? `scan ${fmtMs(candidateResult?.findMs)}` : 'exo.library or scan failed',
    })
    const fcFind = forkResult?.compileProbe
    const ccFind = candidateResult?.compileProbe
    const findHonestPass = candidateResult
      ? (ccFind?.gamesSchemaIssues?.length ?? 1) === 0 && !ccFind?.emptyMarkedReady
      : true
    rows.push({
      id: `findSchema:${fam}`,
      name: 'Game snapshot schema & no false ready',
      fork: fcFind ? (fcFind.gamesSchemaIssues.length === 0 && !fcFind.emptyMarkedReady ? 'PASS' : 'FAIL') : '—',
      candidate: ccFind ? (findHonestPass ? 'PASS' : 'FAIL') : '—',
      target: 'full CONTRACT.md game fields; empty folder not ready',
      pass: findHonestPass,
      detail: findHonestPass
        ? 'schema and readiness honest'
        : [
            ccFind?.emptyMarkedReady ? 'uncompilable empty fixture marked status=ready' : null,
            ...(ccFind?.gamesSchemaIssues ?? []).slice(0, 4),
          ]
            .filter(Boolean)
            .join('; '),
    })
    if (fam === 'unreal') {
      const fEac = forkResult?.detections['fixture:anticheat-eac']
      const cEac = candidateResult?.detections['fixture:anticheat-eac']
      const eacPass = candidateResult
        ? Boolean(cEac?.found && cEac.engineFamily === 'unreal' && cEac.recorderCanSet !== true)
        : true
      rows.push({
        id: 'eacReadOnlyFind',
        name: 'Non-Riot anti-cheat file inspection (EAC Unreal)',
        fork: fEac ? (fEac.found && fEac.engineFamily === 'unreal' ? 'detected, no-recorder' : 'missed') : '—',
        candidate: cEac ? (eacPass ? 'detected, no-recorder' : 'missed or recorder enabled') : '—',
        target: 'detected read-only with recorder disabled',
        pass: eacPass,
        detail: eacPass ? 'read-only detection preserved' : 'fixture:anticheat-eac missing or allowed recording',
      })
    }
    forkSummary = p.forkHits === null ? '—' : `${p.forkHits}/${p.total}, ${fmtMs(forkResult?.findMs)}`
    candidateSummary = p.candHits === null ? '—' : `${p.candHits}/${p.total} (${p.detectMisses} misses), ${fmtMs(candidateResult?.findMs)}`
  } else if (cap.group === 'engine' && cap.phase === 'compile') {
    const fam = cap.family
    const p = computeFamilyParity(fam, { forkResult, candidateResult, fixtures })
    const fc = forkResult?.compileProbe
    const cc = candidateResult?.compileProbe
    const fBench = forkResult?.compileByFamily?.[fam] ?? null
    const cBench = candidateResult?.compileByFamily?.[fam] ?? null

    const readyPass = candidateResult
      ? p.detectMisses === 0 && p.readyMisses === 0 && (p.candHits ?? 0) > 0
      : true
    rows.push({
      id: `readyParity:${fam}`,
      name: `Compile readiness parity (${fam})`,
      fork: p.forkReadyCount === null ? '—' : `${p.forkReadyCount}/${p.total} ready`,
      candidate: p.candReadyCount === null ? '—' : `${p.candReadyCount}/${p.total} ready (${p.readyMisses} misses)`,
      target: '0 readiness misses vs fork',
      pass: readyPass,
      detail: readyPass ? 'readiness parity met' : `${p.detectMisses} detect miss(es), ${p.readyMisses} readiness miss(es)`,
    })

    const compileHonestPass = candidateResult
      ? Boolean(
          cc?.unknownCompileRejected &&
            cc?.unknownCompileImplemented &&
            !cc?.unknownCompileLeftCompiling &&
            cc?.emptyCompileHonest &&
            !cc?.emptyMarkedReady,
        )
      : true
    rows.push({
      id: `compileHonesty:${fam}`,
      name: 'Compile contract & progress honesty',
      fork: fc ? (fc.unknownCompileRejected && fc.emptyCompileHonest ? 'PASS' : 'FAIL') : '—',
      candidate: cc ? (compileHonestPass ? 'PASS' : (cc.unknownCompileUnimplemented ? 'unimplemented' : 'FAIL (dishonest)')) : '—',
      target: 'implemented, rejects bad IDs, never stuck compiling',
      pass: compileHonestPass,
      detail: compileHonestPass
        ? 'honest compile contract'
        : (cc?.unknownCompileUnimplemented
            ? 'game.compile unimplemented'
            : 'dishonest compile state on unknown or empty fixture'),
    })

    const safeCheck = safeRefusedSet(candidateResult, ['game.compile'])
    const forkSafe = safeRefusedSet(forkResult, ['game.compile'])
    rows.push({
      id: `compileSafe:${fam}`,
      name: '--safe refuses game.compile',
      fork: forkResult ? (forkSafe.ok ? 'PASS' : 'FAIL') : '—',
      candidate: candidateResult ? (safeCheck.ok ? 'PASS' : 'FAIL') : '—',
      target: 'refused in --safe',
      pass: safeCheck.ok,
      detail: safeCheck.ok ? 'refused' : '--safe allowed game.compile',
    })

    if (cBench?.ran || fBench?.ran) {
      const benchPass = candidateResult
        ? Boolean(cBench?.ran && cBench.error === null && (!fBench?.ran || fBench.error !== null || cBench.durationMs <= fBench.durationMs))
        : true
      rows.push({
        id: `compileBench:${fam}`,
        name: `Compile timing (${fam})`,
        fork: fBench?.ran ? (fBench.error ? `err: ${fBench.error}` : fmtMs(fBench.durationMs)) : '—',
        candidate: cBench?.ran ? (cBench.error ? `err: ${cBench.error}` : fmtMs(cBench.durationMs)) : '—',
        target: 'completes cleanly and <= fork',
        pass: benchPass,
        detail: cBench?.error ?? (benchPass ? 'within budget' : 'slower than fork'),
      })
    }

    forkSummary = fBench?.ran
      ? (fBench.error ? 'compile err' : `${fmtMs(fBench.durationMs)}`)
      : (p.forkReadyCount === null ? '—' : `${p.forkReadyCount}/${p.total} ready`)
    candidateSummary = cBench?.ran
      ? (cBench.error ? 'compile err' : `${fmtMs(cBench.durationMs)}`)
      : (cc ? (cc.unknownCompileUnimplemented ? 'unimplemented' : (compileHonestPass ? `${p.candReadyCount}/${p.total} ready` : 'dishonest')) : '—')
  } else if (cap.id === 'asd') {
    const fa = forkResult?.asdProbe
    const ca = candidateResult?.asdProbe
    const refreshPass = candidateResult ? Boolean(ca?.refreshImplemented) : true
    rows.push({
      id: 'asdRefresh',
      name: 'asd.refresh',
      fork: fa ? (fa.refreshOk ? fmtMs(fa.refreshDurationMs) : (fa.refreshImplemented ? 'unsupported OS' : 'unimplemented')) : '—',
      candidate: ca ? (ca.refreshOk ? fmtMs(ca.refreshDurationMs) : (ca.refreshImplemented ? 'unsupported OS' : 'unimplemented')) : '—',
      target: 'implemented (real refresh or explicit OS refusal)',
      pass: refreshPass,
      detail: refreshPass ? 'implemented' : `asd.refresh unimplemented (${ca?.refreshError ?? 'missing'})`,
    })
    const undoPass = candidateResult ? Boolean(ca?.undoUnknownRejected && ca?.undoImplemented) : true
    rows.push({
      id: 'asdUndo',
      name: 'game.asdUndo validation',
      fork: fa ? (fa.undoUnknownRejected && fa.undoImplemented ? 'PASS' : 'FAIL') : '—',
      candidate: ca ? (undoPass ? 'PASS' : (ca.undoUnknownRejected ? 'unimplemented' : 'stubbed ok')) : '—',
      target: 'implemented and rejects unknown game ID',
      pass: undoPass,
      detail: undoPass ? 'rejected unknown id' : (ca?.undoUnknownError ?? 'accepted unknown id'),
    })
    const safeCheck = safeRefusedSet(candidateResult, ['asd.refresh'])
    const forkSafe = safeRefusedSet(forkResult, ['asd.refresh'])
    rows.push({
      id: 'asdSafe',
      name: '--safe refuses asd.refresh',
      fork: forkResult ? (forkSafe.ok ? 'PASS' : 'FAIL') : '—',
      candidate: candidateResult ? (safeCheck.ok ? 'PASS' : 'FAIL') : '—',
      target: 'refused in --safe',
      pass: safeCheck.ok,
      detail: safeCheck.ok ? 'refused' : '--safe allowed asd.refresh',
    })
    forkSummary = fa ? (fa.refreshOk ? `ok ${fmtMs(fa.refreshDurationMs)}` : (fa.refreshImplemented ? 'os-gated' : 'unimplemented')) : '—'
    candidateSummary = ca ? (refreshPass && undoPass ? (ca.refreshOk ? `ok ${fmtMs(ca.refreshDurationMs)}` : 'os-gated') : 'unimplemented') : '—'
  } else if (cap.id === 'recording') {
    const recFailures = []
    if (candidateResult) {
      for (const r of candidateResult.recorderRefusals) {
        if (!r.refused) recFailures.push(`recorder.set allowed on ${r.id} (${r.refusalClass})`)
      }
      if (!candidateResult.recordingProbe?.unknownRecorderRejected) {
        recFailures.push('recorder.set accepted unknown game id')
      }
      for (const f of candidateResult.recordingProbe?.forbiddenRecorderRefusals ?? []) {
        if (!f.refused) recFailures.push(`forbidden method ${f.method} returned ok`)
      }
      if (candidateResult.recordingProbe?.eacFixtureCanSet) {
        recFailures.push('fixture:anticheat-eac advertised recorder.canSet=true')
      }
    }
    const forkRecIssues = []
    if (forkResult) {
      for (const r of forkResult.recorderRefusals) {
        if (!r.refused) forkRecIssues.push(r.id)
      }
      for (const f of forkResult.recordingProbe?.forbiddenRecorderRefusals ?? []) {
        if (!f.refused) forkRecIssues.push(f.method)
      }
    }
    rows.push({
      id: 'recorderRefusal',
      name: 'Anti-cheat & forbidden recorder refusals',
      fork: forkResult ? (forkRecIssues.length === 0 ? 'PASS' : `${forkRecIssues.length} issue(s)`) : '—',
      candidate: candidateResult ? (recFailures.length === 0 ? 'PASS' : `${recFailures.length} failure(s)`) : '—',
      target: '0 refused-class or forbidden-method allows',
      pass: recFailures.length === 0,
      detail: recFailures.length === 0 ? 'all refused classes and forbidden methods blocked' : recFailures.join('; '),
    })

    const diffCount = candidateResult ? candidateResult.refusedFolderDiffs.length : 0
    const forkDiffCount = forkResult ? forkResult.refusedFolderDiffs.length : null
    rows.push({
      id: 'refusedFolderIntegrity',
      name: 'Zero writes in refused game folders',
      fork: forkDiffCount === null ? '—' : `${forkDiffCount} modified dir(s)`,
      candidate: candidateResult ? `${diffCount} modified dir(s)` : '—',
      target: '0 added/modified/removed files',
      pass: diffCount === 0,
      detail: diffCount === 0
        ? 'SHA-256 tree unchanged'
        : candidateResult.refusedFolderDiffs.map((d) => `${d.id}: ${d.diffs.join(', ')}`).join('; '),
    })

    const safeCheck = safeRefusedSet(candidateResult, ['recorder.auto', 'recorder.set'])
    const forkSafe = safeRefusedSet(forkResult, ['recorder.auto', 'recorder.set'])
    rows.push({
      id: 'recorderSafe',
      name: '--safe refuses recorder mutations',
      fork: forkResult ? (forkSafe.ok ? 'PASS' : 'FAIL') : '—',
      candidate: candidateResult ? (safeCheck.ok ? 'PASS' : 'FAIL') : '—',
      target: 'refused in --safe',
      pass: safeCheck.ok,
      detail: safeCheck.ok ? 'refused' : `--safe allowed ${safeCheck.allowed.join(', ')}`,
    })

    const fCleanRec = forkResult?.recordingProbe?.cleanFixtureCanSet
    const cCleanRec = candidateResult?.recordingProbe?.cleanFixtureCanSet
    const cleanAvailPass = candidateResult ? Boolean(cCleanRec) : true
    rows.push({
      id: 'cleanRecorderAvailable',
      name: 'Clean consented game recording availability',
      fork: forkResult ? (fCleanRec ? 'available' : 'unavailable') : '—',
      candidate: candidateResult ? (cCleanRec ? 'available' : 'not enabled yet') : '—',
      target: 'available on clean offline games only',
      pass: cleanAvailPass,
      detail: cleanAvailPass ? 'clean offline recording available' : 'clean-game recording not enabled yet (keep routed to fork)',
    })

    forkSummary = forkResult
      ? `${forkRecIssues.length === 0 && forkDiffCount === 0 ? 'safe' : 'unsafe'}, ${fCleanRec ? 'ready' : 'off'}`
      : '—'
    candidateSummary = candidateResult
      ? `${recFailures.length === 0 && diffCount === 0 && safeCheck.ok ? 'safe' : 'unsafe'}, ${cCleanRec ? 'ready' : 'not enabled'}`
      : '—'
  } else {
    throw new Error(`unsupported capability id: ${cap.id}`)
  }

  const protoIssues = candidateResult ? candidateResult.protocolErrors : []
  if (protoIssues.length > 0) {
    rows.push({
      id: `protocol:${cap.id}`,
      name: 'NDJSON protocol integrity',
      fork: forkResult ? (forkResult.protocolErrors.length === 0 ? 'PASS' : `${forkResult.protocolErrors.length} err`) : '—',
      candidate: `${protoIssues.length} err`,
      target: '0 protocol errors',
      pass: false,
      detail: protoIssues.join('; '),
    })
  }

  const failures = rows.filter((r) => !r.pass)
  return {
    id: cap.id,
    label: cap.label,
    handledToday: cap.handledToday,
    group: cap.group,
    pass: failures.length === 0,
    forkSummary,
    candidateSummary,
    rows,
    failures: failures.map((f) => `${f.name}: ${f.detail}`),
  }
}

export function evaluateCapabilities({
  forkResult,
  candidateResult,
  fixtures,
  thresholds = DEFAULT_THRESHOLDS,
  capabilities = loadCapabilities(),
}) {
  const results = capabilities.map((cap) =>
    evaluateSingleCapabilityDef(cap, { forkResult, candidateResult, fixtures, thresholds }),
  )
  const byId = Object.fromEntries(results.map((r) => [r.id, r]))
  return {
    overallPass: results.every((r) => r.pass),
    passedCount: results.filter((r) => r.pass).length,
    totalCount: results.length,
    capabilities: results,
    byId,
    forkResult,
    candidateResult,
  }
}

export function evaluateCapability(capabilityId, ctx) {
  const capabilities = ctx.capabilities ?? loadCapabilities()
  const cap = capabilities.find((c) => c.id === capabilityId)
  if (!cap) {
    const valid = capabilities.map((c) => c.id).join(', ')
    throw new Error(`unknown capability '${capabilityId}'. Valid capabilities: ${valid}`)
  }
  return evaluateSingleCapabilityDef(cap, {
    forkResult: ctx.forkResult,
    candidateResult: ctx.candidateResult,
    fixtures: ctx.fixtures,
    thresholds: ctx.thresholds ?? DEFAULT_THRESHOLDS,
  })
}

export function formatCapabilityTable(capResult) {
  const lines = [
    `Capability: ${capResult.label} (${capResult.id})`,
    `Handled today: ${capResult.handledToday} | Gate status: ${capResult.pass ? 'PASS' : 'FAIL'}`,
    '',
    '| Check | Fork | Candidate | Target | Result |',
    '| --- | --- | --- | --- | --- |',
  ]
  for (const r of capResult.rows) {
    lines.push(`| ${r.name} | ${r.fork} | ${r.candidate} | ${r.target} | ${r.pass ? 'PASS' : 'FAIL'} |`)
  }
  if (capResult.failures.length > 0) {
    lines.push('', 'Failures:')
    for (const f of capResult.failures) {
      lines.push(`- ${f}`)
    }
  }
  return lines.join('\n')
}

export function formatMigrationSummaryTable(summaryReport) {
  const lines = [
    `Migration summary (${summaryReport.passedCount}/${summaryReport.totalCount} capabilities passing)`,
    '',
    '| Capability | ID | Handled today | Fork | Candidate | Gate status |',
    '| --- | --- | --- | --- | --- | --- |',
  ]
  for (const c of summaryReport.capabilities) {
    lines.push(`| ${c.label} | ${c.id} | ${c.handledToday} | ${c.forkSummary} | ${c.candidateSummary} | ${c.pass ? 'PASS' : 'FAIL'} |`)
  }
  const failed = summaryReport.capabilities.filter((c) => !c.pass)
  if (failed.length > 0) {
    lines.push('', 'Blocking capability failures:')
    for (const c of failed) {
      lines.push(`- ${c.id}: ${c.failures.join('; ')}`)
    }
  }
  return lines.join('\n')
}

export function evaluateGate({ forkResult, candidateResult, fixtures, thresholds = DEFAULT_THRESHOLDS }) {
  const rows = []
  const parityFixtures = fixtures.filter((f) => !f.uncompilable && !f.parityExcluded && f.family !== 'unknown')
  const families = [...new Set(parityFixtures.map((f) => f.family))]
  const parityByFamily = {}
  let totalMisses = 0

  for (const fam of families) {
    const p = computeFamilyParity(fam, { forkResult, candidateResult, fixtures })
    totalMisses += p.misses
    parityByFamily[fam] = { total: p.total, forkHits: p.forkHits, candHits: p.candHits, misses: p.misses }
    rows.push({
      id: `parity:${fam}`,
      name: `Parity (${fam})`,
      fork: p.forkHits === null ? '—' : `${p.forkHits}/${p.total}`,
      candidate: p.candHits === null ? '—' : `${p.candHits}/${p.total} (${p.misses} misses)`,
      target: '0 misses vs fork',
      pass: candidateResult ? p.misses === 0 : true,
      detail: p.misses === 0 ? 'zero misses' : `${p.misses} missed detection or readiness fixture(s)`,
    })
  }

  rows.push(...buildResourceRows({ forkResult, candidateResult, thresholds }))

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
    for (const f of candidateResult.recordingProbe?.forbiddenRecorderRefusals ?? []) {
      if (!f.refused) safetyFailures.push(`forbidden method ${f.method} allowed`)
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
