/**
 * Exo Launcher's releases read from GitHub (src/github.js through src/worker.js), with GitHub, R2 and the edge cache stood in for.
 *
 * How it could fail: it offers a release whose .sha256 GitHub's own digest contradicts; it asks GitHub on every poll (and
 * runs into the unauthenticated rate limit); it moves the offered version backwards; it replaces a tag's files that R2
 * already holds; it stores, or serves from R2, an installer whose bytes don't match its SHA-256; it loses a byte range;
 * it fails when GitHub is down instead of answering from R2; it names the file-level update's files when the release
 * doesn't carry both, or with a pack hash GitHub contradicts; it posts the release card twice or never.
 *   node --test test
 */
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { afterEach, beforeEach, test } from 'node:test'
import { CHECK_SECONDS, LAUNCHER_CUTOVER, LAUNCHER_EPOCH, STATE_KEY, compactRelease, fill, isGitHubApiUrl, parseSha256File, supersedes } from '../src/github.js'

const worker = (await import('../src/worker.js')).default
const ORIGIN = 'https://updates.test'
const REPO = 'UhhErix/Exo-Launcher'
const sha = (bytes) => createHash('sha256').update(bytes).digest('hex')
const enc = (text) => new TextEncoder().encode(text)
const DL = (tag, name) => `https://github.com/${REPO}/releases/download/${tag}/${name}`

// ---- R2 -------------------------------------------------------------------------------------------------------------
/** R2 as the Worker sees it. strict: put's sha256 option is enforced, as R2 does; lax stands in for an R2 that missed it. */
function r2({ strict = true } = {}) {
  const objects = new Map()
  const metas = new Map()
  const writes = []
  const etagOf = (bytes) => sha(bytes).slice(0, 32)
  const object = (key, bytes, range) => {
    let part = bytes
    let r
    if (range) {
      const m = /^bytes=(\d*)-(\d*)$/.exec(range.get('range'))
      if (m[1] === '') {
        const suffix = +m[2]
        r = { suffix }
        part = bytes.slice(bytes.length - suffix)
      } else {
        const offset = +m[1]
        if (offset >= bytes.length) throw new RangeError('range not satisfiable')
        const end = m[2] ? Math.min(+m[2], bytes.length - 1) : bytes.length - 1
        r = { offset, length: end - offset + 1 }
        part = bytes.slice(offset, end + 1)
      }
    }
    return {
      key, size: bytes.length, etag: etagOf(bytes), httpEtag: `"${etagOf(bytes)}"`, range: r, customMetadata: metas.get(key) ?? {},
      checksums: { sha256: Buffer.from(sha(bytes), 'hex') },
      body: new Blob([part]).stream(),
      writeHttpMetadata: (h) => h.set('content-type', key.endsWith('.json') ? 'application/json' : 'application/octet-stream'),
      text: async () => new TextDecoder().decode(bytes),
      json: async () => JSON.parse(new TextDecoder().decode(bytes)),
      arrayBuffer: async () => bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength),
    }
  }
  return {
    objects, writes, metas,
    set: (key, value) => objects.set(key, typeof value === 'string' ? enc(value) : value),
    text: (key) => (objects.has(key) ? new TextDecoder().decode(objects.get(key)) : null),
    get: async (key, options) => {
      if (!objects.has(key)) return null
      const o = object(key, objects.get(key), options?.range)
      if (options?.onlyIf?.get?.('if-none-match') === o.httpEtag) { const { body: _b, ...meta } = o; return meta }
      return o
    },
    head: async (key) => (objects.has(key) ? { ...object(key, objects.get(key)), body: undefined } : null),
    put: async (key, value, options = {}) => {
      if (options.onlyIf?.etagDoesNotMatch === '*' && objects.has(key)) return null
      if (options.onlyIf?.etagMatches !== undefined && (!objects.has(key) || etagOf(objects.get(key)) !== options.onlyIf.etagMatches)) return null
      let bytes
      if (value instanceof ReadableStream) bytes = new Uint8Array(await new Response(value).arrayBuffer())
      else bytes = typeof value === 'string' ? enc(value) : new Uint8Array(value)
      if (strict && options.sha256 && sha(bytes) !== options.sha256) throw new Error('put: The SHA-256 checksum you specified did not match')
      objects.set(key, bytes)
      metas.set(key, options.customMetadata ?? {})
      writes.push(key)
      return object(key, bytes)
    },
    delete: async (key) => { objects.delete(key); metas.delete(key) },
    list: async ({ prefix }) => ({ objects: [...objects.keys()].filter((k) => k.startsWith(prefix)).map((key) => ({ key })) }),
  }
}

// ---- GitHub ---------------------------------------------------------------------------------------------------------
/** A release as GitHub's API answers it, with the files it serves at its download URLs. */
function release(tag, { installer = enc('installer ' + tag), shaFile, notesAsset, digests = true, delta, extra = {}, publishedAt = '2026-12-02T00:00:00Z' } = {}) {
  const version = tag.slice(1)
  const setupName = `ExoLauncher-${version}-Setup.exe`
  const files = {
    [setupName]: installer,
    [setupName + '.sha256']: enc(shaFile ?? `${sha(installer)}  ${setupName}\n`),
    ...(notesAsset ? { 'whats-new.json': enc(notesAsset) } : {}),
    ...(delta ?? {}),
    ...extra,
  }
  const json = {
    tag_name: tag, draft: false, prerelease: false, published_at: publishedAt,
    assets: Object.entries(files).map(([name, bytes]) => ({
      name, size: bytes.length, state: 'uploaded', browser_download_url: DL(tag, name),
      digest: digests === true || (Array.isArray(digests) && digests.includes(name)) ? `sha256:${sha(bytes)}` : null,
    })),
  }
  return { tag, json, files }
}

const notesFor = (version, n = 2) => ({ version, items: Array.from({ length: n }, (_, i) => ({ icon: 'Sparkle', title: `Item ${i + 1}`, detail: 'Does a thing.' })) })

/** GitHub: the API, raw.githubusercontent.com and the download host. Every request is recorded. */
function github({ latest, tags = {}, trees = {} }) {
  const state = { latest, down: false, asked: [], etag: '"rel-1"' }
  const all = () => [state.latest, ...Object.values(tags)].filter(Boolean)
  state.fetch = async (input, init = {}) => {
    const url = String(input)
    const headers = new Headers(init.headers ?? {})
    state.asked.push({ url, range: headers.get('range'), inm: headers.get('if-none-match') })
    if (state.down) throw new TypeError('fetch failed')
    if (url === `https://api.github.com/repos/${REPO}/releases/latest`) {
      if (!state.latest) return new Response('{}', { status: 404 })
      if (headers.get('if-none-match') === state.etag) return new Response(null, { status: 304 })
      return Response.json(state.latest.json, { headers: { etag: state.etag } })
    }
    const byTag = /\/releases\/tags\/(v[\d.]+)$/.exec(url)
    if (byTag) {
      const r = all().find((x) => x.tag === byTag[1])
      return r ? Response.json(r.json) : new Response('{}', { status: 404 })
    }
    const raw = new RegExp(`^https://raw\\.githubusercontent\\.com/${REPO}/(v[\\d.]+)/apps/launcher/(.+)$`).exec(url)
    if (raw) {
      const tree = trees[raw[1]]
      return tree?.[raw[2]] !== undefined ? new Response(tree[raw[2]]) : new Response('404', { status: 404 })
    }
    for (const r of all()) {
      for (const [name, bytes] of Object.entries(r.files)) {
        if (url !== DL(r.tag, name)) continue
        const range = headers.get('range')
        if (range) {
          const m = /^bytes=(\d+)-(\d*)$/.exec(range)
          const start = +m[1]
          const end = m[2] ? +m[2] : bytes.length - 1
          return new Response(bytes.slice(start, end + 1), { status: 206, headers: { 'content-range': `bytes ${start}-${end}/${bytes.length}`, 'content-length': String(end - start + 1) } })
        }
        return new Response(bytes, { headers: { 'content-length': String(bytes.length) } })
      }
    }
    return new Response('not found', { status: 404 })
  }
  return state
}

/** The tag's committed tree: VERSION, whatsNew.json and CHANGELOG.md. */
const tree = (version, { notes = notesFor(version, 3), changelog = `# Changelog\n\n## ${version} — November 20, 2026\n- A change.\n` } = {}) => ({
  VERSION: version,
  'contracts/whats-new.json': JSON.stringify([notes, notesFor('0.0.1')]),
  'CHANGELOG.md': changelog,
})

/** The mirror's manifest for a release; pass { epoch: 1 } to simulate a leftover pre-reset R2 record. */
function seed(mirror, tag, installer = enc('installer ' + tag), { epoch = LAUNCHER_EPOCH } = {}) {
  const shaFile = enc(`${sha(installer)}  ExoLauncher-Setup.exe`)
  const notes = enc(JSON.stringify(notesFor(tag.slice(1), 1)))
  const meta = epoch >= LAUNCHER_EPOCH ? { epoch: String(epoch) } : {}
  mirror.set(`launcher/${tag}/ExoLauncher-Setup.exe`, installer)
  mirror.set(`launcher/${tag}/ExoLauncher-Setup.exe.sha256`, shaFile)
  mirror.set(`launcher/${tag}/whats-new.json`, notes)
  mirror.metas.set(`launcher/${tag}/ExoLauncher-Setup.exe`, meta)
  mirror.metas.set(`launcher/${tag}/ExoLauncher-Setup.exe.sha256`, meta)
  mirror.metas.set(`launcher/${tag}/whats-new.json`, meta)
  mirror.set('launcher/latest.json', JSON.stringify({
    schema: 2, ...(epoch >= LAUNCHER_EPOCH ? { epoch } : {}), app: 'launcher', tag, version: tag.slice(1),
    files: {
      setup: { name: 'ExoLauncher-Setup.exe', size: installer.length, sha256: sha(installer) },
      sha256: { name: 'ExoLauncher-Setup.exe.sha256', size: shaFile.length, sha256: sha(shaFile) },
      whatsNew: { name: 'whats-new.json', size: notes.length, sha256: sha(notes) },
    },
  }))
  mirror.metas.set('launcher/latest.json', meta)
}

// ---- the harness ----------------------------------------------------------------------------------------------------
let clock
let gh
const realFetch = globalThis.fetch
const realNow = Date.now
/** The edge cache, honouring max-age as Cloudflare's does. A new call is a new edge with nothing kept. */
function edge() {
  const stored = new Map()
  const keyOf = (req) => (typeof req === 'string' ? req : req.url)
  globalThis.caches = { default: {
    match: async (req) => {
      const kept = stored.get(keyOf(req))
      return kept && Date.now() < kept.expires ? kept.response.clone() : undefined
    },
    put: async (req, res) => {
      const age = Number(/max-age=(\d+)/.exec(res.headers.get('cache-control') ?? '')?.[1] ?? 0)
      stored.set(keyOf(req), { response: res, expires: Date.now() + age * 1000 })
    },
    delete: async (req) => stored.delete(keyOf(req)),
  } }
  return stored
}
function context() {
  const pending = []
  return { pending, waitUntil: (p) => pending.push(p), settle: async () => { while (pending.length) await pending.shift() } }
}
async function ask(path, env, init = {}) {
  const ctx = context()
  const response = await worker.fetch(new Request(ORIGIN + path, init), env, ctx)
  const bytes = init.method === 'HEAD' ? null : new Uint8Array(await response.arrayBuffer())
  await ctx.settle()
  return { response, bytes, json: () => JSON.parse(new TextDecoder().decode(bytes)) }
}
const apiAsks = () => gh.asked.filter((a) => new URL(a.url).hostname === 'api.github.com').length
beforeEach(() => {
  clock = 1_800_000_000_000
  Date.now = () => clock
  edge()
})
afterEach(() => {
  globalThis.fetch = realFetch
  Date.now = realNow
  delete globalThis.caches
})
function use(state) {
  gh = state
  globalThis.fetch = state.fetch
}

