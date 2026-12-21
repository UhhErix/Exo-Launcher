import { limits, telemetryLimits } from './limits.js'
import { ReportError, parseReport, reportInstallId } from './validate.js'
import { TelemetryError, parseBatch, parseDelete } from './telemetry.js'
import { claimBatch, convertLegacyDelete, deleteInstall, deletedInstalls, insertEvents, isInstallDeleted, pruneInstallHours, recentTombstones, recordInstallDelete, releaseBatch, runRetention, utcDay } from './telemetry-store.js'
import { addCrashIndex, crashIndexDeleted, deleteCrashReports, installReportPrefix, pruneCrashIndex, removeCrashIndex } from './crash-store.js'
import { ContactError, contactLimits, parseContact } from './contact.js'
import { ALERT_AT, alertOf, claimAlert, countReport, dailyMessage, digestOf, discordBody, heldBack, isDiscordWebhook, pausedAlert, pruneAlertDays, pruneCrashDays, userAlertOf } from './triage.js'
import { isTestRun, isVersionSkew } from './fingerprint.js'
import { parseUserReport, userLimits } from './user-report.js'
import { counted } from './signal.js'
import { selfTest } from './selftest.js'

const HOUR_MS = 60 * 60 * 1000
const SITE = 'https://getexo.app'
const CONTACT_FROM = 'contact@getexo.app'
const APP_NAMES = { launcher: 'Launcher', cinema: 'Cinema', browser: 'Browser', other: 'Other' }

const ROUTES = [
  ['contact', /^\/v1\/contact$/], ['report', /^\/v1\/report$/], ['user-report', /^\/v1\/user-report$/],
  ['telemetry', /^\/v1\/telemetry$/], ['telemetry-delete', /^\/v1\/telemetry\/delete$/], ['health', /^\/health$/],
]

const worker = counted('reports', ROUTES, {
  async fetch(request, env, ctx) {
    const url = new URL(request.url)
    if (url.pathname === '/health') {
      if (request.method !== 'GET') return new Response('GET only', { status: 405, headers: { Allow: 'GET' } })
      const ok = Boolean(env.REPORTS && env.TELEMETRY)
      return new Response(JSON.stringify({ ok }), { status: ok ? 200 : 503, headers: { 'content-type': 'application/json', 'cache-control': 'no-store' } })
    }
    if (url.pathname === '/v1/contact') return contact(request, env)
    if (url.pathname === '/v1/report') {
      if (request.method !== 'POST') return new Response('POST only', { status: 405, headers: { Allow: 'POST' } })
      return receive(request, env, ctx)
    }
    if (url.pathname === '/v1/user-report') {
      if (request.method !== 'POST') return new Response('POST only', { status: 405, headers: { Allow: 'POST' } })
      return receiveUserReport(request, env)
    }
    if (url.pathname === '/v1/telemetry' || url.pathname === '/v1/telemetry/delete') {
      if (request.method !== 'POST') return new Response(null, { status: 405, headers: { Allow: 'POST' } })
      return telemetry(request, env, url.pathname)
    }
    return new Response('Not found', { status: 404 })
  },

  async scheduled(controller, env) {
    await selfTest(env, (url, init) => (new URL(url).hostname === 'reports.getexo.app' ? worker.fetch(new Request(url, init), env, {}) : fetch(url, init)))
    if (!env.TELEMETRY) return
    const now = Date.now()
    const db = env.TELEMETRY
    const failed = []
    const steps = [
      ['delete sweep', () => sweepDeletes(db, env.REPORTS, now)],
      ['retention', () => runRetention(db, now)],
      ['install hour pruning', () => pruneInstallHours(db, now)],
      ['crash index pruning', () => pruneCrashIndex(db, env.REPORTS, now)],
      ['crash count pruning', () => pruneCrashDays(db, now)],
      ['alert tally pruning', () => pruneAlertDays(db, now)],
    ]
    for (const [name, step] of steps) {
      try { await step() } catch { failed.push(name) }
    }
    let digest = null
    try { digest = await digestOf(db, now) } catch { failed.push('digest') }
    const yesterday = utcDay(now - 24 * HOUR_MS)
    const message = dailyMessage(digest, failed, await heldBack(db, yesterday), yesterday)
    if (message) await tellTeam(env, message)
  },
})

export default worker

async function triage(env, report, key, day) {
  if (!env.TELEMETRY) return
  const testRun = isTestRun(report)
  const suppress = testRun || isVersionSkew(report)
  try {
    const total = await countReport(env.TELEMETRY, report, key, day)
    if (!suppress && ALERT_AT.includes(total)) {
      const does = await claimAlert(env.TELEMETRY, day)
      if (does === 'send') await tellTeam(env, alertOf(report, total))
      else if (does === 'pause') await tellTeam(env, pausedAlert(day))
    }
  } catch {}
}

