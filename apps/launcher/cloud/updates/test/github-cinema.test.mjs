import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { gzipSync } from 'node:zlib'
import { afterEach, beforeEach, test } from 'node:test'
import { CHECK_SECONDS, compactRelease, fill, parseSha256File, stateKeyOf, supersedes } from '../src/github.js'

const worker = (await import('../src/worker.js')).default
const ORIGIN = 'https://updates.test'
const CINEMA_REPO = 'UhhErix/Exo-Cinema'
const LAUNCHER_REPO = 'UhhErix/Exo-Launcher'
const sha = (bytes) => createHash('sha256').update(bytes).digest('hex')
const enc = (value) => new TextEncoder().encode(value)
const cinemaDl = (tag, name) => `https://github.com/${CINEMA_REPO}/releases/download/${tag}/${name}`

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
      key,
      size: bytes.length,
      etag: etagOf(bytes),
      httpEtag: `"${etagOf(bytes)}"`,
      range: r,
      customMetadata: metas.get(key) ?? {},
      checksums: { sha256: Buffer.from(sha(bytes), 'hex') },
      body: new Blob([part]).stream(),
      writeHttpMetadata: (h) => h.set('content-type', key.endsWith('.json') ? 'application/json' : 'application/octet-stream'),
      text: async () => new TextDecoder().decode(bytes),
      json: async () => JSON.parse(new TextDecoder().decode(bytes)),
      arrayBuffer: async () => bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength),
    }
  }
  return {
    objects,
    writes,
    metas,
    set: (key, value) => objects.set(key, typeof value === 'string' ? enc(value) : value),
    text: (key) => (objects.has(key) ? new TextDecoder().decode(objects.get(key)) : null),
    get: async (key, options) => {
      if (!objects.has(key)) return null
      const o = object(key, objects.get(key), options?.range)
      if (options?.onlyIf?.get?.('if-none-match') === o.httpEtag) {
        const { body: _b, ...meta } = o
        return meta
      }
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
    delete: async (key) => {
      objects.delete(key)
      metas.delete(key)
    },
    list: async ({ prefix }) => ({ objects: [...objects.keys()].filter((k) => k.startsWith(prefix)).map((key) => ({ key })) }),
  }
}

function cinemaRelease(tag, { installer = enc('cinema installer ' + tag), shaFile, notesAsset, digests = true, extra = {} } = {}) {
  const version = tag.slice(1)
  const setupName = `ExoCinema-${version}-Setup.exe`
  const files = {
    [setupName]: installer,
    [setupName + '.sha256']: enc(shaFile ?? `${sha(installer)}  ${setupName}\n`),
    ...(notesAsset ? { 'whats-new.json': enc(notesAsset) } : {}),
    ...extra,
  }
  const json = {
    tag_name: tag,
    draft: false,
    prerelease: false,
    published_at: '2026-12-02T00:00:00Z',
    assets: Object.entries(files).map(([name, bytes]) => ({
      name,
      size: bytes.length,
      state: 'uploaded',
      browser_download_url: cinemaDl(tag, name),
      digest: digests === true || (Array.isArray(digests) && digests.includes(name)) ? `sha256:${sha(bytes)}` : null,
    })),
  }
  return { tag, json, files }
}

const notesFor = (version, n = 2) => ({
  version,
  items: Array.from({ length: n }, (_, i) => ({ icon: 'Play', title: `Cinema item ${i + 1}`, detail: 'Playback detail.' })),
})

const cinemaTree = (version, { notes = notesFor(version, 2), changelog = `# Changelog\n\n## ${version} — November 29, 2026\n- Cinema update.\n` } = {}) => ({
  VERSION: version,
  'src/ExoCinema/wwwroot/whats-new.json': JSON.stringify([notes, notesFor('1.0.0')]),
  'CHANGELOG.md': changelog,
})

