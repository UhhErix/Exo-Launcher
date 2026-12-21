import { describe, test } from 'node:test'
import assert from 'node:assert/strict'
import { gen, property } from '@anomaly/tear/pbt'
import { propTest } from '@anomaly/tear/pbt/node'
import { LAUNCHER_CUTOVER, LAUNCHER_CUTOVER_MS, LAUNCHER_EPOCH, assetsOf, compactRelease, namesOf, newer, parseSha256File, supersedes } from '../src/github.js'
import worker from '../src/worker.js'

const ORIGIN = 'https://updates.test'
const SHA256 = 'c'.repeat(64)
const tag = (max = 4) =>
  gen
    .record({
      major: gen.int({ min: 0, max }),
      minor: gen.int({ min: 0, max }),
      patch: gen.int({ min: 0, max }),
    })
    .map((p) => `v${p.major}.${p.minor}.${p.patch}`)
const epoch = () => gen.oneOf(gen.constantFrom(1), gen.constantFrom(2), gen.constantFrom(3))
const candidate = () => gen.record({ tag: tag(), epoch: epoch() })

describe('a version order is strict, total and transitive', () => {
  propTest(
    'newer is a strict total order on plain tags',
    { maxRuns: 200, seed: 3 },
    property(tag(), tag(), tag(), (a, b, c) => {
      assert.equal(newer(a, a), false, a + ' is not newer than itself')
      assert.equal(newer(a, b) && newer(b, a), false, a + ' and ' + b + ' cannot both be newer')
      if (a !== b) assert.equal(newer(a, b) || newer(b, a), true, 'one of ' + a + ' and ' + b + ' is newer')
      if (newer(a, b) && newer(b, c)) assert.equal(newer(a, c), true, 'newer is transitive: ' + a + ' > ' + b + ' > ' + c)
    }),
  )
})

