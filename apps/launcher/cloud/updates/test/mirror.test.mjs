/**
 * The update address's tests: the real worker.js with R2 (the mirror) stood in for. Every request out fails, so these are
 * also the answers when GitHub is down: Exo Launcher's newest release then comes from the mirror alone (github.test.mjs
 * covers the GitHub side).
 *
 * How it could fail: it hands out a tag or a file that isn't in the mirror, serves a file that isn't one of an app's
 * three, answers a manifest whose checks are malformed, loses a download's byte range, keeps a stale newest-version
 * answer longer than a minute, or serves a change list that isn't the mirror's own CHANGELOG.md.
 *   node --test test
 */
import assert from 'node:assert/strict'
import { afterEach, beforeEach, test } from 'node:test'
const worker = (await import('../src/worker.js')).default
const ORIGIN = 'https://exo-updates.test'
const SHA = 'a'.repeat(64)
const manifest = (app, tag, file, { epoch = 2 } = {}) => ({
  schema: 2,
  ...(epoch != null ? { epoch } : {}),
  app,
  tag,
  version: tag.slice(1),
  files: {
    setup: { name: file, size: 10, sha256: SHA },
    sha256: { name: file + '.sha256', size: 80, sha256: 'b'.repeat(64) },
    whatsNew: { name: 'whats-new.json', size: 20, sha256: 'c'.repeat(64) },
  },
})
/** R2 as the worker sees it, with the byte-range shape R2 gives back. */
function standInMirror(objects = {}, metas = {}) {
  const body = (key, range) => {
    const bytes = new TextEncoder().encode(objects[key])
    let part = bytes
    let r
    if (range) {
      const m = /bytes=(\d+)-(\d*)/.exec(range.get('range'))
      const offset = +m[1]
      const end = m[2] ? +m[2] : bytes.length - 1
      r = { offset, length: end - offset + 1 }
      part = bytes.slice(offset, end + 1)
    }
    return {
      size: bytes.length, httpEtag: '"e"', range: r, customMetadata: metas[key] ?? {}, body: new Blob([part]).stream(),
      writeHttpMetadata: (h) => h.set('content-type', key.endsWith('.json') ? 'application/json' : 'application/octet-stream'),
      json: async () => JSON.parse(objects[key]),
    }
  }
  return {
    // R2 answers a failed onlyIf precondition with the metadata alone, no body.
    get: async (key, options) => {
      if (!(key in objects)) return null
      if (options?.onlyIf?.get('if-none-match') === '"e"') { const { body: _body, ...meta } = body(key); return meta }
      return body(key, options?.range)
    },
    head: async (key) => (key in objects ? { ...body(key), body: undefined } : null),
  }
}
const ask = (path, env = {}, init = {}) => worker.fetch(new Request(ORIGIN + path, init), { ...env }, { waitUntil() {} })
const realFetch = globalThis.fetch
let fetched
beforeEach(() => {
  delete globalThis.caches
  fetched = []
  // Any call out to the network is a failure: the Worker must answer from the mirror alone.
  globalThis.fetch = async (url) => { fetched.push(String(url)); throw new Error('network is not allowed in these tests') }
})
afterEach(() => { globalThis.fetch = realFetch })
test('with GitHub down, latest answers from the mirror\'s manifest, with each file\'s size and SHA-256', async () => {
  const env = { MIRROR: standInMirror({ 'launcher/latest.json': JSON.stringify(manifest('launcher', 'v3.24.1', 'ExoLauncher-Setup.exe')) }) }
  const response = await ask('/v1/launcher/latest', env)
  assert.equal(response.status, 200)
  const body = await response.json()
  assert.equal(body.tag, 'v3.24.1')
  assert.equal(body.version, '3.24.1')
  assert.equal(body.source, 'mirror')
  assert.equal(body.files.setup, `${ORIGIN}/v1/launcher/download/v3.24.1/ExoLauncher-Setup.exe`)
  assert.equal(body.files.sha256, `${ORIGIN}/v1/launcher/download/v3.24.1/ExoLauncher-Setup.exe.sha256`)
  assert.equal(body.files.whatsNew, `${ORIGIN}/v1/launcher/download/v3.24.1/whats-new.json`)
  assert.equal(body.checks.setup.sha256, SHA)
  assert.equal(body.checks.setup.size, 10)
  assert.equal(response.headers.get('cache-control'), 'public, max-age=60')
  // At most GitHub's API was tried (this stand-in R2 takes no writes, so no request holds the lease to ask), nothing else.
  assert.ok(fetched.every((url) => new URL(url).hostname === 'api.github.com'), fetched.join(', '))
})
test('an answer the old Worker cached under the plain latest URL is never served after a deploy', async () => {
  // The edge cache is shared by every Worker version: an entry under the plain URL is what an older Worker wrote.
  const stored = new Map()
  const old = new Response(JSON.stringify({ app: 'launcher', tag: 'v3.23.0', source: 'github' }), { headers: { 'content-type': 'application/json' } })
  stored.set(`${ORIGIN}/v1/launcher/latest`, old)
  const puts = []
  globalThis.caches = { default: {
    match: async (req) => stored.get(req.url)?.clone(),
    put: async (req, res) => { puts.push(req.url); stored.set(req.url, res) },
  } }
  const env = { MIRROR: standInMirror({ 'launcher/latest.json': JSON.stringify(manifest('launcher', 'v3.24.1', 'ExoLauncher-Setup.exe')) }) }
  const body = await (await ask('/v1/launcher/latest', env)).json()
  assert.equal(body.tag, 'v3.24.1')
  assert.equal(body.source, 'mirror')
  assert.equal(body.checks.setup.sha256, SHA)
  assert.ok(puts.every((url) => url.startsWith(`${ORIGIN}/v1/launcher/latest?`)), `stored under ${puts}`)
  assert.equal(puts.length, 1)
})
test('a Cinema tag-only manifest from before schema 2 is retired even if re-stamped', async () => {
  for (const m of [{ tag: 'v1.4.0' }, { tag: 'v1.4.0', epoch: 2 }]) {
    const env = { MIRROR: standInMirror({ 'cinema/latest.json': JSON.stringify(m) }, { 'cinema/latest.json': { epoch: '2' } }, { 'cinema/latest.json': { epoch: '2' } }) }
    const res = await ask('/v1/cinema/latest', env)
    assert.equal(res.status, 503)
    assert.equal(res.headers.get('cache-control'), 'no-store')
  }
  assert.deepEqual(fetched, [])
})
test('a manifest that names a bad tag, a wrong file or a malformed hash is refused, never served', async () => {
  const bad = [
    { ...manifest('launcher', 'v3.24.1', 'ExoLauncher-Setup.exe'), tag: 'main' },
    { ...manifest('launcher', 'v3.24.1', 'evil.exe') },
    { ...manifest('launcher', 'v3.24.1', 'ExoLauncher-Setup.exe'), files: { ...manifest('launcher', 'v3.24.1', 'ExoLauncher-Setup.exe').files, setup: { name: 'ExoLauncher-Setup.exe', size: 10, sha256: 'XYZ' } } },
    { schema: 2, tag: 'v3.24.1' },
  ]
  for (const m of bad) {
    const env = { MIRROR: standInMirror({ 'launcher/latest.json': JSON.stringify(m) }) }
    assert.equal((await ask('/v1/launcher/latest', env)).status, 503)
  }
})
test('no manifest in the mirror: latest is 503, never a guess', async () => {
  assert.equal((await ask('/v1/launcher/latest', { MIRROR: standInMirror({}) })).status, 503)
  assert.equal((await ask('/v1/launcher/latest', {})).status, 503)
})
test('only an app\'s own three files, under its own name, ever pass', async () => {
  const env = { MIRROR: standInMirror({ 'launcher/v3.24.1/ExoLauncher-Setup.exe': '0123456789' }) }
  for (const path of [
    '/v1/launcher/download/v3.24.1/ExoCinema-Setup.exe',
    '/v1/launcher/download/v3.24.1/evil.exe',
    '/v1/launcher/download/v3.24.1/..%2F..%2Fx',
    '/v1/launcher/download/main/ExoLauncher-Setup.exe',
    '/v1/other/latest',
    '/v1/launcher/download/v3.24.1/ExoLauncher-Setup.exe/x',
    '/',
  ]) assert.equal((await ask(path, env)).status, 404, path)
  assert.equal((await ask('/v1/launcher/latest', env, { method: 'POST' })).status, 405)
})
test('a release file comes from the mirror, whole or from a byte range, and is immutable for an hour', async () => {
  const env = { MIRROR: standInMirror({ 'cinema/v1.1.0/ExoCinema-Setup.exe': '0123456789' }, { 'cinema/v1.1.0/ExoCinema-Setup.exe': { epoch: '2' } }) }
  const whole = await ask('/v1/cinema/download/v1.1.0/ExoCinema-Setup.exe', env)
  assert.equal(whole.status, 200)
  assert.equal(whole.headers.get('cache-control'), 'public, max-age=86400')
  assert.equal(whole.headers.get('content-length'), '10')
  assert.equal(await whole.text(), '0123456789')
  const rest = await ask('/v1/cinema/download/v1.1.0/ExoCinema-Setup.exe', env, { headers: { range: 'bytes=4-' } })
  assert.equal(rest.status, 206)
  assert.equal(rest.headers.get('content-range'), 'bytes 4-9/10')
  assert.equal(await rest.text(), '456789')
  assert.deepEqual(fetched, [])
  assert.equal((await ask('/v1/cinema/download/v1.0.9/ExoCinema-Setup.exe', env)).status, 404)
  assert.ok(fetched.every((url) => new URL(url).hostname === 'api.github.com'), fetched.join(', '))
})
test('cache metadata stored on the mirror object never stretches a download past its hour', async () => {
  const env = { MIRROR: standInMirror({ 'cinema/v1.4.6/ExoCinema-Setup.exe': '0123456789' }, { 'cinema/v1.4.6/ExoCinema-Setup.exe': { epoch: '2' } }) }
  const r = await ask('/v1/cinema/download/v1.4.6/ExoCinema-Setup.exe', env)
  assert.equal(r.headers.get('cache-control'), 'public, max-age=86400')
})
test('HEAD gets the GET answer\'s status and headers, and no body', async () => {
  const env = { MIRROR: standInMirror({ 'launcher/latest.json': JSON.stringify(manifest('launcher', 'v3.24.1', 'ExoLauncher-Setup.exe')) }) }
  const get = await ask('/v1/launcher/latest', env)
  const head = await worker.fetch(new Request(ORIGIN + '/v1/launcher/latest', { method: 'HEAD' }), env, { waitUntil() {} })
  assert.equal(head.status, get.status)
  assert.equal(head.headers.get('content-type'), get.headers.get('content-type'))
  assert.equal(await head.text(), '')
})
test('latest has an ETag, and a poll that holds it gets a 304 with no body', async () => {
  const env = { MIRROR: standInMirror({ 'launcher/latest.json': JSON.stringify(manifest('launcher', 'v0.1.0', 'ExoLauncher-Setup.exe')) }) }
  const etag = (await ask('/v1/launcher/latest', env)).headers.get('etag')
  assert.match(etag, /^"launcher-e2-v0\.1\.0-[0-9a-f]{32}"$/, etag)
  const polled = await ask('/v1/launcher/latest', env, { headers: { 'if-none-match': etag } })
  assert.equal(polled.status, 304)
  assert.equal(await polled.text(), '')
  const weak = await ask('/v1/launcher/latest', env, { headers: { 'if-none-match': `W/${etag}` } })
  assert.equal(weak.status, 304)
  assert.equal(await weak.text(), '')
  const listed = await ask('/v1/launcher/latest', env, { headers: { 'if-none-match': `"other", W/${etag}` } })
  assert.equal(listed.status, 304)
  const miss = await ask('/v1/launcher/latest', env, { headers: { 'if-none-match': 'W/"launcher-v3.24.0"' } })
  assert.equal(miss.status, 200)
})
test('a same-tag delta backfill changes the ETag: the client that polled before it gets the new files, then a 304', async () => {
  const base = manifest('launcher', 'v0.1.0', 'ExoLauncher-Setup.exe')
  const backfilled = {
    ...base,
    files: {
      ...base.files,
      filesJson: { name: 'files.json', size: 24, sha256: 'd'.repeat(64) },
      filesPack: { name: 'files.pack', size: 40, sha256: 'e'.repeat(64) },
    },
  }
  const objects = { 'launcher/latest.json': JSON.stringify(base) }
  const env = { MIRROR: standInMirror(objects) }
  const polled = await ask('/v1/launcher/latest', env)
  const held = polled.headers.get('etag')
  const before = await polled.json()
  assert.equal(before.files.filesJson, undefined, 'the release was offered before its delta files arrived')

  objects['launcher/latest.json'] = JSON.stringify(backfilled)
  const refreshed = await ask('/v1/launcher/latest', env, { headers: { 'if-none-match': held } })
  assert.equal(refreshed.status, 200, 'the client that polled before the backfill is not told its older copy is current')
  const body = await refreshed.json()
  assert.equal(body.files.filesJson, `${ORIGIN}/v1/launcher/download/v0.1.0/files.json`)
  assert.equal(body.files.filesPack, `${ORIGIN}/v1/launcher/download/v0.1.0/files.pack`)
  assert.deepEqual(body.checks.filesJson, backfilled.files.filesJson)
  const moved = refreshed.headers.get('etag')
  assert.notEqual(moved, held, 'the ETag moved with the served body')

  const again = await ask('/v1/launcher/latest', env, { headers: { 'if-none-match': moved } })
  assert.equal(again.status, 304, 'the unchanged body after the backfill is still a 304')
  assert.equal(await again.text(), '')
})
test('a copy the client already holds is a 304, and a range still gets its bytes', async () => {
  const env = { MIRROR: standInMirror({ 'cinema/v1.1.0/ExoCinema-Setup.exe': '0123456789' }, { 'cinema/v1.1.0/ExoCinema-Setup.exe': { epoch: '2' } }) }
  const held = await ask('/v1/cinema/download/v1.1.0/ExoCinema-Setup.exe', env, { headers: { 'if-none-match': '"e"' } })
  assert.equal(held.status, 304)
  const ranged = await ask('/v1/cinema/download/v1.1.0/ExoCinema-Setup.exe', env, { headers: { range: 'bytes=0-2' } })
  assert.equal(ranged.status, 206)
  assert.equal(await ranged.text(), '012')
})

