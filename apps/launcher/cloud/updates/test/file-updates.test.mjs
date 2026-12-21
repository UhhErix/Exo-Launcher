/**
 * File-level updates' two routes (/v1/<app>/payload/<tag> and /v1/<app>/file/<sha256>), run in local workerd (miniflare)
 * with a real R2 bucket for MIRROR. Nothing reaches the network.
 *
 * How it could fail: a release without a file list answers anything but a 404 nothing keeps (the app would not fall back
 * to Setup, or the publish run would not see a file right after uploading it); a file is served under a name that is not
 * the SHA-256 of its bytes' key; the routes reach another app's files or a release's installer; a file is kept for less
 * than its year or the list longer than a tag's hour; a byte range is lost; or the routes that were there change.
 *   node --test test
 */
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { gunzipSync, gzipSync } from 'node:zlib'
import { after, before, test } from 'node:test'
import { localWorker } from './local-worker.mjs'

const ORIGIN = 'https://updates.test'
const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex')
const DLL = Buffer.from(Array.from({ length: 5000 }, (_, i) => (i * 13) % 256))
const DLL_SHA = sha256(DLL)
const LIST = JSON.stringify({ schema: 1, version: '9.9.9', files: [{ path: 'ExoCinema.dll', size: DLL.length, sha256: DLL_SHA }] })

const mf = localWorker()

before(async () => {
  const bucket = await mf.getR2Bucket('MIRROR')
  const customMetadata = { epoch: '2' }
  await bucket.put('cinema/v9.9.9/payload-manifest.json', LIST, { customMetadata, httpMetadata: { contentType: 'application/json' } })
  await bucket.put(`cinema/files/${DLL_SHA}.gz`, gzipSync(DLL), { customMetadata, httpMetadata: { contentType: 'application/gzip' } })
  const setup = 'ExoCinema-Setup.exe'
  const files = { setup: [setup, 'setup bytes'], sha256: [setup + '.sha256', sha256('setup bytes')], whatsNew: ['whats-new.json', '{}'] }
  const checks = {}
  for (const [part, [name, bytes]] of Object.entries(files)) {
    await bucket.put('cinema/v9.9.9/' + name, bytes, { customMetadata })
    checks[part] = { name, size: bytes.length, sha256: sha256(bytes) }
  }
  await bucket.put('cinema/latest.json', JSON.stringify({ schema: 2, epoch: 2, app: 'cinema', tag: 'v9.9.9', version: '9.9.9', files: checks }), { customMetadata })
})
after(async () => {
  await mf.dispose()
})

const get = (path, init = {}) => mf.dispatchFetch(ORIGIN + path, init)

test('a release\'s file list is served by its tag, as JSON, for a tag\'s hour', async () => {
  const res = await get('/v1/cinema/payload/v9.9.9')
  assert.equal(res.status, 200)
  assert.equal(await res.text(), LIST)
  assert.equal(res.headers.get('content-type'), 'application/json; charset=utf-8')
  assert.equal(res.headers.get('cache-control'), 'public, max-age=86400')
  assert.equal(res.headers.get('location'), null, 'no redirect')
})

test('a release with no file list answers a 404 nothing keeps, so the app uses Setup and a later upload is seen at once', async () => {
  for (const path of ['/v1/cinema/payload/v9.9.8', '/v1/launcher/payload/v9.9.9', `/v1/launcher/file/${DLL_SHA}`, `/v1/cinema/file/${'0'.repeat(64)}`]) {
    const res = await get(path)
    assert.equal(res.status, 404, path)
    assert.equal(res.headers.get('cache-control'), 'no-store', path)
  }
})

test('a file is served by the SHA-256 of its bytes: gzip that unpacks to exactly them, kept for a year', async () => {
  const res = await get(`/v1/cinema/file/${DLL_SHA}`)
  assert.equal(res.status, 200)
  const bytes = gunzipSync(Buffer.from(await res.arrayBuffer()))
  assert.equal(sha256(bytes), DLL_SHA)
  assert.equal(res.headers.get('content-type'), 'application/gzip')
  assert.equal(res.headers.get('content-encoding'), null, 'the app unpacks it itself; no layer in between does')
  assert.equal(res.headers.get('cache-control'), 'public, max-age=31536000, immutable')
})

test('HEAD answers as GET does with no body, and a byte range is honoured', async () => {
  const head = await get(`/v1/cinema/file/${DLL_SHA}`, { method: 'HEAD' })
  assert.equal(head.status, 200)
  assert.equal((await head.arrayBuffer()).byteLength, 0)
  const part = await get(`/v1/cinema/file/${DLL_SHA}`, { headers: { range: 'bytes=0-9' } })
  assert.equal(part.status, 206)
  assert.equal((await part.arrayBuffer()).byteLength, 10)
})

