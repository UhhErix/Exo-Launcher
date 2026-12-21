/**
 * Crash reports by install: the real worker.js, validate.js, crash-store.js and the real migrations, on an in-memory SQLite
 * for D1 and a Map for R2.
 *
 * How it could fail: a report with an install ID is stored without its index row, so a delete leaves it behind; a report
 * without one is refused or indexed; a malformed install ID is stored or the report is refused without saying why; the
 * index keeps another install's objects; a delete answers 204 while objects or rows remain; a failed R2 delete loses the
 * index so a retry cannot finish; the index is written but the report is not (or the reverse) when one of them fails; the
 * stored report carries the install ID; the daily job keeps index rows past 30 days or drops recent ones.
 *
 *   npm test   (node --test test; no packages)
 */
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { DatabaseSync } from 'node:sqlite'
import childProcess from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { syncBuiltinESMExports } from 'node:module'
import worker from '../src/worker.js'
import { limiters } from './limiters.mjs'
import { parseReport, reportInstallId, ReportError } from '../src/validate.js'
import { limits } from '../src/limits.js'
import { utcDay } from '../src/telemetry-store.js'
import { deleteCrashReports } from '../src/crash-store.js'

const MIGRATIONS = ['0002_telemetry.sql', '0003_crash_index.sql', '0004_crash_days.sql', '0005_alert_days.sql', '0006_github_issues.sql', '0007_install_hours.sql', '0008_telemetry_deletes.sql'].map((name) => readFileSync(new URL(`../migrations/${name}`, import.meta.url), 'utf8'))
const DAY = 24 * 60 * 60 * 1000
const INSTALL = '5b0f3c9e-6a2d-4f7e-9c1b-2d8e4a7f0b13'
const OTHER = '0f1e2d3c-4b5a-4968-8778-6a5b4c3d2e1f'

const sample = {
  app: 'launcher',
  version: '3.24.1',
  osBuild: '10.0.26300.1',
  errorType: 'SteamGameException',
  excerpt: '[2026-11-05T19:42:11.001Z] CRASH: unexpected end of stream',
}

/** D1 over node:sqlite, as telemetry.test.mjs has it; `failOn` makes a statement containing that text throw. */
function fakeD1({ failOn = null } = {}) {
  const sql = new DatabaseSync(':memory:')
  for (const migration of MIGRATIONS) sql.exec(migration)
  let before = null
  const statement = (text) => {
    let args = []
    const check = () => {
      if (failOn && text.includes(failOn)) throw new Error('simulated D1 failure')
    }
    const s = {
      bind(...values) {
        args = values
        return s
      },
      async run() {
        if (before) await before(text)
        check()
        const r = sql.prepare(text).run(...args)
        return { meta: { changes: r.changes } }
      },
      async all() {
        if (before) await before(text)
        check()
        return { results: sql.prepare(text).all(...args) }
      },
      async first() {
        if (before) await before(text)
        check()
        return sql.prepare(text).get(...args) ?? null
      },
    }
    return s
  }
  return {
    sql,
    prepare: statement,
    set before(fn) { before = fn },
    async batch(statements) {
      sql.exec('BEGIN')
      try {
        const out = []
        for (const st of statements) out.push(await st.run())
        sql.exec('COMMIT')
        return out
      } catch (error) {
        sql.exec('ROLLBACK')
        throw error
      }
    },
  }
}

/** R2 as a Map: put and delete, with `failDelete` making delete throw (a failure part-way through a delete). */
function fakeR2({ failDelete = false } = {}) {
  const objects = new Map()
  const uploadedAt = new Map()
  return {
    objects,
    async put(key, body) {
      objects.set(key, body)
      uploadedAt.set(key, Date.now())
    },
    expireReports() {
      for (const key of objects.keys()) {
        if (key.startsWith('reports/') && Date.now() - uploadedAt.get(key) >= 30 * DAY) objects.delete(key)
      }
    },
    async list({ prefix, cursor = '', limit }) {
      const keys = [...objects.keys()].filter((key) => key.startsWith(prefix) && key > cursor).sort()
      const page = keys.slice(0, limit)
      return { objects: page.map((key) => ({ key })), truncated: keys.length > limit, cursor: page.at(-1) }
    },
    async delete(keys) {
      if (failDelete) throw new Error('simulated R2 failure')
      for (const key of keys) objects.delete(key)
    },
  }
}

/** The Worker's env. `withDb` false is the dev copy (no D1 binding). */
function makeEnv({ db = fakeD1(), r2 = fakeR2(), withDb = true } = {}) {
  const env = {
    REPORTS: r2,
    ...limiters().bindings,
  }
  if (withDb) env.TELEMETRY = db
  return { env, db, r2 }
}

const userSample = { app: 'launcher', version: '3.25.0', osBuild: '10.0.263.1', message: 'Something broke' }

const envelope = (installId) => ({
  schema: 1, app: 'launcher', version: '3.25.0', channel: 'stable', install_id: installId,
  session_id: 'a1b2c3d4e5f60718', ts: new Date(Date.now()).toISOString(), event: 'app.exit', props: {},
})

const eventsFor = (db, installId) => db.sql.prepare('SELECT COUNT(*) AS n FROM events WHERE install_id = ?').get(installId).n