function github({ latest, tags = {}, trees = {} }) {
  const state = { latest, down: false, asked: [], etag: '"cin-1"' }
  const all = () => [state.latest, ...Object.values(tags)].filter(Boolean)
  state.fetch = async (input, init = {}) => {
    const url = String(input)
    const headers = new Headers(init.headers ?? {})
    state.asked.push({ url, range: headers.get('range'), inm: headers.get('if-none-match') })
    if (state.down) throw new TypeError('fetch failed')
    if (url === `https://api.github.com/repos/${CINEMA_REPO}/releases/latest`) {
      if (!state.latest) return new Response('{}', { status: 404 })
      if (headers.get('if-none-match') === state.etag) return new Response(null, { status: 304 })
      return Response.json(state.latest.json, { headers: { etag: state.etag } })
    }
    const byTag = new RegExp(`^https://api\\.github\\.com/repos/${CINEMA_REPO}/releases/tags/(v[\\d.]+)$`).exec(url)
    if (byTag) {
      const r = all().find((x) => x.tag === byTag[1])
      return r ? Response.json(r.json) : new Response('{}', { status: 404 })
    }
    const raw = new RegExp(`^https://raw\\.githubusercontent\\.com/${CINEMA_REPO}/(v[\\d.]+)/(.+)$`).exec(url)
    if (raw) {
      const tree = trees[raw[1]]
      return tree?.[raw[2]] !== undefined ? new Response(tree[raw[2]]) : new Response('404', { status: 404 })
    }
    for (const r of all()) {
      for (const [name, bytes] of Object.entries(r.files)) {
        if (url !== cinemaDl(r.tag, name)) continue
        const range = headers.get('range')
        if (range) {
          const m = /^bytes=(\d+)-(\d*)$/.exec(range)
          const start = +m[1]
          const end = m[2] ? +m[2] : bytes.length - 1
          return new Response(bytes.slice(start, end + 1), {
            status: 206,
            headers: { 'content-range': `bytes ${start}-${end}/${bytes.length}`, 'content-length': String(end - start + 1) },
          })
        }
        return new Response(bytes, { headers: { 'content-length': String(bytes.length) } })
      }
    }
    return new Response('not found', { status: 404 })
  }
  return state
}

function seedCinema(mirror, tag, epoch = 2) {
  const installer = enc('cinema installer ' + tag)
  const shaFile = enc(`${sha(installer)}  ExoCinema-Setup.exe`)
  const notes = enc(JSON.stringify(notesFor(tag.slice(1), 1)))
  mirror.set(`cinema/${tag}/ExoCinema-Setup.exe`, installer)
  mirror.set(`cinema/${tag}/ExoCinema-Setup.exe.sha256`, shaFile)
  mirror.set(`cinema/${tag}/whats-new.json`, notes)
  mirror.set('cinema/latest.json', JSON.stringify({
    schema: 2,
    ...(epoch === null ? {} : { epoch }),
    app: 'cinema',
    tag,
    version: tag.slice(1),
    files: {
      setup: { name: 'ExoCinema-Setup.exe', size: installer.length, sha256: sha(installer) },
      sha256: { name: 'ExoCinema-Setup.exe.sha256', size: shaFile.length, sha256: sha(shaFile) },
      whatsNew: { name: 'whats-new.json', size: notes.length, sha256: sha(notes) },
    },
  }))
  if (epoch !== null) {
    mirror.metas.set('cinema/latest.json', { epoch: String(epoch) })
    for (const name of ['ExoCinema-Setup.exe', 'ExoCinema-Setup.exe.sha256', 'whats-new.json']) {
      mirror.metas.set(`cinema/${tag}/${name}`, { epoch: String(epoch) })
    }
  }
}

let clock
let gh
const realFetch = globalThis.fetch
const realNow = Date.now

function edge() {
  const stored = new Map()
  const keyOf = (req) => (typeof req === 'string' ? req : req.url)
  globalThis.caches = {
    default: {
      match: async (req) => {
        const kept = stored.get(keyOf(req))
        return kept && Date.now() < kept.expires ? kept.response.clone() : undefined
      },
      put: async (req, res) => {
        const age = Number(/max-age=(\d+)/.exec(res.headers.get('cache-control') ?? '')?.[1] ?? 0)
        stored.set(keyOf(req), { response: res, expires: Date.now() + age * 1000 })
      },
    },
  }
  return stored
}

function context() {
  const pending = []
  return {
    pending,
    waitUntil: (p) => pending.push(p),
    settle: async () => {
      while (pending.length) await pending.shift()
    },
  }
}