for (const app of ['launcher', 'cinema']) {
  const setup = app === 'launcher' ? 'ExoLauncher-Setup.exe' : 'ExoCinema-Setup.exe'
  describe(app + ': the epoch gate never lets a retired line in and never blocks an epoch-2 release', () => {
    propTest(
      'supersedes is the epoch gate and, within an epoch, the version order',
      { maxRuns: 300, seed: 7 },
      property(candidate(), candidate(), candidate(), (a, b, c) => {
        if (a.epoch < LAUNCHER_EPOCH) {
          assert.equal(supersedes(a, null, app), false, a.tag + ' (epoch 1) must not be offered by itself')
          assert.equal(supersedes(a, b, app), false, a.tag + ' (epoch 1) must not replace ' + b.tag)
        }
        if (a.epoch >= LAUNCHER_EPOCH && b.epoch < LAUNCHER_EPOCH) {
          assert.equal(supersedes(a, b, app), true, a.tag + ' (epoch ' + a.epoch + ') must replace the leftover ' + b.tag)
        }
        if (a.epoch === b.epoch && a.epoch >= LAUNCHER_EPOCH) {
          assert.equal(supersedes(a, b, app), newer(a.tag, b.tag), a.tag + ' vs ' + b.tag + ' in epoch ' + a.epoch)
          if (a.tag !== b.tag) {
            assert.equal(supersedes(a, b, app) && supersedes(b, a, app), false, 'the order is antisymmetric')
          }
        }
        if (a.epoch > b.epoch) assert.equal(supersedes(a, b, app), true, 'a later epoch replaces an earlier one')
        if (a.epoch < b.epoch) assert.equal(supersedes(a, b, app), false, 'an earlier epoch never replaces a later one')
        if (a.epoch === b.epoch && b.epoch === c.epoch && a.epoch >= LAUNCHER_EPOCH) {
          if (supersedes(a, b, app) && supersedes(b, c, app)) {
            assert.equal(supersedes(a, c, app), true, 'supersedes is transitive')
          }
        }
      }),
    )
  })

  describe(app + ': the 2026-12-01 cutover is the same instant in every time zone', () => {
    const base = { tag_name: 'v0.1.0', draft: false, prerelease: false, assets: [] }
    const pad = (n, width = 2) => String(n).padStart(width, '0')
    const isoAt = (ms, offsetMinutes) => {
      const local = new Date(ms + offsetMinutes * 60_000)
      const sign = offsetMinutes >= 0 ? '+' : '-'
      const abs = Math.abs(offsetMinutes)
      return (
        `${local.getUTCFullYear()}-${pad(local.getUTCMonth() + 1)}-${pad(local.getUTCDate())}T` +
        `${pad(local.getUTCHours())}:${pad(local.getUTCMinutes())}:${pad(local.getUTCSeconds())}` +
        `${sign}${pad(Math.floor(abs / 60))}:${pad(abs % 60)}`
      )
    }

    propTest(
      'a release is offered exactly when its published instant is at or after the cutover',
      { maxRuns: 300, seed: 11 },
      property(gen.int({ min: -3 * 24 * 3600, max: 3 * 24 * 3600 }), gen.int({ min: -720, max: 840 }), (seconds, offsetMinutes) => {
        const ms = LAUNCHER_CUTOVER_MS + seconds * 1000
        const written = isoAt(ms, offsetMinutes)
        assert.equal(Date.parse(written), ms, written + ' names ' + ms + ' in ' + offsetMinutes + ' minutes')
        const release = compactRelease({ ...base, published_at: written }, app)
        if (ms >= LAUNCHER_CUTOVER_MS) {
          assert.ok(release, written + ' (' + new Date(ms).toISOString() + ') is at or after ' + LAUNCHER_CUTOVER + ' and must be offered')
          assert.equal(release.tag, 'v0.1.0')
          assert.equal(release.epoch, LAUNCHER_EPOCH)
        } else {
          assert.equal(release, null, written + ' (' + new Date(ms).toISOString() + ') is before ' + LAUNCHER_CUTOVER + ' and must be retired')
        }
      }),
    )

    test('boundary spellings at and one second before the cutover', () => {
      const offered = (published_at) => compactRelease({ ...base, published_at }, app) !== null
      assert.equal(offered('2026-12-01T00:00:00Z'), true)
      assert.equal(offered('2026-12-01T00:00:00.000Z'), true)
      assert.equal(offered('2026-12-01T00:00:00+00:00'), true)
      assert.equal(offered('2026-12-01T01:00:00+01:00'), true)
      assert.equal(offered('2026-11-30T19:00:00-05:00'), true, 'the same instant in another zone')
      assert.equal(offered('2026-11-30T23:59:59Z'), false)
      assert.equal(offered('2026-12-01T00:59:59+01:00'), false, 'one second before the cutover in another zone')
      assert.equal(offered('2026-12-01T12:00:00+14:00'), false, 'a wall clock past Dec 1 that is still Nov 30 UTC')
      assert.equal(offered(undefined), false)
      assert.equal(offered(null), false)
      assert.equal(offered(''), false)
      assert.equal(offered('not-a-date'), false)
      assert.equal(offered('2026-12-01'), true, 'a date-only publish time is UTC midnight')
    })
  })

  describe(app + ': the feed names the manifest it serves, and a 304 only for the very answer the client holds', () => {
    const manifest = (t, e) => ({
      schema: 2,
      epoch: e,
      app,
      tag: t,
      version: t.slice(1),
      files: {
        setup: { name: setup, size: 123, sha256: SHA256 },
        sha256: { name: setup + '.sha256', size: 80, sha256: SHA256 },
        whatsNew: { name: 'whats-new.json', size: 456, sha256: SHA256 },
      },
    })
    const ask = async (m, headers = {}, method = 'GET') => {
      const env = {
        MIRROR: {
          async get(key) {
            return key === `${app}/latest.json` ? { customMetadata: { epoch: String(m.epoch) }, json: async () => m } : null
          },
        },
      }
      const response = await worker.fetch(new Request(ORIGIN + `/v1/${app}/latest`, { headers, method }), env, { waitUntil() {} })
      const text = response.status === 200 && method !== 'HEAD' ? await response.text() : null
      return { status: response.status, etag: response.headers.get('etag'), body: text ? JSON.parse(text) : null }
    }

    propTest(
      'a client holding one answer is 304 only for that answer, and 200 for another',
      { maxRuns: 150, seed: 13 },
      property(tag(), epoch(), tag(), epoch(), async (a, ea, b, eb) => {
        const held = await ask(manifest(a, ea))
        if (ea < LAUNCHER_EPOCH) {
          assert.equal(held.status, 503, 'an epoch-1 manifest must not be served')
          return
        }
        assert.equal(held.status, 200, 'a valid manifest is served')
        assert.equal(held.body.tag, a)
        assert.equal(held.body.version, a.slice(1))
        assert.equal(held.body.app, app)
        assert.equal(held.body.epoch, ea, 'the answer names the manifest epoch')
        const again = await ask(manifest(a, ea), { 'if-none-match': held.etag })
        assert.equal(again.status, 304, 'the client holds this very answer')
        const other = await ask(manifest(b, eb), { 'if-none-match': held.etag })
        if (b === a && eb === ea) {
          assert.equal(other.status, 304)
        } else if (eb < LAUNCHER_EPOCH) {
          assert.equal(other.status, 503, 'an epoch-1 manifest is never served')
        } else {
          assert.equal(other.status, 200, 'another answer is not the one the client holds')
          assert.equal(other.body.tag, b)
          assert.equal(other.body.version, b.slice(1))
          assert.equal(other.body.epoch, eb)
          assert.notEqual(other.etag, held.etag, 'the ETag names the answer, so it changes with the tag or epoch')
        }
        const bogus = await ask(manifest(a, ea), { 'if-none-match': `"${app}-e1-v9.9.9"` })
        assert.equal(bogus.status, 200, 'an ETag the client invented is not this answer')
        const head = await ask(manifest(a, ea), { 'if-none-match': held.etag }, 'HEAD')
        assert.equal(head.status, 304, 'a HEAD that holds the answer gets the same 304 as its GET')
      }),
    )
  })
}

