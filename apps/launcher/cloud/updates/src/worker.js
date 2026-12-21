// Exo's update address (../README.md): each Exo app asks here for its newest version and downloads through here, so no
// app names a host that can change under it. Everything is served from the mirror, R2 bucket `exo-releases` (binding MIRROR):
//   <app>/latest.json            the manifest for the newest release (schema 2, see README.md)
//   <app>/<tag>/<file>           the release files, immutable under their tag
//   <app>/CHANGELOG.md           each app's change list, for getexo.app's Changelog pages (/v1/<app>/changelog)
//   <app>/<tag>/payload-manifest.json   every file of the installed app at that release: path, size, SHA-256 (/v1/<app>/payload/<tag>)
//   <app>/files/<sha256>.gz      one app file, gzipped, named by the SHA-256 of its bytes (/v1/<app>/file/<sha256>), never replaced
//   launcher/<tag>/files.json, files.pack   Exo Launcher's file-level update: the file list and the pack its byte ranges come from
//   cache/<github path>          Exo's copy of the GitHub paths the Launcher pins (/v1/cache/<github path>), read-only, by exact key
// Exo Launcher's and Exo Cinema's releases come from GitHub (github.js): the Worker reads each app's newest stable release,
// writes its manifest and small files into the mirror, and copies large files into R2 the first time they are asked for (or
// on the next cron tick), so the apps still only ever talk to this address. Manual publish-release.ps1 uploads (including
// Cinema's payload-manifest.json and /file/<sha256>) stay compatible. cache is cache-mirror.mjs.
import { CHECK_SECONDS, DELTA, EXOPACK_DELTA, EXOPACK_FULL, GITHUB_APPS, LARGE, NAMES, RELEASE_APPS, assetsOf, createTimings, filesOf, fill, hasCurrentEpochMeta, isCurrentLine, isFillBusy, isPruned, materialize, namesOf, needsSameTagDelta, peekReleaseCache, promote, readAbsentParts, readPointer, reconcileChangelog, recordAbsentParts, releaseForTag, startFill, stream, supersedes } from './github.js'
import { record } from './signal.js'
import { r2Store, runWatch } from './watch.js'

const LATEST = /^\/v1\/(launcher|cinema|browser)\/latest$/
const DOWNLOAD = /^\/v1\/(launcher|cinema|browser)\/download\/(v\d{1,4}\.\d{1,4}\.\d{1,4})\/([A-Za-z0-9.-]{1,64})$/
const CHANGELOG = /^\/v1\/(launcher|cinema|browser)\/changelog$/
// File-level updates (misc/updates/file-level-updates.md): an app reads the new release's file list, then fetches only the
// files it doesn't already have, each by the SHA-256 of its bytes. A release without a list answers 404 and the app uses Setup.
const PAYLOAD = /^\/v1\/(launcher|cinema|browser)\/payload\/(v\d{1,4}\.\d{1,4}\.\d{1,4})$/
const FILE = /^\/v1\/(launcher|cinema|browser)\/file\/([0-9a-f]{64})$/
// The newest-version answer is kept at the edge for a minute: a release reaches everyone within about a minute.
const FRESH_SECONDS = 60
// Worker versions share the edge cache. Bump each affected app's key when its latest response changes.
const CACHE_SCHEMA = { launcher: 5, cinema: 6, browser: 1 }
const TAG_SECONDS = 86400
// A change list changes with each release, so it is kept at the edge a minute, as the newest-version answer is.
const CHANGELOG_SECONDS = 60
const CHANGELOG_TYPE = 'text/markdown; charset=utf-8'
/** Exo's cache: a GitHub path is served from R2 under `cache/`, by exact key. Pinned content (a commit, a tag's file) is immutable. */
const CACHE_PREFIX = '/v1/cache/'
const CACHE_SEGMENT = /^[A-Za-z0-9._-]{1,200}$/
const CACHE_REF = /^[0-9a-f]{40}$/
const CACHE_IMMUTABLE_SECONDS = 31536000
const CACHE_POINTER_SECONDS = 300
const MUTABLE_CACHE_KEY = /\/releases\/latest$|^cache\/exo\/dlss-swapper\/catalog\.json$/
// Do not serve existing R2 copies of withheld third-party frame generation mods.
const WITHHELD_REPOS = new Set(['optiscaler/optiscaler', 'dashdogy/mfg-unlocker', 'sdli1995/dlssg_for_sm86'])
/** Keep negative answers for withheld objects out of the normal cache-miss path. */
const WITHHELD_SECONDS = 3600
/** Launcher's file-level and ExoPack updates are optional pairs; Cinema only serves its three required files. */
/** Every file an app's release can serve; nothing else under a tag is ever served. */
const servedOf = (app) => (app === 'launcher' ? { ...filesOf(app), ...DELTA, ...EXOPACK_DELTA, ...EXOPACK_FULL } : filesOf(app))
const downloadParts = Object.fromEntries(RELEASE_APPS.map((app) => [
  app, new Map(Object.entries(servedOf(app)).map(([part, file]) => [file, part])),
]))