async function ask(path, env, init = {}) {
  const ctx = context()
  const response = await worker.fetch(new Request(ORIGIN + path, init), env, ctx)
  const bytes = init.method === 'HEAD' ? null : new Uint8Array(await response.arrayBuffer())
  await ctx.settle()
  return { response, bytes, json: () => JSON.parse(new TextDecoder().decode(bytes)) }
}

const cinemaApiAsks = () => gh.asked.filter((a) => a.url.startsWith(`https://api.github.com/repos/${CINEMA_REPO}/`)).length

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

async function tick(mirror) {
  const ctx = context()
  await worker.scheduled({}, { MIRROR: mirror }, ctx)
  await ctx.settle()
}

test('Cinema rejects unstamped v1.6.0 on every route without an upstream request', async () => {
  const mirror = r2()
  seedCinema(mirror, 'v1.6.0', null)
  const hash = sha('old DLL')
  for (const file of ['ExoCinema-Setup.exe', 'ExoCinema-Setup.exe.sha256', 'whats-new.json']) {
    mirror.set(`cinema/v0.1.0/${file}`, 'pre-reset bytes')
  }
  mirror.set('cinema/CHANGELOG.md', 'old changes')
  mirror.set('cinema/v1.6.0/payload-manifest.json', '{}')
  mirror.set(`cinema/files/${hash}.gz`, gzipSync('old DLL'))
  use(github({ latest: cinemaRelease('v0.1.0') }))
  for (const path of ['latest', 'download/v1.6.0/ExoCinema-Setup.exe', 'download/v1.6.0/ExoCinema-Setup.exe.sha256',
    'download/v1.6.0/whats-new.json', 'payload/v1.6.0', 'changelog', `file/${hash}`]) {
    for (const init of [{}, { method: 'HEAD' }, { headers: { range: 'bytes=9999-' } }, { headers: { 'if-none-match': '*' } }]) {
      const { response } = await ask(`/v1/cinema/${path}`, { MIRROR: mirror }, init)
      assert.equal(response.status, path === 'latest' ? 503 : 404, path)
      assert.equal(response.headers.get('cache-control'), 'no-store', path)
    }
  }
  assert.deepEqual(gh.asked, [])
})

test('Cinema requires the epoch on both the pointer and its R2 metadata', async () => {
  const mirror = r2()
  use(github({}))
  for (const [epoch, meta] of [[2, {}], [2, { epoch: '1' }], [null, { epoch: '2' }], ['2', { epoch: '2' }]]) {
    seedCinema(mirror, 'v1.6.0', epoch)
    mirror.metas.set('cinema/latest.json', meta)
    const { response } = await ask('/v1/cinema/latest', { MIRROR: mirror })
    assert.equal(response.status, 503)
    assert.equal(response.headers.get('cache-control'), 'no-store')
  }
  assert.deepEqual(gh.asked, [])
})

