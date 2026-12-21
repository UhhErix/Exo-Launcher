import { readFileSync } from 'node:fs'
import { DatabaseSync } from 'node:sqlite'
import { assert, choice, host, test, type Choice } from '@anomaly/tear/mbt'
import worker from '../src/worker.js'

type Act = { op: 'report' } | { op: 'bad' } | { op: 'health' }
type Reply = { status: number }
interface Snap {
  objects: number
  index: number
  alerts: number
  newAlerts: number
  limiter: Record<string, number>
}
interface State {
  sent: number
  accepted: number
  groups: number
}

const INSTALL = '5b0f3c9e-6a2d-4f7e-9c1b-2d8e4a7f0b13'
const IP = '198.51.100.7'
const sample = {
  app: 'launcher',
  version: '3.24.1',
  osBuild: '10.0.26300.1',
  errorType: 'SteamGameException',
  excerpt: 'Steam did not start the game in time',
}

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

  const objects = new Map<string, string>()
  const alerts: string[] = []
  const limits = configuredLimits()
  const counts = new Map<string, number>()
  const limiterCalls: Record<string, number> = {}

  const statement = (text: string) => {
    let args: unknown[] = []
    const sync = () => {
      const prepared = sql.prepare(text)
      if (/^\s*(select|with)\b/i.test(text)) return { meta: { changes: 0 }, results: prepared.all(...args as never[]) }
      return { meta: { changes: prepared.run(...args as never[]).changes } }
    }
    const s = {
      bind(...values: unknown[]) {
        args = values
        return s
      },
      async run() {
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
      sync,
    }
    return s
  }
  const TELEMETRY = {
    prepare: statement,
    async batch(statements: { sync(): unknown }[]) {
      await settle()
      return statements.map((s) => s.sync())
    },
  }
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
  const REPORTS = {
    async put(key: string, body: string) {
      await settle()
      objects.set(key, body)
    },
    async delete(keys: string[]) {
      await settle()
      for (const key of keys) objects.delete(key)
    },
  }
  const env = {
    REPORTS,
    TELEMETRY,
    REPORTS_PER_NETWORK: limiter('REPORTS_PER_NETWORK'),
    REPORTS_PER_INSTALL: limiter('REPORTS_PER_INSTALL'),
    REPORTS_CEILING: limiter('REPORTS_CEILING'),
    DISCORD_WEBHOOK_REPORTS: 'https://discord.com/api/webhooks/123456/abcdef',
    async fetcher(_url: string, init: RequestInit) {
      alerts.push(String(init.body))
      return new Response(null, { status: 204 })
    },
  }

  return {
    sql,
    objects,
    alerts,
    limiterCalls,
    async act(action: Act): Promise<Reply> {
      const pending: Promise<unknown>[] = []
      const ctx = { waitUntil: (p: Promise<unknown>) => pending.push(p) }
      let response: Response
      if (action.op === 'report') {
        const body = JSON.stringify({ ...sample, installId: INSTALL })
        response = await worker.fetch(new Request('https://reports.getexo.app/v1/report', { method: 'POST', headers: { 'content-type': 'application/json', 'CF-Connecting-IP': IP }, body }), env as never, ctx as never)
      } else if (action.op === 'bad') {
        const body = JSON.stringify({ ...sample, installId: INSTALL, version: 'not-a-version' })
        response = await worker.fetch(new Request('https://reports.getexo.app/v1/report', { method: 'POST', headers: { 'content-type': 'application/json', 'CF-Connecting-IP': IP }, body }), env as never, ctx as never)
      } else {
        response = await worker.fetch(new Request('https://reports.getexo.app/health'), env as never, ctx as never)
      }
      await Promise.allSettled(pending)
      return { status: response.status }
    },
    observe(): Snap {
      return {
        objects: objects.size,
        index: Number((sql.prepare('SELECT COUNT(*) AS n FROM crash_index').get() as { n: number }).n),
        alerts: alerts.length,
        newAlerts: alerts.filter((body) => body.includes('(new error)')).length,
        limiter: { ...limiterCalls },
      }
    },
  }
}

const reports = host<ReturnType<typeof openApp>, Act, Reply, Snap>({
  open: () => openApp(),
  act: (app, action) => app.act(action),
  observe: (app) => app.observe(),
})

export default test<Act, State, { reports: typeof reports }>({
  id: 'reports-alert-and-store',
  maxSteps: 10,
  concurrency: 2,
  hosts: { reports },
  state: () => ({ sent: 0, accepted: 0, groups: 0 }),
  choices(): Choice<Act>[] {
    return [choice<Act>({ op: 'report' }, 4), choice<Act>({ op: 'bad' }), choice<Act>({ op: 'health' })]
  },
  act(w, action) {
    if (action.op === 'report') w.state.sent += 1
    w.hosts.reports.send(action)
  },
  reply(w, sent, reply) {
    const r = reply as Reply
    if (sent.action.op === 'report' && r.status === 202) {
      w.state.accepted += 1
      w.state.groups = 1
    }
  },
  check(w) {
    const snap = w.snapshots.reports
    assert(snap.objects === w.state.accepted, 'one-object-per-accepted-report', snap.objects + ' objects for ' + w.state.accepted + ' accepted reports')
    assert(snap.index === w.state.accepted, 'one-index-row-per-accepted-report', snap.index + ' index rows for ' + w.state.accepted + ' accepted reports')
    assert((snap.limiter.REPORTS_PER_NETWORK ?? 0) === w.state.sent, 'network-counted-once', (snap.limiter.REPORTS_PER_NETWORK ?? 0) + ' counts for ' + w.state.sent + ' requests')
    assert(snap.newAlerts === w.state.groups, 'one-alert-per-new-error', snap.newAlerts + ' new-error alerts for ' + w.state.groups + ' new errors')
  },
})

