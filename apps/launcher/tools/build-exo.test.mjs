import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync, mkdirSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const TOOLS_DIR = dirname(fileURLToPath(import.meta.url))
const LAUNCHER_DIR = resolve(TOOLS_DIR, '..')
const SCRIPT = join(TOOLS_DIR, 'Build-Exo.ps1')

function runBuildExo(args) {
  return spawnSync('pwsh', ['-NoProfile', '-File', SCRIPT, ...args], {
    cwd: LAUNCHER_DIR,
    encoding: 'utf8',
    timeout: 60000,
  })
}

test('dry-run produces deterministic content hashes and valid JSON report with zero writes', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-build-test-'))
  try {
    const r1Path = join(tmp, 'r1.json')
    const r2Path = join(tmp, 'r2.json')
    const cacheDir = join(tmp, 'empty-cache')

    const res1 = runBuildExo(['-DryRun', '-CacheDir', cacheDir, '-JsonReport', r1Path])
    assert.equal(res1.status, 0, res1.stderr || res1.stdout)
    const res2 = runBuildExo(['-DryRun', '-CacheDir', cacheDir, '-JsonReport', r2Path])
    assert.equal(res2.status, 0, res2.stderr || res2.stdout)

    const r1 = JSON.parse(readFileSync(r1Path, 'utf8'))
    const r2 = JSON.parse(readFileSync(r2Path, 'utf8'))

    assert.equal(r1.dryRun, true)
    assert.equal(r1.mode, 'dev')
    assert.equal(existsSync(cacheDir), false)

    for (const layer of ['voice', 'web', 'native-release', 'native-cdylib', 'steam-ipc', 'host']) {
      assert.match(r1.layers[layer].hash, /^[0-9a-f]{24}$/, `expected 24-hex hash for ${layer}`)
      assert.equal(r1.layers[layer].hash, r2.layers[layer].hash, `hash for ${layer} must be deterministic`)
    }
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('rejects invalid flag combinations cleanly', () => {
  const fastRelease = runBuildExo(['-Mode', 'release', '-Fast', '-DryRun'])
  assert.notEqual(fastRelease.status, 0)
  assert.match(fastRelease.stderr + fastRelease.stdout, /-Fast cannot be used with -Mode release/)

  const noR2rRelease = runBuildExo(['-Mode', 'release', '-NoR2R', '-DryRun'])
  assert.notEqual(noR2rRelease.status, 0)
  assert.match(noR2rRelease.stderr + noR2rRelease.stdout, /-NoR2R cannot be used with -Mode release/)

  const e2eNoSwap = runBuildExo(['-E2E', '-DryRun'])
  assert.notEqual(e2eNoSwap.status, 0)
  assert.match(e2eNoSwap.stderr + e2eNoSwap.stdout, /-E2E requires -Swap/)
})

test('setup/build.ps1 -JoinOnly concatenates shell + engine + trailer without rebuilding', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-setup-join-'))
  const setupOutDir = join(LAUNCHER_DIR, 'setup', 'out')
  const shellPath = join(setupOutDir, 'ExoSetup.exe')
  const createdStub = !existsSync(shellPath)
  try {
    if (createdStub) {
      mkdirSync(setupOutDir, { recursive: true })
      writeFileSync(shellPath, Buffer.from('STUBSHELL'))
    }
    const shellLen = readFileSync(shellPath).length
    const enginePath = join(tmp, 'engine.bin')
    const outPath = join(tmp, 'joined.exe')
    const engineBytes = Buffer.from('FAKE_NSIS_ENGINE_PAYLOAD')
    writeFileSync(enginePath, engineBytes)

    const res = spawnSync('pwsh', [
      '-NoProfile', '-File', join(LAUNCHER_DIR, 'setup', 'build.ps1'),
      '-JoinOnly', '-Engine', enginePath, '-AppBytes', '123456', '-Out', outPath,
    ], { cwd: LAUNCHER_DIR, encoding: 'utf8', timeout: 30000 })
    assert.equal(res.status, 0, res.stderr || res.stdout)

    const joined = readFileSync(outPath)
    assert.equal(joined.length, shellLen + engineBytes.length + 24)
    assert.equal(joined.subarray(joined.length - 8).toString('ascii'), 'EXOSETUP')
    assert.equal(joined.readBigUInt64LE(joined.length - 24), BigInt(engineBytes.length))
    assert.equal(joined.readBigUInt64LE(joined.length - 16), 123456n)
  } finally {
    if (createdStub && existsSync(shellPath)) rmSync(shellPath, { force: true })
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('NoCache forces miss across all layers even when local stamps exist', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-nocache-test-'))
  try {
    const repPath = join(tmp, 'nocache.json')
    const res = runBuildExo(['-DryRun', '-NoCache', '-JsonReport', repPath])
    assert.equal(res.status, 0, res.stderr || res.stdout)
    const rep = JSON.parse(readFileSync(repPath, 'utf8'))
    for (const layer of ['voice', 'web', 'native-release', 'native-cdylib', 'steam-ipc', 'host']) {
      assert.equal(rep.layers[layer].status, 'miss', `expected miss for ${layer} under -NoCache`)
    }
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('stale voice stamp never reports local-hit even when voice/out DLLs exist', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-voice-stamp-test-'))
  const stampPath = join(LAUNCHER_DIR, 'ExoLauncher', 'obj', '.exo-voice-out.sha256')
  const hadStamp = existsSync(stampPath)
  const prevStamp = hadStamp ? readFileSync(stampPath, 'utf8') : null
  try {
    mkdirSync(dirname(stampPath), { recursive: true })
    writeFileSync(stampPath, '000000000000000000000000', 'ascii')
    const repPath = join(tmp, 'voice-stale.json')
    const res = runBuildExo(['-DryRun', '-CacheDir', join(tmp, 'empty'), '-JsonReport', repPath])
    assert.equal(res.status, 0, res.stderr || res.stdout)
    const rep = JSON.parse(readFileSync(repPath, 'utf8'))
    assert.notEqual(rep.layers.voice.status, 'local-hit')
  } finally {
    if (hadStamp) writeFileSync(stampPath, prevStamp, 'utf8')
    else if (existsSync(stampPath)) rmSync(stampPath, { force: true })
    rmSync(tmp, { recursive: true, force: true })
  }
})
