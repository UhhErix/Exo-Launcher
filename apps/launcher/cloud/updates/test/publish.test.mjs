/**
 * publish-release.ps1's order, epoch-2 customMetadata enforcement, and one-way tags, run for real against the real
 * src/worker.js (fixtures/local-service.mjs), a SigV4-verifying S3 stand-in (fixtures/fake-r2-s3.mjs), and R2 CLI
 * stand-in (fixtures/fake-cf.mjs).
 */
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gunzipSync } from 'node:zlib'
import { serve } from './fixtures/local-service.mjs'
import { readObjectMeta, startFakeR2S3, writeObjectWithMeta } from './fixtures/fake-r2-s3.mjs'

const realFetch = globalThis.fetch
globalThis.fetch = (input, init) => {
  const href = typeof input === 'string' ? input : input?.url ?? ''
  if (/^https?:\/\/(127\.0\.0\.1|localhost)(:\d+)?\//.test(href)) return realFetch(input, init)
  return Promise.resolve(new Response('offline in publish.test', { status: 503 }))
}

const script = fileURLToPath(new URL('../publish-release.ps1', import.meta.url))
const cfCli = fileURLToPath(new URL('./fixtures/fake-cf.mjs', import.meta.url))
const wranglerCli = fileURLToPath(new URL('./fixtures/fake-wrangler.mjs', import.meta.url))
const SETUP = 'ExoLauncher-Setup.exe'
const sha = (bytes) => createHash('sha256').update(bytes).digest('hex')

function fixture(t, { app = 'launcher', tag = 'v9.9.9', bytes = 'installer 9.9.9', live = null } = {}) {
  const root = mkdtempSync(join(tmpdir(), 'exo-publish-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const dir = join(root, 'artifacts')
  const bucket = join(root, 'bucket')
  mkdirSync(dir)
  mkdirSync(bucket)
  writeRelease(dir, tag, bytes, app === 'cinema' ? 'ExoCinema-Setup.exe' : SETUP)
  if (live) {
    const liveEpoch = live.epoch === undefined ? 2 : live.epoch
    seedBucketRelease(bucket, live.tag, live.bytes, { epoch: liveEpoch })
  }
  return { app, root, dir, bucket, log: join(root, 'r2.log') }
}

function writeRelease(dir, tag, bytes, setup = SETUP) {
  writeFileSync(join(dir, setup), bytes)
  writeFileSync(join(dir, `${setup}.sha256`), `${sha(bytes)} *${setup}\n`)
  writeFileSync(join(dir, 'whats-new.json'), JSON.stringify({ version: tag.slice(1), items: [] }))
}

function seedBucketRelease(bucket, tag, bytes, { epoch = 2, writeLatest = true } = {}) {
  const meta = epoch != null ? { epoch: String(epoch) } : {}
  const dir = join(bucket, 'launcher', tag)
  mkdirSync(dir, { recursive: true })
  writeObjectWithMeta(bucket, `launcher/${tag}/${SETUP}`, bytes, meta, 'application/octet-stream')
  writeObjectWithMeta(bucket, `launcher/${tag}/${SETUP}.sha256`, `${sha(bytes)} *${SETUP}\n`, meta, 'text/plain')
  writeObjectWithMeta(bucket, `launcher/${tag}/whats-new.json`, JSON.stringify({ version: tag.slice(1), items: [] }), meta, 'application/json')
  if (writeLatest) {
    writeObjectWithMeta(bucket, 'launcher/latest.json', JSON.stringify(manifestOf(dir, tag, { epoch })), meta, 'application/json')
  }
}

function manifestOf(dir, tag, { epoch = 2 } = {}) {
  const file = (name) => {
    const bytes = readFileSync(join(dir, name))
    return { name, size: bytes.length, sha256: sha(bytes) }
  }
  return {
    schema: 2,
    ...(epoch != null ? { epoch } : {}),
    app: 'launcher',
    tag,
    version: tag.slice(1),
    files: { setup: file(SETUP), sha256: file(`${SETUP}.sha256`), whatsNew: file('whats-new.json') },
  }
}

async function startEnv(t, fx, { tamper = false, frozen = null, latestOverride = null, dropMetadata = false, failPut = null, failGet = false, noopDelete = false, writable = false, afterDelete = null, beforePut = null } = {}) {
  const s3 = await startFakeR2S3(fx.bucket, { log: fx.log, dropMetadata, failPut, failGet, noopDelete, afterDelete, beforePut })
  t.after(() => s3.close())
  const effectiveLatestOverride = latestOverride ?? (frozen
    ? () => {
        const m = JSON.parse(frozen)
        const payload = { app: 'launcher', tag: m.tag, version: m.version, ...(m.epoch !== undefined ? { epoch: m.epoch } : {}), checks: m.files }
        return new Response(JSON.stringify(payload), { status: 200, headers: { 'content-type': 'application/json' } })
      }
    : null)
  const svc = await serve(fx.bucket, {
    tamper: tamper ? (path) => (path.endsWith(`/${SETUP}`) ? Buffer.from('tampered installer bytes!') : null) : null,
    latestOverride: effectiveLatestOverride,
    writable,
  })
  t.after(() => svc.close())
  return { base: svc.url, svc, s3 }
}

function publish(fx, envCtx, tag = 'v9.9.9', extra = ['-Publish', '-TestRun'], env = {}) {
  const baseEnv = {
    ...process.env,
    EXO_TEST_CF: cfCli,
    EXO_TEST_WRANGLER: wranglerCli,
    EXO_TEST_UPDATES_BASE: envCtx.base,
    EXO_TEST_R2_S3_ENDPOINT: envCtx.s3.endpoint,
    R2_ACCESS_KEY_ID: envCtx.s3.accessKeyId,
    R2_SECRET_ACCESS_KEY: envCtx.s3.secretAccessKey,
    FAKE_R2_DIR: fx.bucket,
    FAKE_R2_LOG: fx.log,
    ...env,
  }
  for (const [k, v] of Object.entries(baseEnv)) {
    if (v === undefined) delete baseEnv[k]
  }
  return new Promise((resolve) => {
    const child = spawn('pwsh', ['-NoProfile', '-File', script, '-App', fx.app, '-Tag', tag, '-Dir', fx.dir,
      '-Tries', '2', '-RetrySeconds', '0', ...extra], { env: baseEnv })
    let out = ''
    child.stdout.on('data', (d) => { out += d })
    child.stderr.on('data', (d) => { out += d })
    child.on('close', (code) => resolve({ code, out }))
  })
}

const puts = (fx) => (existsSync(fx.log) ? readFileSync(fx.log, 'utf8').trim().split('\n') : []).filter((l) => l.startsWith('put '))

test('manual Cinema publish requires S3 before touching the bucket', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t, { app: 'cinema' })
  const ctx = await startEnv(t, fx)
  const r = await publish(fx, ctx, 'v9.9.9', ['-Publish', '-TestRun'], { R2_SECRET_ACCESS_KEY: undefined })
  assert.equal(r.code, 1, r.out)
  assert.match(r.out, /R2 S3 credentials/)
  assert.deepEqual(ctx.s3.requests, [])
  assert.deepEqual(puts(fx), [])
})

test('manual Cinema reset re-stamps identical files, serves epoch 2 and refuses a subsequent rollback', { timeout: 120_000 }, async (t) => {
  const tag = 'v0.1.0'
  const fx = fixture(t, { app: 'cinema', tag })
  const ctx = await startEnv(t, fx)
  const key = 'cinema/latest.json'
  const setup = `cinema/${tag}/ExoCinema-Setup.exe`
  writeObjectWithMeta(fx.bucket, key, JSON.stringify({ tag: 'v1.6.0' }))
  writeObjectWithMeta(fx.bucket, setup, readFileSync(join(fx.dir, 'ExoCinema-Setup.exe')))
  writeFileSync(join(fx.dir, 'CHANGELOG.md'), '## 0.1.0 beta\n')
  const r = await publish(fx, ctx, tag, ['-TestRun', '-Publish', '-AllowReset'])
  assert.equal(r.code, 0, r.out)
  const stored = JSON.parse(readFileSync(join(fx.bucket, key), 'utf8'))
  const served = await (await fetch(`${ctx.base}/v1/cinema/latest`)).json()
  assert.equal(stored.epoch, 2)
  assert.equal(served.epoch, 2)
  assert.equal(served.tag, tag)
  for (const file of [setup, setup + '.sha256', `cinema/${tag}/whats-new.json`, key]) {
    assert.equal(readObjectMeta(fx.bucket, file)?.customMetadata.epoch, '2', file)
  }
  assert.deepEqual(readObjectMeta(fx.bucket, 'cinema/CHANGELOG.md').customMetadata, { epoch: '2', tag })
  const before = puts(fx)
  writeRelease(fx.dir, 'v0.0.9', 'older', 'ExoCinema-Setup.exe')
  const older = await publish(fx, ctx, 'v0.0.9', ['-TestRun', '-Publish', '-AllowReset'])
  assert.equal(older.code, 1, older.out)
  assert.match(older.out, /would roll back cinema/)
  assert.deepEqual(puts(fx), before)
})

test('a missing Cinema epoch fails even with -SkipManifestChecks and restores a legacy pointer without upgrading it', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t, { app: 'cinema', tag: 'v0.1.0' })
  const key = 'cinema/latest.json'
  const before = JSON.stringify({ tag: 'v1.6.0' })
  writeObjectWithMeta(fx.bucket, key, before)
  const ctx = await startEnv(t, fx, {
    latestOverride: () => Response.json({ app: 'cinema', tag: JSON.parse(readFileSync(join(fx.bucket, key), 'utf8')).tag }),
  })
  const r = await publish(fx, ctx, 'v0.1.0', ['-TestRun', '-Publish', '-AllowReset', '-SkipManifestChecks'])
  assert.equal(r.code, 1, r.out)
  assert.match(r.out, /\[FAIL\] \/v1\/cinema\/latest carries epoch >= 2/)
  assert.equal(readFileSync(join(fx.bucket, key), 'utf8'), before)
  assert.equal(readObjectMeta(fx.bucket, key)?.customMetadata.epoch, undefined)
})

