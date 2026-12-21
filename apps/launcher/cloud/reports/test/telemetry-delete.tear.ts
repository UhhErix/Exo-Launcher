import { readFileSync } from 'node:fs'
import { DatabaseSync } from 'node:sqlite'
import { assert, choice, host, test, type Choice } from '@anomaly/tear/mbt'
import worker from '../src/worker.js'
import { installKey } from '../src/telemetry.js'
import { telemetryLimits } from '../src/limits.js'

type Act = { op: 'telemetry'; rows: 1 | 2 } | { op: 'flood' } | { op: 'report'; hold?: 'index' | 'put' } | { op: 'release'; failCleanup?: boolean } | { op: 'delete' } | { op: 'sweep' }
type Reply = { status: number; held: boolean; requests: number; noop?: boolean }
interface Snap {
  rows: number
  claims: number
  crashes: number
  objects: number
  outsideLifecycle: number
  limiter: Record<string, number>
}
interface State {
  step: number
  expected: number
  sent: number
  roundHasDelete: boolean
  acceptedInDeleteRound: number
  crashes: number
  held: boolean
  deletedWhileHeld: boolean
  tombstoned: boolean
}

const INSTALL = '5b0f3c9e-6a2d-4f7e-9c1b-2d8e4a7f0b13'
const KEY = installKey(INSTALL)
const IP = '203.0.113.9'
const CRASH = { app: 'launcher', version: '3.25.0', osBuild: '10.0.26300.1', errorType: 'SteamGameException', excerpt: '[2026-12-10T19:42:11.001Z] CRASH: unexpected end of stream', installId: INSTALL }