function resolveRoute(url) {
  const path = url.pathname
  let match
  if ((match = LATEST.exec(path))) return { route: 'latest', app: match[1] }
  if ((match = DOWNLOAD.exec(path))) return { route: 'download', app: match[1], tag: match[2], name: match[3] }
  if ((match = CHANGELOG.exec(path))) return { route: 'changelog', app: match[1] }
  if ((match = PAYLOAD.exec(path))) return { route: 'payload', app: match[1], tag: match[2] }
  if ((match = FILE.exec(path))) return { route: 'file', app: match[1], hash: match[2] }
  if (path.startsWith(CACHE_PREFIX)) {
    const key = cacheKey(url)
    return { route: isWithheldCacheKey(key) ? 'cache-withheld' : 'cache', key }
  }
  return { route: path === '/health' ? 'health' : 'other' }
}

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url)
    const { route, app, tag, name, hash, key } = resolveRoute(url)
    let response
    try {
      if (request.method !== 'GET' && request.method !== 'HEAD') response = new Response('GET only', { status: 405, headers: { allow: 'GET, HEAD' } })
      else if (route === 'latest') response = await latest(app, url.origin, request, env, ctx)
      else if (route === 'download') response = await download(app, tag, name, request, env, ctx).catch(unavailableDownload)
      else if (route === 'changelog') response = await changelog(app, request, env)
      else if (route === 'payload') response = await payload(app, tag, request, env)
      else if (route === 'file') response = await file(app, hash, request, env)
      else if (route === 'cache' || route === 'cache-withheld') response = await cached(url, key, route === 'cache-withheld', request, env, ctx)
      else if (route === 'health') response = health(env)
      else response = new Response('Not found', { status: 404 })
      return request.method === 'HEAD' ? new Response(null, response) : response
    } finally {
      record(env, 'updates', route, response?.status ?? 500)
    }
  },
  /**
   * Each tick runs the vendor cache watch and checks the newest GitHub release for each app.
   * A tick waits briefly for a concurrent GitHub check so it can promote that check's result.
   */
  async scheduled(controller, env, ctx) {
    if (!env.MIRROR) return
    ctx.waitUntil(runWatch({ store: r2Store(env.MIRROR), log: (line) => console.log(line) }))
    for (const app of GITHUB_APPS) ctx.waitUntil(syncApp(app, env, ctx).catch(() => {}))
  },
}

function health(env) {
  const ok = Boolean(env.MIRROR)
  return new Response(JSON.stringify({ ok }), { status: ok ? 200 : 503, headers: { 'content-type': 'application/json', 'cache-control': 'no-store' } })
}

/**
 * An app's manifest for /latest: GitHub's newest stable release when it is newer than the mirror's and checks out
 * (github.js promote), else the mirror's <app>/latest.json. GitHub down, slow or refusing: the mirror's answer, as before.
 */
const bgRefreshInFlight = new WeakMap()
const coldRefreshInFlight = new WeakMap()

function flightMapOf(store, mirror) {
  let map = store.get(mirror)
  if (!map) {
    map = new Map()
    store.set(mirror, map)
  }
  return map
}

function latestCacheKey(origin, app) {
  return new Request(`${origin}/v1/${app}/latest?schema=${CACHE_SCHEMA[app]}`)
}