test('a good release: the tag files go up with epoch=2 and check out through the real Worker first, latest.json last', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t)
  const ctx = await startEnv(t, fx)
  const r = await publish(fx, ctx)
  assert.equal(r.code, 0, r.out)
  assert.deepEqual(puts(fx), [
    `put launcher/v9.9.9/${SETUP}`, `put launcher/v9.9.9/${SETUP}.sha256`, 'put launcher/v9.9.9/whats-new.json', 'put launcher/latest.json',
  ])
  for (const key of [`launcher/v9.9.9/${SETUP}`, `launcher/v9.9.9/${SETUP}.sha256`, 'launcher/v9.9.9/whats-new.json', 'launcher/latest.json']) {
    assert.equal(readObjectMeta(fx.bucket, key)?.customMetadata?.epoch, '2', `missing epoch=2 on ${key}`)
  }
  assert.equal(JSON.parse(readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8')).tag, 'v9.9.9')
})

test('objects uploaded without customMetadata.epoch=2 are rejected by the real Worker with 404 before latest.json is touched', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t, { tag: 'v0.1.0', bytes: 'installer 0.1.0' })
  const ctx = await startEnv(t, fx, { dropMetadata: true })
  const r = await publish(fx, ctx, 'v0.1.0')
  assert.equal(r.code, 1, r.out)
  assert.match(r.out, /status 404/)
  assert.match(r.out, /latest\.json was not touched/)
  assert.equal(puts(fx).includes('put launcher/latest.json'), false)
})