async function tellTeam(env, { subject, text }) {
  if (!isDiscordWebhook(env.DISCORD_WEBHOOK_REPORTS)) return
  const post = env.fetcher ?? ((...args) => fetch(...args))
  await Promise.allSettled([
    post(env.DISCORD_WEBHOOK_REPORTS, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(discordBody({ subject, text })) }),
  ])
}

async function sweepDeletes(db, bucket, now) {
  let installs
  try {
    installs = await recentTombstones(db, now)
  } catch (error) {
    if (/no such table/i.test(String(error?.message ?? error))) return
    throw error
  }
  let firstError = null
  for (const { install_id: installId, deleting } of installs) {
    try {
      if (deleting) await convertLegacyDelete(db, installId, now)
    } catch (error) {
      firstError ??= error
    }
    try {
      await deleteInstall(db, installId)
    } catch (error) {
      firstError ??= error
    }
    try {
      await deleteCrashReports(db, bucket, installId)
    } catch (error) {
      firstError ??= error
    }
  }
  if (firstError) throw firstError
}

async function receive(request, env, ctx) {
  const now = Date.now()
  if (!isJson(request.headers.get('Content-Type'))) return new Response('JSON only', { status: 415 })
  const declared = request.headers.get('Content-Length')
  if (declared !== null && !(Number(declared) <= limits.bodyBytes)) return new Response('Too large', { status: 413 })
  const text = await readCapped(request, limits.bodyBytes)
  if (text === null) return new Response('Too large', { status: 413 })

  let report
  let installId
  try {
    const value = JSON.parse(text)
    report = parseReport(value)
    installId = reportInstallId(value)
  } catch (error) {
    if (error instanceof ReportError) return new Response(error.message, { status: error.status })
    return new Response('Not JSON', { status: 400 })
  }

  const refusal = await reportRefusal(env, request, 'report', installId, now)
  if (refusal) return refusal

  const day = utcDay(now)
  const file = `${day}/${crypto.randomUUID()}.json`
  const key = reportPrefix(installId) + file

  const kept = await storeReport(env, installId, key, day, now, () => env.REPORTS.put(key, JSON.stringify(report), { httpMetadata: { contentType: 'application/json' } }))
  if (kept === 'unavailable') return new Response('Unavailable', { status: 503 })
  if (kept === 'deleted') return new Response(null, { status: 204 })
  const counted = triage(env, report, installId === null ? key : file, day)
  if (ctx?.waitUntil) ctx.waitUntil(counted)
  else await counted
  return new Response(null, { status: 202 })
}

async function receiveUserReport(request, env) {
  const now = Date.now()
  if (request.headers.has('Origin')) return empty(403)
  if (!isJson(request.headers.get('Content-Type'))) return new Response('JSON only', { status: 415 })
  const declared = request.headers.get('Content-Length')
  if (declared !== null && !(Number(declared) <= userLimits.bodyBytes)) return new Response('Too large', { status: 413 })
  const text = await readCapped(request, userLimits.bodyBytes)
  if (text === null) return new Response('Too large', { status: 413 })

  let report
  let installId
  try {
    const value = JSON.parse(text)
    report = parseUserReport(value)
    installId = reportInstallId(value)
  } catch (error) {
    if (error instanceof ReportError) return new Response(error.message, { status: error.status })
    return new Response('Not JSON', { status: 400 })
  }
  const refusal = await reportRefusal(env, request, 'user-report', installId, now)
  if (refusal) return refusal

  const day = utcDay(now)
  const ref = crypto.randomUUID().replace(/-/g, '').slice(0, 8)
  const file = `${day}/user-${crypto.randomUUID()}.json`
  const key = reportPrefix(installId) + file
  const stored = { ...report, ref }

  const kept = await storeReport(env, installId, key, day, now, () => env.REPORTS.put(key, JSON.stringify(stored), { httpMetadata: { contentType: 'application/json' } }))
  if (kept === 'unavailable') return new Response('Unavailable', { status: 503 })
  if (kept === 'deleted') return new Response(null, { status: 204 })
  const locator = installId === null ? { key } : { reference: file }
  await tellTeam(env, userAlertOf(stored, locator)).catch(() => {})
  return Response.json({ ref }, { status: 202 })
}

const reportPrefix = (installId) => installId === null ? limits.prefix : installReportPrefix(installId)

async function reportRefusal(env, request, route, installId, now) {
  const deleted = () => installId !== null && env.TELEMETRY && isInstallDeleted(env.TELEMETRY, installId, now)
  try {
    if (await deleted()) return empty(204)
    if (await admitted(env, request, route, installId === null ? [] : [installId])) return null
    return await deleted() ? empty(204) : new Response('Slow down', { status: 429 })
  } catch {
    return empty(503)
  }
}