// ---- the manifest ---------------------------------------------------------------------------------------------------
test('a newer GitHub release becomes the manifest: the .sha256 checked against GitHub\'s digest, What\'s New and the changelog from the tag', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  const rel = release('v3.27.0')
  use(github({ latest: rel, trees: { 'v3.27.0': tree('3.27.0') } }))
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  const { response, json } = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(response.status, 200)
  const body = json()
  assert.equal(body.tag, 'v3.27.0')
  assert.equal(body.version, '3.27.0')
  assert.equal(body.source, 'mirror')
  assert.equal(body.files.setup, `${ORIGIN}/v1/launcher/download/v3.27.0/ExoLauncher-Setup.exe`)
  assert.deepEqual(Object.keys(body.files), ['setup', 'sha256', 'whatsNew'])
  const installer = rel.files['ExoLauncher-3.27.0-Setup.exe']
  assert.deepEqual(body.checks.setup, { name: 'ExoLauncher-Setup.exe', size: installer.length, sha256: sha(installer) })
  // The .sha256 the apps read names the file they ask for, as Build-Release writes it.
  assert.equal(mirror.text('launcher/v3.27.0/ExoLauncher-Setup.exe.sha256'), `${sha(installer)}  ExoLauncher-Setup.exe`)
  assert.equal(body.checks.sha256.sha256, sha(mirror.objects.get('launcher/v3.27.0/ExoLauncher-Setup.exe.sha256')))
  // What's New: the tag's entry (three items), not anything else.
  const notes = JSON.parse(mirror.text('launcher/v3.27.0/whats-new.json'))
  assert.equal(notes.version, '3.27.0')
  assert.equal(notes.items.length, 3)
  assert.match(mirror.text('launcher/CHANGELOG.md'), /## 3\.27\.0/)
  assert.equal(JSON.parse(mirror.text('launcher/latest.json')).tag, 'v3.27.0')
  // Nothing large was asked of GitHub to answer: no installer bytes in the poll's path.
  assert.ok(!gh.asked.some((a) => a.url.endsWith('.exe') && a.range === null && gh.asked.indexOf(a) < 4))
})

test('the release\'s whats-new.json asset is preferred over the tag\'s entry', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  const asset = JSON.stringify(notesFor('3.27.0', 5))
  use(github({ latest: release('v3.27.0', { notesAsset: asset }), trees: { 'v3.27.0': tree('3.27.0') } }))
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  const { json } = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(json().tag, 'v3.27.0')
  assert.equal(mirror.text('launcher/v3.27.0/whats-new.json'), asset)
})

test('a release GitHub\'s own record contradicts, or a tag without its notes, VERSION or changelog entry, is not offered', async (t) => {
  const cases = {
    'the .sha256 names another hash': () => ({ latest: release('v3.27.0', { shaFile: `${'f'.repeat(64)}  ExoLauncher-3.27.0-Setup.exe` }), trees: { 'v3.27.0': tree('3.27.0') } }),
    'the .sha256 names another file': () => ({ latest: release('v3.27.0', { shaFile: `${sha(enc('installer v3.27.0'))}  Other.exe` }), trees: { 'v3.27.0': tree('3.27.0') } }),
    'VERSION is another version': () => ({ latest: release('v3.27.0'), trees: { 'v3.27.0': { ...tree('3.27.0'), VERSION: '3.26.9' } } }),
    'no What\'s New entry': () => ({ latest: release('v3.27.0'), trees: { 'v3.27.0': { ...tree('3.27.0'), 'contracts/whats-new.json': '[]' } } }),
    'no changelog entry': () => ({ latest: release('v3.27.0'), trees: { 'v3.27.0': tree('3.27.0', { changelog: '## 3.26.0 — x\n' }) } }),
    'GitHub recorded no SHA-256 for the installer': () => ({ latest: release('v3.27.0', { digests: ['ExoLauncher-3.27.0-Setup.exe.sha256'] }), trees: { 'v3.27.0': tree('3.27.0') } }),
    'no installer attached': () => ({ latest: { ...release('v3.27.0'), json: { ...release('v3.27.0').json, assets: [] } }, trees: { 'v3.27.0': tree('3.27.0') } }),
  }
  for (const [name, setup] of Object.entries(cases)) {
    await t.test(name, async () => {
      edge()
      const mirror = r2()
      seed(mirror, 'v3.26.0')
      use(github(setup()))
      const { json } = await ask('/v1/launcher/latest', { MIRROR: mirror })
      assert.equal(json().tag, 'v3.26.0')
      assert.equal(JSON.parse(mirror.text('launcher/latest.json')).tag, 'v3.26.0')
      const beforeFallback = gh.asked.length
      const unmirrored = await ask('/v1/launcher/download/v3.27.0/ExoLauncher-Setup.exe', { MIRROR: mirror })
      assert.equal(unmirrored.response.status, 404)
      assert.equal(gh.asked.length, beforeFallback)
    })
  }
})

test('the offered version never moves backwards: an older GitHub release leaves the mirror\'s newer one', async () => {
  const mirror = r2()
  seed(mirror, 'v3.28.0')
  use(github({ latest: release('v3.27.0'), trees: { 'v3.27.0': tree('3.27.0') } }))
  const { json } = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(json().tag, 'v3.28.0')
  assert.ok(!mirror.objects.has('launcher/v3.27.0/whats-new.json'))
})

test('the same tag as the mirror\'s is answered from the mirror unchanged (3.26.0: the 18-item notes already there stay)', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  const before = mirror.text('launcher/latest.json')
  use(github({ latest: release('v3.26.0'), trees: { 'v3.26.0': tree('3.26.0') } }))
  const { json } = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(json().tag, 'v3.26.0')
  assert.equal(mirror.text('launcher/latest.json'), before)
  assert.equal(JSON.parse(mirror.text('launcher/v3.26.0/whats-new.json')).items.length, 1)
  assert.ok(!gh.asked.some((a) => new URL(a.url).hostname === 'raw.githubusercontent.com'))
})

test('never replace: a tag whose .sha256 the mirror already holds with another hash is refused', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  mirror.set('launcher/v3.27.0/ExoLauncher-Setup.exe.sha256', `${'e'.repeat(64)}  ExoLauncher-Setup.exe`)
  mirror.metas.set('launcher/v3.27.0/ExoLauncher-Setup.exe.sha256', { epoch: String(LAUNCHER_EPOCH) })
  use(github({ latest: release('v3.27.0'), trees: { 'v3.27.0': tree('3.27.0') } }))
  const { json } = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(json().tag, 'v3.26.0')
  assert.equal(mirror.text('launcher/v3.27.0/ExoLauncher-Setup.exe.sha256'), `${'e'.repeat(64)}  ExoLauncher-Setup.exe`)
})

// ---- the cache ------------------------------------------------------------------------------------------------------
test('GitHub is asked at most once per five minutes: the edge keeps the answer, R2 keeps the time for every other edge', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  use(github({ latest: release('v3.26.0') }))
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(apiAsks(), 1)
  // The answer's own 60 s edge copy aside (another key), the GitHub check is kept: a minute later, nothing is asked.
  clock += 61_000
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(apiAsks(), 1, 'the same edge keeps the check')
  edge()
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  // A fresh edge (nothing cached) reads the check time from R2 and does not ask GitHub either.
  assert.equal(apiAsks(), 1)
  assert.equal(JSON.parse(mirror.text(STATE_KEY)).release.tag, 'v3.26.0')
})

test('past five minutes the edge answers with what it has and asks again in the background, conditionally (a 304 costs nothing)', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  use(github({ latest: release('v3.26.0') }))
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  clock += (CHECK_SECONDS + 1) * 1000
  // The 60 s answer copy has expired at this edge, and its GitHub check is stale: it answers, and asks in the background.
  const { json } = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(json().tag, 'v3.26.0')
  const last = gh.asked.filter((a) => new URL(a.url).hostname === 'api.github.com').at(-1)
  assert.equal(apiAsks(), 2)
  assert.equal(last.inm, '"rel-1"')
})

test('a new release reaches the manifest once the check is due again, and the 60-second answer copy has passed', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  const state = github({ latest: release('v3.26.0'), trees: { 'v3.27.0': tree('3.27.0') } })
  use(state)
  assert.equal((await ask('/v1/launcher/latest', { MIRROR: mirror })).json().tag, 'v3.26.0')
  state.latest = release('v3.27.0')
  state.etag = '"rel-2"'
  clock += 120_000
  edge()
  assert.equal((await ask('/v1/launcher/latest', { MIRROR: mirror })).json().tag, 'v3.26.0', 'within the five minutes, no new ask')
  clock += CHECK_SECONDS * 1000
  edge()
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal((await ask('/v1/launcher/latest', { MIRROR: mirror })).json().tag, 'v3.27.0')
})

// ---- GitHub down ----------------------------------------------------------------------------------------------------
test('GitHub down: the last manifest and the installer come from R2', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  const state = github({ latest: release('v3.27.0') })
  state.down = true
  use(state)
  const latest = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(latest.response.status, 200)
  assert.equal(latest.json().tag, 'v3.26.0')
  const setup = await ask('/v1/launcher/download/v3.26.0/ExoLauncher-Setup.exe', { MIRROR: mirror })
  assert.equal(setup.response.status, 200)
  assert.equal(sha(setup.bytes), sha(enc('installer v3.26.0')))
  assert.ok(setup.response.headers.get('etag'))
  // A tag R2 doesn't hold, with GitHub down: a 404 nothing keeps, never a guess.
  const missing = await ask('/v1/launcher/download/v3.27.0/ExoLauncher-Setup.exe', { MIRROR: mirror })
  assert.equal(missing.response.status, 404)
  assert.equal(missing.response.headers.get('cache-control'), 'no-store')
})

// ---- the installer: pass-through, the copy into R2, its SHA-256 -----------------------------------------------------
test('an installer not yet in R2 is passed through from GitHub while R2 gets its copy; the next request is R2\'s', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  const rel = release('v3.27.0', { installer: enc('x'.repeat(5000)) })
  use(github({ latest: rel, trees: { 'v3.27.0': tree('3.27.0') } }))
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  mirror.delete('launcher/v3.27.0/ExoLauncher-Setup.exe') // the promotion's own background copy, undone: the first download does it
  const first = await ask('/v1/launcher/download/v3.27.0/ExoLauncher-Setup.exe', { MIRROR: mirror })
  assert.equal(first.response.status, 200)
  assert.equal(sha(first.bytes), sha(enc('x'.repeat(5000))))
  assert.equal(first.response.headers.get('content-length'), '5000')
  assert.equal(first.response.headers.get('etag'), null, 'no ETag: a client never resumes against a pass-through')
  assert.equal(first.response.headers.get('cache-control'), 'no-store')
  assert.equal(sha(mirror.objects.get('launcher/v3.27.0/ExoLauncher-Setup.exe')), sha(enc('x'.repeat(5000))))
  assert.ok(!mirror.objects.has('_fill/launcher/v3.27.0/ExoLauncher-Setup.exe'), 'the fill lock is released')
  const before = gh.asked.length
  const second = await ask('/v1/launcher/download/v3.27.0/ExoLauncher-Setup.exe', { MIRROR: mirror })
  assert.equal(second.response.status, 200)
  assert.ok(second.response.headers.get('etag'))
  assert.equal(gh.asked.length, before, 'served from R2 without asking GitHub')
  // The .sha256 and whats-new.json are R2's too.
  const shaFile = await ask('/v1/launcher/download/v3.27.0/ExoLauncher-Setup.exe.sha256', { MIRROR: mirror })
  assert.equal(parseSha256File(new TextDecoder().decode(shaFile.bytes), ['ExoLauncher-Setup.exe']), sha(enc('x'.repeat(5000))))
})