test("an app's changelog comes from the mirror as markdown, kept at the edge a minute, and never asks GitHub", async () => {
  const env = { MIRROR: standInMirror({ 'launcher/CHANGELOG.md': '## 0.1.0 beta\n- Notes.\n' }, { 'launcher/CHANGELOG.md': { tag: 'v0.1.0', epoch: '2' } }) }
  const response = await ask('/v1/launcher/changelog', env)
  assert.equal(response.status, 200)
  assert.equal(response.headers.get('content-type'), 'text/markdown; charset=utf-8')
  assert.equal(response.headers.get('cache-control'), 'public, max-age=60')
  assert.equal(response.headers.get('cdn-cache-control'), 'max-age=60')
  assert.equal(await response.text(), '## 0.1.0 beta\n- Notes.\n')
  assert.deepEqual(fetched, [])
})
test("a changelog is answered for each of the apps, and only from that app's own key", async () => {
  const env = {
    MIRROR: standInMirror(
      { 'cinema/CHANGELOG.md': '## 1.4.7\n', 'launcher/CHANGELOG.md': '## 0.1.0 beta\n', 'browser/CHANGELOG.md': '## 1.4.5\n' },
      { 'cinema/CHANGELOG.md': { epoch: '2' }, 'launcher/CHANGELOG.md': { tag: 'v0.1.0', epoch: '2' } },
    ),
  }
  assert.equal(await (await ask('/v1/cinema/changelog', env)).text(), '## 1.4.7\n')
  assert.equal(await (await ask('/v1/launcher/changelog', env)).text(), '## 0.1.0 beta\n')
  assert.equal((await ask('/v1/browser/changelog', env)).status, 404, 'Exo Browser is gone')
})
test('a changelog is 404 until uploaded, for an unknown app, a path past it, or a POST', async () => {
  const env = { MIRROR: standInMirror({ 'launcher/latest.json': JSON.stringify(manifest('launcher', 'v3.24.1', 'ExoLauncher-Setup.exe')) }) }
  for (const path of ['/v1/cinema/changelog', '/v1/other/changelog', '/v1/launcher/changelog/x', '/v1/launcher/CHANGELOG.md', '/v1/launcher/changelog.md'])
    assert.equal((await ask(path, env)).status, 404, path)
  assert.equal((await ask('/v1/launcher/changelog', env, { method: 'POST' })).status, 405)
  assert.equal((await ask('/v1/launcher/changelog', {})).status, 503, 'no mirror bound')
})
test("a changelog HEAD gets the GET's headers and no body, and a held copy is a 304", async () => {
  const env = { MIRROR: standInMirror({ 'cinema/CHANGELOG.md': '## 1.4.5\n' }, { 'cinema/CHANGELOG.md': { epoch: '2' } }) }
  const get = await ask('/v1/cinema/changelog', env)
  const head = await worker.fetch(new Request(ORIGIN + '/v1/cinema/changelog', { method: 'HEAD' }), env, { waitUntil() {} })
  assert.equal(head.status, 200)
  assert.equal(head.headers.get('content-type'), get.headers.get('content-type'))
  assert.equal(head.headers.get('cache-control'), 'public, max-age=60')
  assert.equal(await head.text(), '')
  const held = await ask('/v1/cinema/changelog', env, { headers: { 'if-none-match': '"e"' } })
  assert.equal(held.status, 304)
})
test("the stored content type never overrides the changelog's markdown type", async () => {
  // This stand-in stores an object with no type as octet-stream, as an upload without --content-type would be.
  const env = { MIRROR: standInMirror({ 'cinema/CHANGELOG.md': '## 1.4.7\n' }, { 'cinema/CHANGELOG.md': { epoch: '2' } }) }
  assert.equal((await ask('/v1/cinema/changelog', env)).headers.get('content-type'), 'text/markdown; charset=utf-8')
})