test('manual launcher -Publish without R2 S3 credentials fails before uploading anything', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t, { tag: 'v0.1.0', bytes: 'installer 0.1.0' })
  const ctx = await startEnv(t, fx)
  const r = await publish(fx, ctx, 'v0.1.0', ['-Publish', '-TestRun'], {
    R2_ACCESS_KEY_ID: undefined,
    R2_SECRET_ACCESS_KEY: undefined,
    EXO_TEST_R2_S3_ENDPOINT: undefined,
  })
  assert.equal(r.code, 1, r.out)
  assert.match(r.out, /R2 S3 credentials|customMetadata\.epoch=2/i)
  assert.match(r.out, /nothing uploaded/)
  assert.deepEqual(puts(fx), [])
})

test('served bytes that do not match: latest.json is never uploaded and the live release stays offered', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t, { live: { tag: 'v9.9.8', bytes: 'installer 9.9.8' } })
  const before = readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8')
  const ctx = await startEnv(t, fx, { tamper: true })
  const r = await publish(fx, ctx)
  assert.equal(r.code, 1, r.out)
  assert.match(r.out, /latest\.json was not touched/)
  assert.equal(puts(fx).includes('put launcher/latest.json'), false)
  assert.equal(readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8'), before)
})

test('a fill started while latest cannot recreate a pruned tag after a marker HEAD failure', { timeout: 120_000 }, async (t) => {
  const old = 'v0.1.0'
  const next = 'v0.1.1'
  const files = [SETUP, `${SETUP}.sha256`, 'whats-new.json']
  const fx = fixture(t, { tag: old, bytes: 'installer 0.1.0' })
  const prefix = `launcher/${old}/`
  const setupKey = prefix + SETUP
  const repeated = prefix + 'whats-new.json'
  const publishedKey = `_published/launcher/${old}.json`
  const pruneKey = `_pruned/launcher/${old}.json`
  const marking = Promise.withResolvers()
  const resumeMarker = Promise.withResolvers()
  let respawned = false
  const ctx = await startEnv(t, fx, {
    writable: true,
    async beforePut(key) {
      if (key !== pruneKey) return
      marking.resolve()
      await resumeMarker.promise
    },
    afterDelete(key) {
      if (key !== repeated || respawned) return
      respawned = true
      writeObjectWithMeta(fx.bucket, key, '{}', { epoch: '2' }, 'application/json')
    },
  })
  const first = await publish(fx, ctx, old)
  assert.equal(first.code, 0, first.out)
  const archived = readFileSync(join(fx.bucket, 'launcher', 'latest.json'))
  const oldFiles = new Map(files.map((file) => [file, readFileSync(join(fx.bucket, 'launcher', old, file))]))
  writeObjectWithMeta(fx.bucket, publishedKey, archived, { epoch: '2' }, 'application/json')

  rmSync(join(fx.bucket, setupKey))
  writeObjectWithMeta(fx.bucket, prefix + 'files.pack', 'old pack')
  writeObjectWithMeta(fx.bucket, prefix + 'payload-manifest.json', 'old manifest')

  const upstream = []
  const fetch = globalThis.fetch
  const rel = {
    tag_name: old, draft: false, prerelease: false, published_at: '2026-12-02T00:00:00Z',
    assets: Object.values(JSON.parse(archived).files).map(({ name, size, sha256 }) => ({
      name, size, state: 'uploaded', digest: `sha256:${sha256}`,
      browser_download_url: `https://github.com/UhhErix/Exo-Launcher/releases/download/${old}/${name}`,
    })),
  }
  const repo = 'UhhErix/Exo-Launcher'
  const github = new Map([
    [`https://api.github.com/repos/${repo}/releases/tags/${old}`, JSON.stringify(rel)],
    [`https://raw.githubusercontent.com/${repo}/${old}/apps/launcher/VERSION`, old.slice(1)],
    ...[...oldFiles].map(([file, bytes]) => [`https://github.com/${repo}/releases/download/${old}/${file}`, bytes]),
  ])
  const filling = Promise.withResolvers()
  const resumeFill = Promise.withResolvers()
  const { head, put, delete: remove } = ctx.svc.mirror
  let setupWritten = false
  let markerReads = 0
  let deletes = 0
  ctx.svc.mirror.put = async (key, bytes, options) => {
    if (key !== setupKey) return put(key, bytes, options)
    filling.resolve()
    await resumeFill.promise
    const written = await put(key, bytes, options)
    setupWritten = Boolean(written)
    return written
  }
  ctx.svc.mirror.head = async (key) => {
    if (setupWritten && key === pruneKey && ++markerReads === 1) throw new Error('marker HEAD failed')
    return head(key)
  }
  ctx.svc.mirror.delete = async (key) => {
    if (setupWritten && key === setupKey && ++deletes === 1) throw new Error('cleanup DELETE failed')
    await remove(key)
  }
  let pruning
  let fillSettled
  const download = (file) => fetch(`${ctx.base}/v1/launcher/download/${old}/${file}`)
  const assertMissing = async (file) => {
    const response = await download(file)
    assert.equal(response.status, 404)
    assert.equal(response.headers.get('cache-control'), 'no-store')
    await response.text()
  }
  try {
    globalThis.fetch = (input, init) => {
      const url = String(input)
      upstream.push(url)
      const bytes = github.get(url)
      return bytes === undefined ? fetch(input, init) : Promise.resolve(new Response(bytes))
    }
    const current = await download(SETUP)
    assert.equal(current.status, 200)
    assert.deepEqual(Buffer.from(await current.arrayBuffer()), oldFiles.get(SETUP))
    fillSettled = ctx.svc.settle()
    assert.equal(await Promise.race([filling.promise.then(() => true), fillSettled.then(() => false)]), true)
    assert.equal(existsSync(join(fx.bucket, `_fill/${setupKey}`)), true)

    writeRelease(fx.dir, next, 'installer 0.1.1')
    const second = await publish(fx, ctx, next)
    assert.equal(second.code, 0, second.out)
    assert.equal(JSON.parse(readFileSync(join(fx.bucket, 'launcher/latest.json'))).tag, next)
    pruning = publish(fx, ctx, next, ['-Publish', '-TestRun', '-PruneOlder', '-OlderTag', old, '-PruneGraceSeconds', '0'])
    const earlyResult = await Promise.race([marking.promise.then(() => null), pruning])
    assert.equal(earlyResult, null, earlyResult?.out)
    assert.equal(existsSync(join(fx.bucket, pruneKey)), false, 'the marker PUT is in flight')
    upstream.length = 0
    await assertMissing(SETUP)
    assert.deepEqual(upstream, [])
    assert.equal(existsSync(join(fx.bucket, setupKey)), false)

    resumeMarker.resolve()
    const prune = await pruning
    assert.equal(prune.code, 0, prune.out)
    assert.match(prune.out, /Waiting 0 seconds/)
    assert.ok(prune.out.includes(`Deleting exo-releases/${repeated} again`), prune.out)
    assert.deepEqual(readdirSync(join(fx.bucket, prefix)), [])
    resumeFill.resolve()
    await fillSettled
    assert.deepEqual(readdirSync(join(fx.bucket, prefix)), [], 'the late write was removed')
    assert.equal(markerReads, 2)
    assert.equal(deletes, 2)
    for (const file of files) await assertMissing(file)
    assert.deepEqual(upstream, [])
  } finally {
    resumeMarker.resolve()
    resumeFill.resolve()
    await pruning
    await fillSettled
    await ctx.svc.settle()
    globalThis.fetch = fetch
  }

  assert.equal(existsSync(join(fx.bucket, pruneKey)), true)
  for (const key of [publishedKey, `_absent/launcher/${old}.json`, `_fill/${setupKey}`]) {
    assert.equal(existsSync(join(fx.bucket, key)), false, key)
  }
  assert.deepEqual(readdirSync(join(fx.bucket, prefix)), [])
  const log = readFileSync(fx.log, 'utf8').trim().split('\n')
  const markerPut = log.indexOf(`put ${pruneKey}`)
  const archiveDelete = log.indexOf(`delete ${publishedKey}`)
  assert.ok(markerPut >= 0 && archiveDelete > markerPut)
  for (const file of [`${SETUP}.sha256`, 'whats-new.json', 'files.pack', 'payload-manifest.json']) {
    assert.ok(log.indexOf(`delete ${prefix}${file}`) > archiveDelete)
  }
})

