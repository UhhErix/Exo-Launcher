#!/usr/bin/env node
import { readFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const TOOLS_DIR = dirname(fileURLToPath(import.meta.url))
export const DEFAULT_BASELINE = join(TOOLS_DIR, 'ci-baselines', 'bench-baseline.json')

export const DEFAULT_TOLERANCES = {
  allocOpsPct: 10,
  allocOpsFloor: 20,
  allocBytesPct: 10,
  allocBytesFloor: 4096,
  buildP50Pct: 35,
  buildP50FloorMs: 0.5,
  buildP99Pct: 45,
  buildP99FloorMs: 0.75,
  treePct: 2,
  enforceIdleZero: true,
}

export const CI_TOLERANCES = {
  ...DEFAULT_TOLERANCES,
  buildP50Pct: 60,
  buildP50FloorMs: 1.0,
  buildP99Pct: 80,
  buildP99FloorMs: 1.5,
}

function pctDelta(base, cur) {
  if (base === 0) return cur === 0 ? 0 : Infinity
  return ((cur - base) / base) * 100
}

function indexScenes(report, label, failures) {
  const byName = new Map()
  if (!Array.isArray(report?.scenes)) {
    failures.push({ scene: '*', reason: `${label} has no scene list` })
    return byName
  }
  for (const scene of report.scenes) {
    const name = scene?.name
    if (typeof name !== 'string' || !name.trim()) {
      failures.push({ scene: '*', reason: `${label} has an unnamed scene` })
    } else if (byName.has(name)) {
      failures.push({ scene: name, reason: `${label} has duplicate scene '${name}'` })
    } else {
      byName.set(name, scene)
    }
  }
  return byName
}

function checkMeasurements(scene, label, fields, failures) {
  for (const [group, key] of fields) {
    const value = scene[group]?.[key]
    if (!Number.isFinite(value) || value < 0) {
      failures.push({ scene: scene.name, reason: `${label} has missing or invalid ${group}.${key}` })
    }
  }
}

export function compareBench(baseline, current, options = {}) {
  const tol = { ...(options.ci ? CI_TOLERANCES : DEFAULT_TOLERANCES), ...(options.tolerances ?? {}) }
  const failures = []
  const compared = []
  const result = () => ({
    ok: failures.length === 0,
    tolerances: tol,
    comparedCount: compared.length,
    failureCount: failures.length,
    compared,
    failures,
  })

  if (baseline.frames !== current.frames ||
      (baseline.frames !== undefined && (!Number.isSafeInteger(baseline.frames) || baseline.frames < 1))) {
    failures.push({ scene: '*', reason: `current frames ${current.frames}, baseline ${baseline.frames}; match EXO_BENCH_FRAMES before comparing the final scroll position` })
  }
  if (baseline.profile !== current.profile) {
    failures.push({ scene: '*', reason: `current profile ${current.profile} differs from baseline ${baseline.profile}` })
  }
  const baseByName = indexScenes(baseline, 'baseline', failures)
  const curByName = indexScenes(current, 'current', failures)
  if (failures.length) return result()

  const fields = [['allocs_per_frame', 'median_ops'], ['allocs_per_frame', 'median_bytes']]
  if (!options.skipTiming) fields.push(['build', 'median_ms'], ['build', 'p99_ms'])
  if (tol.enforceIdleZero) fields.push(['idle', 'active_frames_60'])
  if (tol.treePct >= 0) fields.push(['tree', 'glyphs'], ['tree', 'instances'], ['tree', 'layout_nodes'])

  if (options.requireAll) {
    for (const name of baseByName.keys()) {
      if (!curByName.has(name)) {
        failures.push({ scene: name, metric: 'presence', reason: `missing baseline scene '${name}'` })
      }
    }
  }

  for (const [name, cur] of curByName.entries()) {
    const base = baseByName.get(name)
    if (!base) continue

    if (cur.frames !== base.frames || (baseline.frames !== undefined && base.frames !== baseline.frames)) {
      failures.push({ scene: name, reason: `scene frames ${cur.frames}, baseline ${base.frames}, expected ${baseline.frames ?? base.frames}` })
      continue
    }
    if (cur.mode !== base.mode || JSON.stringify(cur.size) !== JSON.stringify(base.size)) {
      failures.push({ scene: name, reason: `workload ${cur.mode} ${cur.size} differs from baseline ${base.mode} ${base.size}` })
      continue
    }
    const before = failures.length
    checkMeasurements(base, 'baseline', fields, failures)
    checkMeasurements(cur, 'current', fields, failures)
    if (failures.length !== before) continue

    const sceneFailures = []

    const baseOps = base.allocs_per_frame.median_ops
    const curOps = cur.allocs_per_frame.median_ops
    const opsAllowed = Math.max(baseOps * (1 + tol.allocOpsPct / 100), baseOps + tol.allocOpsFloor)
    if (curOps > opsAllowed) {
      sceneFailures.push(`allocs.median_ops ${curOps} > ${Math.round(opsAllowed)} (base ${baseOps}, +${pctDelta(baseOps, curOps).toFixed(1)}%)`)
    }

    const baseBytes = base.allocs_per_frame.median_bytes
    const curBytes = cur.allocs_per_frame.median_bytes
    const bytesAllowed = Math.max(baseBytes * (1 + tol.allocBytesPct / 100), baseBytes + tol.allocBytesFloor)
    if (curBytes > bytesAllowed) {
      sceneFailures.push(`allocs.median_bytes ${curBytes} > ${Math.round(bytesAllowed)} (base ${baseBytes}, +${pctDelta(baseBytes, curBytes).toFixed(1)}%)`)
    }

    if (!options.skipTiming) {
      const baseP50 = base.build.median_ms
      const curP50 = cur.build.median_ms
      const p50Allowed = Math.max(baseP50 * (1 + tol.buildP50Pct / 100), baseP50 + tol.buildP50FloorMs)
      if (curP50 > p50Allowed) {
        sceneFailures.push(`build.median_ms ${curP50.toFixed(3)}ms > ${p50Allowed.toFixed(3)}ms (base ${baseP50.toFixed(3)}ms, +${pctDelta(baseP50, curP50).toFixed(1)}%)`)
      }

      const baseP99 = base.build.p99_ms
      const curP99 = cur.build.p99_ms
      const p99Allowed = Math.max(baseP99 * (1 + tol.buildP99Pct / 100), baseP99 + tol.buildP99FloorMs)
      if (curP99 > p99Allowed) {
        sceneFailures.push(`build.p99_ms ${curP99.toFixed(3)}ms > ${p99Allowed.toFixed(3)}ms (base ${baseP99.toFixed(3)}ms, +${pctDelta(baseP99, curP99).toFixed(1)}%)`)
      }
    }

    if (tol.enforceIdleZero && base.idle.active_frames_60 === 0 && cur.idle.active_frames_60 > 0) {
      sceneFailures.push(`idle.active_frames_60 ${cur.idle.active_frames_60} > 0 (static scene must stay idle)`)
    }

    if (tol.treePct >= 0) {
      for (const k of ['glyphs', 'instances', 'layout_nodes']) {
        const bv = base.tree[k]
        const cv = cur.tree[k]
        const allowed = Math.ceil(bv * (1 + tol.treePct / 100))
        if (cv > allowed) {
          sceneFailures.push(`tree.${k} ${cv} > ${allowed} (base ${bv})`)
        }
      }
    }

    for (const reason of sceneFailures) {
      failures.push({ scene: name, reason })
    }
    compared.push({
      scene: name,
      ok: sceneFailures.length === 0,
      buildP50Base: base.build?.median_ms ?? 0,
      buildP50Cur: cur.build?.median_ms ?? 0,
      allocOpsBase: baseOps,
      allocOpsCur: curOps,
      failures: sceneFailures,
    })
  }

  if (compared.length === 0 && failures.length === 0) {
    failures.push({ scene: '*', reason: 'no overlapping scenes found between baseline and current bench JSON' })
  }

  return result()
}

function parseArgs(argv) {
  const opts = { baseline: DEFAULT_BASELINE, current: null, ci: false, requireAll: false, skipTiming: false, json: false, tolerances: {} }
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i]
    if (a === '--baseline') opts.baseline = resolve(argv[++i])
    else if (a === '--current') opts.current = resolve(argv[++i])
    else if (a === '--ci') opts.ci = true
    else if (a === '--require-all') opts.requireAll = true
    else if (a === '--skip-timing') opts.skipTiming = true
    else if (a === '--json') opts.json = true
    else if (a === '--alloc-ops-pct') opts.tolerances.allocOpsPct = Number(argv[++i])
    else if (a === '--alloc-bytes-pct') opts.tolerances.allocBytesPct = Number(argv[++i])
    else if (a === '--build-p50-pct') opts.tolerances.buildP50Pct = Number(argv[++i])
    else if (a === '--build-p99-pct') opts.tolerances.buildP99Pct = Number(argv[++i])
    else if (a === '--tree-pct') opts.tolerances.treePct = Number(argv[++i])
    else throw new Error(`unknown option: ${a}`)
  }
  if (!opts.current) throw new Error('missing required --current <bench.json>')
  return opts
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const opts = parseArgs(process.argv.slice(2))
    const baseline = JSON.parse(readFileSync(opts.baseline, 'utf8'))
    const current = JSON.parse(readFileSync(opts.current, 'utf8'))
    const result = compareBench(baseline, current, opts)
    if (opts.json) {
      process.stdout.write(JSON.stringify(result) + '\n')
    } else {
      const status = result.ok ? 'PASS' : 'FAIL'
      process.stdout.write(`Bench gate ${status}: ${result.comparedCount} scene(s) checked, ${result.failureCount} failure(s)\n`)
      for (const f of result.failures) {
        process.stderr.write(`  FAIL [${f.scene}] ${f.reason}\n`)
      }
    }
    if (!result.ok) process.exitCode = 1
  } catch (e) {
    process.stderr.write(`Bench gate error: ${e.message}\n`)
    process.exitCode = 2
  }
}