test('the promotion copies the installer into R2 in the background, before anyone downloads it', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  use(github({ latest: release('v3.27.0'), trees: { 'v3.27.0': tree('3.27.0') } }))
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(sha(mirror.objects.get('launcher/v3.27.0/ExoLauncher-Setup.exe')), sha(enc('installer v3.27.0')))
})

test('a copy whose bytes are not the .sha256\'s hash is never kept: R2 refuses it, and one R2 kept anyway is deleted', async () => {
  const good = enc('the real installer')
  const bad = enc('a tampered installer')
  const asset = { url: DL('v3.27.0', 'ExoLauncher-3.27.0-Setup.exe'), size: bad.length }
  const expected = { size: bad.length, sha256: sha(good) }
  const serve = async () => new Response(bad, { headers: { 'content-length': String(bad.length) } })
  globalThis.fetch = serve
  const strict = r2()
  assert.equal(await fill({ MIRROR: strict }, 'launcher/v3.27.0/ExoLauncher-Setup.exe', asset, expected), 'refused')
  assert.ok(!strict.objects.has('launcher/v3.27.0/ExoLauncher-Setup.exe'))
  const lax = r2({ strict: false })
  assert.equal(await fill({ MIRROR: lax }, 'launcher/v3.27.0/ExoLauncher-Setup.exe', asset, expected), 'mismatch')
  assert.ok(!lax.objects.has('launcher/v3.27.0/ExoLauncher-Setup.exe'), 'deleted, so it is never served')
  assert.ok(!lax.objects.has('_fill/launcher/v3.27.0/ExoLauncher-Setup.exe'))
  // A body of another length than GitHub recorded is not even uploaded.
  assert.equal(await fill({ MIRROR: lax }, 'k', { ...asset, size: 3 }, { size: 3, sha256: sha(good) }), 'wrong-size')
  assert.ok(!lax.writes.includes('k'))
})

test('never replace: an installer R2 holds is never copied over, and a fill in progress is not started twice', async () => {
  const mirror = r2()
  mirror.set('launcher/v3.27.0/ExoLauncher-Setup.exe', enc('already here'))
  mirror.metas.set('launcher/v3.27.0/ExoLauncher-Setup.exe', { epoch: String(LAUNCHER_EPOCH) })
  let asked = 0
  globalThis.fetch = async () => { asked++; return new Response('other') }
  const asset = { url: 'https://github.com/x', size: 5 }
  assert.equal(await fill({ MIRROR: mirror }, 'launcher/v3.27.0/ExoLauncher-Setup.exe', asset, { size: 5, sha256: sha(enc('other')) }), 'present')
  assert.equal(mirror.text('launcher/v3.27.0/ExoLauncher-Setup.exe'), 'already here')
  mirror.set('_fill/launcher/v3.27.0/files.pack', JSON.stringify({ at: clock - 1000 }))
  assert.equal(await fill({ MIRROR: mirror }, 'launcher/v3.27.0/files.pack', asset, { size: 5, sha256: sha(enc('other')) }), 'busy')
  assert.equal(asked, 0)
  // A lock left by a run that died is taken over after ten minutes.
  clock += 11 * 60_000
  assert.equal(await fill({ MIRROR: mirror }, 'launcher/v3.27.0/files.pack', asset, { size: 5, sha256: sha(enc('other')) }), 'stored')
})

for (const state of ['same bytes', 'different bytes', 'different size', 'unreadable']) {
  test(`cold /latest with a retained installer: ${state}`, async (t) => {
    const tag = 'v0.1.0'
    const setupKey = `launcher/${tag}/ExoLauncher-Setup.exe`
    const checksumKey = setupKey + '.sha256'
    const mirror = r2()
    use(github({ latest: release(tag), trees: { [tag]: tree(tag.slice(1)) } }))
    const env = { MIRROR: mirror }
    const path = '/v1/launcher/latest'
    const initial = await ask(path, env)
    assert.equal(initial.response.status, 200)
    const retained = mirror.objects.get(setupKey)
    assert.equal(sha(retained), initial.json().checks.setup.sha256)
    await mirror.delete('launcher/latest.json')
    await mirror.delete(checksumKey)
    clock += (CHECK_SECONDS + 1) * 1000
    edge()

    if (state === 'different bytes' || state === 'different size') {
      const installer = Buffer.alloc(retained.length + Number(state === 'different size'), 'X')
      gh.latest = release(tag, { installer })
      gh.etag = '"rel-replaced"'
    } else if (state === 'unreadable') {
      const head = mirror.head
      mirror.head = async (key) => {
        if (key === setupKey) throw new Error('installer HEAD failed')
        return head(key)
      }
    }

    const warn = t.mock.method(console, 'warn', () => {})
    const result = await ask(path, env)
    assert.deepEqual(mirror.objects.get(setupKey), retained)
    if (state === 'same bytes') {
      assert.equal(result.response.status, 200)
      assert.equal(result.json().checks.setup.sha256, sha(retained))
      assert.equal(JSON.parse(mirror.text('launcher/latest.json')).tag, tag)
      assert.equal(mirror.text(checksumKey), sha(retained) + '  ExoLauncher-Setup.exe')
    } else {
      assert.equal(result.response.status, 503)
      assert.equal(result.response.headers.get('cache-control'), 'no-store')
      assert.equal(mirror.objects.has('launcher/latest.json'), false)
      assert.equal(mirror.objects.has(checksumKey), false)
      assert.ok(warn.mock.calls.some(({ arguments: args }) => args.join(' ').includes(setupKey)))
    }
  })
}

test('a current release download returns 503 no-store when GitHub cannot materialize it', async () => {
  const tag = 'v0.1.0'
  const setupName = 'ExoLauncher-0.1.0-Setup.exe'
  const mirror = r2()
  use(github({ latest: release(tag), trees: { [tag]: tree(tag.slice(1)) } }))
  const env = { MIRROR: mirror }
  assert.equal((await ask('/v1/launcher/latest', env)).response.status, 200)
  await mirror.delete(`launcher/${tag}/ExoLauncher-Setup.exe`)
  const fetch = gh.fetch
  const path = `/v1/launcher/download/${tag}/ExoLauncher-Setup.exe`
  await mirror.delete(STATE_KEY)
  for (const site of ['release', 'checksum', 'installer']) {
    clock += (CHECK_SECONDS + 1) * 1000
    edge()
    globalThis.fetch = async (input, init) => {
      const url = String(input)
      const unavailable = site === 'release' ? url.startsWith('https://api.github.com/')
        : url === DL(tag, site === 'checksum' ? setupName + '.sha256' : setupName)
      return unavailable ? new Response(null, { status: 503 }) : fetch(input, init)
    }
    const { response } = await ask(path, env)
    assert.equal(response.status, 503, site)
    assert.equal(response.headers.get('cache-control'), 'no-store', site)
    assert.equal(response.headers.get('retry-after'), null, site)
  }
})

test('a tag the mirror does not know is 404 without a GitHub call, so a scan leaves the promotion budget for /latest', async () => {
  const mirror = r2()
  const state = github({ latest: release('v0.1.0'), trees: { 'v0.1.0': tree('0.1.0') } })
  use(state)
  for (let scan = 0; scan < 3; scan++) {
    for (let i = 0; i < 5; i++) {
      const res = await ask(`/v1/launcher/download/v9.${scan}.${i}/ExoLauncher-Setup.exe`, { MIRROR: mirror })
      assert.equal(res.response.status, 404, 'scan ' + scan + ' tag ' + i)
      assert.equal(res.response.headers.get('cache-control'), 'no-store')
    }
  }
  assert.equal(apiAsks(), 0, 'a tag the mirror does not know never spends GitHub\'s budget')
  assert.ok(!gh.asked.some((a) => a.url.includes('/releases/tags/')), 'no tag lookup was made')

  const latest = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(latest.response.status, 200)
  assert.equal(latest.json().tag, 'v0.1.0')
  assert.equal(apiAsks(), 1, 'one ask for the newest release, the one promotion makes')
  assert.equal(JSON.parse(mirror.text('launcher/latest.json')).tag, 'v0.1.0')

  const before = apiAsks()
  const late = await ask('/v1/launcher/download/v9.9.9/ExoLauncher-Setup.exe', { MIRROR: mirror })
  assert.equal(late.response.status, 404)
  assert.equal(apiAsks(), before)
})

test('missing historical installer, checksum and notes are mirror-only even with a legacy publication record', async (t) => {
  const old = 'v0.1.0'
  const next = 'v0.1.1'
  const mirror = r2()
  const env = { MIRROR: mirror }
  const historical = release(old)
  const state = github({ latest: historical, tags: { [old]: historical }, trees: { [old]: tree('0.1.0'), [next]: tree('0.1.1') } })
  use(state)
  assert.equal((await ask('/v1/launcher/latest', env)).json().tag, old)

  mirror.set(`_published/launcher/${old}.json`, mirror.text('launcher/latest.json'))
  mirror.metas.set(`_published/launcher/${old}.json`, { epoch: String(LAUNCHER_EPOCH) })
  state.latest = release(next)
  state.etag = '"rel-2"'
  clock += (CHECK_SECONDS + 1) * 1000
  edge()
  await ask('/v1/launcher/latest', env)
  assert.equal((await ask('/v1/launcher/latest', env)).json().tag, next)
  assert.deepEqual(mirror.writes.filter((key) => key.startsWith('_published/')), [])

  const log = t.mock.method(console, 'warn', () => {})
  for (const name of ['ExoLauncher-Setup.exe', 'ExoLauncher-Setup.exe.sha256', 'whats-new.json']) {
    const key = `launcher/${old}/${name}`
    const path = `/v1/launcher/download/${old}/${name}`
    const kept = await ask(path, env)
    assert.equal(kept.response.status, 200, key)
    assert.deepEqual(kept.bytes, mirror.objects.get(key), key)
    await mirror.delete(key)
    const before = new Map(mirror.objects)
    const writesBefore = mirror.writes.length
    const asksBefore = state.asked.length

    const missing = await ask(path, env)
    assert.equal(missing.response.status, 404, key)
    assert.equal(missing.response.headers.get('cache-control'), 'no-store', key)
    assert.equal(state.asked.length, asksBefore, key)
    assert.equal(mirror.writes.length, writesBefore, key)
    assert.deepEqual(mirror.objects, before, key)
    assert.deepEqual(JSON.parse(log.mock.calls.at(-1).arguments[0]), { event: 'release-object-missing', tag: old, key })
    mirror.set(key, kept.bytes)
    mirror.metas.set(key, { epoch: String(LAUNCHER_EPOCH) })
  }
})

test('a missing download cannot be filled when the current feed cannot be read', async () => {
  const mirror = r2()
  const state = github({ latest: release('v0.1.0'), trees: { 'v0.1.0': tree('0.1.0') } })
  use(state)
  const get = mirror.get
  mirror.get = async (key, options) => {
    if (key === 'launcher/latest.json') throw new Error('feed is temporarily unavailable')
    return get(key, options)
  }
  const missing = await ask('/v1/launcher/download/v0.1.0/ExoLauncher-Setup.exe', { MIRROR: mirror })
  assert.equal(missing.response.status, 503)
  assert.equal(missing.response.headers.get('cache-control'), 'no-store')
  assert.deepEqual(state.asked, [])
  assert.deepEqual(mirror.writes, [])
})