function configuredLimits(): Record<string, number> {
  const toml = readFileSync(new URL('../wrangler.toml', import.meta.url), 'utf8')
  const top = toml.split(/^\[env\./m)[0]
  const out: Record<string, number> = {}
  for (const block of top.split(/^\[\[ratelimits\]\]/m).slice(1)) {
    const name = /^name = "([A-Z_]+)"/m.exec(block)?.[1]
    const limit = /^simple = \{ limit = (\d+), period = 60 \}/m.exec(block)?.[1]
    if (name && limit) out[name] = Number(limit)
  }
  return out
}

const MIGRATIONS = ['0002_telemetry.sql', '0003_crash_index.sql', '0004_crash_days.sql', '0005_alert_days.sql', '0006_github_issues.sql', '0007_install_hours.sql', '0008_telemetry_deletes.sql']
const settle = () => new Promise<void>((resolve) => queueMicrotask(resolve))

function openApp() {
  const sql = new DatabaseSync(':memory:')
  for (const file of MIGRATIONS) sql.exec(readFileSync(new URL('../migrations/' + file, import.meta.url), 'utf8'))

  const limits = configuredLimits()
  const counts = new Map<string, number>()
  const limiterCalls: Record<string, number> = {}
  let holding: 'index' | 'put' | null = null
  let gate: Promise<void> = Promise.resolve()
  let openGate: (() => void) | null = null
  let reachedGate: (() => void) | null = null
  let heldPutKey: string | null = null
  let failDeleteForKey: string | null = null
  let held: { response: Promise<Response>; pending: Promise<unknown>[] } | null = null

  const statement = (text: string) => {
    let args: unknown[] = []
    const s = {
      bind(...values: unknown[]) {
        args = values
        return s
      },
      async run() {
        if (holding === 'index' && text.includes('INSERT INTO crash_index')) {
          holding = null
          reachedGate?.()
          reachedGate = null
          await gate
        }
        await settle()
        const r = sql.prepare(text).run(...args as never[])
        return { meta: { changes: r.changes } }
      },
      async all() {
        await settle()
        return { results: sql.prepare(text).all(...args as never[]) }
      },
      async first() {
        await settle()
        return sql.prepare(text).get(...args as never[]) ?? null
      },
    }
    return s
  }
  const TELEMETRY = { prepare: statement, async batch(list: { run(): Promise<unknown> }[]) { await settle(); const out = []; for (const s of list) out.push(await s.run()); return out } }
  const limiter = (binding: string) => ({
    async limit({ key }: { key: string }) {
      await settle()
      limiterCalls[binding] = (limiterCalls[binding] ?? 0) + 1
      const id = binding + '|' + key
      const n = (counts.get(id) ?? 0) + 1
      counts.set(id, n)
      return { success: n <= (limits[binding] ?? 1_000_000) }
    },
  })
  const objects = new Map<string, string>()
  let outsideLifecycle = 0
  const REPORTS = {
    async put(key: string, body: string) {
      if (holding === 'put') {
        holding = null
        heldPutKey = key
        reachedGate?.()
        reachedGate = null
        await gate
      }
      await settle()
      if (!key.startsWith('reports/')) outsideLifecycle++
      objects.set(key, body)
    },
    async list({ prefix }: { prefix: string }) {
      await settle()
      const keys = [...objects.keys()].filter((key) => key.startsWith(prefix))
      return { objects: keys.map((key) => ({ key })), truncated: false }
    },
    async delete(keys: string[]) {
      await settle()
      if (failDeleteForKey && keys.includes(failDeleteForKey)) {
        failDeleteForKey = null
        throw new Error('simulated late report cleanup failure')
      }
      for (const key of keys) objects.delete(key)
    },
  }
  const env = {
    REPORTS,
    TELEMETRY,
    REPORTS_PER_NETWORK: limiter('REPORTS_PER_NETWORK'),
    REPORTS_PER_INSTALL: limiter('REPORTS_PER_INSTALL'),
    REPORTS_CEILING: limiter('REPORTS_CEILING'),
  }

  const envelope = () => ({
    schema: 1,
    app: 'launcher',
    version: '3.25.0',
    channel: 'stable',
    install_id: INSTALL,
    session_id: 'a1b2c3d4e5f60718',
    ts: new Date().toISOString(),
    event: 'perf.frame',
    props: { n: 1 },
  })

  const send = (path: string, body: unknown, headers: Record<string, string> = {}) => {
    const pending: Promise<unknown>[] = []
    const ctx = { waitUntil: (p: Promise<unknown>) => pending.push(p) }
    const response = worker.fetch(new Request('https://reports.getexo.app' + path, { method: 'POST', headers: { 'content-type': 'application/json', ...headers }, body: JSON.stringify(body) }), env as never, ctx as never)
    return { response, pending }
  }

  return {
    sql,
    limiterCalls,
    async act(action: Act): Promise<Reply> {
      const headers = { 'CF-Connecting-IP': IP }
      if (action.op === 'delete') {
        const sent = send('/v1/telemetry/delete', { install_id: INSTALL })
        const response = await sent.response
        await Promise.allSettled(sent.pending)
        return { status: response.status, held: false, requests: 1 }
      }
      if (action.op === 'sweep') {
        await worker.scheduled({}, env as never)
        return { status: 200, held: false, requests: 0 }
      }
      if (action.op === 'report') {
        if (held) return { status: 0, held: false, requests: 0, noop: true }
        holding = action.hold ?? 'index'
        gate = new Promise<void>((resolve) => { openGate = resolve })
        let arrived: () => void = () => {}
        const atGate = new Promise<void>((resolve) => { arrived = resolve })
        reachedGate = arrived
        const report = send('/v1/report', CRASH)
        held = report
        const which = await Promise.race([atGate.then(() => 'held' as const), report.response.then(() => 'done' as const)])
        if (which === 'done') {
          holding = null
          openGate?.()
          openGate = null
          reachedGate = null
          held = null
          const response = await report.response
          await Promise.allSettled(report.pending)
          return { status: response.status, held: false, requests: 1 }
        }
        const del = send('/v1/telemetry/delete', { install_id: INSTALL })
        const response = await del.response
        await Promise.allSettled(del.pending)
        return { status: response.status, held: true, requests: 2 }
      }
      if (action.op === 'release') {
        const done = held
        if (!done) return { status: 0, held: false, requests: 0 }
        held = null
        const failedKey = action.failCleanup ? heldPutKey : null
        heldPutKey = null
        failDeleteForKey = failedKey
        openGate?.()
        openGate = null
        const response = await done.response
        await Promise.allSettled(done.pending)
        if (failedKey && failDeleteForKey === null) {
          await worker.scheduled({}, env as never)
          assert(!objects.has(failedKey), 'sweep-removes-late-unindexed-object', 'the late PUT survived the recovery sweep')
        }
        failDeleteForKey = null
        return { status: response.status, held: false, requests: 0 }
      }
      const rows = action.op === 'flood' ? telemetryLimits.eventsPerInstallHour - 240 : action.rows
      const events = Array.from({ length: rows }, envelope)
      const sent = send('/v1/telemetry', { schema: 1, events }, headers)
      const response = await sent.response
      await Promise.allSettled(sent.pending)
      return { status: response.status, held: false, requests: 1 }
    },
    observe(): Snap {
      return {
        rows: Number((sql.prepare('SELECT COUNT(*) AS n FROM events').get() as { n: number }).n),
        claims: Number((sql.prepare('SELECT COALESCE(SUM(n), 0) AS n FROM install_hours WHERE install_id = ?').get(KEY) as { n: number }).n),
        crashes: Number((sql.prepare('SELECT COUNT(*) AS n FROM crash_index WHERE install_id = ?').get(INSTALL) as { n: number }).n),
        objects: objects.size,
        outsideLifecycle,
        limiter: { ...limiterCalls },
      }
    },
    async close() {
      openGate?.()
      if (held) await held.response.catch(() => {})
    },
  }
}

const telemetry = host<ReturnType<typeof openApp>, Act, Reply, Snap>({
  open: () => openApp(),
  act: (app, action) => app.act(action),
  observe: (app) => app.observe(),
  close: (app) => app.close(),
})

export default test<Act, State, { telemetry: typeof telemetry }>({
  id: 'telemetry-delete-overlap',
  maxSteps: 12,
  concurrency: 2,
  hosts: { telemetry },
  state: () => ({ step: -1, expected: 0, sent: 0, roundHasDelete: false, acceptedInDeleteRound: 0, crashes: 0, held: false, deletedWhileHeld: false, tombstoned: false }),
  choices(w): Choice<Act>[] {
    if (w.state.held) return [
      choice<Act>({ op: 'delete' }, 3),
      choice<Act>({ op: 'release' }, 3),
      choice<Act>({ op: 'release', failCleanup: true }, 3),
    ]
    return [
      choice<Act>({ op: 'telemetry', rows: 1 }, 3),
      choice<Act>({ op: 'telemetry', rows: 2 }, 2),
      choice<Act>({ op: 'flood' }),
      choice<Act>({ op: 'report', hold: 'index' }, 2),
      choice<Act>({ op: 'report', hold: 'put' }, 2),
      choice<Act>({ op: 'delete' }, 2),
      choice<Act>({ op: 'sweep' }),
    ]
  },
  act(w, action) {
    if (w.step !== w.state.step) {
      w.state.step = w.step
      w.state.roundHasDelete = false
      w.state.acceptedInDeleteRound = 0
    }
    if (action.op === 'report') w.state.held = true
    w.hosts.telemetry.send(action)
  },
  reply(w, sent, reply) {
    const r = reply as Reply
    const action = sent.action
    if (r.noop) return
    w.state.sent += r.requests
    if (action.op === 'sweep') return
    if (action.op === 'delete') {
      if (r.status === 204) {
        w.state.expected = 0
        w.state.crashes = 0
        w.state.roundHasDelete = true
        w.state.tombstoned = true
        if (w.state.held) w.state.deletedWhileHeld = true
      }
      return
    }
    if (action.op === 'report') {
      if (!r.held) {
        w.state.held = false
        w.state.deletedWhileHeld = false
        return
      }
      if (r.status === 204) {
        w.state.expected = 0
        w.state.crashes = 0
        w.state.roundHasDelete = true
        w.state.tombstoned = true
        w.state.deletedWhileHeld = true
      }
      return
    }
    if (action.op === 'release') {
      if (r.status === 0) return
      if (r.status === 202) {
        assert(!w.state.tombstoned || !w.state.deletedWhileHeld, 'tombstone-blocks-held-report', '202 after tombstone')
        if (!w.state.deletedWhileHeld) w.state.crashes += 1
      }
      w.state.held = false
      w.state.deletedWhileHeld = false
      return
    }
    if (r.status === 202 && w.state.tombstoned && !w.state.roundHasDelete) {
      assert(false, 'tombstone-refuses-later-telemetry', '202 after tombstone')
    }
    if (r.status !== 202) return
    const rows = action.op === 'flood' ? telemetryLimits.eventsPerInstallHour - 240 : action.rows
    if (w.state.roundHasDelete) w.state.acceptedInDeleteRound += rows
    else w.state.expected += rows
  },
  check(w) {
    const snap = w.snapshots.telemetry
    assert(snap.outsideLifecycle === 0, 'report-keys-match-bucket-lifecycle', 'every report key must start with reports/')
    if (w.state.roundHasDelete) {
      assert(snap.rows === 0, 'delete-round-leaves-no-rows', snap.rows + ' rows survived a delete')
      assert(snap.crashes === 0, 'delete-round-leaves-no-crash-rows', snap.crashes + ' crash rows survived a delete')
      assert(snap.objects === 0, 'delete-round-leaves-no-report-objects', snap.objects + ' report objects survived a delete')
    } else {
      assert(snap.rows === w.state.expected, 'accepted-rows-are-stored', snap.rows + ' rows for ' + w.state.expected + ' accepted')
      assert(snap.crashes === w.state.crashes, 'accepted-crash-reports-are-indexed', snap.crashes + ' crash rows for ' + w.state.crashes + ' accepted')
      assert(snap.objects === w.state.crashes, 'accepted-crash-reports-are-stored', snap.objects + ' report objects for ' + w.state.crashes + ' accepted')
    }
    assert(snap.claims <= telemetryLimits.eventsPerInstallHour, 'hour-cap', snap.claims + ' claimed in one hour')
    const counted = snap.limiter.REPORTS_PER_NETWORK ?? 0
    if (!w.state.tombstoned) {
      assert(counted === w.state.sent, 'active-network-counted-once', counted + ' counts for ' + w.state.sent + ' active requests')
    } else {
      assert(counted <= w.state.sent, 'network-never-double-counted', counted + ' counts for ' + w.state.sent + ' requests')
    }
  },
})