async function buildLatestResponse(app, origin, manifest) {
  const names = {
    ...filesOf(app),
    ...(manifest.files?.filesJson ? DELTA : {}),
    ...(manifest.files?.deltaPack && manifest.files?.deltaSig ? EXOPACK_DELTA : {}),
    ...(manifest.files?.fullPack && manifest.files?.fullSig ? EXOPACK_FULL : {}),
  }
  const files = Object.fromEntries(Object.keys(names).map((part) => [part, `${origin}/v1/${app}/download/${manifest.tag}/${names[part]}`]))
  const checks = manifest.files ? Object.fromEntries(Object.keys(names).map((part) => [part, manifest.files[part]])) : undefined
  const body = { app, tag: manifest.tag, version: manifest.tag.slice(1), epoch: manifest.epoch, source: 'mirror', files, ...(checks ? { checks } : {}) }
  const payload = new TextEncoder().encode(JSON.stringify(body))
  return new Response(payload, {
    headers: {
      'content-type': 'application/json',
      etag: await answerEtag(app, manifest, payload),
      'cache-control': `public, max-age=${FRESH_SECONDS}`,
      'cdn-cache-control': `max-age=${FRESH_SECONDS}`,
    },
  })
}

function scheduleBackgroundRefresh(app, origin, env, ctx) {
  if (!env.MIRROR || typeof env.MIRROR !== 'object') return Promise.resolve()
  const flights = flightMapOf(bgRefreshInFlight, env.MIRROR)
  const existing = flights.get(app)
  if (existing) return existing
  const cache = globalThis.caches?.default
  const task = (async () => {
    try {
      const pointer = await readPointer(app, env)
      if (pointer.status !== 'valid' && pointer.status !== 'missing') return
      const result = await promote(env, ctx, { app, current: pointer.manifest, bypassStaleEdge: true })
      if (cache && result.updated && currentLineManifest(app, result.manifest)) {
        const fresh = await buildLatestResponse(app, origin, result.manifest)
        await cache.put(latestCacheKey(origin, app), fresh).catch(() => {})
      }
      await fillPublished(app, result, env)
    } catch {}
  })().finally(() => {
    if (flights.get(app) === task) flights.delete(app)
  })
  flights.set(app, task)
  return task
}

async function appManifest(app, origin, env, ctx, timings, current) {
  if (!env.MIRROR || !GITHUB_APPS.includes(app)) return current
  if (current) {
    const relCache = await peekReleaseCache(app, timings)
    const verified = currentLineManifest(app, (await readPointer(app, env, timings)).manifest)
    if (!verified) return null
    const candidate = relCache.release
    const shouldRefresh = !relCache.hit || !relCache.fresh ||
      Boolean(candidate && (supersedes(candidate, verified, app) || needsSameTagDelta(app, candidate, verified)))
    if (shouldRefresh) ctx?.waitUntil?.(scheduleBackgroundRefresh(app, origin, env, ctx))
    return verified
  }
  const flights = typeof env.MIRROR === 'object' && env.MIRROR !== null ? flightMapOf(coldRefreshInFlight, env.MIRROR) : null
  const inFlight = flights?.get(app)
  if (inFlight) return inFlight
  const runCold = (async () => {
    try {
      const result = await promote(env, ctx, { app, current, timings })
      if (result.release) ctx?.waitUntil?.(fillPublished(app, result, env).catch(() => {}))
      return currentLineManifest(app, result.manifest)
    } catch {
      return currentLineManifest(app, (await readPointer(app, env, timings)).manifest)
    }
  })().finally(() => {
    if (flights?.get(app) === runCold) flights.delete(app)
  })
  flights?.set(app, runCold)
  return runCold
}

async function fillPublished(app, { release, releaseManifest }, env) {
  if (release && releaseManifest) await fillLarge(app, release, releaseManifest, env)
}

async function fillLarge(app, release, manifest, env) {
  const assets = assetsOf(release, app)
  const names = namesOf(app)
  for (const part of LARGE) {
    if (assets[part] && manifest.files?.[part]) await fill(env, `${app}/${manifest.tag}/${names[part]}`, assets[part], manifest.files[part], { app })
  }
}

async function syncApp(app, env, ctx) {
  const pointer = await readPointer(app, env)
  if (pointer.status !== 'valid' && pointer.status !== 'missing' && pointer.status !== 'retired') return
  const result = await promote(env, ctx, { app, current: pointer.manifest, awaitLease: true })
  const manifest = currentLineManifest(app, result.manifest)
  if (manifest) await reconcileChangelog(env, manifest.tag, app)
  await fillPublished(app, result, env)
  if (!manifest || result.releaseManifest?.tag === manifest.tag) return
  const release = await releaseForTag(manifest.tag, env, ctx, { app })
  if (release) await fillLarge(app, release, manifest, env)
}