test('Cinema cron replaces retired v1.6.0 with epoch 2, then advances numerically and ignores a legacy re-publication', async () => {
  const mirror = r2()
  seedCinema(mirror, 'v1.6.0', null)
  mirror.set('cinema/CHANGELOG.md', 'old changes')
  mirror.metas.set('cinema/CHANGELOG.md', { tag: 'v1.6.0' })
  const retired = { tag: 'v1.6.0', assets: {} }
  mirror.set(stateKeyOf('cinema'), JSON.stringify({ checkedAt: clock, etag: '"retired"', release: retired }))
  await caches.default.put('https://exo-updates.internal/github/cinema?v=2',
    Response.json({ at: clock, release: retired }, { headers: { 'cache-control': 'max-age=86400' } }))
  const trees = Object.fromEntries(['0.1.0', '0.1.1', '1.6.0', '1.10.0'].map((v) => ['v' + v, cinemaTree(v)]))
  use(github({ trees }))
  assert.equal((await ask('/v1/cinema/latest', { MIRROR: mirror })).response.status, 503)
  for (const [tag, date, expected] of [
    ['v0.1.0', '2026-12-01T00:00:00Z', 'v0.1.0'],
    ['v0.1.1', '2026-12-02T00:00:00Z', 'v0.1.1'],
    ['v1.6.0', '2026-11-29T12:00:00Z', 'v0.1.1'],
    ['v1.10.0', '2027-02-01T00:00:00Z', 'v1.10.0'],
  ]) {
    if (tag === 'v1.6.0') {
      mirror.set(stateKeyOf('cinema'), JSON.stringify({ checkedAt: clock, release: retired }))
    }
    gh.latest = cinemaRelease(tag)
    gh.latest.json.published_at = date
    gh.etag = `"${tag}"`
    await tick(mirror)
    const { response, json } = await ask('/v1/cinema/latest', { MIRROR: mirror })
    assert.equal(response.status, 200)
    const body = json()
    assert.equal(body.tag, expected)
    assert.equal(body.epoch, 2)
    assert.equal(JSON.parse(mirror.text('cinema/latest.json')).epoch, 2)
    assert.deepEqual(mirror.metas.get('cinema/CHANGELOG.md'), { tag: expected, epoch: '2' })
    for (const key of mirror.writes.filter((key) => key.startsWith('cinema/'))) {
      assert.equal(mirror.metas.get(key)?.epoch, '2', key)
    }
    for (const [part, url] of Object.entries(body.files)) {
      const file = await ask(new URL(url).pathname, { MIRROR: mirror })
      assert.equal(file.response.status, 200)
      assert.equal(sha(file.bytes), body.checks[part].sha256)
    }
    clock += (CHECK_SECONDS + 1) * 1000
  }
  assert.equal(gh.asked.find(({ url }) => url.includes(CINEMA_REPO))?.inm, null)
  assert.equal(supersedes(retired, { tag: 'v0.1.1', epoch: 2 }, 'cinema'), false)
})

test('an empty Cinema mirror refuses a pre-cutover GitHub release, then promotes the first beta on demand', async () => {
  const mirror = r2()
  const legacy = cinemaRelease('v1.6.0')
  legacy.json.published_at = '2026-11-29T12:00:00Z'
  use(github({ latest: legacy, trees: { 'v1.6.0': cinemaTree('1.6.0'), 'v0.1.0': cinemaTree('0.1.0') } }))
  const path = '/v1/cinema/latest'
  assert.equal((await ask(path, { MIRROR: mirror })).response.status, 503)
  await tick(mirror)
  assert.equal(mirror.writes.some((key) => key.startsWith('cinema/')), false)
  gh.latest = cinemaRelease('v0.1.0')
  clock += (CHECK_SECONDS + 1) * 1000
  assert.equal((await ask(path, { MIRROR: mirror })).response.status, 503, 'stale negative entry revalidates in the background')
  const { json } = await ask(path, { MIRROR: mirror })
  assert.equal(json().tag, 'v0.1.0')
  assert.equal(json().epoch, 2)
})

test('Cinema invalidates the schema-5 edge key and rejects an epochless ETag even during an R2 outage', async () => {
  const mirror = r2()
  seedCinema(mirror, 'v0.1.0')
  use(github({}))
  const store = edge()
  const path = '/v1/cinema/latest'
  const old = JSON.stringify({ app: 'cinema', tag: 'v1.6.0', version: '1.6.0', source: 'mirror' })
  const etag = `"cinema-v1.6.0-${sha(old).slice(0, 32)}"`
  const stale = () => new Response(old, { headers: { etag, 'cache-control': 'max-age=60' } })
  await caches.default.put(`${ORIGIN}${path}?schema=5`, stale())
  const first = await ask(path, { MIRROR: mirror }, { headers: { 'if-none-match': etag } })
  assert.equal(first.response.status, 200)
  assert.equal(first.json().epoch, 2)
  const current = first.response.headers.get('etag')
  assert.match(current, /^"cinema-e2-v0\.1\.0-[0-9a-f]{32}"$/)
  const key = `${ORIGIN}${path}?schema=6`
  assert.ok(store.has(key))
  mirror.get = async () => { throw new Error('R2 offline') }
  assert.equal((await ask(path, { MIRROR: mirror }, { headers: { 'if-none-match': current } })).response.status, 304)
  await caches.default.put(key, stale())
  const refused = await ask(path, { MIRROR: mirror })
  assert.equal(refused.response.status, 503)
  assert.equal(refused.response.headers.get('cache-control'), 'no-store')
})