// ---- byte ranges ----------------------------------------------------------------------------------------------------
function deltaRelease(tag, { packHashIn = 'asset', packBytes = enc('0123456789abcdefghij'), listExtra = {} } = {}) {
  const header = { version: tag.slice(1), pack: packHashIn === 'header' ? { size: packBytes.length, sha256: sha(packBytes) } : undefined, files: [{ path: 'ExoLauncher.exe', size: 9, sha256: 'a'.repeat(64), offset: 0, length: 10 }], ...listExtra }
  return release(tag, {
    delta: {
      'files.json': enc(JSON.stringify(header)),
      'files.pack': packBytes,
      ...(packHashIn === 'asset' ? { 'files.pack.sha256': enc(`${sha(packBytes)}  files.pack`) } : {}),
    },
  })
}

test('the pack from R2 answers one byte range with 206 and Content-Range; a list of ranges gets the whole file; past the end is 416', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  use(github({ latest: deltaRelease('v3.27.0'), trees: { 'v3.27.0': tree('3.27.0') } }))
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.ok(mirror.objects.has('launcher/v3.27.0/files.pack'), 'the promotion copied the pack into R2')
  const before = gh.asked.length
  const part = await ask('/v1/launcher/download/v3.27.0/files.pack', { MIRROR: mirror }, { headers: { range: 'bytes=10-14' } })
  assert.equal(part.response.status, 206)
  assert.equal(new TextDecoder().decode(part.bytes), 'abcde')
  assert.equal(part.response.headers.get('content-range'), 'bytes 10-14/20')
  assert.equal(part.response.headers.get('content-length'), '5')
  assert.equal(gh.asked.length, before, 'ranges come from R2')
  const tail = await ask('/v1/launcher/download/v3.27.0/files.pack', { MIRROR: mirror }, { headers: { range: 'bytes=-3' } })
  assert.equal(tail.response.status, 206)
  assert.equal(tail.response.headers.get('content-range'), 'bytes 17-19/20')
  const many = await ask('/v1/launcher/download/v3.27.0/files.pack', { MIRROR: mirror }, { headers: { range: 'bytes=0-1,5-6' } })
  assert.equal(many.response.status, 200)
  assert.equal(many.bytes.length, 20)
  const past = await ask('/v1/launcher/download/v3.27.0/files.pack', { MIRROR: mirror }, { headers: { range: 'bytes=99-' } })
  assert.equal(past.response.status, 416)
  assert.equal(past.response.headers.get('content-range'), 'bytes */20')
})

test('a range of a pack R2 doesn\'t hold yet is streamed from GitHub\'s asset, and R2 gets the whole pack', async () => {
  const mirror = r2()
  seed(mirror, 'v3.27.0') // the mirror already names the tag (say, promoted by an older Worker), but holds no pack
  const rel = deltaRelease('v3.27.0')
  use(github({ latest: rel, trees: { 'v3.27.0': tree('3.27.0') } }))
  const part = await ask('/v1/launcher/download/v3.27.0/files.pack', { MIRROR: mirror }, { headers: { range: 'bytes=2-4' } })
  assert.equal(part.response.status, 206)
  assert.equal(new TextDecoder().decode(part.bytes), '234')
  assert.equal(part.response.headers.get('content-range'), 'bytes 2-4/20')
  assert.ok(gh.asked.some((a) => a.url === DL('v3.27.0', 'files.pack') && a.range === 'bytes=2-4'))
  assert.equal(mirror.text('launcher/v3.27.0/files.pack'), '0123456789abcdefghij')
  const head = await ask('/v1/launcher/download/v3.27.0/files.json', { MIRROR: mirror }, { method: 'HEAD' })
  assert.equal(head.response.status, 200)
})

// ---- the file-level update in the manifest --------------------------------------------------------------------------
test('a release with files.json and files.pack names both in the manifest, with the pack\'s SHA-256 from files.pack.sha256', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  const rel = deltaRelease('v3.27.0')
  use(github({ latest: rel, trees: { 'v3.27.0': tree('3.27.0') } }))
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  const { json } = await ask('/v1/launcher/latest', { MIRROR: mirror })
  const body = json()
  assert.equal(body.files.filesJson, `${ORIGIN}/v1/launcher/download/v3.27.0/files.json`)
  assert.equal(body.files.filesPack, `${ORIGIN}/v1/launcher/download/v3.27.0/files.pack`)
  assert.deepEqual(body.checks.filesPack, { name: 'files.pack', size: 20, sha256: sha(rel.files['files.pack']) })
  assert.equal(body.checks.filesJson.sha256, sha(rel.files['files.json']))
  // The old client reads at most 4096 bytes of this answer.
  assert.ok(JSON.stringify(body).length < 2048)
  const list = await ask('/v1/launcher/download/v3.27.0/files.json', { MIRROR: mirror })
  assert.equal(list.response.status, 200)
  assert.equal(list.response.headers.get('content-type'), 'application/json; charset=utf-8')
  assert.equal(sha(list.bytes), sha(rel.files['files.json']))
})

test('the pack\'s SHA-256 may come from files.json\'s header instead', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  use(github({ latest: deltaRelease('v3.27.0', { packHashIn: 'header' }), trees: { 'v3.27.0': tree('3.27.0') } }))
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  const body = (await ask('/v1/launcher/latest', { MIRROR: mirror })).json()
  assert.equal(body.checks.filesPack.sha256, sha(enc('0123456789abcdefghij')))
})

test('a pack hash GitHub contradicts, or a files.json for another version, refuses the release; a release without the pair has no delta', async (t) => {
  await t.test('pack hash', async () => {
    edge()
    const mirror = r2()
    seed(mirror, 'v3.26.0')
    const rel = deltaRelease('v3.27.0')
    rel.files['files.pack.sha256'] = enc(`${'0'.repeat(64)}  files.pack`)
    rel.json.assets.find((a) => a.name === 'files.pack.sha256').digest = `sha256:${sha(rel.files['files.pack.sha256'])}`
    rel.json.assets.find((a) => a.name === 'files.pack.sha256').size = rel.files['files.pack.sha256'].length
    use(github({ latest: rel, trees: { 'v3.27.0': tree('3.27.0') } }))
    assert.equal((await ask('/v1/launcher/latest', { MIRROR: mirror })).json().tag, 'v3.26.0')
  })
  await t.test('files.json version', async () => {
    edge()
    const mirror = r2()
    seed(mirror, 'v3.26.0')
    use(github({ latest: deltaRelease('v3.27.0', { listExtra: { version: '3.26.0' } }), trees: { 'v3.27.0': tree('3.27.0') } }))
    assert.equal((await ask('/v1/launcher/latest', { MIRROR: mirror })).json().tag, 'v3.26.0')
  })
  await t.test('only files.json', async () => {
    edge()
    const mirror = r2()
    seed(mirror, 'v3.26.0')
    use(github({ latest: release('v3.27.0', { extra: { 'files.json': enc('{}') } }), trees: { 'v3.27.0': tree('3.27.0') } }))
    await ask('/v1/launcher/latest', { MIRROR: mirror })
    const body = (await ask('/v1/launcher/latest', { MIRROR: mirror })).json()
    assert.equal(body.tag, 'v3.27.0')
    assert.equal(body.files.filesJson, undefined)
    assert.equal(body.checks.filesPack, undefined)
  })
})

test('same-tag delta backfill adds filesJson and filesPack to latest.json', async () => {
  const mirror = r2()
  seed(mirror, 'v3.27.0')
  const rel = deltaRelease('v3.27.0')
  use(github({ latest: rel, trees: { 'v3.27.0': tree('3.27.0') } }))
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  const { json } = await ask('/v1/launcher/latest', { MIRROR: mirror })
  const body = json()
  assert.equal(body.tag, 'v3.27.0')
  assert.equal(body.files.filesJson, `${ORIGIN}/v1/launcher/download/v3.27.0/files.json`)
  assert.equal(body.files.filesPack, `${ORIGIN}/v1/launcher/download/v3.27.0/files.pack`)
  assert.equal(mirror.text('launcher/v3.27.0/files.pack'), '0123456789abcdefghij')
  assert.equal((await mirror.head('launcher/latest.json'))?.customMetadata?.epoch, '2')
})

test('the cron promotes a new release and copies its installer and pack into R2', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  use(github({ latest: deltaRelease('v3.27.0'), trees: { 'v3.27.0': tree('3.27.0') } }))
  const ctx = context()
  // The cache watch shares the tick; its own requests (vendor repos) get GitHub's 404 here and are not this test's concern.
  await worker.scheduled({}, { MIRROR: mirror }, ctx)
  await ctx.settle()
  assert.equal(JSON.parse(mirror.text('launcher/latest.json')).tag, 'v3.27.0')
  assert.equal(sha(mirror.objects.get('launcher/v3.27.0/ExoLauncher-Setup.exe')), sha(enc('installer v3.27.0')))
  assert.equal(mirror.text('launcher/v3.27.0/files.pack'), '0123456789abcdefghij')
})

// ---- what is kept of a release --------------------------------------------------------------------------------------
test('drafts, pre-releases, pre-cutover launcher releases and non-vX.Y.Z tags are never a release; assets off the release\'s own URL are dropped', () => {
  const base = release('v3.27.0').json
  assert.equal(compactRelease({ ...base, draft: true }), null)
  assert.equal(compactRelease({ ...base, prerelease: true }), null)
  assert.equal(compactRelease({ ...base, tag_name: 'v3.27.0-beta' }), null)
  assert.equal(compactRelease({ ...base, published_at: '2026-11-29T23:59:59Z' }), null)
  assert.equal(compactRelease({ ...base, published_at: 'not-a-date' }), null)
  assert.equal(compactRelease({ ...base, published_at: undefined }), null)
  const cutover = compactRelease({ ...base, published_at: LAUNCHER_CUTOVER })
  assert.equal(cutover.tag, 'v3.27.0')
  assert.equal(cutover.epoch, LAUNCHER_EPOCH)
  const moved = compactRelease({ ...base, assets: base.assets.map((a) => ({ ...a, browser_download_url: 'https://example.com/' + a.name })) })
  assert.deepEqual(moved.assets, {})
})

// ---- races and retries ----------------------------------------------------------------------------------------------
test('two promotions at once never move the pointer backwards, and the change list stays the newest one\'s', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  use(github({ latest: release('v3.27.0'), trees: { 'v3.27.0': tree('3.27.0') } }))
  // Another request promotes v3.28.0 between this one's read of the pointer and its write.
  const put = mirror.put
  let raced = false
  mirror.put = async (key, value, options) => {
    if (key === 'launcher/latest.json' && !raced) {
      raced = true
      const newer = JSON.parse(mirror.text('launcher/latest.json'))
      Object.assign(newer, { tag: 'v3.28.0', version: '3.28.0' })
      await put(key, JSON.stringify(newer))
      await put('launcher/CHANGELOG.md', '## 3.28.0 — x\n', { customMetadata: { tag: 'v3.28.0', epoch: String(LAUNCHER_EPOCH) } })
    }
    return put(key, value, options)
  }
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  const { json } = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(json().tag, 'v3.28.0')
  assert.equal(JSON.parse(mirror.text('launcher/latest.json')).tag, 'v3.28.0')
  assert.equal(mirror.text('launcher/CHANGELOG.md'), '## 3.28.0 — x\n')
})

test('an older change list is never written over a newer one\'s', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  mirror.set('launcher/CHANGELOG.md', '## 3.28.0 — x\n')
  mirror.metas.set('launcher/CHANGELOG.md', { tag: 'v3.28.0', epoch: String(LAUNCHER_EPOCH) })
  use(github({ latest: release('v3.27.0'), trees: { 'v3.27.0': tree('3.27.0') } }))
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(JSON.parse(mirror.text('launcher/latest.json')).tag, 'v3.27.0')
  assert.equal(mirror.text('launcher/CHANGELOG.md'), '## 3.28.0 — x\n')
})

