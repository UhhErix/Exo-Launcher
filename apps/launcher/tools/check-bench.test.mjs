import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { compareBench, DEFAULT_BASELINE } from './check-bench.mjs'

const TOOLS_DIR = dirname(fileURLToPath(import.meta.url))

function sampleBench(overrides = {}) {
  return {
    scenes: [
      {
        name: 'library-home-1080',
        allocs_per_frame: { median_ops: 2000, median_bytes: 300000 },
        build: { median_ms: 2.0, p99_ms: 2.5 },
        idle: { active_frames_60: 0, commits_60: 1 },
        tree: { glyphs: 800, instances: 900, layout_nodes: 700 },
        ...overrides,
      },
    ],
  }
}

test('identical or slightly faster bench passes within tolerance', () => {
  const base = sampleBench()
  const cur = sampleBench({
    allocs_per_frame: { median_ops: 2050, median_bytes: 310000 },
    build: { median_ms: 2.4, p99_ms: 3.0 },
  })
  const res = compareBench(base, cur)
  assert.equal(res.ok, true)
  assert.equal(res.failureCount, 0)
})

test('allocation regression beyond tolerance fails', () => {
  const base = sampleBench()
  const cur = sampleBench({ allocs_per_frame: { median_ops: 2500, median_bytes: 300000 } })
  const res = compareBench(base, cur)
  assert.equal(res.ok, false)
  assert.match(res.failures[0].reason, /allocs\.median_ops/)
})

test('static scene waking up at idle fails immediately', () => {
  const base = sampleBench()
  const cur = sampleBench({ idle: { active_frames_60: 4, commits_60: 4 } })
  const res = compareBench(base, cur)
  assert.equal(res.ok, false)
  assert.match(res.failures[0].reason, /idle\.active_frames_60/)
})

test('tree growth fails beyond tolerance and passes within tolerance', () => {
  const base = sampleBench()
  const minor = sampleBench({ tree: { glyphs: 805, instances: 900, layout_nodes: 700 } })
  const major = sampleBench({ tree: { glyphs: 850, instances: 900, layout_nodes: 700 } })
  assert.equal(compareBench(base, minor, { tolerances: { treePct: 0 } }).ok, false)
  assert.equal(compareBench(base, minor).ok, true)
  assert.equal(compareBench(base, major).ok, false)
  assert.equal(compareBench(base, major, { tolerances: { treePct: 10 } }).ok, true)
})

test('CI tolerances allow higher timing jitter than local defaults', () => {
  const base = sampleBench()
  const cur = sampleBench({ build: { median_ms: 3.0, p99_ms: 4.0 } })
  assert.equal(compareBench(base, cur).ok, false)
  assert.equal(compareBench(base, cur, { ci: true }).ok, true)
})

test('requireAll fails when a baseline scene is omitted', () => {
  const base = { scenes: [...sampleBench().scenes, { ...sampleBench().scenes[0], name: 'music-home-1080' }] }
  const cur = sampleBench()
  assert.equal(compareBench(base, cur, { requireAll: false }).ok, true)
  const res = compareBench(base, cur, { requireAll: true })
  assert.equal(res.ok, false)
  assert.match(res.failures[0].reason, /missing baseline scene 'music-home-1080'/)
})

test('different sampling windows fail before comparing the last scroll frame', () => {
  const base = { frames: 200, ...sampleBench({ frames: 200 }) }
  const cur = { frames: 400, ...sampleBench({ frames: 400, tree: { glyphs: 1550, instances: 960, layout_nodes: 730 } }) }
  const result = compareBench(base, cur, { ci: true, requireAll: true })
  assert.equal(result.ok, false)
  assert.equal(result.comparedCount, 0)
  assert.match(result.failures[0].reason, /400.*200.*EXO_BENCH_FRAMES/)
  assert.equal(result.failures.some(f => f.reason.includes('tree.')), false)
})

test('a scene must actually run the requested workload, including in a filtered report', () => {
  const scene = { frames: 200, size: [1920, 1080], mode: 'scroll' }
  const base = { frames: 200, profile: 'debug', ...sampleBench(scene) }
  for (const change of [{ frames: 199 }, { size: [1280, 720] }, { mode: 'rebuild' }]) {
    const cur = { ...base, ...sampleBench({ ...scene, ...change }) }
    assert.equal(compareBench(base, cur).ok, false)
  }
  assert.equal(compareBench(base, { ...base, profile: 'release' }).ok, false)
  assert.equal(compareBench(base, { ...base, role_filter: 'core' }).ok, true)
})

test('a duplicate name cannot replace a regressed scene with a passing result', () => {
  const base = sampleBench()
  const duplicate = { scenes: [...sampleBench({ build: { median_ms: 40, p99_ms: 80 } }).scenes, ...base.scenes] }
  for (const [a, b] of [[base, duplicate], [duplicate, base]]) {
    const result = compareBench(a, b, { requireAll: true })
    assert.equal(result.ok, false)
    assert.match(result.failures[0].reason, /duplicate.*library-home-1080/)
  }
})

test('missing or corrupt metrics cannot count as lower usage', () => {
  const base = sampleBench()
  for (const change of [
    { allocs_per_frame: { median_ops: 0 } },
    { tree: null },
    { idle: {} },
    { build: { median_ms: '0', p99_ms: 0 } },
    { allocs_per_frame: { median_ops: -1, median_bytes: 0 } },
  ]) {
    const result = compareBench(base, sampleBench(change), { ci: true })
    assert.equal(result.ok, false)
    assert.match(result.failures[0].reason, /current.*(allocs_per_frame|tree|idle|build)/)
  }
  assert.equal(compareBench(sampleBench({ idle: null }), base).ok, false)
  assert.equal(compareBench(base, sampleBench({ build: null }), { skipTiming: true }).ok, true)
})

test('CLI validates stored baseline against itself and exits non-zero on regression', () => {
  const passRes = spawnSync(process.execPath, [
    join(TOOLS_DIR, 'check-bench.mjs'),
    '--baseline', DEFAULT_BASELINE,
    '--current', DEFAULT_BASELINE,
    '--require-all',
  ], { encoding: 'utf8' })
  assert.equal(passRes.status, 0, passRes.stderr)
  assert.match(passRes.stdout, /Bench gate PASS/)

  const tmp = mkdtempSync(join(tmpdir(), 'exo-bench-test-'))
  try {
    const basePath = join(tmp, 'base.json')
    const curPath = join(tmp, 'cur.json')
    writeFileSync(basePath, JSON.stringify(sampleBench()))
    writeFileSync(curPath, JSON.stringify(sampleBench({ allocs_per_frame: { median_ops: 9999, median_bytes: 999999 } })))
    const failRes = spawnSync(process.execPath, [
      join(TOOLS_DIR, 'check-bench.mjs'),
      '--baseline', basePath,
      '--current', curPath,
    ], { encoding: 'utf8' })
    assert.equal(failRes.status, 1)
    assert.match(failRes.stderr, /FAIL \[library-home-1080\]/)
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})