const hash = gen.stringOf(gen.constantFrom('0', '1', '9', 'a', 'b', 'f'), { minLength: 64, maxLength: 64 })
const NAMES = ['ExoLauncher-Setup.exe', 'ExoLauncher-Setup.exe.sha256', 'whats-new.json']

describe('a .sha256 file is read for a hash and a name it may name, in any allowed spelling', () => {
  propTest('the parse is the hash, or nothing', { maxRuns: 200, seed: 5 }, property(hash, gen.constantFrom(...NAMES), gen.bool(), (value, name, starred) => {
    const written = `${value}  ${starred ? '*' : ''}${name}`
    assert.equal(parseSha256File(written, NAMES), value)
    assert.equal(parseSha256File(value.toUpperCase() + '  ' + name, NAMES), value)
    assert.equal(parseSha256File('sha256:' + value, NAMES), value)
    assert.equal(parseSha256File(`${value}  another.exe`, NAMES), null, 'a hash for a name that is not ours is refused')
    assert.equal(parseSha256File(value + ' extra words here', NAMES), null)
    assert.equal(parseSha256File(value.slice(1), NAMES), null, 'a short hash is refused')
  }))
})

describe('a release is stable, a plain tag, and its assets are uploaded files on its own host', () => {
  const asset = gen.record({
    name: gen.oneOf(gen.constantFrom('ExoLauncher-4.0.1-Setup.exe', 'ExoLauncher-Setup.exe', 'whats-new.json', 'files.pack', 'other.txt'), gen.string({ maxLength: 12, charset: 'alphanumeric' })),
    size: gen.int({ min: 0, max: 100000 }),
    state: gen.oneOf(gen.constantFrom('uploaded'), gen.constantFrom('new', 'pending')),
    url: gen.oneOf(
      gen.constantFrom('https://github.com/UhhErix/Exo-Launcher/releases/download/v4.0.1/ExoLauncher-Setup.exe'),
      gen.constantFrom('https://example.com/UhhErix/Exo-Launcher/releases/download/v4.0.1/x.exe'),
      gen.constantFrom('https://github.com/someone/else/releases/download/v4.0.1/x.exe'),
    ),
    digest: gen.option(gen.constantFrom('sha256:' + 'a'.repeat(64), 'md5:abc')),
  })
  propTest('compactRelease accepts only what the Worker can offer', { maxRuns: 150, seed: 7 }, property(gen.record({
    published_at: gen.constant('2026-12-01T00:00:00Z'),
    draft: gen.bool(),
    prerelease: gen.bool(),
    tag_name: gen.oneOf(gen.constantFrom('v4.0.1', 'v1.2.3'), gen.constantFrom('4.0.1', 'v4.0', 'nightly', 'v4.0.1-beta')),
    assets: gen.array(asset, { maxLength: 5 }),
  }), (json) => {
    const release = compactRelease({ ...json, assets: json.assets.map((a) => ({ ...a, browser_download_url: a.url })) })
    const stable = json.draft === false && json.prerelease === false && /^v\d{1,4}\.\d{1,4}\.\d{1,4}$/.test(json.tag_name)
    if (!stable) return assert.equal(release, null, JSON.stringify(json))
    assert.equal(release.tag, json.tag_name)
    for (const [name, kept] of Object.entries(release.assets)) {
      const source = json.assets.findLast((a) =>
        a.name === name && a.state === 'uploaded' && a.url === kept.url)
      assert.equal(source.state, 'uploaded')
      assert.ok(Number.isSafeInteger(kept.size))
      assert.ok(kept.url.startsWith('https://github.com/UhhErix/Exo-Launcher/releases/download/'))
      assert.equal(kept.sha256, /^sha256:([0-9a-f]{64})$/.exec(source.digest ?? '')?.[1] ?? null)
    }
  }))
})