function withTimingHeader(response, timings) {
  const headers = new Headers(response.headers)
  headers.set('server-timing', timings.header())
  return new Response(response.body, { status: response.status, headers })
}

async function latest(app, origin, request, env, ctx) {
  const timings = createTimings(app)
  const cache = globalThis.caches?.default
  const key = latestCacheKey(origin, app)
  const pointer = await readPointer(app, env, timings)
  // Check the original TTL after the R2 read so a slow outage cannot revive an expired answer.
  const kept = cache ? await timings.time('edge-hit', () => cache.match(key).catch(() => undefined)) : undefined
  const current = currentLineManifest(app, pointer.manifest)
  const cachedRelease = kept && await cachedLatest(app, kept)
  if (cachedRelease) {
    const expected = current && await buildLatestResponse(app, origin, current)
    if (pointer.status === 'unavailable' || expected?.headers.get('etag') === kept.headers.get('etag') ||
      (current && supersedes(cachedRelease, current, app))) {
      timings.setDesc('edge-hit', 'hit')
      timings.setDesc('release-cache', 'skip')
      return withTimingHeader(revalidated(request, kept), timings)
    }
  }
  timings.setDesc('edge-hit', 'miss')
  const mayCheckGitHub = pointer.status === 'valid' || (pointer.status === 'missing' && !kept)
  const manifest = mayCheckGitHub ? await appManifest(app, origin, env, ctx, timings, current) : null
  if (!manifest) {
    if (pointer.status !== 'unavailable' && kept && cache?.delete) ctx.waitUntil(cache.delete(key).catch(() => {}))
    return withTimingHeader(new Response('No release found', { status: 503, headers: { 'cache-control': 'no-store' } }), timings)
  }
  const response = await buildLatestResponse(app, origin, manifest)
  if (cache) ctx.waitUntil(cache.put(key, response.clone()))
  return withTimingHeader(revalidated(request, response), timings)
}
const hexDigest = (bytes) => bytes && [...new Uint8Array(bytes)].map((b) => b.toString(16).padStart(2, '0')).join('')
async function bodyDigestPrefix(bytes) {
  return hexDigest(await crypto.subtle.digest('SHA-256', bytes)).slice(0, 32)
}
async function answerEtag(app, manifest, payload) {
  const digest = await bodyDigestPrefix(payload)
  return `"${app}-e${manifest.epoch}-${manifest.tag}-${digest}"`
}
/** Validate the exact cached bytes before considering their epoch and version. */
async function cachedLatest(app, kept) {
  if (kept.status !== 200) return null
  const etag = kept.headers.get('etag') ?? ''
  const match = /^"(?<app>launcher|cinema|browser)-e(?<epoch>\d+)-(?<tag>v\d{1,4}\.\d{1,4}\.\d{1,4})-(?<digest>[0-9a-f]{32})"$/.exec(etag)
  if (match?.groups.app !== app) return null
  const { epoch, tag, digest } = match.groups
  const release = { tag, epoch: Number(epoch) }
  if (!isCurrentLine(release, app)) return null
  try {
    return (await bodyDigestPrefix(await kept.clone().arrayBuffer())) === digest ? release : null
  } catch {
    return null
  }
}
/** The same answer as a 304 when the client already holds it (If-None-Match names its ETag). */
function revalidated(request, response) {
  const etag = response.headers.get('etag')
  const asked = request.headers.get('if-none-match')
  if (response.status !== 200 || !etag || !asked) return response
  const weak = (tag) => tag.trim().replace(/^W\//, '')
  const target = weak(etag)
  const named = asked.trim() === '*' || asked.split(',').some((tag) => weak(tag) === target)
  return named ? new Response(null, { status: 304, headers: response.headers }) : response
}
/**
 * A retired pointer can still be compared and replaced during promotion, but must never be served.
 */
const currentLineManifest = (app, manifest) => isCurrentLine(manifest, app) ? manifest : null
// A release file: the mirror's copy, with GitHub fallback only for the current release.
const missingDownload = () => new Response('Not found', { status: 404, headers: { 'cache-control': 'no-store' } })
const unavailableDownload = () => new Response('Not available', { status: 503, headers: { 'cache-control': 'no-store' } })
const busyDownload = () => new Response('Download is being restored. Try again shortly.', {
  status: 503, headers: { 'retry-after': '5', 'cache-control': 'no-store' },
})
async function download(app, tag, name, request, env, ctx) {
  const part = downloadParts[app].get(name)
  if (!part) return missingDownload()
  const key = `${app}/${tag}/${name}`
  if (await isPruned(env.MIRROR, app, tag)) return missingTaggedDownload(tag, key)
  const type = name === NAMES.filesJson
    ? 'application/json; charset=utf-8'
    : name === NAMES.deltaSig || name === NAMES.fullSig
      ? 'text/plain; charset=utf-8'
      : undefined
  const { response: served, rejected } = await readMirror(key, request, env, { seconds: TAG_SECONDS, type })
  if (rejected || served.status !== 404 || !env.MIRROR) return served
  if (!GITHUB_APPS.includes(app)) return missingDownload()
  const pointer = await readPointer(app, env)
  if (pointer.status === 'unavailable' || pointer.status === 'invalid') return unavailableDownload()
  const current = currentLineManifest(app, pointer.manifest)
  if (current?.tag !== tag) return missingTaggedDownload(tag, key)
  if (!Object.hasOwn(filesOf(app), part) && !current.files?.[part]) {
    const absent = await readAbsentParts(env.MIRROR, app, tag, CHECK_SECONDS)
    if (absent?.has(part)) return missingDownload()
  }
  return fromGitHub(app, tag, part, key, type, request, env, ctx, current.files?.setup?.sha256)
}

function missingTaggedDownload(tag, key) {
  console.warn(JSON.stringify({ event: 'release-object-missing', tag, key }))
  return missingDownload()
}

async function fromGitHub(app, tag, part, key, type, request, env, ctx, expectedSetupHash) {
  const unlessPruned = async (response) => {
    if (!(await isPruned(env.MIRROR, app, tag))) return response
    await response.body?.cancel().catch(() => {})
    return missingDownload()
  }
  if (LARGE.has(part)) {
    const busy = await isFillBusy(env.MIRROR, key).catch(() => null)
    if (busy === null) return unlessPruned(unavailableDownload())
    if (busy) return unlessPruned(busyDownload())
  }
  const release = await releaseForTag(tag, env, ctx, { app }).catch(() => null)
  if (await isPruned(env.MIRROR, app, tag)) return missingDownload()
  if (!release) return unavailableDownload()
  const { manifest, error } = await materialize(release, env, { app, expectedSetupHash }).catch((error) => ({ error }))
  if (!manifest) {
    console.warn(`GitHub release ${tag} not served: ${error}.`)
    return unlessPruned(unavailableDownload())
  }
  await recordAbsentParts(env.MIRROR, app, tag, manifest.files)
  if (await isPruned(env.MIRROR, app, tag)) return missingDownload()
  const mirrored = async () => unlessPruned(found(await fromMirror(key, request, env, { seconds: TAG_SECONDS, type })))
  if (!LARGE.has(part)) return mirrored()
  const asset = assetsOf(release, app)[part]
  const expected = manifest.files[part]
  if (!asset || !expected) return missingDownload()
  const { outcome, pending } = await startFill(env, key, asset, expected, { app }).catch(() => ({}))
  if (outcome === 'busy') return unlessPruned(busyDownload())
  if (outcome === 'pruned') return missingDownload()
  if (outcome === 'present') return mirrored()
  if (pending) {
    const settled = pending.catch(() => {})
    ctx?.waitUntil?.(settled)
  }
  return unlessPruned(await stream(asset, request))
}

/** An app's CHANGELOG.md from the mirror, as markdown; 404 until a current-line release has written one. */
async function changelog(app, request, env) {
  return found(await fromMirror(`${app}/CHANGELOG.md`, request, env, { seconds: CHANGELOG_SECONDS, type: CHANGELOG_TYPE }))
}
/** A release's file list, immutable under its tag as its other files are. Never kept when it is missing: it may arrive a moment later. */
async function payload(app, tag, request, env) {
  if (await isPruned(env.MIRROR, app, tag)) return missingDownload()
  return found(await fromMirror(`${app}/${tag}/payload-manifest.json`, request, env, { seconds: TAG_SECONDS, type: 'application/json; charset=utf-8' }))
}
/** One app file by the SHA-256 of its bytes, gzipped. The name says what the bytes are, so it is kept for a year. */
async function file(app, sha256, request, env) {
  return found(await fromMirror(`${app}/files/${sha256}.gz`, request, env, { seconds: CACHE_IMMUTABLE_SECONDS, immutable: true, type: 'application/gzip' }))
}
/** A 404 that nothing keeps: the publish run asks for a file before it uploads it, and must see it right after. */
function found(response) {
  return response.status === 404 ? new Response('Not found', { status: 404, headers: { 'cache-control': 'no-store' } }) : response
}
/**
 * Exo's cache for a GitHub path (/v1/cache/<owner>/<repo>/...), read-only: the R2 object under `cache/` with the same
 * path, and nothing else. Two shapes are not a plain path: a folder listing (contents/<folder>?ref=<40-hex commit>)
 * maps to the object `contents/<folder>@<commit>`, and any other query is refused. Every segment is a plain name, so no
 * path can reach an app's release files, and a folder with no object of its own answers 404 (no listing exists).
 */
async function cached(url, key, withheld, request, env, ctx) {
  if (!key) return new Response('Not found', { status: 404, headers: { 'cache-control': 'no-store' } })
  if (withheld) {
    const cache = globalThis.caches?.default
    const edgeKey = new Request(`${url.origin}/v1/${key}?withheld=1`)
    const kept = await cache?.match(edgeKey)
    if (kept) return kept
    const negative = new Response('Not found', {
      status: 404,
      headers: {
        'cache-control': `public, max-age=${WITHHELD_SECONDS}`,
        'cdn-cache-control': `max-age=${WITHHELD_SECONDS}`,
      },
    })
    if (cache) ctx?.waitUntil?.(cache.put(edgeKey, negative.clone()).catch(() => {}))
    return negative
  }
  const mutable = MUTABLE_CACHE_KEY.test(key)
  return fromMirror(key, request, env, {
    seconds: mutable ? CACHE_POINTER_SECONDS : CACHE_IMMUTABLE_SECONDS,
    immutable: !mutable,
    requireEpoch: false, // Vendor cache entries are independent of the app release lines.
    type: contentTypeOf(key),
  })
}
function cacheSegments(pathname) {
  if (!pathname.startsWith(CACHE_PREFIX)) return null
  const parts = pathname.slice(CACHE_PREFIX.length).split('/')
  const names = parts.map((part) => {
    try {
      return decodeURIComponent(part)
    } catch {
      return null
    }
  })
  if (names.length < 3 || names.some((name) => name === null || !CACHE_SEGMENT.test(name) || name === '.' || name === '..')) return null
  return names
}
function isWithheldCacheKey(key) {
  return Boolean(key && WITHHELD_REPOS.has(key.split('/').slice(1, 3).join('/').toLowerCase()))
}
function cacheKey(url) {
  const names = cacheSegments(url.pathname)
  if (!names) return null
  if (!url.search) return `cache/${names.join('/')}`
  const query = [...new URLSearchParams(url.search)]
  const ref = query.length === 1 && query[0][0] === 'ref' ? query[0][1] : ''
  if (names[2] !== 'contents' || names.length < 4 || !CACHE_REF.test(ref)) return null
  return `cache/${names[0]}/${names[1]}/contents/${names.slice(3).join('/')}@${ref}`
}
/** The type a cache object is served as, by what it is: a listing or a metadata JSON, a licence text, or a binary. */
function contentTypeOf(key) {
  if (MUTABLE_CACHE_KEY.test(key) || /\/(contents|commits)\/|\.json$/.test(key)) return 'application/json; charset=utf-8'
  if (key.endsWith('.md')) return 'text/markdown; charset=utf-8'
  if (key.endsWith('.txt')) return 'text/plain; charset=utf-8'
  return 'application/octet-stream'
}
/**
 * The mirror's copy, with byte ranges so an interrupted download picks up where it stopped, and a 304 when the client
 * already has this exact copy (R2 answers the condition itself, so the body is never read).
 */
async function fromMirror(key, request, env, options = {}) {
  return (await readMirror(key, request, env, options)).response
}
function isUnsatisfiableRange(rangeHeader, objectSize) {
  if (!rangeHeader) return false
  const trimmed = rangeHeader.trim()
  if (!trimmed.toLowerCase().startsWith('bytes=') || trimmed.includes(',')) return false
  const match = /^bytes=(\d*)-(\d*)$/i.exec(trimmed)
  if (!match || (match[1] === '' && match[2] === '')) return true
  if (objectSize <= 0) return true
  if (match[1] === '') {
    return Number(match[2]) === 0
  }
  const start = Number(match[1])
  const end = match[2] === '' ? null : Number(match[2])
  return !Number.isSafeInteger(start) || start >= objectSize || (end !== null && (!Number.isSafeInteger(end) || end < start))
}

async function readMirror(key, request, env, { seconds = TAG_SECONDS, type, immutable = false, requireEpoch = true } = {}) {
  if (!env.MIRROR) return { response: new Response('Not available', { status: 503, headers: { 'cache-control': 'no-store' } }), rejected: false }
  const notFoundNoStore = () => new Response('Not found', { status: 404, headers: { 'cache-control': 'no-store' } })
  const rangeNotSatisfiable = (size) => new Response(null, { status: 416, headers: { 'content-range': `bytes */${size}`, 'cache-control': 'no-store' } })
  const heading = request.method === 'HEAD'
  const rangeHeader = !heading && request.headers.has('range') ? request.headers.get('range') : null
  const ranged = Boolean(rangeHeader && rangeHeader.trim().toLowerCase().startsWith('bytes=') && !rangeHeader.includes(','))
  const suffix = /^bytes=-(\d+)$/i.exec(rangeHeader?.trim() ?? '')?.[1]
  const entireSuffix = Number(suffix) > Number.MAX_SAFE_INTEGER
  let object
  try {
    object = heading
      ? await env.MIRROR.head(key)
      : await env.MIRROR.get(key, entireSuffix ? undefined : ranged ? { range: request.headers } : { onlyIf: request.headers })
  } catch (error) {
    const meta = ranged ? await env.MIRROR.head(key) : null
    if (!meta) throw error
    if (requireEpoch && !hasCurrentEpochMeta(meta)) return { response: notFoundNoStore(), rejected: true }
    if (!isUnsatisfiableRange(rangeHeader, meta.size)) throw error
    return { response: rangeNotSatisfiable(meta.size), rejected: false }
  }
  if (!object) return { response: new Response('Not found', { status: 404 }), rejected: false }
  if (requireEpoch && !hasCurrentEpochMeta(object)) return { response: notFoundNoStore(), rejected: true }
  if (ranged && isUnsatisfiableRange(rangeHeader, object.size)) {
    await object.body?.cancel?.().catch(() => {})
    return { response: rangeNotSatisfiable(object.size), rejected: false }
  }
  const headers = new Headers({ etag: object.httpEtag, 'accept-ranges': 'bytes' })
  object.writeHttpMetadata(headers)
  if (type) headers.set('content-type', type)
  if (!headers.has('content-type')) headers.set('content-type', 'application/octet-stream')
  headers.set('cache-control', `public, max-age=${seconds}${immutable ? ', immutable' : ''}`)
  headers.set('cdn-cache-control', `max-age=${seconds}`)
  if (!heading && !object.body) return { response: new Response(null, { status: 304, headers }), rejected: false }
  const range = entireSuffix ? { suffix: object.size } : object.range
  if (ranged && range) {
    let start
    let length
    if (range.suffix !== undefined) {
      const clamped = Math.min(range.suffix, object.size)
      if (clamped <= 0) {
        await object.body?.cancel?.().catch(() => {})
        return { response: rangeNotSatisfiable(object.size), rejected: false }
      }
      start = object.size - clamped
      length = clamped
    } else {
      start = range.offset ?? 0
      if (start < 0 || start >= object.size) {
        await object.body?.cancel?.().catch(() => {})
        return { response: rangeNotSatisfiable(object.size), rejected: false }
      }
      const maxLen = object.size - start
      length = Math.min(range.length ?? maxLen, maxLen)
      if (length <= 0) {
        await object.body?.cancel?.().catch(() => {})
        return { response: rangeNotSatisfiable(object.size), rejected: false }
      }
    }
    headers.set('content-range', `bytes ${start}-${start + length - 1}/${object.size}`)
    headers.set('content-length', String(length))
    return { response: new Response(object.body, { status: 206, headers }), rejected: false }
  }
  headers.set('content-length', String(object.size))
  return { response: new Response(heading ? null : object.body, { headers }), rejected: false }
}