test('many cold edges at once ask GitHub once: the others answer with the last release while one holds the lease', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  use(github({ latest: release('v3.26.0') }))
  const answers = await Promise.all(Array.from({ length: 8 }, async () => {
    const ctx = context()
    const response = await worker.fetch(new Request(ORIGIN + '/v1/launcher/latest'), { MIRROR: mirror }, ctx)
    await ctx.settle()
    return (await response.json()).tag
  }))
  assert.deepEqual([...new Set(answers)], ['v3.26.0'])
  assert.equal(apiAsks(), 1)
  assert.ok(!mirror.objects.has('_github/launcher.lease'), 'the lease is released')
  // A lease left by a request that died is taken over after 30 seconds.
  clock += (CHECK_SECONDS + 1) * 1000
  mirror.set('_github/launcher.lease', JSON.stringify({ at: clock }))
  edge()
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(apiAsks(), 1, 'a fresh lease: not asked')
  clock += 31_000
  edge()
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(apiAsks(), 2)
})

test('a changelog whose three promotion writes failed is reconciled on the next cron tick without overwriting newer tags', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  mirror.set('launcher/CHANGELOG.md', '## 3.26.0 — old\n')
  mirror.metas.set('launcher/CHANGELOG.md', { tag: 'v3.26.0' })
  use(github({ latest: release('v3.27.0'), trees: { 'v3.27.0': tree('3.27.0') } }))
  const origPut = mirror.put
  let failChangelog = true
  mirror.put = async (key, value, options) => {
    if (key === 'launcher/CHANGELOG.md' && failChangelog) throw new Error('R2 write failed')
    return origPut(key, value, options)
  }
  await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(JSON.parse(mirror.text('launcher/latest.json')).tag, 'v3.27.0')
  assert.equal(mirror.text('launcher/CHANGELOG.md'), '## 3.26.0 — old\n')
  failChangelog = false
  const tick = context()
  await worker.scheduled({}, { MIRROR: mirror }, tick)
  await tick.settle()
  assert.match(mirror.text('launcher/CHANGELOG.md'), /## 3\.27\.0/)
  // Never overwrite a newer changelog already in R2.
  mirror.set('launcher/CHANGELOG.md', '## 3.28.0 — newer\n')
  mirror.metas.set('launcher/CHANGELOG.md', { tag: 'v3.28.0', epoch: String(LAUNCHER_EPOCH) })
  const tick2 = context()
  await worker.scheduled({}, { MIRROR: mirror }, tick2)
  await tick2.settle()
  assert.equal(mirror.text('launcher/CHANGELOG.md'), '## 3.28.0 — newer\n')
})

test('isGitHubApiUrl only matches exact https://api.github.com host', () => {
  assert.equal(isGitHubApiUrl('https://api.github.com/repos/UhhErix/Exo-Launcher/releases/latest'), true)
  assert.equal(isGitHubApiUrl('https://api.github.com:443/repos/UhhErix/Exo-Launcher/releases/latest'), true)
  assert.equal(isGitHubApiUrl('https://api.github.com.evil.com/repos/UhhErix/Exo-Launcher'), false)
  assert.equal(isGitHubApiUrl('http://api.github.com/repos/UhhErix/Exo-Launcher'), false)
  assert.equal(isGitHubApiUrl('not-a-url'), false)
})

test('supersedes gates launcher by release epoch and never blocks future 3.x or 4.x releases on epoch 2', () => {
  const e2 = (tag) => ({ tag, epoch: LAUNCHER_EPOCH })
  const legacy = (tag) => ({ tag })
  assert.equal(supersedes('v4.1.0', null, 'launcher'), false)
  assert.equal(supersedes(legacy('v4.1.0'), null, 'launcher'), false)
  assert.equal(supersedes(legacy('v3.27.0'), null, 'launcher'), false)
  assert.equal(supersedes(e2('v0.1.0'), null, 'launcher'), true)
  assert.equal(supersedes(e2('v0.1.0'), legacy('v4.1.0'), 'launcher'), true)
  assert.equal(supersedes(e2('v0.1.0'), legacy('v3.27.0'), 'launcher'), true)
  assert.equal(supersedes(legacy('v4.1.0'), e2('v0.1.0'), 'launcher'), false)
  assert.equal(supersedes(legacy('v3.27.0'), e2('v0.1.0'), 'launcher'), false)
  assert.equal(supersedes(legacy('v4.1.0'), e2('v1.0.0'), 'launcher'), false)
  assert.equal(supersedes(e2('v0.1.1'), e2('v0.1.0'), 'launcher'), true)
  assert.equal(supersedes(e2('v0.1.0'), e2('v0.1.1'), 'launcher'), false)
  assert.equal(supersedes(e2('v1.0.0'), e2('v0.9.9'), 'launcher'), true)
  assert.equal(supersedes(e2('v3.0.0'), e2('v2.9.9'), 'launcher'), true)
  assert.equal(supersedes(e2('v4.0.0'), e2('v3.9.9'), 'launcher'), true)
  assert.equal(supersedes(e2('v4.1.0'), e2('v4.0.0'), 'launcher'), true)
  assert.equal(supersedes(e2('v4.2.0'), e2('v0.1.0'), 'launcher'), true)
  assert.equal(supersedes('v1.5.0', null, 'cinema'), false)
  assert.equal(supersedes('v1.5.0', 'v1.4.0', 'cinema'), false)
})

test('empty bucket refuses legacy pre-cutover 4.1.0 promotion via /latest, cron, and /download backfill', async () => {
  const legacy410 = release('v4.1.0', { publishedAt: '2026-11-29T12:00:00Z' })
  const state = github({
    latest: legacy410,
    trees: { 'v4.1.0': tree('4.1.0') },
  })
  use(state)
  const mirror = r2()

  const latest = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(latest.response.status, 503)
  assert.equal(latest.response.headers.get('cache-control'), 'no-store')
  assert.equal(mirror.objects.has('launcher/latest.json'), false)
  assert.equal(mirror.objects.has('launcher/CHANGELOG.md'), false)

  const tick = context()
  await worker.scheduled({}, { MIRROR: mirror }, tick)
  await tick.settle()
  assert.equal(mirror.objects.has('launcher/latest.json'), false)
  assert.equal(mirror.objects.has('launcher/CHANGELOG.md'), false)

  const dl = await ask('/v1/launcher/download/v4.1.0/ExoLauncher-Setup.exe', { MIRROR: mirror })
  assert.equal(dl.response.status, 404)
  assert.equal(dl.response.headers.get('cache-control'), 'no-store')
  assert.equal(mirror.objects.has('launcher/v4.1.0/ExoLauncher-Setup.exe'), false)
  assert.equal(mirror.objects.has('launcher/v4.1.0/ExoLauncher-Setup.exe.sha256'), false)
  assert.ok(!state.asked.some((req) => req.url.includes('/releases/download/v4.1.0/')))
})

test('leftover _github/launcher.json and leftover v4.1.0 R2 artefacts are ignored and never served', async () => {
  const mirror = r2()
  seed(mirror, 'v4.1.0', undefined, { epoch: 1 })
  mirror.set('launcher/CHANGELOG.md', '## 4.1.0 — November 29, 2026\n- Legacy.\n')
  mirror.metas.set('launcher/CHANGELOG.md', { tag: 'v4.1.0' })
  mirror.set(STATE_KEY, JSON.stringify({
    checkedAt: clock,
    etag: '"old-etag"',
    release: { tag: 'v4.1.0', assets: {} },
    ok: true,
  }))
  const legacy410 = release('v4.1.0', { publishedAt: '2026-11-29T12:00:00Z' })
  const state = github({ latest: legacy410, trees: { 'v4.1.0': tree('4.1.0') } })
  use(state)

  const latest = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(latest.response.status, 503)
  assert.equal(latest.response.headers.get('cache-control'), 'no-store')
  assert.equal(state.asked.find((r) => r.url.endsWith('/releases/latest'))?.inm, null)

  const beforeCalls = state.asked.length
  const dl = await ask('/v1/launcher/download/v4.1.0/ExoLauncher-Setup.exe', { MIRROR: mirror })
  assert.equal(dl.response.status, 404)
  assert.equal(dl.response.headers.get('cache-control'), 'no-store')
  const head = await ask('/v1/launcher/download/v4.1.0/ExoLauncher-Setup.exe', { MIRROR: mirror }, { method: 'HEAD' })
  assert.equal(head.response.status, 404)
  const ranged = await ask('/v1/launcher/download/v4.1.0/ExoLauncher-Setup.exe', { MIRROR: mirror }, { headers: { range: 'bytes=9999-' } })
  assert.equal(ranged.response.status, 404)
  const cl = await ask('/v1/launcher/changelog', { MIRROR: mirror })
  assert.equal(cl.response.status, 404)
  assert.equal(cl.response.headers.get('cache-control'), 'no-store')
  assert.equal(state.asked.length, beforeCalls, 'leftover R2 artefacts must not trigger GitHub calls')
})