// No update signing (no keys, owner's rule): a release is the three files. A stray .sig in a manifest or the bucket is never served.
test('a release answers with its three files only, and the edge key names schema 5', async (t) => {
  const stored = new Map()
  const puts = []
  globalThis.caches = { default: {
    match: async (req) => stored.get(req.url)?.clone(),
    put: async (req, res) => { puts.push(req.url); stored.set(req.url, res) },
  } }
  t.after(() => { delete globalThis.caches })
  const m = manifest('cinema', 'v1.4.7', 'ExoCinema-Setup.exe')
  m.files.sig = { name: 'ExoCinema-Setup.exe.sig', size: 10, sha256: 'd'.repeat(64) }
  const env = { MIRROR: standInMirror({ 'cinema/latest.json': JSON.stringify(m) }, { 'cinema/latest.json': { epoch: '2' } }) }
  const body = await (await ask('/v1/cinema/latest', env)).json()
  assert.deepEqual(Object.keys(body.files), ['setup', 'sha256', 'whatsNew'])
  assert.deepEqual(Object.keys(body.checks), ['setup', 'sha256', 'whatsNew'])
  assert.deepEqual(puts, [`${ORIGIN}/v1/cinema/latest?schema=6`])
})
test('a .sig in the bucket is not served: 404, and nothing is asked of it', async () => {
  const mirror = standInMirror({ 'cinema/v1.4.7/ExoCinema-Setup.exe.sig': '{}' })
  const asked = []
  const env = { MIRROR: { get: async (key, options) => { asked.push(key); return mirror.get(key, options) }, head: mirror.head } }
  for (const path of ['/v1/cinema/download/v1.4.7/ExoCinema-Setup.exe.sig', '/v1/launcher/download/v1.4.7/ExoLauncher-Setup.exe.sig'])
    assert.equal((await ask(path, env)).status, 404, path)
  assert.deepEqual(asked, [])
  assert.deepEqual(fetched, [])
})
test('single launcher feed serves 0.1.0 manifests with epoch 2 and launcher-beta route is gone', async () => {
  const env = {
    MIRROR: standInMirror({
      'launcher/latest.json': JSON.stringify(manifest('launcher', 'v0.1.0', 'ExoLauncher-Setup.exe')),
    }),
  }
  const latest = await (await ask('/v1/launcher/latest', env)).json()
  assert.equal(latest.app, 'launcher')
  assert.equal(latest.tag, 'v0.1.0')
  assert.equal(latest.epoch, 2)
  assert.equal(latest.files.setup, `${ORIGIN}/v1/launcher/download/v0.1.0/ExoLauncher-Setup.exe`)
  assert.equal((await ask('/v1/launcher-beta/latest', env)).status, 404)
})
test('leftover old-line v4.1.0 records in R2 are refused across /latest, /download, /payload, /file and /changelog without calling GitHub', async () => {
  const legacyManifest = manifest('launcher', 'v4.1.0', 'ExoLauncher-Setup.exe', { epoch: null })
  const env = {
    MIRROR: standInMirror(
      {
        'launcher/latest.json': JSON.stringify(legacyManifest),
        'launcher/v4.1.0/ExoLauncher-Setup.exe': 'legacy-installer',
        'launcher/v4.1.0/ExoLauncher-Setup.exe.sha256': `${SHA}  ExoLauncher-Setup.exe`,
        'launcher/v4.1.0/payload-manifest.json': '{"schema":1,"version":"4.1.0","files":[]}',
        [`launcher/files/${SHA}.gz`]: 'legacy-blob',
        'launcher/CHANGELOG.md': '## 4.1.0 — November 29, 2026\n- Legacy.\n',
      },
      {
        'launcher/CHANGELOG.md': { tag: 'v4.1.0' },
      },
    ),
  }
  const latest = await ask('/v1/launcher/latest', env)
  assert.equal(latest.status, 503)
  assert.equal(latest.headers.get('cache-control'), 'no-store')

  fetched.length = 0
  for (const path of [
    '/v1/launcher/download/v4.1.0/ExoLauncher-Setup.exe',
    '/v1/launcher/download/v4.1.0/ExoLauncher-Setup.exe.sha256',
    '/v1/launcher/payload/v4.1.0',
    `/v1/launcher/file/${SHA}`,
    '/v1/launcher/changelog',
  ]) {
    const res = await ask(path, env)
    assert.equal(res.status, 404, path)
    assert.equal(res.headers.get('cache-control'), 'no-store', path)
  }
  assert.deepEqual(fetched, [], 'leftover R2 artefacts must never trigger a GitHub call')
})
test('an edge-cached schema-4 latest response serving legacy v4.1.0 is never served after deploy', async (t) => {
  const stored = new Map()
  stored.set(`${ORIGIN}/v1/launcher/latest?schema=4`, new Response(JSON.stringify({ app: 'launcher', tag: 'v4.1.0', source: 'mirror' }), { headers: { 'content-type': 'application/json' } }))
  globalThis.caches = { default: {
    match: async (req) => stored.get(req.url)?.clone(),
    put: async (req, res) => { stored.set(req.url, res) },
  } }
  t.after(() => { delete globalThis.caches })
  const env = { MIRROR: standInMirror({ 'launcher/latest.json': JSON.stringify(manifest('launcher', 'v4.1.0', 'ExoLauncher-Setup.exe', { epoch: null })) }) }
  const res = await ask('/v1/launcher/latest', env)
  assert.equal(res.status, 503)
})
test('rollout rejects an edge entry with a tag-only ETag, and the validator hashes exact served bytes only', async (t) => {
  const base = manifest('launcher', 'v0.1.0', 'ExoLauncher-Setup.exe')
  const backfilled = {
    ...base,
    files: {
      ...base.files,
      filesJson: { name: 'files.json', size: 24, sha256: 'd'.repeat(64) },
      filesPack: { name: 'files.pack', size: 40, sha256: 'e'.repeat(64) },
    },
  }
  const primedBody = {
    app: 'launcher',
    tag: 'v0.1.0',
    version: '0.1.0',
    epoch: 2,
    source: 'mirror',
    files: {
      setup: `${ORIGIN}/v1/launcher/download/v0.1.0/ExoLauncher-Setup.exe`,
      sha256: `${ORIGIN}/v1/launcher/download/v0.1.0/ExoLauncher-Setup.exe.sha256`,
      whatsNew: `${ORIGIN}/v1/launcher/download/v0.1.0/whats-new.json`,
      filesJson: `${ORIGIN}/v1/launcher/download/v0.1.0/files.json`,
      filesPack: `${ORIGIN}/v1/launcher/download/v0.1.0/files.pack`,
    },
    checks: backfilled.files,
  }
  const stored = new Map()
  stored.set(
    `${ORIGIN}/v1/launcher/latest?schema=5`,
    new Response(JSON.stringify(primedBody), {
      headers: {
        'content-type': 'application/json',
        etag: '"launcher-e2-v0.1.0"',
        'cache-control': 'public, max-age=60',
      },
    }),
  )
  globalThis.caches = {
    default: {
      match: async (req) => stored.get(req.url)?.clone(),
      put: async (req, res) => { stored.set(req.url, res) },
    },
  }
  t.after(() => { delete globalThis.caches })

  const objects = { 'launcher/latest.json': JSON.stringify(backfilled) }
  const env = { MIRROR: standInMirror(objects) }
  const pending = []
  const ctx = { waitUntil: (p) => pending.push(p) }
  const first = await worker.fetch(
    new Request(ORIGIN + '/v1/launcher/latest', { headers: { 'if-none-match': '"launcher-e2-v0.1.0"' } }),
    env,
    ctx,
  )
  await Promise.all(pending)
  assert.equal(first.status, 200)
  const firstJson = await first.json()
  assert.equal(firstJson.files.filesJson, `${ORIGIN}/v1/launcher/download/v0.1.0/files.json`)
  assert.equal(firstJson.files.filesPack, `${ORIGIN}/v1/launcher/download/v0.1.0/files.pack`)
  const newEtag = first.headers.get('etag')
  assert.match(newEtag, /^"launcher-e2-v0\.1\.0-[0-9a-f]{32}"$/)

  const second = await worker.fetch(
    new Request(ORIGIN + '/v1/launcher/latest', { headers: { 'if-none-match': newEtag } }),
    env,
    ctx,
  )
  assert.equal(second.status, 304)
  assert.equal(second.headers.get('etag'), newEtag)

  delete globalThis.caches
  const cleanRes = await ask('/v1/launcher/latest', { MIRROR: standInMirror({ 'launcher/latest.json': JSON.stringify(base) }) })
  const cleanBytes = await cleanRes.text()
  const cleanEtag = cleanRes.headers.get('etag')

  const withServedCheckField = {
    ...base,
    files: {
      ...base.files,
      setup: { ...base.files.setup, note: 'revised-check-field' },
    },
  }
  const servedFieldRes = await ask('/v1/launcher/latest', { MIRROR: standInMirror({ 'launcher/latest.json': JSON.stringify(withServedCheckField) }) })
  const servedFieldBytes = await servedFieldRes.text()
  assert.notEqual(servedFieldBytes, cleanBytes)
  assert.notEqual(servedFieldRes.headers.get('etag'), cleanEtag)

  const withUnservedManifestField = {
    ...base,
    internalBuildId: 'build-42',
    files: {
      ...base.files,
      sig: { name: 'ExoLauncher-Setup.exe.sig', size: 10, sha256: 'f'.repeat(64) },
    },
  }
  const unservedFieldRes = await ask('/v1/launcher/latest', { MIRROR: standInMirror({ 'launcher/latest.json': JSON.stringify(withUnservedManifestField) }) })
  const unservedFieldBytes = await unservedFieldRes.text()
  assert.equal(unservedFieldBytes, cleanBytes)
  assert.equal(unservedFieldRes.headers.get('etag'), cleanEtag)
})
test('manifests with zero, negative or unsafe integer file sizes are refused', async () => {
  for (const badSize of [0, -1, -100, Number.MAX_SAFE_INTEGER + 1]) {
    const base = manifest('launcher', 'v0.1.0', 'ExoLauncher-Setup.exe')
    const badSetup = { ...base, files: { ...base.files, setup: { ...base.files.setup, size: badSize } } }
    assert.equal((await ask('/v1/launcher/latest', { MIRROR: standInMirror({ 'launcher/latest.json': JSON.stringify(badSetup) }) })).status, 503, `setup size ${badSize}`)
    const legacyWithChecks = { ...badSetup, schema: 1 }
    assert.equal((await ask('/v1/launcher/latest', { MIRROR: standInMirror({ 'launcher/latest.json': JSON.stringify(legacyWithChecks) }) })).status, 503, `legacy setup size ${badSize}`)

    const badDelta = {
      ...base,
      files: {
        ...base.files,
        filesJson: { name: 'files.json', size: 24, sha256: 'd'.repeat(64) },
        filesPack: { name: 'files.pack', size: badSize, sha256: 'e'.repeat(64) },
      },
    }
    assert.equal((await ask('/v1/launcher/latest', { MIRROR: standInMirror({ 'launcher/latest.json': JSON.stringify(badDelta) }) })).status, 503, `delta size ${badSize}`)
  }
})