describe('assetsOf picks the release installer and its .sha256, and the delta files only when all are attached', () => {
  propTest('the chosen installer is the versioned one when it exists', { maxRuns: 150, seed: 9 }, property(tag(), gen.bool(), gen.bool(), (t, versioned, delta) => {
    const version = t.slice(1)
    const names = namesOf('launcher')
    const assets = {}
    const add = (name) => { assets[name] = { size: 10, sha256: 'b'.repeat(64), url: 'https://github.com/UhhErix/Exo-Launcher/releases/download/' + t + '/' + name } }
    add(versioned ? `ExoLauncher-${version}-Setup.exe` : names.setup)
    add(names.whatsNew)
    add((versioned ? `ExoLauncher-${version}-Setup.exe` : names.setup) + '.sha256')
    if (delta) { add(names.filesJson); add(names.filesPack) }
    const picked = assetsOf({ tag: t, assets }, 'launcher')
    assert.equal(picked.setup.name, versioned ? `ExoLauncher-${version}-Setup.exe` : names.setup)
    assert.equal(picked.sha256.name, picked.setup.name + '.sha256')
    assert.equal(picked.whatsNew.name, names.whatsNew)
    assert.equal(picked.filesJson?.name ?? null, delta ? names.filesJson : null)
    assert.equal(picked.filesPack?.name ?? null, delta ? names.filesPack : null)
  }))
})

describe('the feed names exactly the tag, version and file checks of the manifest it serves', () => {
  const sha = 'c'.repeat(64)
  const manifest = (t) => ({
    schema: 2,
    epoch: LAUNCHER_EPOCH,
    app: 'launcher',
    tag: t,
    version: t.slice(1),
    files: {
      setup: { name: 'ExoLauncher-Setup.exe', size: 123, sha256: sha },
      sha256: { name: 'ExoLauncher-Setup.exe.sha256', size: 80, sha256: sha },
      whatsNew: { name: 'whats-new.json', size: 456, sha256: sha },
    },
  })
  propTest('every valid manifest answers with that tag and those checks', { maxRuns: 100, seed: 11 }, property(tag(), async (t) => {
    const latest = { MIRROR: { async get(key) { return key === 'launcher/latest.json' ? { json: async () => manifest(t) } : null } } }
    const response = await worker.fetch(new Request('https://updates.test/v1/launcher/latest'), latest, { waitUntil() {} })
    assert.equal(response.status, 200, 'a valid manifest is served')
    const body = await response.json()
    assert.equal(body.tag, t)
    assert.equal(body.version, t.slice(1))
    assert.equal(body.app, 'launcher')
    for (const [part, url] of Object.entries(body.files)) {
      assert.ok(url.startsWith('https://updates.test/v1/launcher/download/' + t + '/'), part + ' is under ' + t)
      assert.deepEqual(body.checks[part], manifest(t).files[part], part + ' is the manifest file')
    }
  }))
})