test('only a whole lower-case SHA-256 or a plain tag is a name: nothing else reaches the bucket', async () => {
  const paths = [
    `/v1/cinema/file/${DLL_SHA.toUpperCase()}`,
    `/v1/cinema/file/${DLL_SHA}.gz`,
    `/v1/cinema/file/${DLL_SHA.slice(1)}`,
    `/v1/cinema/file/${DLL_SHA}/x`,
    '/v1/cinema/file/..%2Flatest.json',
    '/v1/cinema/payload/latest',
    '/v1/cinema/payload/v9.9.9/ExoCinema-Setup.exe',
    '/v1/cinema/payload/files',
    '/v1/other/payload/v9.9.9',
  ]
  for (const path of paths) assert.equal((await get(path)).status, 404, path)
})

test('the routes that were there are as they were: the download route serves a release\'s three files and no file list', async () => {
  assert.equal((await get('/v1/cinema/download/v9.9.9/ExoCinema-Setup.exe')).status, 200)
  assert.equal((await get('/v1/cinema/download/v9.9.9/payload-manifest.json')).status, 404)
  assert.equal((await get('/v1/cinema/latest')).status, 200)
  assert.equal((await get(`/v1/cinema/file/${DLL_SHA}`, { method: 'POST' })).status, 405)
})

test('leftover old-line launcher payload and file blobs without epoch 2 return 404 no-store in workerd', async () => {
  const bucket = await mf.getR2Bucket('MIRROR')
  const legacySha = sha256(Buffer.from('legacy-launcher-dll'))
  const currentSha = sha256(Buffer.from('epoch2-launcher-dll'))
  await bucket.put('launcher/v4.1.0/payload-manifest.json', JSON.stringify({ schema: 1, version: '4.1.0', files: [] }), { httpMetadata: { contentType: 'application/json' } })
  await bucket.put(`launcher/files/${legacySha}.gz`, gzipSync(Buffer.from('legacy-launcher-dll')), { httpMetadata: { contentType: 'application/gzip' } })
  await bucket.put(`launcher/files/${currentSha}.gz`, gzipSync(Buffer.from('epoch2-launcher-dll')), { httpMetadata: { contentType: 'application/gzip' }, customMetadata: { epoch: '2' } })

  for (const path of ['/v1/launcher/payload/v4.1.0', `/v1/launcher/file/${legacySha}`]) {
    const res = await get(path)
    assert.equal(res.status, 404, path)
    assert.equal(res.headers.get('cache-control'), 'no-store', path)
  }
  const ok = await get(`/v1/launcher/file/${currentSha}`)
  assert.equal(ok.status, 200)
})

test('cold promotion verifies a retained R2 installer even without a stored SHA-256', async (t) => {
  for (const match of [true, false]) {
    await t.test(match ? 'matching bytes are offered' : 'same-size replacement is refused', async (t) => {
      const repo = 'UhhErix/Exo-Launcher'
      const tag = 'v0.1.0'
      const setup = 'ExoLauncher-Setup.exe'
      const key = `launcher/${tag}/${setup}`
      const retained = Buffer.from('original installer')
      const candidate = match ? retained : Buffer.from('replaced installer')
      const sidecar = Buffer.from(`${sha256(candidate)}  ${setup}\n`)
      const asset = (name, bytes) => ({
        name, size: bytes.length, state: 'uploaded', digest: 'sha256:' + sha256(bytes),
        browser_download_url: `https://github.com/${repo}/releases/download/${tag}/${name}`,
      })
      const assets = [
        asset(setup, candidate),
        asset(setup + '.sha256', sidecar),
        asset('whats-new.json', Buffer.from('{"version":"0.1.0","items":[]}')),
      ]
      const upstream = new Map([
        [`https://api.github.com/repos/${repo}/releases/latest`, JSON.stringify({
          tag_name: tag, draft: false, prerelease: false, published_at: '2026-12-02T00:00:00Z', assets,
        })],
        [assets[0].browser_download_url, candidate],
        [assets[1].browser_download_url, sidecar],
        [assets[2].browser_download_url, '{"version":"0.1.0","items":[]}'],
        [`https://raw.githubusercontent.com/${repo}/${tag}/apps/launcher/VERSION`, '0.1.0'],
        [`https://raw.githubusercontent.com/${repo}/${tag}/apps/launcher/CHANGELOG.md`, '## 0.1.0\n'],
      ])
      const local = localWorker((request) => upstream.has(request.url) ? new Response(upstream.get(request.url)) : new Response(null, { status: 404 }))
      t.after(() => local.dispose())
      const bucket = await local.getR2Bucket('MIRROR')
      const written = await bucket.put(key, retained, { customMetadata: { epoch: '2' } })
      assert.equal(written.checksums.sha256, undefined)

      const response = await local.dispatchFetch(ORIGIN + '/v1/launcher/latest')
      assert.equal(response.status, match ? 200 : 503)
      if (match) {
        const latest = await response.json()
        assert.equal(latest.checks.setup.sha256, sha256(retained))
        assert.ok(await bucket.head(key + '.sha256'))
        assert.ok(await bucket.head('launcher/latest.json'))
      } else {
        assert.equal(response.headers.get('cache-control'), 'no-store')
        await response.text()
        assert.equal(await bucket.head(key + '.sha256'), null)
        assert.equal(await bucket.head('launcher/latest.json'), null)
      }
      assert.deepEqual(Buffer.from(await (await bucket.get(key)).arrayBuffer()), retained)
    })
  }
})