test('single launcher feed promotes 0.1.0 from an empty mirror with delta files and upgrades through 3.0.0 and 4.2.0', async () => {
  const r010 = deltaRelease('v0.1.0')
  const r011 = release('v0.1.1')
  const r100 = release('v1.0.0')
  const r299 = release('v2.9.9')
  const r300 = release('v3.0.0')
  const r420 = release('v4.2.0')
  const legacy410 = release('v4.1.0', { publishedAt: '2026-11-29T12:00:00Z' })
  const state = github({
    latest: r010,
    trees: {
      'v0.1.0': tree('0.1.0', { changelog: '# Changelog\n\n## 0.1.0 beta — December 1, 2026\n- First beta.\n' }),
      'v0.1.1': tree('0.1.1', { changelog: '# Changelog\n\n## 0.1.1 beta — December 10, 2026\n- Patch.\n' }),
      'v1.0.0': tree('1.0.0', { changelog: '# Changelog\n\n## 1.0.0 — January 1, 2027\n- Stable.\n' }),
      'v2.9.9': tree('2.9.9', { changelog: '# Changelog\n\n## 2.9.9 — January 1, 2028\n- Two.\n' }),
      'v3.0.0': tree('3.0.0', { changelog: '# Changelog\n\n## 3.0.0 — February 1, 2028\n- Three.\n' }),
      'v4.2.0': tree('4.2.0', { changelog: '# Changelog\n\n## 4.2.0 — March 1, 2028\n- Four.\n' }),
      'v4.1.0': tree('4.1.0'),
    },
  })
  use(state)
  const mirror = r2()

  const first = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(first.response.status, 200)
  const body = first.json()
  assert.equal(body.app, 'launcher')
  assert.equal(body.tag, 'v0.1.0')
  assert.equal(body.version, '0.1.0')
  assert.equal(body.epoch, LAUNCHER_EPOCH)
  assert.equal(body.files.setup, `${ORIGIN}/v1/launcher/download/v0.1.0/ExoLauncher-Setup.exe`)
  assert.equal(body.files.filesJson, `${ORIGIN}/v1/launcher/download/v0.1.0/files.json`)
  assert.equal(body.files.filesPack, `${ORIGIN}/v1/launcher/download/v0.1.0/files.pack`)
  assert.match(mirror.text('launcher/CHANGELOG.md'), /## 0\.1\.0 beta/)
  assert.equal(mirror.metas.get('launcher/CHANGELOG.md')?.epoch, String(LAUNCHER_EPOCH))

  state.latest = legacy410
  state.etag = '"rel-retired"'
  clock += (CHECK_SECONDS + 1) * 1000
  edge()
  const blocked = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(blocked.json().tag, 'v0.1.0')

  for (const [next, etag] of [[r011, '"rel-2"'], [r100, '"rel-3"'], [r299, '"rel-4"'], [r300, '"rel-5"'], [r420, '"rel-6"']]) {
    state.latest = next
    state.etag = etag
    clock += (CHECK_SECONDS + 1) * 1000
    edge()
    await ask('/v1/launcher/latest', { MIRROR: mirror })
    const res = await ask('/v1/launcher/latest', { MIRROR: mirror })
    assert.equal(res.response.status, 200)
    assert.equal(res.json().tag, next.tag)
    assert.equal(res.json().epoch, LAUNCHER_EPOCH)
  }
})

test('single launcher feed promotes 0.1.0 over a leftover 4.x latest.json, CHANGELOG.md and _github state', async () => {
  const mirror = r2()
  seed(mirror, 'v4.1.0', undefined, { epoch: 1 })
  mirror.set('launcher/CHANGELOG.md', '## 4.1.0 — November 29, 2026\n- Legacy.\n')
  mirror.metas.set('launcher/CHANGELOG.md', { tag: 'v4.1.0' })
  mirror.set(STATE_KEY, JSON.stringify({ checkedAt: clock, etag: '"legacy"', release: { tag: 'v4.1.0', assets: {} }, ok: true }))
  const r010 = deltaRelease('v0.1.0')
  use(github({
    latest: r010,
    trees: {
      'v0.1.0': tree('0.1.0', { changelog: '# Changelog\n\n## 0.1.0 beta — December 1, 2026\n- First beta.\n' }),
    },
  }))

  const res = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(res.response.status, 200)
  const body = res.json()
  assert.equal(body.app, 'launcher')
  assert.equal(body.tag, 'v0.1.0')
  assert.equal(body.epoch, LAUNCHER_EPOCH)
  assert.equal(body.files.filesJson, `${ORIGIN}/v1/launcher/download/v0.1.0/files.json`)
  assert.equal(body.files.filesPack, `${ORIGIN}/v1/launcher/download/v0.1.0/files.pack`)
  const stored = JSON.parse(mirror.text('launcher/latest.json'))
  assert.equal(stored.tag, 'v0.1.0')
  assert.equal(stored.epoch, LAUNCHER_EPOCH)
  assert.match(mirror.text('launcher/CHANGELOG.md'), /## 0\.1\.0 beta/)
  assert.equal(mirror.metas.get('launcher/CHANGELOG.md')?.tag, 'v0.1.0')
  assert.equal(mirror.metas.get('launcher/CHANGELOG.md')?.epoch, String(LAUNCHER_EPOCH))
  const cl = await ask('/v1/launcher/changelog', { MIRROR: mirror })
  assert.equal(cl.response.status, 200)
})

test('a failed latest-pointer write cannot authorize a missing installer, even with a staged checksum', async () => {
  const mirror = r2()
  const current = 'v0.1.0'
  const candidate = 'v0.1.1'
  const next = 'v0.1.2'
  const releases = Object.fromEntries([current, candidate, next].map((tag) => [tag, release(tag)]))
  const trees = Object.fromEntries(Object.keys(releases).map((tag) => [tag, tree(tag.slice(1))]))
  const state = github({ latest: releases[current], tags: releases, trees })
  const env = { MIRROR: mirror }
  use(state)
  const updateUpstream = (tag) => {
    state.latest = releases[tag]
    state.etag = `"rel-${tag}"`
    clock += (CHECK_SECONDS + 1) * 1000
    edge()
  }

  assert.equal((await ask('/v1/launcher/latest', env)).json().tag, current)
  updateUpstream(candidate)
  const put = mirror.put
  mirror.put = (key, value, options) => key === 'launcher/latest.json' ? Promise.resolve(null) : put(key, value, options)
  await ask('/v1/launcher/latest', env)
  mirror.put = put
  assert.equal(JSON.parse(mirror.text('launcher/latest.json')).tag, current)
  assert.ok(await mirror.head(`launcher/${candidate}/ExoLauncher-Setup.exe.sha256`))

  const miss = async () => {
    const before = state.asked.length
    const writesBefore = mirror.writes.length
    const download = await ask(`/v1/launcher/download/${candidate}/ExoLauncher-Setup.exe`, env)
    assert.equal(download.response.status, 404)
    assert.equal(download.response.headers.get('cache-control'), 'no-store')
    assert.equal(state.asked.length, before)
    assert.equal(mirror.writes.length, writesBefore)
  }
  await miss()
  updateUpstream(next)
  await ask('/v1/launcher/latest', env)
  assert.equal((await ask('/v1/launcher/latest', env)).json().tag, next)
  await miss()
})

const retainedPairs = [
  { list: 'files.json', pack: 'files.pack', listPart: 'filesJson', packPart: 'filesPack' },
  { list: 'delta.exopack.sig', pack: 'delta.exopack', listPart: 'deltaSig', packPart: 'deltaPack' },
  { list: 'full.exopack.sig', pack: 'full.exopack', listPart: 'fullSig', packPart: 'fullPack' },
]

for (const { list, pack, listPart, packPart } of retainedPairs) {
  test(`a promotion retry refuses a new pack with a mismatched retained ${list}`, async (t) => {
    const tag = 'v0.1.1'
    const old = 'v0.1.0'
    const listKey = `launcher/${tag}/${list}`
    const mirror = r2()
    seed(mirror, old)
    const pointer = mirror.text('launcher/latest.json')
    const variant = (n) => {
      const bytes = enc(`pack ${n}`)
      return release(tag, { extra: {
        [pack]: bytes,
        [list]: list === 'files.json'
          ? enc(JSON.stringify({ version: tag.slice(1), pack: { sha256: sha(bytes), size: bytes.length }, files: [] }))
          : new Uint8Array(64).fill(n),
      } })
    }
    const first = variant(1)
    const state = github({ latest: first, trees: { [tag]: tree(tag.slice(1)) } })
    use(state)
    const env = { MIRROR: mirror }
    const poll = () => ask('/v1/launcher/latest', env)
    const put = mirror.put
    let blocked = 0
    mirror.put = async (key, bytes, options) => {
      if (key === 'launcher/latest.json') {
        blocked++
        return null
      }
      return put(key, bytes, options)
    }
    assert.equal((await poll()).json().tag, old)
    assert.equal(blocked, 3)
    assert.equal(mirror.text('launcher/latest.json'), pointer)
    assert.deepEqual(mirror.objects.get(listKey), first.files[list])
    mirror.put = put

    const setCandidate = (candidate, etag) => {
      state.latest = candidate
      state.etag = etag
      clock += (CHECK_SECONDS + 1) * 1000
      edge()
    }
    const warnings = t.mock.method(console, 'warn', () => {})
    setCandidate(variant(2), '"changed-pack"')
    await poll()
    assert.equal(mirror.text('launcher/latest.json'), pointer)
    assert.equal((await poll()).json().tag, old)
    assert.ok(warnings.mock.calls.some(({ arguments: args }) => String(args[0]).includes(listKey)), 'refusal names the retained key')
    assert.deepEqual(mirror.objects.get(listKey), first.files[list])

    setCandidate(first, '"original-pack"')
    await poll()
    const advertised = (await poll()).json()
    assert.equal(advertised.tag, tag)
    for (const [part, name] of [[listPart, list], [packPart, pack]]) {
      const download = await ask(new URL(advertised.files[part]).pathname, env)
      assert.equal(download.response.status, 200)
      assert.deepEqual(download.bytes, first.files[name])
      assert.equal(sha(download.bytes), advertised.checks[part].sha256)
      if (name === 'files.json') assert.equal(download.json().pack.sha256, advertised.checks[packPart].sha256)
    }
  })
}

test('a prune marker rejects downloads before the publisher finishes deleting archived files', async () => {
  const mirror = r2()
  const old = 'v0.1.0'
  seed(mirror, old)
  seed(mirror, 'v0.1.1')
  await mirror.put(`_pruned/launcher/${old}.json`, '{}')
  const state = github({ tags: { [old]: release(old) }, trees: { [old]: tree('0.1.0') } })
  use(state)

  const prefix = `launcher/${old}/`
  await mirror.delete(`${prefix}ExoLauncher-Setup.exe`)
  for (const file of ['ExoLauncher-Setup.exe', 'ExoLauncher-Setup.exe.sha256', 'whats-new.json']) {
    const denied = await ask(`/v1/launcher/download/${old}/${file}`, { MIRROR: mirror })
    assert.equal(denied.response.status, 404)
  }
  assert.equal(state.asked.length, 0)
  assert.equal(await mirror.head(`${prefix}ExoLauncher-Setup.exe`), null)
})

test('manual publishing can verify mirrored files before writing latest, without a GitHub fallback', async () => {
  const mirror = r2()
  seed(mirror, 'v0.1.0')
  mirror.delete('launcher/latest.json')
  const available = release('v0.1.0')
  use(github({ latest: available, trees: { 'v0.1.0': tree('0.1.0') } }))

  for (const file of ['ExoLauncher-Setup.exe', 'ExoLauncher-Setup.exe.sha256', 'whats-new.json']) {
    const verified = await ask(`/v1/launcher/download/v0.1.0/${file}`, { MIRROR: mirror })
    assert.equal(verified.response.status, 200)
    assert.equal(sha(verified.bytes), sha(mirror.objects.get(`launcher/v0.1.0/${file}`)))
  }
  mirror.delete('launcher/v0.1.0/ExoLauncher-Setup.exe.sha256')
  const missing = await ask('/v1/launcher/download/v0.1.0/ExoLauncher-Setup.exe.sha256', { MIRROR: mirror })
  assert.equal(missing.response.status, 404)
  assert.equal(gh.asked.length, 0)
})

test('probing absent optional files across historical promoted tags and cold edges does not drain the GitHub API budget', async () => {
  const mirror = r2()
  const tags = ['v0.1.0', 'v0.1.1', 'v0.1.2', 'v0.1.3', 'v0.1.4']
  const rels = Object.fromEntries(tags.map((t) => [t, release(t)]))
  const trees = Object.fromEntries(tags.map((t) => [t, tree(t.slice(1))]))
  const state = github({ latest: rels['v0.1.0'], tags: rels, trees })
  use(state)

  for (let i = 0; i < tags.length; i++) {
    state.latest = rels[tags[i]]
    state.etag = `"rel-${i}"`
    if (i > 0) {
      clock += (CHECK_SECONDS + 1) * 1000
      edge()
    }
    await ask('/v1/launcher/latest', { MIRROR: mirror })
    assert.equal((await ask('/v1/launcher/latest', { MIRROR: mirror })).json().tag, tags[i])
  }

  const beforeHistoricalProbes = apiAsks()
  for (let round = 0; round < 3; round++) {
    clock += (CHECK_SECONDS + 1) * 1000
    edge()
    for (const oldTag of tags.slice(0, -1)) {
      for (const opt of ['delta.exopack', 'full.exopack', 'files.pack']) {
        const res = await ask(`/v1/launcher/download/${oldTag}/${opt}`, { MIRROR: mirror })
        assert.equal(res.response.status, 404)
      }
    }
  }
  assert.equal(apiAsks(), beforeHistoricalProbes)

  const beforeCurrentProbes = apiAsks()
  for (let colo = 0; colo < 4; colo++) {
    edge()
    const d1 = await ask('/v1/launcher/download/v0.1.4/delta.exopack', { MIRROR: mirror })
    const d2 = await ask('/v1/launcher/download/v0.1.4/full.exopack', { MIRROR: mirror })
    assert.equal(d1.response.status, 404)
    assert.equal(d2.response.status, 404)
  }
  assert.ok(apiAsks() - beforeCurrentProbes <= 1)
})

test('a missing installer requires a readable pointer before it can be treated as historical', async () => {
  const mirror = r2()
  const old = release('v0.1.1')
  const state = github({ latest: old, tags: { [old.tag]: old } })
  use(state)
  const path = '/v1/launcher/download/v0.1.1/ExoLauncher-Setup.exe'
  mirror.set('launcher/latest.json', '{invalid json')
  for (const method of ['GET', 'HEAD']) {
    const { response } = await ask(path, { MIRROR: mirror }, { method })
    assert.equal(response.status, 503, method)
    assert.equal(response.headers.get('cache-control'), 'no-store', method)
  }
  assert.equal(state.asked.length, 0)

  seed(mirror, 'v0.1.2')
  for (const method of ['GET', 'HEAD']) {
    const { response } = await ask(path, { MIRROR: mirror }, { method })
    assert.equal(response.status, 404, method)
    assert.equal(response.headers.get('cache-control'), 'no-store', method)
  }
  assert.equal(state.asked.length, 0)
})

test('invalid UTF-8 in release metadata becomes a validation refusal across materialize, latest, cron, and download fallback', async () => {
  const { materialize: materializeRelease } = await import('../src/github.js')
  const badUtf8 = new Uint8Array([0xff, 0xfe, 0xfd])

  const mirror = r2()
  seed(mirror, 'v0.1.0')

  const badShaRel = release('v0.1.1')
  badShaRel.files['ExoLauncher-0.1.1-Setup.exe.sha256'] = badUtf8
  badShaRel.json.assets.find((a) => a.name === 'ExoLauncher-0.1.1-Setup.exe.sha256').size = badUtf8.byteLength
  badShaRel.json.assets.find((a) => a.name === 'ExoLauncher-0.1.1-Setup.exe.sha256').digest = `sha256:${sha(badUtf8)}`

  const state = github({
    latest: badShaRel,
    tags: { 'v0.1.0': release('v0.1.0'), 'v0.1.1': badShaRel },
    trees: { 'v0.1.0': tree('0.1.0'), 'v0.1.1': tree('0.1.1') },
  })
  use(state)

  const matBadSha = await materializeRelease({ tag: 'v0.1.1', epoch: LAUNCHER_EPOCH, assets: Object.fromEntries(badShaRel.json.assets.map((a) => [a.name, { size: a.size, sha256: a.digest.slice(7), url: a.browser_download_url }])) }, { MIRROR: mirror })
  assert.ok(matBadSha.error)

  const afterInvalidChecksum = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(afterInvalidChecksum.response.status, 200)
  assert.equal(afterInvalidChecksum.json().tag, 'v0.1.0')
  assert.equal(await mirror.head('launcher/v0.1.1/ExoLauncher-Setup.exe.sha256'), null)

  mirror.delete('launcher/v0.1.0/ExoLauncher-Setup.exe')
  const prevFetch = globalThis.fetch
  globalThis.fetch = async (input, init) => {
    const url = String(input)
    if (url.endsWith('/v0.1.0/apps/launcher/VERSION')) return new Response(badUtf8, { status: 200 })
    if (url.endsWith('/v0.1.1/apps/launcher/CHANGELOG.md')) return new Response(badUtf8, { status: 200 })
    return prevFetch(input, init)
  }

  const dlRes = await ask('/v1/launcher/download/v0.1.0/ExoLauncher-Setup.exe', { MIRROR: mirror })
  assert.equal(dlRes.response.status, 503)
  assert.equal(dlRes.response.headers.get('cache-control'), 'no-store')

  state.latest = release('v0.1.1')
  state.etag = '"rel-bad-cl"'
  clock += (CHECK_SECONDS + 1) * 1000
  edge()
  const latestRes = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(latestRes.response.status, 200)
  assert.equal(latestRes.json().tag, 'v0.1.0')
  const tick = context()
  await worker.scheduled({}, { MIRROR: mirror }, tick)
  await tick.settle()
  assert.equal(JSON.parse(mirror.text('launcher/latest.json')).tag, 'v0.1.0')
  assert.equal(await mirror.head('launcher/v0.1.1/ExoLauncher-Setup.exe'), null)
})
test('warm-edge misses serve the verified R2 manifest immediately while a coalesced background task promotes and separate stage timings are reported', async () => {
  const mirror = r2()
  seed(mirror, 'v0.1.0')
  const r010 = release('v0.1.0')
  const r011 = release('v0.1.1')
  const state = github({
    latest: r010,
    tags: { 'v0.1.0': r010, 'v0.1.1': r011 },
    trees: { 'v0.1.0': tree('0.1.0'), 'v0.1.1': tree('0.1.1') },
  })
  use(state)

  const cold = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(cold.response.status, 200)
  assert.equal(cold.json().tag, 'v0.1.0')
  const coldTiming = cold.response.headers.get('server-timing') ?? ''
  for (const stage of ['edge-hit', 'release-cache', 'r2', 'github', 'binary-fill']) {
    assert.match(coldTiming, new RegExp(`\\b${stage};dur=`))
  }

  const hit = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(hit.response.status, 200)
  assert.match(hit.response.headers.get('server-timing') ?? '', /edge-hit;dur=[0-9.]+;desc="hit"/)

  state.latest = r011
  state.etag = '"rel-011-bg"'
  clock += (CHECK_SECONDS + 1) * 1000

  let releaseGate
  const gate = new Promise((resolve) => { releaseGate = resolve })
  const baseFetch = globalThis.fetch
  globalThis.fetch = async (input, init) => {
    await gate
    return baseFetch(input, init)
  }

  const contexts = Array.from({ length: 6 }, () => context())
  const foregroundAnswers = await Promise.all(
    contexts.map((ctx) => worker.fetch(new Request(ORIGIN + '/v1/launcher/latest'), { MIRROR: mirror }, ctx)),
  )
  for (const res of foregroundAnswers) {
    assert.equal(res.status, 200)
    const body = await res.json()
    assert.equal(body.tag, 'v0.1.0')
    assert.match(res.headers.get('server-timing') ?? '', /github;dur=0(\.0+)?\b/)
  }

  const asksBeforeGate = apiAsks()
  releaseGate()
  await Promise.all(contexts.map((ctx) => ctx.settle()))
  globalThis.fetch = baseFetch

  assert.equal(apiAsks() - asksBeforeGate, 1)
  assert.equal(JSON.parse(mirror.text('launcher/latest.json')).tag, 'v0.1.1')
  assert.equal(sha(mirror.objects.get('launcher/v0.1.1/ExoLauncher-Setup.exe')), sha(enc('installer v0.1.1')))

  const afterBg = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(afterBg.response.status, 200)
  assert.equal(afterBg.json().tag, 'v0.1.1')
})
test('an R2 outage serves the digest-valid edge answer only within its original TTL', async () => {
  const mirror = r2()
  seed(mirror, 'v0.1.0')
  const state = github({})
  state.down = true
  use(state)
  const env = { MIRROR: mirror }
  const path = '/v1/launcher/latest'
  const put = globalThis.caches.default.put
  let puts = 0
  globalThis.caches.default.put = async (...args) => {
    puts++
    return put(...args)
  }
  const initial = await ask(path, env)
  assert.equal(initial.response.status, 200)
  const validator = initial.response.headers.get('etag')
  const get = mirror.get
  const initialPuts = puts
  mirror.get = async () => { throw new Error('R2 temporarily unavailable') }
  const upstreamCalls = state.asked.length

  const cached = await ask(path, env)
  assert.equal(cached.response.status, 200)
  assert.deepEqual(cached.bytes, initial.bytes)
  const conditional = await ask(path, env, { headers: { 'if-none-match': validator } })
  assert.equal(conditional.response.status, 304)
  assert.equal(conditional.response.headers.get('etag'), validator)
  assert.equal(conditional.bytes.length, 0)
  assert.equal(state.asked.length, upstreamCalls)
  assert.equal(puts, initialPuts)

  const started = clock
  clock = started + 59_000
  assert.equal((await ask(path, env)).response.status, 200)
  mirror.get = async (key, options) => {
    if (key !== 'launcher/latest.json') return get(key, options)
    clock += 2_000
    throw new Error('R2 failed after the edge entry expired')
  }
  for (const init of [{}, { headers: { 'if-none-match': validator } }, { method: 'HEAD' }]) {
    clock = started + 59_000
    const expired = await ask(path, env, init)
    assert.equal(expired.response.status, 503, JSON.stringify(init))
    assert.equal(expired.response.headers.get('cache-control'), 'no-store', JSON.stringify(init))
  }
  assert.equal(puts, initialPuts)
  assert.equal(state.asked.length, upstreamCalls)

  const key = new Request(`${ORIGIN}${path}?schema=5`)
  await globalThis.caches.default.put(key, new Response(initial.bytes, {
    headers: { 'cache-control': 'public, max-age=60', etag: '"launcher-e2-v0.1.0"' },
  }))
  assert.equal((await ask(path, env)).response.status, 503, 'a tag-only validator is never reused during an outage')

  mirror.get = get
  for (const replacement of ['{invalid json', null]) {
    seed(mirror, 'v0.1.0')
    assert.equal((await ask(path, env)).response.status, 200)
    if (replacement === null) await mirror.delete('launcher/latest.json')
    else mirror.set('launcher/latest.json', replacement)
    const invalid = await ask(path, env, { headers: { 'if-none-match': validator } })
    assert.equal(invalid.response.status, 503, 'a successful R2 read invalidates the old edge entry')
    mirror.get = async () => { throw new Error('R2 temporarily unavailable') }
    assert.equal((await ask(path, env)).response.status, 503, 'an entry invalidated by a successful read cannot be reused')
    mirror.get = get
  }
})

test('cron same-tag delta backfill within the 60s edge TTL invalidates stale cached validator, and upstream 304 records ok true', async () => {
  const mirror = r2()
  const baseRel = release('v0.1.0')
  const tagsMap = { 'v0.1.0': baseRel }
  const state = github({
    latest: baseRel,
    tags: tagsMap,
    trees: { 'v0.1.0': tree('0.1.0') },
  })
  use(state)

  const initial = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(initial.response.status, 200)
  const preBackfillEtag = initial.response.headers.get('etag')
  assert.equal(initial.json().files.filesJson, undefined)
  assert.equal(JSON.parse(mirror.text(STATE_KEY)).ok, true)

  clock += (CHECK_SECONDS + 1) * 1000
  edge()
  const revalUpstream = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(revalUpstream.response.status, 200)
  const refreshedState = JSON.parse(mirror.text(STATE_KEY))
  assert.equal(refreshedState.ok, true)
  assert.equal(refreshedState.checkedAt, clock)
  assert.equal(state.asked.filter((entry) => entry.url.endsWith('/releases/latest')).at(-1).inm, state.etag)

  const cachedStore = edge()
  const preCron = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(preCron.response.status, 200)
  assert.equal(preCron.json().files.filesJson, undefined)
  assert.ok(cachedStore.size >= 1)

  const withDelta = deltaRelease('v0.1.0')
  state.latest = withDelta
  tagsMap['v0.1.0'] = withDelta
  state.etag = '"rel-010-delta"'
  clock += (CHECK_SECONDS + 1) * 1000
  cachedStore.delete('https://exo-updates.internal/github/launcher?v=2')

  const preBackfillCached = cachedStore.get(`${ORIGIN}/v1/launcher/latest?schema=5`)
  cachedStore.set(`${ORIGIN}/v1/launcher/latest?schema=5`, { response: preBackfillCached.response, expires: clock + 60_000 })

  const tick = context()
  await worker.scheduled({}, { MIRROR: mirror }, tick)
  await tick.settle()
  assert.ok(JSON.parse(mirror.text('launcher/latest.json')).files.filesJson)

  const afterCron = await ask('/v1/launcher/latest', { MIRROR: mirror }, { headers: { 'if-none-match': preBackfillEtag } })
  assert.equal(afterCron.response.status, 200)
  assert.ok(afterCron.json().files.filesJson)
  assert.ok(afterCron.json().files.filesPack)
})

test('a cold edge returns the verified manifest while its first GitHub fetch is blocked', async () => {
  const mirror = r2()
  seed(mirror, 'v0.1.0')
  use(github({ latest: release('v0.1.1'), trees: { 'v0.1.1': tree('0.1.1') } }))
  const baseFetch = globalThis.fetch
  let releaseGitHub
  const blocked = new Promise((resolve) => { releaseGitHub = resolve })
  globalThis.fetch = async (input, init) => {
    await blocked
    return baseFetch(input, init)
  }
  const ctx = context()
  const response = worker.fetch(new Request(ORIGIN + '/v1/launcher/latest'), { MIRROR: mirror }, ctx)
  try {
    const result = await Promise.race([response, new Promise((resolve) => setTimeout(resolve, 150, null))])
    assert.ok(result, 'the foreground response must not need a GitHub response')
    assert.equal(result.status, 200)
    assert.equal((await result.json()).tag, 'v0.1.0')
  } finally {
    releaseGitHub()
    await response
    await ctx.settle()
  }
  assert.equal((await ask('/v1/launcher/latest', { MIRROR: mirror })).json().tag, 'v0.1.1')
})

test('a poll that cannot promote answers with the pointer another request published meanwhile', async () => {
  const mirror = r2()
  use(github({ latest: null }))
  const get = mirror.get
  let read = 0
  mirror.get = async (key, options) => {
    const seen = await get(key, options)
    if (key === 'launcher/latest.json' && ++read === 1) {
      seed(mirror, 'v3.27.0')
    }
    return seen
  }
  const { response, json } = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(response.status, 200)
  assert.equal(json().tag, 'v3.27.0', 'the answer is what is published, not the copy read before another promote')
})

for (const conditional of [false, true]) {
  test(`a ${conditional ? 'conditional' : 'plain'} poll with an existing pointer serves and caches a concurrent publication`, async () => {
    const mirror = r2()
    seed(mirror, 'v3.26.0')
    use(github({ latest: null }))
    const env = { MIRROR: mirror }
    const path = '/v1/launcher/latest'
    const old = await ask(path, env)
    assert.equal(old.json().tag, 'v3.26.0')
    const stored = edge()
    const get = mirror.get
    let reads = 0
    mirror.get = async (key, options) => {
      const seen = await get(key, options)
      if (key === 'launcher/latest.json' && ++reads === 1) seed(mirror, 'v3.27.0')
      return seen
    }
    const init = conditional ? { headers: { 'if-none-match': old.response.headers.get('etag') } } : {}
    const { response, json } = await ask(path, env, init)
    assert.equal(response.status, 200)
    assert.equal(json().tag, 'v3.27.0')
    const kept = stored.get(`${ORIGIN}${path}?schema=5`)
    assert.ok(kept, 'the new edge caches its response')
    assert.equal((await kept.response.clone().json()).tag, 'v3.27.0')
  })
}

test('a cron that loses the GitHub check to a download promotes the release the holder records, asking GitHub once', async () => {
  const mirror = r2()
  seed(mirror, 'v3.26.0')
  mirror.objects.delete('launcher/v3.26.0/ExoLauncher-Setup.exe.sha256')
  const state = github({
    latest: release('v3.27.0'),
    tags: { 'v3.26.0': release('v3.26.0') },
    trees: { 'v3.26.0': tree('3.26.0'), 'v3.27.0': tree('3.27.0') },
  })
  const answer = state.fetch
  let open
  const gate = new Promise((resolve) => { open = resolve })
  state.fetch = async (input, init) => {
    if (String(input) === `https://api.github.com/repos/${REPO}/releases/latest`) await gate
    return answer(input, init)
  }
  use(state)
  const lost = Promise.withResolvers()
  const put = mirror.put
  mirror.put = async (key, bytes, options) => {
    const written = await put(key, bytes, options)
    if (key === '_github/launcher.lease' && !written) lost.resolve()
    return written
  }
  const ctx = context()
  const download = worker.fetch(new Request(ORIGIN + '/v1/launcher/download/v3.26.0/ExoLauncher-Setup.exe.sha256'), { MIRROR: mirror }, ctx)
  for (let i = 0; i < 200 && !mirror.objects.has('_github/launcher.lease'); i++) await new Promise((resolve) => setTimeout(resolve, 1))
  assert.ok(mirror.objects.has('_github/launcher.lease'), 'the download holds the lease')
  const tick = context()
  const cron = worker.scheduled({}, { MIRROR: mirror }, tick)
  await lost.promise
  open()
  assert.equal((await download).status, 200)
  await cron
  await ctx.settle()
  await tick.settle()
  assert.ok(mirror.text('launcher/latest.json'), 'the cron promoted the release the holder recorded')
  assert.equal(JSON.parse(mirror.text('launcher/latest.json')).tag, 'v3.27.0')
  assert.equal(mirror.text('launcher/CHANGELOG.md')?.includes('## 3.27.0'), true)
  const latest = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(latest.response.status, 200)
  assert.equal(latest.json().tag, 'v3.27.0')
  assert.equal(state.asked.filter((a) => a.url === `https://api.github.com/repos/${REPO}/releases/latest`).length, 1, 'the lease loser did not ask GitHub again')
  assert.equal(mirror.writes.filter((key) => key === 'launcher/latest.json').length, 1, 'the pointer was promoted once, not twice')
  assert.ok(!mirror.objects.has('_github/launcher.lease'), 'the lease is released')
})

for (const source of ['cold poll', 'background refresh', 'cron']) {
  test(`a ${source} promotion superseded during its changelog write fills its advertised installer`, async () => {
    const mirror = r2()
    if (source === 'background refresh') seed(mirror, 'v3.26.0')
    const first = release('v3.27.0')
    const state = github({
      latest: first,
      tags: { [first.tag]: first },
      trees: { 'v3.27.0': tree('3.27.0'), 'v3.28.0': tree('3.28.0') },
    })
    use(state)

    let atChangelog
    const paused = new Promise((resolve) => { atChangelog = resolve })
    let releaseChangelog
    const held = new Promise((resolve) => { releaseChangelog = resolve })
    const origPut = mirror.put
    let gatedOnce = false
    mirror.put = async (key, value, options) => {
      if (key === 'launcher/CHANGELOG.md' && !gatedOnce) {
        gatedOnce = true
        atChangelog()
        await held
      }
      return origPut(key, value, options)
    }

    const edgeA = edge()
    const env = { MIRROR: mirror }
    const startCron = async () => {
      const tick = context()
      await worker.scheduled({}, env, tick)
      await tick.settle()
    }
    const promotion = source === 'cron' ? startCron() : ask('/v1/launcher/latest', env)
    await Promise.race([paused, promotion.then(() => { throw new Error('the first promotion never reached the changelog write') })])
    const edgeB = edge()
    const reader = context()
    const poll = () => worker.fetch(new Request(ORIGIN + '/v1/launcher/latest'), env, reader)
    let advertised
    try {
      assert.equal(JSON.parse(mirror.text('launcher/latest.json')).tag, 'v3.27.0')
      const observed = await poll()
      assert.equal(observed.status, 200)
      advertised = await observed.json()
      assert.equal(advertised.tag, 'v3.27.0')
      assert.equal(await mirror.head('launcher/v3.27.0/ExoLauncher-Setup.exe'), null)

      state.latest = release('v3.28.0')
      state.etag = '"rel-2"'
      await mirror.delete(STATE_KEY)
      await startCron()
      const pollB = await poll()
      assert.equal(pollB.status, 200)
      assert.equal((await pollB.json()).tag, 'v3.28.0')
      assert.ok(edgeB.has(`${ORIGIN}/v1/launcher/latest?schema=5`))
    } finally {
      releaseChangelog()
    }
    const resA = await promotion
    await reader.settle()
    if (source === 'cold poll') {
      assert.equal(resA.response.status, 200)
      assert.equal(resA.json().tag, 'v3.28.0')
    }
    if (source !== 'cron') {
      const cachedA = await edgeA.get(`${ORIGIN}/v1/launcher/latest?schema=5`).response.clone().json()
      assert.equal(cachedA.tag, 'v3.28.0')
    }
    const before = state.asked.length
    const download = await ask(new URL(advertised.files.setup).pathname, { MIRROR: mirror })
    assert.equal(download.response.status, 200)
    assert.equal(sha(download.bytes), advertised.checks.setup.sha256)
    assert.equal(state.asked.length, before, 'the superseded URL is served from R2 without consulting GitHub')
  })
}

for (const [fault, badRead] of [
  ['unreadable body', (object) => ({ ...object, json: async () => { throw new SyntaxError('bad R2 body') } })],
  ['non-200 object', (object) => ({ ...object, status: 502 })],
  ['invalid manifest', (object) => ({ ...object, json: async () => ({ tag: 'v4.0.0', schema: 2, files: {} }) })],
  ['invalid tag', (object) => ({ ...object, json: async () => ({ tag: 'bad' }) })],
  ['GET exception', () => { throw new Error('comparison GET failed') }],
]) {
  test(`a two-poller comparison with ${fault} never rolls back a newer pointer`, async () => {
    const key = 'launcher/latest.json'
    const mirror = r2()
    const state = github({
      latest: release('v4.0.1'),
      trees: { 'v4.0.1': tree('4.0.1'), 'v4.0.2': tree('4.0.2') },
    })
    use(state)

    const comparison = Promise.withResolvers()
    const held = Promise.withResolvers()
    let pointerReads = 0
    const mirrorA = {
      ...mirror,
      async get(name, options) {
        if (name === key && ++pointerReads === 2) {
          comparison.resolve()
          await held.promise
          return badRead(await mirror.get(name, options))
        }
        return mirror.get(name, options)
      },
    }

    edge()
    const pollA = ask('/v1/launcher/latest', { MIRROR: mirrorA })
    try {
      await comparison.promise
      edge()
      state.latest = release('v4.0.2')
      state.etag = '"rel-2"'
      await mirror.delete(STATE_KEY)
      const pollB = await ask('/v1/launcher/latest', { MIRROR: mirror })
      assert.equal(pollB.response.status, 200)
      assert.equal(pollB.json().tag, 'v4.0.2')
    } finally {
      held.resolve()
    }
    const poll = await pollA
    assert.equal(JSON.parse(mirror.text(key)).tag, 'v4.0.2')
    assert.equal(mirror.writes.filter((name) => name === key).length, 1, 'only the newer poll wrote the pointer')
    if (poll.response.status === 503) assert.equal(poll.response.headers.get('cache-control'), 'no-store')
    else {
      assert.equal(poll.response.status, 200)
      assert.equal(poll.json().tag, 'v4.0.2')
    }
  })
}

test('a losing promoter whose final pointer recheck throws answers 503 no-store rather than its stale snapshot', async () => {
  const mirror = r2()
  use(github({ latest: release('v3.27.0'), trees: { 'v3.27.0': tree('3.27.0') } }))

  const origGet = mirror.get
  const origPut = mirror.put
  mirror.put = async (key, value, options) => {
    if (key === 'launcher/latest.json') return null
    return origPut(key, value, options)
  }
  let pointerReads = 0
  mirror.get = async (key, options) => {
    if (key === 'launcher/latest.json') {
      pointerReads += 1
      if (pointerReads === 5) throw new Error('simulated R2 read failure on recheck')
    }
    return origGet(key, options)
  }

  const { response } = await ask('/v1/launcher/latest', { MIRROR: mirror })
  assert.equal(response.status, 503)
  assert.equal(response.headers.get('cache-control'), 'no-store')
})