test('oversized suffix ranges clamp to object size and ranged R2 storage failures are not misreported as 416', async () => {
  const bytes = new TextEncoder().encode('0123456789abcdefghij')
  const suffixMirror = {
    get: async (_key, options) => {
      const hdr = options?.range?.get('range') ?? ''
      const m = /^bytes=-(\d+)$/.exec(hdr)
      if (m || !options) {
        const suffix = m ? Number(m[1]) : bytes.length
        const part = bytes.slice(Math.max(0, bytes.length - suffix))
        return {
          size: bytes.length,
          httpEtag: '"e"',
          ...(m ? { range: { suffix } } : {}),
          customMetadata: { epoch: '2' },
          body: new Blob([part]).stream(),
          writeHttpMetadata: () => {},
        }
      }
      throw new RangeError('range not satisfiable')
    },
    head: async (key) => key === 'cinema/v1.1.0/ExoCinema-Setup.exe'
      ? ({ size: bytes.length, httpEtag: '"e"', customMetadata: { epoch: '2' }, writeHttpMetadata: () => {} })
      : null,
  }

  const oversized = await ask('/v1/cinema/download/v1.1.0/ExoCinema-Setup.exe', { MIRROR: suffixMirror }, { headers: { range: 'bytes=-50' } })
  assert.equal(oversized.status, 206)
  assert.equal(oversized.headers.get('content-range'), 'bytes 0-19/20')
  assert.equal(oversized.headers.get('content-length'), '20')
  assert.equal(await oversized.text(), '0123456789abcdefghij')

  const hugeSuffix = await ask('/v1/cinema/download/v1.1.0/ExoCinema-Setup.exe', { MIRROR: suffixMirror }, { headers: { range: 'bytes=-9007199254740992' } })
  assert.equal(hugeSuffix.status, 206)
  assert.equal(hugeSuffix.headers.get('content-range'), 'bytes 0-19/20')
  assert.equal(await hugeSuffix.text(), '0123456789abcdefghij')

  const zeroSuffix = await ask('/v1/cinema/download/v1.1.0/ExoCinema-Setup.exe', { MIRROR: suffixMirror }, { headers: { range: 'bytes=-0' } })
  assert.equal(zeroSuffix.status, 416)
  assert.equal(zeroSuffix.headers.get('content-range'), 'bytes */20')

  const brokenStorageMirror = {
    get: async () => { throw new Error('R2 backend read failure') },
    head: async (key) => key === 'cinema/v1.1.0/ExoCinema-Setup.exe'
      ? ({ size: bytes.length, httpEtag: '"e"', customMetadata: { epoch: '2' }, writeHttpMetadata: () => {} })
      : null,
  }
  const outage = await ask('/v1/cinema/download/v1.1.0/ExoCinema-Setup.exe', { MIRROR: brokenStorageMirror }, { headers: { range: 'bytes=0-4' } })
  assert.equal(outage.status, 503)
  assert.equal(outage.headers.get('cache-control'), 'no-store')
  const trueOutOfBounds = await ask('/v1/cinema/download/v1.1.0/ExoCinema-Setup.exe', { MIRROR: brokenStorageMirror }, { headers: { range: 'bytes=25-30' } })
  assert.equal(trueOutOfBounds.status, 416)
  assert.equal(trueOutOfBounds.headers.get('content-range'), 'bytes */20')
})