const post = (path, body, headers = {}) =>
  new Request(`https://reports.getexo.app${path}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', ...headers },
    body: typeof body === 'string' ? body : JSON.stringify(body),
  })

const ingestPaths = (installId) => [
  ['/v1/report', { ...sample, installId }],
  ['/v1/user-report', { ...userSample, installId }],
  ['/v1/telemetry', [envelope(installId)]],
]

const indexRows = (db, install) => db.sql.prepare('SELECT install_id, r2_key, received_day FROM crash_index WHERE install_id = ? ORDER BY r2_key').all(install).map((r) => ({ ...r }))

test('a report with an install ID is accepted, stored, and indexed under that install', async () => {
  const { env, db, r2 } = makeEnv()
  const response = await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)
  assert.equal(response.status, 202)
  assert.equal(r2.objects.size, 1)
  const [[key, body]] = [...r2.objects]
  const [prefix, install, day, file] = key.split('/')
  assert.equal(prefix, 'reports')
  assert.equal(install, INSTALL)
  assert.equal(day, utcDay(Date.now()))
  assert.match(file, /^[0-9a-f-]{36}\.json$/)
  const rows = indexRows(db, INSTALL)
  assert.deepEqual(rows, [{ install_id: INSTALL, r2_key: key, received_day: utcDay(Date.now()) }])
  // The install ID is in the key and index, never the stored JSON.
  assert.deepEqual(Object.keys(JSON.parse(body)).sort(), ['app', 'errorType', 'excerpt', 'osBuild', 'version'])
})

test('a report without an install ID (an old client) is accepted and not indexed', async () => {
  const { env, db, r2 } = makeEnv()
  assert.equal((await worker.fetch(post('/v1/report', sample), env)).status, 202)
  assert.equal(r2.objects.size, 1)
  assert.equal(db.sql.prepare('SELECT COUNT(*) AS n FROM crash_index').get().n, 0)
})

test('a malformed install ID refuses the report with 400 and stores nothing', async () => {
  const bad = [null, 42, '', 'abc', INSTALL.slice(0, -1), INSTALL + '0', `{${INSTALL}}`, INSTALL.replace(/-/g, 'g'), ['x'], { id: INSTALL }, true]
  for (const installId of bad) {
    const { env, db, r2 } = makeEnv()
    const response = await worker.fetch(post('/v1/report', { ...sample, installId }), env)
    assert.equal(response.status, 400, `${JSON.stringify(installId)} should be refused`)
    assert.equal(r2.objects.size, 0, `${JSON.stringify(installId)} must not be stored`)
    assert.equal(db.sql.prepare('SELECT COUNT(*) AS n FROM crash_index').get().n, 0)
  }
  assert.throws(() => reportInstallId({ ...sample, installId: 'nope' }), ReportError)
  assert.throws(() => parseReport({ ...sample, installId: 7 }), /Bad install ID/)
})

test('an install ID is accepted in the telemetry forms (hyphenated or 32 hex, any case) and stored in one form', async () => {
  assert.equal(reportInstallId({ ...sample, installId: INSTALL.toUpperCase() }), INSTALL)
  assert.equal(reportInstallId({ ...sample, installId: INSTALL.replace(/-/g, '') }), INSTALL)
  assert.equal(reportInstallId(sample), null)
  const { env, db } = makeEnv()
  await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL.replace(/-/g, '').toUpperCase() }), env)
  assert.equal(indexRows(db, INSTALL).length, 1)
})

test('other unknown fields are still refused, with an install ID present', async () => {
  const { env, r2 } = makeEnv()
  assert.equal((await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL, userName: 'Erix' }), env)).status, 400)
  assert.equal(r2.objects.size, 0)
})

test('a report with an install ID answers 503 when there is no index (the dev copy) and stores nothing', async () => {
  const { env, r2 } = makeEnv({ withDb: false })
  assert.equal((await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)).status, 503)
  assert.equal(r2.objects.size, 0)
  assert.equal((await worker.fetch(post('/v1/report', sample), env)).status, 202)
})

test('an index failure answers 503 and stores no report', async () => {
  const { env, r2 } = makeEnv({ db: fakeD1({ failOn: 'INSERT INTO crash_index' }) })
  const response = await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)
  assert.equal(response.status, 503)
  assert.equal(r2.objects.size, 0)
})

test('a failed R2 write answers 503 and removes the index row it just wrote, so nothing points at a missing object', async () => {
  const { env, db } = makeEnv()
  env.REPORTS.put = async () => {
    throw new Error('simulated R2 write failure')
  }
  const response = await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)
  assert.equal(response.status, 503)
  assert.equal(db.sql.prepare('SELECT COUNT(*) AS n FROM crash_index').get().n, 0)
})

test('delete removes that install’s events and crash objects, keeps the others, and answers 204', async () => {
  const { env, db, r2 } = makeEnv()
  await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)
  await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL, excerpt: 'second' }), env)
  await worker.fetch(post('/v1/report', { ...sample, installId: OTHER }), env)
  await worker.fetch(post('/v1/report', sample), env)
  assert.equal(r2.objects.size, 4)
  const mine = indexRows(db, INSTALL).map((r) => r.r2_key)
  assert.equal(mine.length, 2)
  const theirs = indexRows(db, OTHER).map((r) => r.r2_key)

  // Events for the same install, from the telemetry endpoint (the same D1).
  const envelope = { schema: 1, app: 'launcher', version: '3.25.0', channel: 'stable', install_id: INSTALL, session_id: 'a1b2c3d4e5f60718', ts: new Date().toISOString(), event: 'app.exit', props: {} }
  assert.equal((await worker.fetch(post('/v1/telemetry', [envelope]), env)).status, 202)

  const response = await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)
  assert.equal(response.status, 204)
  assert.equal(db.sql.prepare('SELECT COUNT(*) AS n FROM events WHERE install_id = ?').get(INSTALL).n, 0)
  assert.equal(indexRows(db, INSTALL).length, 0)
  for (const key of mine) assert.equal(r2.objects.has(key), false, `${key} must be gone`)
  assert.equal(indexRows(db, OTHER).length, 1)
  for (const key of theirs) assert.equal(r2.objects.has(key), true, 'another install’s report stays')
  assert.equal(r2.objects.size, 2)
})

test('a delete for an install with no crash reports still answers 204', async () => {
  const { env } = makeEnv()
  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
})

test('a delete matches the install ID in any form the report used', async () => {
  const { env, db, r2 } = makeEnv()
  await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL.replace(/-/g, '') }), env)
  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL.toUpperCase() }), env)).status, 204)
  assert.equal(indexRows(db, INSTALL).length, 0)
  assert.equal(r2.objects.size, 0)
})

test('a failed R2 delete answers 503 and keeps the index, so a retry removes the objects', async () => {
  const r2 = fakeR2()
  const { env, db } = makeEnv({ r2 })
  await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)
  r2.delete = async () => {
    throw new Error('simulated R2 failure')
  }
  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 503)
  assert.equal(indexRows(db, INSTALL).length, 1, 'the index keeps the key the retry needs')
  assert.equal(r2.objects.size, 1)

  r2.delete = async (keys) => {
    for (const key of keys) r2.objects.delete(key)
  }
  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
  assert.equal(r2.objects.size, 0)
  assert.equal(indexRows(db, INSTALL).length, 0)
})

test('a report in flight when the delete answers leaves no index row and no object', async () => {
  const db = fakeD1()
  let arrived
  const atIndex = new Promise((resolve) => { arrived = resolve })
  let release
  const held = new Promise((resolve) => { release = resolve })
  let heldOnce = false
  db.before = async (text) => {
    if (heldOnce || !text.includes('INSERT INTO crash_index')) return
    heldOnce = true
    arrived()
    await held
  }
  const { env, r2 } = makeEnv({ db })
  const first = worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)
  await atIndex
  assert.equal(indexRows(db, INSTALL).length, 0, 'the report is at its index when the delete starts')
  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
  release()
  assert.equal((await first).status, 204)
  await new Promise((resolve) => setTimeout(resolve, 5))
  assert.equal(indexRows(db, INSTALL).length, 0, 'the report in flight when the delete answered left no row')
  assert.equal(r2.objects.size, 0, 'and no object')
})

test('a report whose object lands after the delete started is removed again', async () => {
  const { env, db, r2 } = makeEnv()
  let arrived
  const atPut = new Promise((resolve) => { arrived = resolve })
  let release
  const held = new Promise((resolve) => { release = resolve })
  const put = r2.put
  let heldOnce = false
  r2.put = async (key, body) => {
    if (!heldOnce) {
      heldOnce = true
      arrived()
      await held
    }
    return put(key, body)
  }
  const first = worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)
  await atPut
  assert.equal(indexRows(db, INSTALL).length, 1, 'the report is indexed when the delete starts')
  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
  release()
  assert.equal((await first).status, 204)
  await worker.scheduled({}, env)
  assert.equal(indexRows(db, INSTALL).length, 0)
  assert.equal(r2.objects.size, 0, 'the object written after the delete was removed again')
})

for (const [path, body] of [['/v1/report', sample], ['/v1/user-report', userSample]]) {
  for (const recovery of ['scheduled sweep', 'bucket lifecycle']) {
    test(`${recovery} recovers a late ${path} PUT even when ingestion cannot delete the object`, async (t) => {
      const { env, db, r2 } = makeEnv()
      let now = 1_800_000_000_000
      t.mock.method(Date, 'now', () => now)
      const atPut = Promise.withResolvers()
      const held = Promise.withResolvers()
      const put = r2.put
      const del = r2.delete
      r2.put = async (key, body) => {
        atPut.resolve(key)
        await held.promise
        await put(key, body)
      }

      const report = worker.fetch(post(path, { ...body, installId: INSTALL }), env)
      const key = await atPut.promise
      assert.equal(indexRows(db, INSTALL).length, 1)
      assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
      assert.equal(indexRows(db, INSTALL).length, 0)
      r2.delete = async (keys) => {
        assert.deepEqual(keys, [key])
        throw new Error('compensating delete unavailable')
      }
      held.resolve()
      assert.equal((await report).status, 503)
      assert.equal(r2.objects.has(key), true)
      assert.equal(indexRows(db, INSTALL).length, 0)

      r2.delete = del
      if (recovery === 'scheduled sweep') {
        await worker.scheduled({}, env)
        assert.equal(r2.objects.size, 0)
      } else {
        env.CONTACT_PER_IP = { limit: async () => ({ success: true }) }
        assert.equal((await worker.fetch(post('/v1/contact', { app: 'launcher', message: 'Help please' }, { Origin: 'https://getexo.app' }), env)).status, 202)
        const contact = [...r2.objects.keys()].find((key) => key.startsWith('contact/'))
        assert.ok(contact)

        const list = r2.list
        r2.list = async () => { throw new Error('prefix listing unavailable') }
        for (let day = 1; day <= 7; day++) {
          now += DAY
          await worker.scheduled({}, env)
        }
        r2.list = list
        now += DAY
        await worker.scheduled({}, env)
        assert.equal(r2.objects.has(key), true, 'the orphan missed the seven-day sweep')

        now += 24 * DAY
        assert.equal((await worker.fetch(post(path, { ...body, installId: OTHER }), env)).status, 202)
        const recent = indexRows(db, OTHER)[0].r2_key
        await worker.scheduled({}, env)
        r2.expireReports()
        assert.equal(r2.objects.has(key), false, 'the reports/ lifecycle rule expires the unindexed orphan')
        assert.deepEqual([...r2.objects.keys()], [contact, recent])
      }
      assert.equal(indexRows(db, INSTALL).length, 0)
      const [prefix, install, day, file] = key.split('/')
      assert.equal(prefix, 'reports')
      assert.equal(install, INSTALL)
      assert.match(day, /^\d{4}-\d{2}-\d{2}$/)
      assert.match(file, /^(?:user-)?[0-9a-f-]{36}\.json$/)
    })
  }
}

test('an explicit delete erases every page of unindexed objects under its install prefix', async () => {
  const { env, db, r2 } = makeEnv()
  const day = utcDay(Date.now())
  for (let i = 0; i < 1002; i++) await r2.put(`reports/${INSTALL}/${day}/${i}.json`, '{}')
  const previousScoped = `${INSTALL}/${day}/previous.json`
  const other = `reports/${OTHER}/${day}/other.json`
  const anonymous = `reports/${day}/anonymous.json`
  await r2.put(previousScoped, '{}')
  await r2.put(other, '{}')
  await r2.put(anonymous, '{}')

  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
  assert.equal(r2.objects.size, 2)
  assert.equal(r2.objects.has(other), true)
  assert.equal(r2.objects.has(anonymous), true)
  assert.equal(indexRows(db, INSTALL).length, 0)
})

test('user-report alerts keep install IDs private and scoped references resolve only until deletion', async (t) => {
  const { env, db, r2 } = makeEnv()
  const posts = []
  env.DISCORD_WEBHOOK_REPORTS = 'https://discord.com/api/webhooks/123456/test'
  env.fetcher = async (_url, init) => { posts.push(JSON.parse(init.body)) }
  const excerpt = 'ERROR: Could not start the game'
  const contact = 'sender@example.com'
  const locators = []
  for (const install of [{ installId: INSTALL }, {}]) {
    const response = await worker.fetch(post('/v1/user-report', { ...userSample, ...install, excerpt, contact }), env)
    assert.equal(response.status, 202)
    const [key] = [...r2.objects.keys()].slice(-1)
    const payload = posts.at(-1)
    assert.doesNotMatch(JSON.stringify(payload), new RegExp(INSTALL), 'Discord must not receive the install ID')
    assert.ok(payload.content.includes(`Contact: ${contact}`))
    assert.equal(payload.content.includes(excerpt), false)
    const locatorPattern = install.installId
      ? /Logs: attached · Report reference: (\S+)/
      : /Logs: attached · stored at (\S+)/
    const locator = locatorPattern.exec(payload.content)?.[1]
    if (install.installId) {
      assert.match(locator, /^\d{4}-\d{2}-\d{2}\/user-[0-9a-f-]{36}\.json$/)
      assert.equal(key, `reports/${INSTALL}/${locator}`)
      assert.deepEqual(indexRows(db, INSTALL).map((row) => row.r2_key), [key])
    } else {
      assert.equal(locator, key, 'the anonymous alert advertises the exact R2 key')
      assert.match(key, /^reports\/\d{4}-\d{2}-\d{2}\/user-[0-9a-f-]{36}\.json$/)
    }
    locators.push({ locator, key })
  }
  assert.equal(posts.length, 2)

  const args = process.argv
  let requestedKey
  const cli = t.mock.method(childProcess, 'execFileSync', (program, args) => {
    assert.equal(program, 'npx')
    if (args[2] === 'd1') {
      assert.deepEqual(args.slice(2, -1), ['d1', 'execute', 'exo-telemetry', '--remote', '--json', '--command'])
      return JSON.stringify([{ results: db.sql.prepare(JSON.parse(args.at(-1))).all() }])
    }
    requestedKey = args[5].slice('exo-crash-reports/'.length)
    assert.deepEqual(args.slice(2, -1), ['r2', 'object', 'get', `exo-crash-reports/${requestedKey}`, '--remote', '--file'])
    const body = r2.objects.get(requestedKey)
    assert.ok(body, 'Wrangler must be given a key that exists')
    writeFileSync(args.at(-1), body)
    return ''
  })
  const output = t.mock.method(console, 'log', () => {})
  syncBuiltinESMExports()
  try {
    for (const [i, { locator, key }] of locators.entries()) {
      process.argv = [process.execPath, 'triage.mjs', '--report', locator]
      requestedKey = null
      output.mock.resetCalls()
      await import('../triage.mjs?user-report=' + i)
      assert.equal(requestedKey, key)
      assert.equal(JSON.parse(output.mock.calls.at(-1).arguments[0]).excerpt, excerpt)
    }

    assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
    process.argv = [process.execPath, 'triage.mjs', '--report', locators[0].locator]
    requestedKey = null
    await assert.rejects(import('../triage.mjs?user-report=deleted'), /Report has expired or was deleted/)
    assert.equal(requestedKey, null, 'the deleted reference no longer resolves to an R2 key')
  } finally {
    process.argv = args
    cli.mock.restore()
    syncBuiltinESMExports()
  }
})

test('a legacy interrupted delete is fenced and converted by a sweep or a delete retry', async () => {
  for (const retry of ['scheduled sweep', 'explicit delete']) {
    const { env, db, r2 } = makeEnv()
    const now = Date.now()
    const day = utcDay(now)
    const key = `reports/${day}/legacy.json`
    await r2.put(key, '{}')
    db.sql.prepare('INSERT INTO crash_index (install_id, r2_key, received_day) VALUES (?, ?, ?)').run(INSTALL, key, day)
    db.sql.prepare('INSERT INTO telemetry_deletes (install_id, deleted_at, deleting) VALUES (?, 0, 1)').run(INSTALL)

    assert.equal((await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)).status, 204, retry)
    assert.equal((await worker.fetch(post('/v1/user-report', { ...userSample, installId: INSTALL }), env)).status, 204, retry)
    assert.equal((await worker.fetch(post('/v1/telemetry', [envelope(INSTALL)]), env)).status, 204, retry)
    assert.deepEqual([...r2.objects.keys()], [key])
    assert.equal(eventsFor(db, INSTALL), 0)

    if (retry === 'scheduled sweep') await worker.scheduled({}, env)
    else assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
    assert.equal(r2.objects.size, 0, retry)
    assert.equal(indexRows(db, INSTALL).length, 0, retry)
    const marker = db.sql.prepare('SELECT deleted_at, deleting FROM telemetry_deletes WHERE install_id = ?').get(INSTALL)
    assert.equal(marker.deleting, 0, retry)
    assert.ok(marker.deleted_at >= now, retry)
    db.sql.prepare('UPDATE telemetry_deletes SET deleted_at = ? WHERE install_id = ?').run(now - 29 * DAY, INSTALL)
    assert.equal((await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)).status, 204, retry)
    assert.equal(r2.objects.size, 0, retry)
  }
})

test('a known tombstone returns 204 before every limiter while an active install still receives 429', async () => {
  const { env, db, r2 } = makeEnv()
  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
  for (const refusing of ['REPORTS_PER_INSTALL', 'REPORTS_PER_NETWORK', 'REPORTS_CEILING']) {
    const limiter = limiters({ allow: (binding) => binding !== refusing })
    Object.assign(env, limiter.bindings)
    for (const [path, body] of ingestPaths(INSTALL)) assert.equal((await worker.fetch(post(path, body), env)).status, 204, `${path} / ${refusing}`)
    assert.deepEqual(limiter.calls, [], 'a deleted install never calls a limiter')
    for (const [path, body] of ingestPaths(OTHER)) assert.equal((await worker.fetch(post(path, body), env)).status, 429, `${path} / ${refusing}`)
  }
  assert.equal(eventsFor(db, INSTALL), 0)
  assert.equal(indexRows(db, INSTALL).length, 0)
  assert.equal(r2.objects.size, 0)
})

test('a delete completed while a refusing limiter is in flight still yields a terminal 204', async () => {
  for (const [path, body] of ingestPaths(INSTALL)) {
    const { env, db, r2 } = makeEnv()
    const waiting = Promise.withResolvers()
    const held = Promise.withResolvers()
    env.REPORTS_PER_INSTALL = {
      async limit({ key }) {
        if (key.startsWith('delete:')) return { success: true }
        waiting.resolve()
        await held.promise
        return { success: false }
      },
    }
    const ingestion = worker.fetch(post(path, body), env)
    await waiting.promise
    try {
      assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
    } finally {
      held.resolve()
    }
    assert.equal((await ingestion).status, 204, path)
    assert.equal(indexRows(db, INSTALL).length, 0, path)
    assert.equal(eventsFor(db, INSTALL), 0, path)
    assert.equal(r2.objects.size, 0, path)
  }
})

test('a mixed telemetry batch limits only active installs and stores only their events', async () => {
  const { env, db } = makeEnv()
  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
  const limiter = limiters({ allow: (binding, key) => binding !== 'REPORTS_PER_INSTALL' || key !== `telemetry:${INSTALL}` })
  Object.assign(env, limiter.bindings)
  assert.equal((await worker.fetch(post('/v1/telemetry', [envelope(INSTALL), envelope(OTHER)]), env)).status, 202)
  assert.equal(eventsFor(db, INSTALL), 0)
  assert.equal(eventsFor(db, OTHER), 1)
  assert.deepEqual(limiter.calls.filter(({ binding }) => binding === 'REPORTS_PER_INSTALL').map(({ key }) => key), [`telemetry:${OTHER}`])
})

test('a crash report or user-report after delete is refused with 204 for 30 days and stored only after 30 days', async () => {
  const { env, db, r2 } = makeEnv()
  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
  assert.equal((await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)).status, 204)
  const userBody = { app: 'launcher', version: '3.25.0', osBuild: '10.0.26300.1', message: 'Something broke', installId: INSTALL }
  assert.equal((await worker.fetch(post('/v1/user-report', userBody), env)).status, 204)
  assert.equal(indexRows(db, INSTALL).length, 0)
  assert.equal(r2.objects.size, 0)

  db.sql.prepare('UPDATE telemetry_deletes SET deleted_at = ? WHERE install_id = ?').run(Date.now() - (limits.keepDays + 1) * DAY, INSTALL)
  assert.equal((await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)).status, 202)
  assert.equal(indexRows(db, INSTALL).length, 1, 'after 30 days the tombstone expires')
  assert.equal(r2.objects.size, 1)
})

test('a report or user-report without an R2 bucket binding answers 503 and indexes nothing', async () => {
  const { env, db } = makeEnv()
  delete env.REPORTS
  assert.equal((await worker.fetch(post('/v1/report', sample), env)).status, 503)
  assert.equal((await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)).status, 503)
  const userBody = { app: 'launcher', version: '3.25.0', osBuild: '10.0.26300.1', message: 'Something broke' }
  assert.equal((await worker.fetch(post('/v1/user-report', userBody), env)).status, 503)
  assert.equal((await worker.fetch(post('/v1/user-report', { ...userBody, installId: INSTALL }), env)).status, 503)
  assert.equal(indexRows(db, INSTALL).length, 0)
})

test('a user-report whose R2 write fails answers 503 and removes its index row, and one in flight during delete leaves nothing', async () => {
  const userBody = { app: 'launcher', version: '3.25.0', osBuild: '10.0.26300.1', message: 'Something broke', installId: INSTALL }
  const failing = makeEnv()
  failing.env.REPORTS.put = async () => { throw new Error('simulated R2 write failure') }
  assert.equal((await worker.fetch(post('/v1/user-report', userBody), failing.env)).status, 503)
  assert.equal(indexRows(failing.db, INSTALL).length, 0)

  const { env, db, r2 } = makeEnv()
  let arrived
  const atPut = new Promise((resolve) => { arrived = resolve })
  let release
  const held = new Promise((resolve) => { release = resolve })
  const put = r2.put
  let heldOnce = false
  r2.put = async (key, body) => {
    if (!heldOnce) {
      heldOnce = true
      arrived()
      await held
    }
    return put(key, body)
  }
  const first = worker.fetch(post('/v1/user-report', userBody), env)
  await atPut
  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
  release()
  assert.equal((await first).status, 204)
  await worker.scheduled({}, env)
  assert.equal(indexRows(db, INSTALL).length, 0)
  assert.equal(r2.objects.size, 0)
})

test('a delete without an R2 bucket binding answers 503 and keeps telemetry events', async () => {
  const { env, db } = makeEnv()
  const envelope = { schema: 1, app: 'launcher', version: '3.25.0', channel: 'stable', install_id: INSTALL, session_id: 'a1b2c3d4e5f60718', ts: new Date().toISOString(), event: 'app.exit', props: {} }
  assert.equal((await worker.fetch(post('/v1/telemetry', [envelope]), env)).status, 202)
  delete env.REPORTS
  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 503)
  assert.equal(db.sql.prepare('SELECT COUNT(*) AS n FROM events WHERE install_id = ?').get(INSTALL).n, 1)
  assert.equal(db.sql.prepare('SELECT COUNT(*) AS n FROM telemetry_deletes WHERE install_id = ?').get(INSTALL).n, 0)
})

test('deleteCrashReports removes only the confirmed deletion set and never wipes an intervening insert', async () => {
  const db = fakeD1()
  const r2 = fakeR2()
  const day = utcDay(Date.now())
  const key1 = `reports/${day}/first.json`
  const key2 = `reports/${day}/second.json`
  await r2.put(key1, '{}')
  db.sql.prepare('INSERT INTO crash_index (install_id, r2_key, received_day) VALUES (?, ?, ?)').run(INSTALL, key1, day)
  const del = r2.delete
  let injected = false
  r2.delete = async (keys) => {
    await del(keys)
    if (!injected) {
      injected = true
      await r2.put(key2, '{}')
      db.sql.prepare('INSERT INTO crash_index (install_id, r2_key, received_day) VALUES (?, ?, ?)').run(INSTALL, key2, day)
    }
  }
  assert.equal(await deleteCrashReports(db, r2, INSTALL), 1)
  assert.equal(r2.objects.has(key1), false)
  assert.equal(r2.objects.has(key2), true)
  assert.deepEqual(indexRows(db, INSTALL).map((r) => r.r2_key), [key2])
  assert.equal(await deleteCrashReports(db, r2, INSTALL), 1)
  assert.equal(r2.objects.size, 0)
  assert.equal(indexRows(db, INSTALL).length, 0)
})

test('an interrupted multi-batch delete keeps unconfirmed index rows and tombstone so the scheduled sweep finishes', async () => {
  const { env, db, r2 } = makeEnv()
  const day = utcDay(Date.now())
  const insert = db.sql.prepare('INSERT INTO crash_index (install_id, r2_key, received_day) VALUES (?, ?, ?)')
  for (let i = 0; i < 1002; i++) {
    const key = `reports/${day}/${String(i).padStart(4, '0')}.json`
    await r2.put(key, '{}')
    insert.run(INSTALL, key, day)
  }
  const origDelete = r2.delete
  let batches = 0
  r2.delete = async (keys) => {
    batches += 1
    if (batches === 2) throw new Error('simulated R2 partial failure')
    return origDelete(keys)
  }
  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 503)
  assert.equal(r2.objects.size, 2, 'the first batch of 1000 objects was deleted')
  assert.equal(indexRows(db, INSTALL).length, 2, 'only the unconfirmed batch remains in the index')
  assert.equal(db.sql.prepare('SELECT COUNT(*) AS n FROM telemetry_deletes WHERE install_id = ?').get(INSTALL)?.n, 1)

  r2.delete = origDelete
  await worker.scheduled({}, env)
  assert.equal(r2.objects.size, 0)
  assert.equal(indexRows(db, INSTALL).length, 0)
  assert.equal(db.sql.prepare('SELECT COUNT(*) AS n FROM telemetry_deletes WHERE install_id = ?').get(INSTALL)?.n, 1)
})

test('a report whose delete-check fails answers 503 without throwing', async () => {
  const checkFails = makeEnv({ db: fakeD1({ failOn: 'SELECT 1 AS deleted' }) })
  assert.equal((await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), checkFails.env)).status, 503)
  assert.equal(checkFails.r2.objects.size, 0)
  assert.equal(indexRows(checkFails.db, INSTALL).length, 0)
})

test('paused limiter during delete leaves nothing stored after sweep and refuses subsequent ingestion with 204', async (t) => {
  const realNow = Date.now
  let clock = 1_800_000_000_000
  Date.now = () => clock
  t.after(() => { Date.now = realNow })

  for (const [path, body] of [
    ['/v1/report', { ...sample, installId: INSTALL }],
    ['/v1/user-report', { app: 'launcher', version: '3.25.0', osBuild: '10.0.26300.1', message: 'Something broke', installId: INSTALL }],
  ]) {
    const { env, db, r2 } = makeEnv()
    let arrived
    const atLimiter = new Promise((resolve) => { arrived = resolve })
    let release
    const held = new Promise((resolve) => { release = resolve })
    const origLimit = env.REPORTS_PER_INSTALL.limit
    let heldOnce = false
    env.REPORTS_PER_INSTALL = {
      async limit(arg) {
        if (!heldOnce && arg.key !== `delete:${INSTALL}`) {
          heldOnce = true
          arrived()
          await held
        }
        return origLimit(arg)
      },
    }
    const inflight = worker.fetch(post(path, body), env)
    await atLimiter
    assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
    clock += 5
    release()
    assert.equal((await inflight).status, 204)
    await worker.scheduled({}, env)
    assert.equal(indexRows(db, INSTALL).length, 0)
    assert.equal(r2.objects.size, 0)
    assert.equal((await worker.fetch(post(path, body), env)).status, 204)
    const envelope = { schema: 1, app: 'launcher', version: '3.25.0', channel: 'stable', install_id: INSTALL, session_id: 'a1b2c3d4e5f60718', ts: new Date(clock).toISOString(), event: 'app.exit', props: {} }
    assert.equal((await worker.fetch(post('/v1/telemetry', [envelope]), env)).status, 204)
    assert.equal(db.sql.prepare('SELECT COUNT(*) AS n FROM events WHERE install_id = ?').get(INSTALL).n, 0)
    assert.equal((await worker.fetch(post(path, { ...body, installId: OTHER }), env)).status, 202)
    assert.equal(indexRows(db, OTHER).length, 1)
  }
})

test('overlapping deletes never reopen ingestion and sweep leaves nothing stored', async () => {
  const { env, db, r2 } = makeEnv()
  await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)
  const origDelete = r2.delete
  let atSecond
  const reachedSecond = new Promise((resolve) => { atSecond = resolve })
  let releaseSecond
  const heldSecond = new Promise((resolve) => { releaseSecond = resolve })
  let delCalls = 0
  r2.delete = async (keys) => {
    delCalls += 1
    if (delCalls === 1) {
      atSecond()
      await heldSecond
    }
    return origDelete(keys)
  }

  const second = worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)
  await reachedSecond
  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)

  assert.equal((await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)).status, 204)
  assert.equal((await worker.fetch(post('/v1/user-report', { app: 'launcher', version: '3.25.0', osBuild: '10.0.26300.1', message: 'Help', installId: INSTALL }), env)).status, 204)
  const envelope = { schema: 1, app: 'launcher', version: '3.25.0', channel: 'stable', install_id: INSTALL, session_id: 'a1b2c3d4e5f60718', ts: new Date().toISOString(), event: 'app.exit', props: {} }
  assert.equal((await worker.fetch(post('/v1/telemetry', [envelope]), env)).status, 204)

  releaseSecond()
  assert.equal((await second).status, 204)
  await worker.scheduled({}, env)
  assert.equal(indexRows(db, INSTALL).length, 0)
  assert.equal(r2.objects.size, 0)
  assert.equal(db.sql.prepare('SELECT COUNT(*) AS n FROM events WHERE install_id = ?').get(INSTALL).n, 0)
})

test('clock skew across isolates leaves no orphaned object or index row after sweep', async (t) => {
  const realNow = Date.now
  let clock = 1_800_000_000_010
  Date.now = () => clock
  t.after(() => { Date.now = realNow })

  const { env, db, r2 } = makeEnv()
  let arrived
  const atPut = new Promise((resolve) => { arrived = resolve })
  let release
  const held = new Promise((resolve) => { release = resolve })
  const put = r2.put
  let heldOnce = false
  r2.put = async (key, body) => {
    if (!heldOnce) {
      heldOnce = true
      arrived()
      await held
    }
    return put(key, body)
  }

  const reportReq = worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)
  await atPut
  clock = 1_800_000_000_000
  assert.equal((await worker.fetch(post('/v1/telemetry/delete', { install_id: INSTALL }), env)).status, 204)
  release()
  assert.equal((await reportReq).status, 204)
  await worker.scheduled({}, env)
  assert.equal(r2.objects.size, 0)
  assert.equal(indexRows(db, INSTALL).length, 0)
  assert.equal((await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)).status, 204)
  assert.equal(r2.objects.size, 0)
})

test('scheduled sweep cleans leftover rows and objects within the seven-day window only', async () => {
  const { env, db, r2 } = makeEnv()
  const now = Date.now()
  const day = utcDay(now)
  const freshKey = `reports/${day}/fresh.json`
  const oldKey = `reports/${day}/old.json`
  await r2.put(freshKey, '{}')
  await r2.put(oldKey, '{}')
  db.sql.prepare('INSERT INTO crash_index (install_id, r2_key, received_day) VALUES (?, ?, ?), (?, ?, ?)').run(INSTALL, freshKey, day, OTHER, oldKey, day)
  db.sql.prepare('INSERT INTO telemetry_deletes (install_id, deleted_at, deleting) VALUES (?, ?, 0), (?, ?, 0)').run(INSTALL, now - 6 * DAY, OTHER, now - 8 * DAY)

  await worker.scheduled({}, env)
  assert.equal(indexRows(db, INSTALL).length, 0)
  assert.equal(r2.objects.has(freshKey), false)
  assert.equal(indexRows(db, OTHER).length, 1)
  assert.equal(r2.objects.has(oldKey), true)
})

test('the sweep isolates failures between installs and stores, reports the failure, and retries the next day', async (t) => {
  const clock = t.mock.method(Date, 'now', () => 1_800_000_000_000)
  const { env, db, r2 } = makeEnv()
  const now = Date.now()
  const posts = []
  env.DISCORD_WEBHOOK_REPORTS = 'https://discord.com/api/webhooks/123456/test'
  env.fetcher = async (_url, init) => { posts.push(JSON.parse(init.body).content) }
  for (const installId of [INSTALL, OTHER]) {
    assert.equal((await worker.fetch(post('/v1/telemetry', [envelope(installId)]), env)).status, 202)
  }
  const day = utcDay(now)
  const keyA = `reports/${day}/a.json`
  const keyB = `reports/${day}/b.json`
  await r2.put(keyA, '{}')
  await r2.put(keyB, '{}')
  db.sql.prepare('INSERT INTO crash_index (install_id, r2_key, received_day) VALUES (?, ?, ?), (?, ?, ?)').run(INSTALL, keyA, day, OTHER, keyB, day)
  db.sql.prepare('INSERT INTO telemetry_deletes (install_id, deleted_at, deleting) VALUES (?, ?, 0), (?, ?, 0)').run(INSTALL, now - 3_600_001, OTHER, now - 3_600_000)

  const del = r2.delete
  const attempted = []
  r2.delete = async (keys) => {
    attempted.push(...keys)
    if (keys.includes(keyA)) throw new Error('only first install R2 delete failed')
    return del(keys)
  }
  await worker.scheduled({}, env)
  assert.deepEqual(attempted, [keyA, keyB])
  assert.equal(indexRows(db, OTHER).length, 0)
  assert.equal(r2.objects.has(keyB), false)
  assert.equal(eventsFor(db, OTHER), 0)
  assert.equal(eventsFor(db, INSTALL), 0)
  assert.equal(indexRows(db, INSTALL).length, 1)
  assert.equal(r2.objects.has(keyA), true)
  assert.ok(posts.some((content) => content.includes('daily job failed: delete sweep')))

  r2.delete = del
  clock.mock.mockImplementation(() => now + DAY)
  await worker.scheduled({}, env)
  assert.equal(indexRows(db, INSTALL).length, 0)
  assert.equal(r2.objects.has(keyA), false)
})

test('the sweep still deletes crash reports when deleting that install’s events fails', async () => {
  const { env, db, r2 } = makeEnv()
  assert.equal((await worker.fetch(post('/v1/telemetry', [envelope(INSTALL)]), env)).status, 202)
  assert.equal((await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)).status, 202)
  db.sql.prepare('INSERT INTO telemetry_deletes (install_id, deleted_at, deleting) VALUES (?, ?, 0)').run(INSTALL, Date.now() - 60_000)
  db.before = (text) => { if (text.startsWith('DELETE FROM events WHERE install_id')) throw new Error('D1 events delete failed') }

  await worker.scheduled({}, env)
  assert.equal(eventsFor(db, INSTALL), 1)
  assert.equal(indexRows(db, INSTALL).length, 0)
  assert.equal(r2.objects.size, 0)
})

test('a contact submission whose R2 write fails answers 503 with CORS headers', async () => {
  const { env } = makeEnv()
  env.CONTACT_PER_IP = { limit: async () => ({ success: true }) }
  env.REPORTS.put = async () => { throw new Error('simulated R2 write failure') }
  const req = new Request('https://reports.getexo.app/v1/contact', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Origin: 'https://getexo.app', 'CF-Connecting-IP': '203.0.113.77' },
    body: JSON.stringify({ app: 'launcher', message: 'Help please' }),
  })
  const res = await worker.fetch(req, env)
  assert.equal(res.status, 503)
  assert.equal(res.headers.get('Access-Control-Allow-Origin'), 'https://getexo.app')
})

test('the daily job drops index rows older than 30 days and keeps recent ones', async () => {
  const { env, db } = makeEnv()
  const insert = db.sql.prepare('INSERT INTO crash_index (install_id, r2_key, received_day) VALUES (?, ?, ?)')
  insert.run(INSTALL, 'reports/old.json', utcDay(Date.now() - (limits.keepDays + 1) * DAY))
  insert.run(INSTALL, 'reports/edge.json', utcDay(Date.now() - (limits.keepDays - 1) * DAY))
  await worker.scheduled({}, env)
  const keys = db.sql.prepare('SELECT r2_key FROM crash_index ORDER BY r2_key').all().map((r) => r.r2_key)
  assert.deepEqual(keys, ['reports/edge.json'])
})

test('scheduled retention deletes previously scoped objects outside reports/ and prunes lifecycle-covered index rows', async (t) => {
  const { env, db, r2 } = makeEnv()
  const now = Date.now()
  assert.equal((await worker.fetch(post('/v1/report', { ...sample, installId: INSTALL }), env)).status, 202)
  const [expired] = r2.objects.keys()
  const day = utcDay(now)
  assert.equal(db.sql.prepare('SELECT sample_key FROM crash_days').get().sample_key, expired.split('/').slice(-2).join('/'))
  const legacy = `reports/${day}/legacy.json`
  const previousScoped = `${INSTALL}/${day}/previous.json`
  await r2.put(legacy, '{}')
  await r2.put(previousScoped, '{}')
  const insert = db.sql.prepare('INSERT INTO crash_index (install_id, r2_key, received_day) VALUES (?, ?, ?)')
  insert.run(INSTALL, legacy, day)
  insert.run(INSTALL, previousScoped, day)

  t.mock.method(Date, 'now', () => now + 32 * DAY)
  assert.equal((await worker.fetch(post('/v1/report', { ...sample, installId: OTHER }), env)).status, 202)
  const recent = indexRows(db, OTHER)[0].r2_key
  const del = r2.delete
  r2.delete = async () => { throw new Error('R2 retention delete failed') }
  await worker.scheduled({}, env)
  assert.deepEqual(indexRows(db, INSTALL).map(({ r2_key }) => r2_key), [previousScoped])
  assert.equal(r2.objects.has(previousScoped), true)
  r2.delete = del
  await worker.scheduled({}, env)
  assert.equal(indexRows(db, INSTALL).length, 0)
  assert.deepEqual([...r2.objects.keys()], [expired, legacy, recent])
  assert.equal(indexRows(db, OTHER).length, 1)
})

test('the index is keyed by install and key, so one report is not indexed twice', () => {
  const db = fakeD1()
  const insert = db.sql.prepare('INSERT INTO crash_index (install_id, r2_key, received_day) VALUES (?, ?, ?)')
  insert.run(INSTALL, 'reports/a.json', '2026-11-06')
  assert.throws(() => insert.run(INSTALL, 'reports/a.json', '2026-11-06'), /UNIQUE|constraint/i)
})