test('prune refuses the current latest tag before writing a marker or deleting its files', { timeout: 120_000 }, async (t) => {
  const tag = 'v0.1.0'
  const bytes = 'installer 0.1.0'
  const fx = fixture(t, { tag, bytes, live: { tag, bytes } })
  const ctx = await startEnv(t, fx)
  const run = await publish(fx, ctx, tag, ['-Publish', '-TestRun', '-PruneOlder', '-OlderTag', tag])
  assert.notEqual(run.code, 0)
  assert.ok(run.out.includes(`${tag} is not older than ${tag}; refusing to delete it.`), run.out)
  assert.equal(existsSync(join(fx.bucket, `_pruned/launcher/${tag}.json`)), false)
  assert.deepEqual(ctx.s3.requests, [])
  const latest = await globalThis.fetch(`${ctx.base}/v1/launcher/latest`)
  assert.equal((await latest.json()).tag, tag)
  const setup = await globalThis.fetch(`${ctx.base}/v1/launcher/download/${tag}/${SETUP}`)
  assert.equal(setup.status, 200)
  assert.equal(await setup.text(), bytes)
})

test('a newest-version answer that never names the tag: the latest.json from before is put back', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t, { live: { tag: 'v9.9.8', bytes: 'installer 9.9.8' } })
  const before = readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8')
  const ctx = await startEnv(t, fx, { frozen: before })
  const r = await publish(fx, ctx)
  assert.equal(r.code, 1, r.out)
  assert.deepEqual(puts(fx).filter((l) => l === 'put launcher/latest.json').length, 2)
  assert.equal(readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8'), before)
})