test('a cached latest answer never outlives a release the mirror publishes meanwhile', async (t) => {
  const stored = new Map()
  const key = `${ORIGIN}/v1/launcher/latest?schema=5`
  globalThis.caches = { default: {
    match: async (req) => stored.get(req.url)?.clone(),
    put: async (req, res) => { stored.set(req.url, res) },
  } }
  t.after(() => { delete globalThis.caches })
  const objects = { 'launcher/latest.json': JSON.stringify(manifest('launcher', 'v3.24.1', 'ExoLauncher-Setup.exe')) }
  const env = { MIRROR: standInMirror(objects) }
  assert.equal((await (await ask('/v1/launcher/latest', env)).json()).tag, 'v3.24.1')
  assert.ok(stored.has(key), 'the answer was kept at the edge')
  objects['launcher/latest.json'] = JSON.stringify(manifest('launcher', 'v3.24.2', 'ExoLauncher-Setup.exe'))
  assert.equal((await (await ask('/v1/launcher/latest', env)).json()).tag, 'v3.24.2', 'the edge did not serve its older answer')
  assert.equal((await stored.get(key).json()).tag, 'v3.24.2', 'the edge holds the newer answer now')
})
test('an edge answer newer than the mirror is served, so a rollback cannot downgrade a client', async (t) => {
  const stored = new Map()
  const key = `${ORIGIN}/v1/launcher/latest?schema=5`
  globalThis.caches = { default: {
    match: async (req) => stored.get(req.url)?.clone(),
    put: async (req, res) => { stored.set(req.url, res) },
  } }
  t.after(() => { delete globalThis.caches })
  const objects = { 'launcher/latest.json': JSON.stringify(manifest('launcher', 'v3.24.2', 'ExoLauncher-Setup.exe')) }
  const env = { MIRROR: standInMirror(objects) }
  const held = await ask('/v1/launcher/latest', env)
  assert.equal((await held.json()).tag, 'v3.24.2')
  objects['launcher/latest.json'] = JSON.stringify(manifest('launcher', 'v3.24.1', 'ExoLauncher-Setup.exe'))
  const response = await ask('/v1/launcher/latest', env)
  assert.equal(response.headers.get('etag'), held.headers.get('etag'))
  assert.equal((await response.json()).tag, 'v3.24.2')
  assert.ok(stored.has(key))
})