test('a newer Cinema GitHub release promotes into R2 with separate state and lease keys, changelog, and whats-new', async () => {
  const mirror = r2()
  seedCinema(mirror, 'v1.5.2')
  const rel = cinemaRelease('v1.5.3')
  use(github({ latest: rel, trees: { 'v1.5.3': cinemaTree('1.5.3') } }))
  await ask('/v1/cinema/latest', { MIRROR: mirror })
  const { response, json } = await ask('/v1/cinema/latest', { MIRROR: mirror })
  assert.equal(response.status, 200)
  const body = json()
  assert.equal(body.app, 'cinema')
  assert.equal(body.epoch, 2)
  assert.equal(body.tag, 'v1.5.3')
  assert.equal(body.version, '1.5.3')
  assert.equal(body.source, 'mirror')
  assert.equal(body.files.setup, `${ORIGIN}/v1/cinema/download/v1.5.3/ExoCinema-Setup.exe`)
  assert.deepEqual(Object.keys(body.files), ['setup', 'sha256', 'whatsNew'])
  const installer = rel.files['ExoCinema-1.5.3-Setup.exe']
  assert.deepEqual(body.checks.setup, { name: 'ExoCinema-Setup.exe', size: installer.length, sha256: sha(installer) })
  assert.equal(mirror.text('cinema/v1.5.3/ExoCinema-Setup.exe.sha256'), `${sha(installer)}  ExoCinema-Setup.exe`)
  assert.equal(JSON.parse(mirror.text('cinema/v1.5.3/whats-new.json')).version, '1.5.3')
  assert.match(mirror.text('cinema/CHANGELOG.md'), /## 1\.5\.3/)
  assert.equal(JSON.parse(mirror.text('cinema/latest.json')).tag, 'v1.5.3')
  assert.equal(JSON.parse(mirror.text(stateKeyOf('cinema'))).release.tag, 'v1.5.3')
  assert.equal(mirror.objects.has('_github/cinema.lease'), false)
  assert.equal(mirror.objects.has('_github/launcher.json'), false)
  assert.equal(sha(mirror.objects.get('cinema/v1.5.3/ExoCinema-Setup.exe')), sha(installer))
})

test('Cinema prefers the whats-new.json release asset over src/ExoCinema/wwwroot/whats-new.json', async () => {
  const mirror = r2()
  seedCinema(mirror, 'v1.5.2')
  const asset = JSON.stringify(notesFor('1.5.3', 4))
  use(github({ latest: cinemaRelease('v1.5.3', { notesAsset: asset }), trees: { 'v1.5.3': cinemaTree('1.5.3') } }))
  await ask('/v1/cinema/latest', { MIRROR: mirror })
  const { json } = await ask('/v1/cinema/latest', { MIRROR: mirror })
  assert.equal(json().tag, 'v1.5.3')
  assert.equal(mirror.text('cinema/v1.5.3/whats-new.json'), asset)
})

test('Cinema ignores Launcher delta assets and keeps payload-manifest.json and /v1/cinema/file/<sha256> working', async () => {
  const mirror = r2()
  seedCinema(mirror, 'v1.5.2')
  const dll = enc('ExoCinema.dll bytes')
  const dllSha = sha(dll)
  const payloadManifest = JSON.stringify({ schema: 1, version: '1.5.3', files: [{ path: 'ExoCinema.dll', size: dll.length, sha256: dllSha }] })
  await mirror.put('cinema/v1.5.3/payload-manifest.json', payloadManifest, { customMetadata: { epoch: '2' } })
  await mirror.put(`cinema/files/${dllSha}.gz`, gzipSync(dll), { customMetadata: { epoch: '2' } })
  const rel = cinemaRelease('v1.5.3', {
    extra: {
      'files.json': enc('{"version":"1.5.3"}'),
      'files.pack': enc('pack-bytes'),
      'delta.exopack': enc('delta'),
      'delta.exopack.sig': enc('a'.repeat(128)),
    },
  })
  use(github({ latest: rel, trees: { 'v1.5.3': cinemaTree('1.5.3') } }))
  await ask('/v1/cinema/latest', { MIRROR: mirror })
  const body = (await ask('/v1/cinema/latest', { MIRROR: mirror })).json()
  assert.equal(body.tag, 'v1.5.3')
  assert.deepEqual(Object.keys(body.files), ['setup', 'sha256', 'whatsNew'])
  const payloadRes = await ask('/v1/cinema/payload/v1.5.3', { MIRROR: mirror })
  assert.equal(payloadRes.response.status, 200)
  assert.equal(new TextDecoder().decode(payloadRes.bytes), payloadManifest)
  const fileRes = await ask(`/v1/cinema/file/${dllSha}`, { MIRROR: mirror })
  assert.equal(fileRes.response.status, 200)
  assert.equal(fileRes.response.headers.get('content-type'), 'application/gzip')
  assert.equal((await ask('/v1/cinema/download/v1.5.3/files.json', { MIRROR: mirror })).response.status, 404)
})

test('Cinema polling respects CHECK_SECONDS and _github/cinema.lease across cold edges', async () => {
  const mirror = r2()
  seedCinema(mirror, 'v1.5.2')
  use(github({ latest: cinemaRelease('v1.5.2') }))
  const answers = await Promise.all(Array.from({ length: 6 }, async () => {
    const ctx = context()
    const response = await worker.fetch(new Request(ORIGIN + '/v1/cinema/latest'), { MIRROR: mirror }, ctx)
    await ctx.settle()
    return (await response.json()).tag
  }))
  assert.deepEqual([...new Set(answers)], ['v1.5.2'])
  assert.equal(cinemaApiAsks(), 1)
  assert.equal(mirror.objects.has('_github/cinema.lease'), false)
  clock += (CHECK_SECONDS + 1) * 1000
  mirror.set('_github/cinema.lease', JSON.stringify({ at: clock }))
  edge()
  await ask('/v1/cinema/latest', { MIRROR: mirror })
  assert.equal(cinemaApiAsks(), 1)
  clock += 31_000
  edge()
  await ask('/v1/cinema/latest', { MIRROR: mirror })
  assert.equal(cinemaApiAsks(), 2)
})

test('Cinema refuses bad digest, mismatched VERSION, missing changelog entry, or older tags', async (t) => {
  const cases = {
    'mismatched .sha256': () => ({ latest: cinemaRelease('v1.5.3', { shaFile: `${'f'.repeat(64)}  ExoCinema-1.5.3-Setup.exe` }), trees: { 'v1.5.3': cinemaTree('1.5.3') } }),
    'wrong VERSION': () => ({ latest: cinemaRelease('v1.5.3'), trees: { 'v1.5.3': { ...cinemaTree('1.5.3'), VERSION: '1.5.2' } } }),
    'missing changelog entry': () => ({ latest: cinemaRelease('v1.5.3'), trees: { 'v1.5.3': cinemaTree('1.5.3', { changelog: '# Changelog\n\n## 1.5.2 — old\n' }) } }),
    'missing GitHub digest': () => ({ latest: cinemaRelease('v1.5.3', { digests: ['ExoCinema-1.5.3-Setup.exe.sha256'] }), trees: { 'v1.5.3': cinemaTree('1.5.3') } }),
    'older tag': () => ({ latest: cinemaRelease('v1.5.1'), trees: { 'v1.5.1': cinemaTree('1.5.1') } }),
  }
  for (const [name, setup] of Object.entries(cases)) {
    await t.test(name, async () => {
      edge()
      const mirror = r2()
      seedCinema(mirror, 'v1.5.2')
      use(github(setup()))
      const { json } = await ask('/v1/cinema/latest', { MIRROR: mirror })
      assert.equal(json().tag, 'v1.5.2')
      assert.equal(JSON.parse(mirror.text('cinema/latest.json')).tag, 'v1.5.2')
    })
  }
})

test('Cinema lazy R2 fill streams installer (and ranges) on miss, populates R2 with SHA-256 check, then serves from R2', async () => {
  const mirror = r2()
  seedCinema(mirror, 'v1.5.2')
  const payload = enc('0123456789abcdefghij'.repeat(50))
  const rel = cinemaRelease('v1.5.3', { installer: payload })
  use(github({ latest: rel, trees: { 'v1.5.3': cinemaTree('1.5.3') } }))
  await ask('/v1/cinema/latest', { MIRROR: mirror })
  mirror.delete('cinema/v1.5.3/ExoCinema-Setup.exe')
  const part = await ask('/v1/cinema/download/v1.5.3/ExoCinema-Setup.exe', { MIRROR: mirror }, { headers: { range: 'bytes=10-19' } })
  assert.equal(part.response.status, 206)
  assert.equal(new TextDecoder().decode(part.bytes), 'abcdefghij')
  assert.equal(part.response.headers.get('etag'), null)
  assert.equal(sha(mirror.objects.get('cinema/v1.5.3/ExoCinema-Setup.exe')), sha(payload))
  assert.equal(mirror.objects.has('_fill/cinema/v1.5.3/ExoCinema-Setup.exe'), false)
  const before = gh.asked.length
  const cached = await ask('/v1/cinema/download/v1.5.3/ExoCinema-Setup.exe', { MIRROR: mirror })
  assert.equal(cached.response.status, 200)
  assert.ok(cached.response.headers.get('etag'))
  assert.equal(sha(cached.bytes), sha(payload))
  assert.equal(gh.asked.length, before)
  const shaRes = await ask('/v1/cinema/download/v1.5.3/ExoCinema-Setup.exe.sha256', { MIRROR: mirror })
  assert.equal(parseSha256File(new TextDecoder().decode(shaRes.bytes), ['ExoCinema-Setup.exe']), sha(payload))
})

test('Cinema fill refuses tampered bytes and deletes mismatched copies', async () => {
  const good = enc('valid cinema setup')
  const bad = enc('tampered cin setup')
  const asset = { url: cinemaDl('v1.5.3', 'ExoCinema-1.5.3-Setup.exe'), size: bad.length }
  const expected = { size: bad.length, sha256: sha(good) }
  globalThis.fetch = async () => new Response(bad, { headers: { 'content-length': String(bad.length) } })
  const strict = r2({ strict: true })
  assert.equal(await fill({ MIRROR: strict }, 'cinema/v1.5.3/ExoCinema-Setup.exe', asset, expected), 'refused')
  assert.equal(strict.objects.has('cinema/v1.5.3/ExoCinema-Setup.exe'), false)
  const lax = r2({ strict: false })
  assert.equal(await fill({ MIRROR: lax }, 'cinema/v1.5.3/ExoCinema-Setup.exe', asset, expected), 'mismatch')
  assert.equal(lax.objects.has('cinema/v1.5.3/ExoCinema-Setup.exe'), false)
})

test('Cinema cron promotes a new release and fills its changelog and installer', async () => {
  const mirror = r2()
  seedCinema(mirror, 'v1.5.2')
  const rel53 = cinemaRelease('v1.5.3')
  use(github({ latest: rel53, trees: { 'v1.5.3': cinemaTree('1.5.3') } }))
  const ctx = context()
  await worker.scheduled({}, { MIRROR: mirror }, ctx)
  await ctx.settle()
  assert.equal(JSON.parse(mirror.text('cinema/latest.json')).tag, 'v1.5.3')
  assert.match(mirror.text('cinema/CHANGELOG.md'), /## 1\.5\.3/)
  assert.equal(sha(mirror.objects.get('cinema/v1.5.3/ExoCinema-Setup.exe')), sha(rel53.files['ExoCinema-1.5.3-Setup.exe']))
})

test('compactRelease enforces each app repository URL prefix', () => {
  const cin = cinemaRelease('v1.5.3').json
  assert.equal(Object.keys(compactRelease(cin, 'cinema').assets).length, 2)
  assert.deepEqual(compactRelease(cin, 'launcher').assets, {})
  const spoofed = {
    ...cin,
    assets: cin.assets.map((a) => ({ ...a, browser_download_url: `https://github.com/${LAUNCHER_REPO}/releases/download/v1.5.3/${a.name}` })),
  }
  assert.deepEqual(compactRelease(spoofed, 'cinema').assets, {})
})