test('a /v1/launcher/latest response missing epoch or serving epoch 1 fails publish and restores prior latest.json even with -SkipManifestChecks', { timeout: 120_000 }, async (t) => {
  for (const badEpoch of [undefined, 1]) {
    const fx = fixture(t, { tag: 'v0.1.1', bytes: 'installer 0.1.1', live: { tag: 'v0.1.0', bytes: 'installer 0.1.0' } })
    const before = readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8')
    let uploadedLatest = false
    const ctx = await startEnv(t, fx, {
      latestOverride: () => {
        const file = join(fx.bucket, 'launcher', 'latest.json')
        const m = JSON.parse(readFileSync(file, 'utf8'))
        if (m.tag === 'v0.1.1') uploadedLatest = true
        const body = {
          app: 'launcher',
          tag: m.tag,
          version: m.version,
          ...(m.tag === 'v0.1.1' ? (badEpoch !== undefined ? { epoch: badEpoch } : {}) : { epoch: m.epoch }),
          checks: m.files,
        }
        return new Response(JSON.stringify(body), { status: 200, headers: { 'content-type': 'application/json' } })
      },
    })
    const r = await publish(fx, ctx, 'v0.1.1', ['-Publish', '-TestRun', '-SkipManifestChecks'])
    assert.equal(uploadedLatest, true)
    assert.equal(r.code, 1, r.out)
    assert.match(r.out, /\[FAIL\] \/v1\/launcher\/latest carries epoch >= 2/)
    assert.equal(readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8'), before)
    assert.equal(readObjectMeta(fx.bucket, 'launcher/latest.json')?.customMetadata?.epoch, '2')
  }
})

test('Step 1 reads /v1/launcher/latest once so a transient error after the first GET cannot misclassify epoch 2 as legacy', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t, { tag: 'v0.1.0', bytes: 'installer 0.1.0', live: { tag: 'v0.1.1', bytes: 'installer 0.1.1', epoch: 2 } })
  const before = readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8')
  let latestCalls = 0
  const ctx = await startEnv(t, fx, {
    latestOverride: () => {
      latestCalls++
      if (latestCalls > 1) return new Response('transient 503', { status: 503 })
      const m = JSON.parse(before)
      return new Response(JSON.stringify({ app: 'launcher', tag: m.tag, version: m.version, epoch: 2, checks: m.files }), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      })
    },
  })
  const r = await publish(fx, ctx, 'v0.1.0', ['-Publish', '-TestRun', '-AllowReset'])
  assert.equal(r.code, 1, r.out)
  assert.equal(latestCalls, 1, 'Step 1 must only GET /v1/launcher/latest once')
  assert.deepEqual(puts(fx), [])
  assert.equal(readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8'), before)
})