test('latest serves a warm digest-valid entry during an R2 outage only until its original expiration', async (t) => {
  const key = `${ORIGIN}/v1/launcher/latest?schema=5`
  const stored = new Map()
  let time = 0
  let puts = 0
  globalThis.caches = { default: {
    match: async (req) => {
      const entry = stored.get(req.url)
      return entry && time < entry.expires ? entry.response.clone() : undefined
    },
    put: async (req, response) => {
      puts++
      const ttl = Number(/max-age=(\d+)/.exec(response.headers.get('cache-control'))?.[1])
      stored.set(req.url, { response, expires: time + ttl })
    },
  } }
  t.after(() => { delete globalThis.caches })

  const env = { MIRROR: standInMirror({
    'launcher/latest.json': JSON.stringify(manifest('launcher', 'v3.24.1', 'ExoLauncher-Setup.exe')),
  }) }
  const warm = await ask('/v1/launcher/latest', env)
  const etag = warm.headers.get('etag')
  const body = await warm.text()
  assert.equal(JSON.parse(body).tag, 'v3.24.1')
  const valid = stored.get(key)
  const outage = { MIRROR: { get: async () => { throw new Error('R2 read failed') } } }
  const statusOutage = { MIRROR: { get: async () => ({ status: 502 }) } }
  const options = { headers: { 'if-none-match': etag } }
  time = 59
  const fallback = await ask('/v1/launcher/latest', outage)
  assert.equal(fallback.status, 200)
  assert.equal(await fallback.text(), body)
  assert.equal((await ask('/v1/launcher/latest', statusOutage, options)).status, 304)
  assert.equal(puts, 1, 'outage reads must not extend the original lifetime')

  const assertRefused = async (env) => {
    for (const init of [{}, options, { method: 'HEAD', ...options }]) {
      const response = await ask('/v1/launcher/latest', env, init)
      assert.equal(response.status, 503)
      assert.equal(response.headers.get('cache-control'), 'no-store')
    }
  }
  const badPointers = [
    { get: async () => null },
    { get: async () => ({ status: 404 }) },
    { get: async () => ({ json: async () => { throw new SyntaxError('bad json') } }) },
    { get: async () => ({ json: async () => ({ schema: 2, tag: 'v3.24.1', epoch: 2 }) }) },
  ]
  for (const mirror of badPointers) await assertRefused({ MIRROR: mirror })
  stored.set(key, { ...valid, response: new Response(body + ' ', { headers: valid.response.headers }) })
  await assertRefused(outage)
  stored.set(key, valid)
  time = 60
  await assertRefused(outage)
  assert.equal(puts, 1)
})