async function storeReport(env, installId, key, day, now, write) {
  if (!env.REPORTS) return 'unavailable'
  if (installId !== null) {
    if (!env.TELEMETRY) return 'unavailable'
    try {
      if (!(await addCrashIndex(env.TELEMETRY, installId, key, day, now))) return 'deleted'
    } catch {
      return 'unavailable'
    }
  }
  try {
    await write()
  } catch {
    if (installId !== null) {
      await env.REPORTS.delete([key]).then(() => removeCrashIndex(env.TELEMETRY, installId, key)).catch(() => {})
    }
    return 'unavailable'
  }
  if (installId !== null) {
    let deleted = false
    try {
      deleted = await crashIndexDeleted(env.TELEMETRY, installId, key, now)
    } catch {
      const removed = await env.REPORTS.delete([key]).then(() => true, () => false)
      if (removed) await removeCrashIndex(env.TELEMETRY, installId, key).catch(() => {})
      return 'unavailable'
    }
    if (deleted) {
      try {
        await env.REPORTS.delete([key])
      } catch {
        return 'unavailable'
      }
      await removeCrashIndex(env.TELEMETRY, installId, key).catch(() => {})
      return 'deleted'
    }
  }
  return 'stored'
}

async function telemetry(request, env, path) {
  const now = Date.now()
  if (request.headers.has('Origin')) return empty(403)
  const deleting = path === '/v1/telemetry/delete'
  if (!env.TELEMETRY || (deleting && !env.REPORTS)) return empty(503)
  const max = deleting ? telemetryLimits.deleteBodyBytes : telemetryLimits.bodyBytes
  const declared = request.headers.get('Content-Length')
  if (declared !== null && !(Number(declared) <= max)) return empty(413)
  const text = await readCapped(request, max)
  if (text === null) return empty(413)

  try {
    const value = JSON.parse(text)
    return deleting ? await deleteTelemetry(env, request, value, now) : await receiveTelemetry(env, request, value, now)
  } catch (error) {
    if (error instanceof TelemetryError || error instanceof SyntaxError) return empty(400)
    return empty(503)
  }
}

async function receiveTelemetry(env, request, value, now) {
  const rows = parseBatch(value, now)
  if (rows.length === 0) return empty(202)

  const db = env.TELEMETRY
  const active = new Map()
  for (const row of rows) active.set(row.install_id, (active.get(row.install_id) ?? 0) + 1)
  const distinct = active.size
  for (const id of await deletedInstalls(db, [...active.keys()], now)) active.delete(id)
  if (!active.size) return empty(204)
  if (!(await admitted(env, request, 'telemetry', active.keys()))) {
    const deleted = await deletedInstalls(db, [...active.keys()], now)
    return empty(deleted.length === active.size ? 204 : 429)
  }

  const claimed = await claimBatch(db, active, now)
  const release = (counts) => releaseBatch(db, counts, now).catch(() => {})
  try {
    if (claimed.size !== active.size) {
      const missed = [...active.keys()].filter((id) => !claimed.has(id))
      if ((await deletedInstalls(db, missed, now)).length !== missed.length) {
        await release(claimed)
        return empty(429)
      }
    }
    if (!claimed.size) return empty(204)
    const accepted = claimed.size === distinct
      ? rows : rows.filter((row) => claimed.has(row.install_id))
    const refused = await insertEvents(db, accepted, now)
    if (refused.length) await release(new Map(refused.map((id) => [id, claimed.get(id)])))
    return empty(refused.length === claimed.size ? 204 : 202)
  } catch (error) {
    await release(claimed)
    throw error
  }
}

async function deleteTelemetry(env, request, value, now) {
  const installId = parseDelete(value)
  if (!(await admitted(env, request, 'delete', [installId]))) return empty(429)
  await recordInstallDelete(env.TELEMETRY, installId, now)
  await deleteInstall(env.TELEMETRY, installId)
  await deleteCrashReports(env.TELEMETRY, env.REPORTS, installId)
  return empty(204)
}

const empty = (status) => new Response(null, { status })

async function admitted(env, request, route, installIds) {
  if (!(await env.REPORTS_PER_NETWORK.limit({ key: `${route}:${networkOf(request.headers.get('CF-Connecting-IP'))}` })).success) return false
  for (const id of installIds) {
    if (!(await env.REPORTS_PER_INSTALL.limit({ key: `${route}:${id}` })).success) return false
  }
  return (await env.REPORTS_CEILING.limit({ key: route })).success
}