test('a newer tag that reached the bucket during the run (the address still a minute old) is never pointed back', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t, { live: { tag: 'v9.9.8', bytes: 'installer 9.9.8' } })
  const served = readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8')
  const newer = JSON.stringify({ ...JSON.parse(served), tag: 'v9.9.10', version: '9.9.10' })
  writeObjectWithMeta(fx.bucket, 'launcher/latest.json', newer, { epoch: '2' }, 'application/json')
  const ctx = await startEnv(t, fx, { frozen: served })
  const r = await publish(fx, ctx)
  assert.equal(r.code, 1, r.out)
  assert.match(r.out, /already names v9\.9\.10, newer than v9\.9\.9/)
  assert.equal(puts(fx).includes('put launcher/latest.json'), false)
  assert.equal(readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8'), newer)
})

test('a tag that already holds another build is refused before anything uploads', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t, { bytes: 'a second build of 9.9.9' })
  seedBucketRelease(fx.bucket, 'v9.9.9', 'the first build of 9.9.9', { writeLatest: false })
  const ctx = await startEnv(t, fx)
  for (const whatIf of [['-TestRun'], ['-Publish', '-TestRun']]) {
    const r = await publish(fx, ctx, 'v9.9.9', whatIf)
    assert.equal(r.code, 1, r.out)
    assert.match(r.out, /already holds other files; nothing uploaded/)
  }
  assert.deepEqual(puts(fx), [])
  assert.equal(readFileSync(join(fx.bucket, 'launcher', 'v9.9.9', SETUP), 'utf8'), 'the first build of 9.9.9')
})

test('the same binary build again with epoch=2 streams raw bytes through the R2 S3 API without corruption and uploads none of the tag files again, while un-epoched identical files are re-stamped', { timeout: 120_000 }, async (t) => {
  const binaryInstaller = Buffer.from([0x4d, 0x5a, 0x00, 0x01, 0x0a, 0x0d, 0x7f, 0x80, 0xfe, 0xff, 0x50, 0x45])
  const fx = fixture(t, { bytes: binaryInstaller })
  seedBucketRelease(fx.bucket, 'v9.9.9', binaryInstaller, { epoch: 2, writeLatest: false })
  const ctx = await startEnv(t, fx)
  const r = await publish(fx, ctx)
  assert.equal(r.code, 0, r.out)
  assert.deepEqual(puts(fx), ['put launcher/latest.json'])

  const fx2 = fixture(t, { tag: 'v0.1.0', bytes: 'installer 0.1.0' })
  seedBucketRelease(fx2.bucket, 'v0.1.0', 'installer 0.1.0', { epoch: null, writeLatest: false })
  const ctx2 = await startEnv(t, fx2)
  const r2 = await publish(fx2, ctx2, 'v0.1.0')
  assert.equal(r2.code, 0, r2.out)
  assert.deepEqual(puts(fx2), [
    `put launcher/v0.1.0/${SETUP}`,
    `put launcher/v0.1.0/${SETUP}.sha256`,
    'put launcher/v0.1.0/whats-new.json',
    'put launcher/latest.json',
  ])
  assert.equal(readObjectMeta(fx2.bucket, `launcher/v0.1.0/${SETUP}`)?.customMetadata?.epoch, '2')
})

