import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { afterEach, beforeEach, test } from 'node:test'
import { GITHUB_APPS, RELEASE_APPS, isCurrentLine, supersedes } from '../src/github.js'

const worker = (await import('../src/worker.js')).default
const ORIGIN = 'https://updates.test'
const sha = (bytes) => createHash('sha256').update(bytes).digest('hex')
const enc = (value) => new TextEncoder().encode(value)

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

const NAMES = ['ExoBrowser-Setup.exe', 'ExoBrowser-Setup.exe.sha256', 'whats-new.json']

function seedBrowser(mirror, tag, { epoch = 2, schema = 2, meta = true } = {}) {
  const installer = enc('browser installer ' + tag)
  const shaFile = enc(`${sha(installer)}  ExoBrowser-Setup.exe`)
  const notes = enc(JSON.stringify({ version: tag.slice(1), items: [{ icon: 'Sparkle', title: 'New', detail: 'Something new.' }] }))
  const bytes = { 'ExoBrowser-Setup.exe': installer, 'ExoBrowser-Setup.exe.sha256': shaFile, 'whats-new.json': notes }
  for (const name of NAMES) {
    mirror.set(`browser/${tag}/${name}`, bytes[name])
    if (meta) mirror.metas.set(`browser/${tag}/${name}`, { epoch: String(epoch) })
  }
  mirror.set('browser/latest.json', JSON.stringify({
    schema,
    ...(epoch === null ? {} : { epoch }),
    app: 'browser',
    tag,
    version: tag.slice(1),
    files: {
      setup: { name: 'ExoBrowser-Setup.exe', size: installer.length, sha256: sha(installer) },
      sha256: { name: 'ExoBrowser-Setup.exe.sha256', size: shaFile.length, sha256: sha(shaFile) },
      whatsNew: { name: 'whats-new.json', size: notes.length, sha256: sha(notes) },
    },
  }))
  if (meta) mirror.metas.set('browser/latest.json', { epoch: String(epoch) })
  return installer
}

const realFetch = globalThis.fetch
let asked
beforeEach(() => {
  edge()
  asked = []
  globalThis.fetch = async (input) => {
    asked.push(String(input))
    throw new TypeError('the Browser feed must not ask anyone')
  }
})
afterEach(() => {
  globalThis.fetch = realFetch
  delete globalThis.caches
})

test('Browser is a release line here but never a GitHub one', () => {
  assert.ok(RELEASE_APPS.includes('browser'))
  assert.ok(!GITHUB_APPS.includes('browser'))
  assert.deepEqual(GITHUB_APPS, ['launcher', 'cinema'])
  assert.ok(isCurrentLine({ epoch: 2 }, 'browser'))
  assert.ok(!isCurrentLine({ epoch: 1 }, 'browser'))
  assert.ok(supersedes({ epoch: 2, tag: 'v0.1.1' }, { epoch: 2, tag: 'v0.1.0' }, 'browser'))
  assert.ok(!supersedes({ epoch: 2, tag: 'v0.1.0' }, { epoch: 2, tag: 'v0.1.1' }, 'browser'))
})

test('Browser serves a published release from the mirror alone', async () => {
  const mirror = r2()
  const installer = seedBrowser(mirror, 'v0.1.1')
  const env = { MIRROR: mirror }
  const latest = await ask('/v1/browser/latest', env)
  assert.equal(latest.response.status, 200)
  const body = latest.json()
  assert.equal(body.app, 'browser')
  assert.equal(body.tag, 'v0.1.1')
  assert.equal(body.version, '0.1.1')
  assert.equal(body.epoch, 2)
  assert.equal(body.files.setup, `${ORIGIN}/v1/browser/download/v0.1.1/ExoBrowser-Setup.exe`)
  assert.equal(body.checks.setup.sha256, sha(installer))
  assert.equal(body.checks.setup.size, installer.length)
  assert.equal(body.files.filesJson, undefined)
  const etag = latest.response.headers.get('etag')
  assert.match(etag, /^"browser-e2-v0\.1\.1-[0-9a-f]{32}"$/)
  const again = await ask('/v1/browser/latest', env, { headers: { 'if-none-match': etag } })
  assert.equal(again.response.status, 304)
  const setup = await ask('/v1/browser/download/v0.1.1/ExoBrowser-Setup.exe', env)
  assert.equal(setup.response.status, 200)
  assert.deepEqual(setup.bytes, installer)
  const part = await ask('/v1/browser/download/v0.1.1/ExoBrowser-Setup.exe', env, { headers: { range: 'bytes=2-5' } })
  assert.equal(part.response.status, 206)
  assert.deepEqual(part.bytes, installer.slice(2, 6))
  for (const name of ['ExoBrowser-Setup.exe.sha256', 'whats-new.json']) {
    assert.equal((await ask(`/v1/browser/download/v0.1.1/${name}`, env)).response.status, 200, name)
  }
  assert.deepEqual(asked, [])
})

test('an empty Browser mirror has no release and asks nobody', async () => {
  const env = { MIRROR: r2() }
  const latest = await ask('/v1/browser/latest', env)
  assert.equal(latest.response.status, 503)
  assert.equal(latest.response.headers.get('cache-control'), 'no-store')
  const setup = await ask('/v1/browser/download/v0.1.0/ExoBrowser-Setup.exe', env)
  assert.equal(setup.response.status, 404)
  assert.equal(setup.response.headers.get('cache-control'), 'no-store')
  assert.deepEqual(asked, [])
})

test('Browser needs schema 2 and epoch 2 on the pointer and its objects', async () => {
  for (const [opts, route] of [[{ epoch: null }, 'latest'], [{ epoch: 1 }, 'latest'], [{ schema: 1 }, 'latest'], [{ meta: false }, 'latest']]) {
    const mirror = r2()
    seedBrowser(mirror, 'v0.1.1', opts)
    const { response } = await ask(`/v1/browser/${route}`, { MIRROR: mirror })
    assert.equal(response.status, 503, JSON.stringify(opts))
    assert.equal(response.headers.get('cache-control'), 'no-store')
  }
  const mirror = r2()
  seedBrowser(mirror, 'v0.1.1', { meta: false })
  for (const name of NAMES) {
    const { response } = await ask(`/v1/browser/download/v0.1.1/${name}`, { MIRROR: mirror })
    assert.equal(response.status, 404, name)
  }
  assert.deepEqual(asked, [])
})

test('only the Browser\'s own three files are ever served under its tags', async () => {
  const mirror = r2()
  seedBrowser(mirror, 'v0.1.1')
  for (const name of ['ExoLauncher-Setup.exe', 'ExoCinema-Setup.exe', 'files.pack', 'files.json', 'latest.json']) {
    mirror.set(`browser/v0.1.1/${name}`, 'stray')
    mirror.metas.set(`browser/v0.1.1/${name}`, { epoch: '2' })
    const { response } = await ask(`/v1/browser/download/v0.1.1/${name}`, { MIRROR: mirror })
    assert.equal(response.status, 404, name)
  }
  const other = await ask('/v1/browser/download/v0.1.1/../launcher/latest.json', { MIRROR: mirror })
  assert.equal(other.response.status, 404)
  assert.deepEqual(asked, [])
})