export function networkOf(ip) {
  if (!ip) return 'unknown'
  if (!ip.includes(':')) return ip
  if (ip.includes('.')) return ip.slice(ip.lastIndexOf(':') + 1)
  const [head, tail = ''] = ip.toLowerCase().split('::')
  const left = head ? head.split(':') : []
  const right = ip.includes('::') && tail ? tail.split(':') : []
  const groups = ip.includes('::') ? [...left, ...Array(8 - left.length - right.length).fill('0'), ...right] : left
  return `${groups.slice(0, 4).map((g) => g.replace(/^0+(?=.)/, '')).join(':')}::/64`
}

async function contact(request, env) {
  if (request.headers.get('Origin') !== SITE) return empty(403)
  const cors = { 'Access-Control-Allow-Origin': SITE, Vary: 'Origin' }
  if (request.method === 'OPTIONS') {
    return new Response(null, { status: 204, headers: { ...cors, 'Access-Control-Allow-Methods': 'POST', 'Access-Control-Allow-Headers': 'Content-Type', 'Access-Control-Max-Age': '600' } })
  }
  if (request.method !== 'POST') return new Response(null, { status: 405, headers: { ...cors, Allow: 'POST, OPTIONS' } })
  if (!isJson(request.headers.get('Content-Type'))) return new Response(null, { status: 415, headers: cors })
  const declared = request.headers.get('Content-Length')
  if (declared !== null && !(Number(declared) <= contactLimits.bodyBytes)) return new Response(null, { status: 413, headers: cors })
  const text = await readCapped(request, contactLimits.bodyBytes)
  if (text === null) return new Response(null, { status: 413, headers: cors })

  let message
  try {
    message = parseContact(JSON.parse(text))
  } catch (error) {
    if (error instanceof ContactError) return Response.json({ field: error.field, problem: error.problem }, { status: 400, headers: cors })
    return new Response(null, { status: 400, headers: cors })
  }
  if (message.spam) return new Response(null, { status: 202, headers: cors })

  const ip = request.headers.get('CF-Connecting-IP') ?? 'unknown'
  if (!(await env.CONTACT_PER_IP.limit({ key: ip })).success) return Response.json({ field: null, problem: 'Slow down: try again in a minute.' }, { status: 429, headers: cors })
  if (!env.REPORTS) return new Response(null, { status: 503, headers: cors })

  const { spam, ...stored } = message
  try {
    await env.REPORTS.put(`contact/${utcDay(Date.now())}/${crypto.randomUUID()}.json`, JSON.stringify(stored), { httpMetadata: { contentType: 'application/json' } })
  } catch {
    return new Response(null, { status: 503, headers: cors })
  }
  await notify(env, stored).catch(() => {})
  return new Response(null, { status: 202, headers: cors })
}

function notify(env, { app, email, message }) {
  return mail(env, {
    subject: `Exo contact: ${APP_NAMES[app]}`,
    text: `App: ${APP_NAMES[app]}\nReply to: ${email ?? 'nobody (no address given)'}\n\n${message}\n`,
    replyTo: email,
  })
}

async function mail(env, { subject, text, replyTo }) {
  if (!env.CONTACT_MAIL || !env.CONTACT_TO) return
  const EmailMessage = env.EmailMessage ?? (await import('cloudflare:email')).EmailMessage
  const headers = [
    `From: Exo <${CONTACT_FROM}>`,
    `To: ${env.CONTACT_TO}`,
    `Subject: ${subject.replace(/[\r\n]+/g, ' ')}`,
    'MIME-Version: 1.0',
    'Content-Type: text/plain; charset=utf-8',
    'Content-Transfer-Encoding: base64',
  ]
  if (replyTo) headers.push(`Reply-To: ${replyTo}`)
  const raw = `${headers.join('\r\n')}\r\n\r\n${base64(new TextEncoder().encode(text))}`
  await env.CONTACT_MAIL.send(new EmailMessage(CONTACT_FROM, env.CONTACT_TO, raw))
}

function base64(bytes) {
  let binary = ''
  for (const byte of bytes) binary += String.fromCharCode(byte)
  return btoa(binary).replace(/.{76}/g, '$&\r\n')
}

function isJson(type) {
  return type !== null && /^application\/json(;|$)/i.test(type.trim())
}

async function readCapped(request, max) {
  if (!request.body) return ''
  const reader = request.body.getReader()
  const chunks = []
  let total = 0
  for (;;) {
    const { done, value } = await reader.read()
    if (done) break
    total += value.byteLength
    if (total > max) {
      await reader.cancel()
      return null
    }
    chunks.push(value)
  }
  const bytes = new Uint8Array(total)
  let at = 0
  for (const chunk of chunks) {
    bytes.set(chunk, at)
    at += chunk.byteLength
  }
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes)
  } catch {
    return ''
  }
}