test('the dry run is the default: without -Publish nothing is uploaded', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t)
  const ctx = await startEnv(t, fx)
  const r = await publish(fx, ctx, 'v9.9.9', ['-TestRun'])
  assert.equal(r.code, 0, r.out)
  assert.match(r.out, /WHATIF PASS/)
  assert.deepEqual(puts(fx), [])
})

test('a stand-in left in the environment fails a real run instead of passing it', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t)
  const ctx = await startEnv(t, fx)
  for (const extra of [['-Publish'], []]) {
    const r = await publish(fx, ctx, 'v9.9.9', extra)
    assert.equal(r.code, 1, r.out)
    assert.match(r.out, /EXO_TEST_CF, EXO_TEST_WRANGLER, EXO_TEST_UPDATES_BASE or EXO_TEST_R2_S3_ENDPOINT is set/)
  }
  const s3Only = await publish(fx, ctx, 'v9.9.9', [], { EXO_TEST_CF: undefined, EXO_TEST_UPDATES_BASE: undefined })
  assert.equal(s3Only.code, 1, s3Only.out)
  assert.match(s3Only.out, /EXO_TEST_R2_S3_ENDPOINT is set/)
  assert.equal(existsSync(fx.log), false, 'nothing was asked of R2')
})

test('an R2 answer that is not the missing-key message stops the run; it is never taken for "not there"', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t)
  const ctx = await startEnv(t, fx, { failGet: true })
  const r = await publish(fx, ctx, 'v9.9.9', ['-Publish', '-TestRun'])
  assert.equal(r.code, 1, r.out)
  assert.match(r.out, /could not read exo-releases\/launcher\/v9\.9\.9/)
  assert.deepEqual(puts(fx), [])
})

test('putting the old latest.json back is tried again before it says to do it by hand', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t, { live: { tag: 'v9.9.8', bytes: 'installer 9.9.8' } })
  const before = readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8')
  const ctx = await startEnv(t, fx, { frozen: before, failPut: 'launcher/latest.json:2-4' })
  const r = await publish(fx, ctx)
  assert.equal(r.code, 1, r.out)
  assert.match(r.out, /try 1 of 3/)
  assert.doesNotMatch(r.out, /by hand/)
  assert.equal(readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8'), before)
})

test('first release v0.1.0 with delta files, CHANGELOG.md, and -Payload stamps epoch=2 (and tag on CHANGELOG) and checks out through the real Worker', { timeout: 180_000 }, async (t) => {
  const fx = fixture(t, { tag: 'v0.1.0', bytes: 'installer 0.1.0' })
  const filesJson = JSON.stringify({ schema: 1, version: '0.1.0', installer: 'b'.repeat(64), files: [] })
  const filesPack = 'delta-pack-010'
  const changelog = '# Changelog\n\n## 0.1.0 beta — December 9, 2026\n\n- Public beta.\n'
  writeFileSync(join(fx.dir, 'files.json'), filesJson)
  writeFileSync(join(fx.dir, 'files.pack'), filesPack)
  writeFileSync(join(fx.dir, 'files.pack.sha256'), `${sha(filesPack)} *files.pack\n`)
  writeFileSync(join(fx.dir, 'CHANGELOG.md'), changelog)
  const payloadDir = join(fx.root, 'payload')
  mkdirSync(join(payloadDir, 'sub'), { recursive: true })
  writeFileSync(join(payloadDir, 'ExoLauncher.exe'), 'launcher-bin')
  writeFileSync(join(payloadDir, 'sub', 'data.txt'), 'launcher-data')
  const payloadList = JSON.stringify({
    schema: 1,
    version: '0.1.0',
    files: [
      { path: 'ExoLauncher.exe', size: Buffer.byteLength('launcher-bin'), sha256: sha('launcher-bin') },
      { path: 'sub/data.txt', size: Buffer.byteLength('launcher-data'), sha256: sha('launcher-data') },
    ],
  })
  writeFileSync(join(payloadDir, 'payload-manifest.json'), payloadList)
  writeFileSync(join(fx.dir, 'payload-manifest.json'), payloadList)

  const ctx = await startEnv(t, fx)
  const r = await publish(fx, ctx, 'v0.1.0', ['-Publish', '-TestRun', '-Payload', payloadDir])
  assert.equal(r.code, 0, r.out)
  assert.match(r.out, /File-level update: published/)

  const expectedKeys = [
    `launcher/v0.1.0/${SETUP}`,
    `launcher/v0.1.0/${SETUP}.sha256`,
    'launcher/v0.1.0/whats-new.json',
    'launcher/v0.1.0/files.json',
    'launcher/v0.1.0/files.pack',
    'launcher/v0.1.0/files.pack.sha256',
    `launcher/files/${sha('launcher-bin')}.gz`,
    `launcher/files/${sha('launcher-data')}.gz`,
    'launcher/v0.1.0/payload-manifest.json',
    'launcher/latest.json',
    'launcher/CHANGELOG.md',
  ]
  for (const key of expectedKeys) {
    assert.equal(readObjectMeta(fx.bucket, key)?.customMetadata?.epoch, '2', `missing epoch=2 on ${key}`)
  }
  assert.equal(readObjectMeta(fx.bucket, 'launcher/CHANGELOG.md')?.customMetadata?.tag, 'v0.1.0')
  assert.equal(gunzipSync(readFileSync(join(fx.bucket, 'launcher', 'files', `${sha('launcher-bin')}.gz`))).toString(), 'launcher-bin')

  const latestRes = await realFetch(`${ctx.base}/v1/launcher/latest`)
  assert.equal(latestRes.status, 200)
  const latestBody = await latestRes.json()
  assert.equal(latestBody.tag, 'v0.1.0')
  assert.equal(latestBody.epoch, 2)
  assert.equal(latestBody.checks.filesJson.sha256, sha(filesJson))
  assert.equal(latestBody.checks.filesPack.sha256, sha(filesPack))

  const changelogRes = await realFetch(`${ctx.base}/v1/launcher/changelog`)
  assert.equal(changelogRes.status, 200)
  assert.equal(await changelogRes.text(), changelog)

  const payloadRes = await realFetch(`${ctx.base}/v1/launcher/payload/v0.1.0`)
  assert.equal(payloadRes.status, 200)
  assert.equal(await payloadRes.text(), payloadList)
})

test('a string epoch in the bucket latest is treated as legacy, not coerced to numeric epoch 2', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t, { tag: 'v0.1.0', bytes: 'installer 0.1.0' })
  seedBucketRelease(fx.bucket, 'v4.1.0', 'installer 4.1.0', { epoch: '2' })
  const ctx = await startEnv(t, fx)
  const r = await publish(fx, ctx, 'v0.1.0')
  assert.equal(r.code, 0, r.out)
  const manifest = JSON.parse(readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8'))
  assert.equal(manifest.tag, 'v0.1.0')
  assert.equal(manifest.epoch, 2)
})

test('v0.1.0 can replace a leftover pre-epoch-2 v4.1.0 latest.json with -AllowReset, but never rolls back an epoch-2 release', { timeout: 120_000 }, async (t) => {
  const fx = fixture(t, { tag: 'v0.1.0', bytes: 'installer 0.1.0' })
  seedBucketRelease(fx.bucket, 'v4.1.0', 'installer 4.1.0', { epoch: null })
  const legacyBody = readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8')
  const ctx = await startEnv(t, fx, {
    latestOverride: () => {
      const m = JSON.parse(readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8'))
      return new Response(JSON.stringify({ app: 'launcher', tag: m.tag, version: m.version, ...(m.epoch !== undefined ? { epoch: m.epoch } : {}), checks: m.files }), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      })
    },
  })
  const blocked = await publish(fx, ctx, 'v0.1.0')
  assert.equal(blocked.code, 1, 'without -AllowReset, live legacy tag is flagged')
  const ok = await publish(fx, ctx, 'v0.1.0', ['-Publish', '-TestRun', '-AllowReset'])
  assert.equal(ok.code, 0, ok.out)
  const manifest = JSON.parse(readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8'))
  assert.equal(manifest.tag, 'v0.1.0')
  assert.equal(manifest.epoch, 2)
  assert.notEqual(JSON.stringify(manifest), legacyBody)

  seedBucketRelease(fx.bucket, 'v0.1.1', 'installer 0.1.1', { epoch: 2 })
  const rollback = await publish(fx, ctx, 'v0.1.0', ['-Publish', '-TestRun', '-AllowReset'])
  assert.equal(rollback.code, 1, rollback.out)
  assert.equal(JSON.parse(readFileSync(join(fx.bucket, 'launcher', 'latest.json'), 'utf8')).tag, 'v0.1.1')
})
