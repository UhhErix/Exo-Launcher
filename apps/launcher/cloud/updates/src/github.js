// Exo Launcher's and Exo Cinema's releases read from GitHub by the Worker itself (../README.md) into R2 exo-releases.
// latest: newest stable release (CHECK_SECONDS); materialize: verified small files written once; promote: latest.json + CHANGELOG.md;
// fill: large files copied to R2 with SHA-256 check; stream: byte-range pass-through until filled. Unauthenticated public GitHub API.
const APPS = {
  launcher: {
    app: 'launcher',
    repo: 'UhhErix/Exo-Launcher',
    setupPrefix: 'ExoLauncher',
    names: {
      setup: 'ExoLauncher-Setup.exe',
      sha256: 'ExoLauncher-Setup.exe.sha256',
      whatsNew: 'whats-new.json',
      filesJson: 'files.json',
      filesPack: 'files.pack',
      deltaPack: 'delta.exopack',
      deltaSig: 'delta.exopack.sig',
      fullPack: 'full.exopack',
      fullSig: 'full.exopack.sig',
    },
    versionPath: 'apps/launcher/VERSION',
    changelogPath: 'apps/launcher/CHANGELOG.md',
    whatsNewPaths: ['apps/launcher/contracts/whats-new.json'],
    supportsDelta: true,
  },
  cinema: {
    app: 'cinema',
    repo: 'UhhErix/Exo-Cinema',
    setupPrefix: 'ExoCinema',
    names: {
      setup: 'ExoCinema-Setup.exe',
      sha256: 'ExoCinema-Setup.exe.sha256',
      whatsNew: 'whats-new.json',
    },
    versionPath: 'VERSION',
    changelogPath: 'CHANGELOG.md',
    whatsNewPaths: ['src/ExoCinema/wwwroot/whats-new.json'],
    supportsDelta: false,
  },
  browser: {
    app: 'browser',
    repo: null,
    setupPrefix: 'ExoBrowser',
    names: {
      setup: 'ExoBrowser-Setup.exe',
      sha256: 'ExoBrowser-Setup.exe.sha256',
      whatsNew: 'whats-new.json',
    },
    supportsDelta: false,
  },
}
export const RELEASE_APPS = Object.keys(APPS)
export const GITHUB_APPS = RELEASE_APPS.filter((app) => APPS[app].repo)
export const REPO = APPS.launcher.repo
const API = 'https://api.github.com'
const RAW = 'https://raw.githubusercontent.com'
const TAG = /^v\d{1,4}\.\d{1,4}\.\d{1,4}$/
const SHA256 = /^[0-9a-f]{64}$/
const AGENT = { 'user-agent': 'exo-updates (+https://getexo.app)' }
const HEADERS = { ...AGENT, 'x-github-api-version': '2022-11-28' }
/** GitHub is asked about the newest release at most this often, all edges together. */
export const CHECK_SECONDS = 300
/** The check's state: when GitHub was last asked, its ETag, and the release it named. */
export const stateKeyOf = (app = 'launcher') => `_github/${appConfig(app).app}.json`
export const STATE_KEY = stateKeyOf('launcher')
/** One edge at a time asks GitHub: the others answer with the last release meanwhile. A lease older than this is taken over. */
const leaseKeyOf = (app = 'launcher') => `_github/${appConfig(app).app}.lease`
const LEASE_SECONDS = 30
// All release feeds reset together. Keep the original export names for Launcher consumers.
export const RELEASE_EPOCH = 2
export const RELEASE_CUTOVER = '2026-12-01T00:00:00Z'
export const RELEASE_CUTOVER_MS = Date.parse(RELEASE_CUTOVER)
export { RELEASE_EPOCH as LAUNCHER_EPOCH, RELEASE_CUTOVER as LAUNCHER_CUTOVER, RELEASE_CUTOVER_MS as LAUNCHER_CUTOVER_MS }
const epochMetadata = { epoch: String(RELEASE_EPOCH) }
/** Each edge keeps the check's answer this long before it reads STATE_KEY again; past it, the old answer still serves once. */
const edgeKeyOf = (app = 'launcher') => `https://exo-updates.internal/github/${appConfig(app).app}?v=2`
const releaseKeyOf = (app, tag) => `https://exo-updates.internal/github/${appConfig(app).app}/${tag}?v=2`
/** One copy at a time per file: a fill in progress holds _fill/<key> for at most this long. */
const FILL_LOCK_SECONDS = 600
/** GitHub's answers are small; anything larger is refused rather than read. */
const LIMITS = { release: 1 << 20, sha256: 4096, sig: 4096, whatsNew: 64 << 10, whatsNewSource: 2 << 20, changelog: 8 << 20, version: 64, filesJson: 16 << 20 }
/** The largest file this copies: an installer, or a release's files.pack. */
export const MAX_FILE_BYTES = 1 << 30
/** How long one request to GitHub may take before the mirror's own copy answers instead. */
const ASK_MS = 8000
const FILL_TIMEOUT_MS = 30_000

/** The names a release's files have in the mirror (and at /v1/<app>/download/<tag>/<name>). */
export const NAMES = APPS.launcher.names
export const namesOf = (app = 'launcher') => appConfig(app).names
export const DELTA = { filesJson: NAMES.filesJson, filesPack: NAMES.filesPack }
export const EXOPACK_DELTA = { deltaPack: NAMES.deltaPack, deltaSig: NAMES.deltaSig }
export const EXOPACK_FULL = { fullPack: NAMES.fullPack, fullSig: NAMES.fullSig }
export const filesOf = (app) => {
  const { setup, sha256, whatsNew } = namesOf(app)
  return { setup, sha256, whatsNew }
}
/** The files a client downloads whole or by range, copied into R2 by fill; the others are small and written by materialize. */
export const LARGE = new Set(['setup', 'filesPack', 'deltaPack', 'fullPack'])

function appConfig(app = 'launcher') {
  const cfg = APPS[app]
  if (!cfg) throw new Error(`Unknown release app: ${app}`)
  return cfg
}

const lastFillDurationMs = new Map()
export const lastBinaryFillMs = (app = 'launcher') => lastFillDurationMs.get(app) ?? 0

export function createTimings(app = 'launcher') {
  const stages = {
    'edge-hit': { dur: 0, desc: 'miss' },
    'release-cache': { dur: 0, desc: 'miss' },
    r2: { dur: 0, desc: null },
    github: { dur: 0, desc: null },
    'binary-fill': { dur: lastBinaryFillMs(app), desc: null },
  }
  return {
    stages,
    setDesc(stage, desc) {
      if (stages[stage]) stages[stage].desc = desc
    },
    add(stage, ms) {
      if (stages[stage]) stages[stage].dur += Math.max(0, ms)
    },
    async time(stage, fn) {
      const start = performance.now()
      try {
        return await fn()
      } finally {
        if (stages[stage]) stages[stage].dur += Math.max(0, performance.now() - start)
      }
    },
    header() {
      return Object.entries(stages)
        .map(([name, info]) => `${name};dur=${info.dur.toFixed(2)}${info.desc ? `;desc="${info.desc}"` : ''}`)
        .join(', ')
    },
  }
}

const now = () => Date.now()
const hex = (buffer) => [...new Uint8Array(buffer)].map((b) => b.toString(16).padStart(2, '0')).join('')
const digestOf = (asset) => (/^sha256:([0-9a-f]{64})$/.exec(asset?.digest ?? '') ?? [])[1] ?? null

/** A version's order, for "is this tag newer": v0.2.0 -> [0, 2, 0]. */
export function newer(a, b) {
  const x = a.slice(1).split('.').map(Number)
  const y = b.slice(1).split('.').map(Number)
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i]
  return false
}

export const epochOf = (record) => (typeof record === 'object' && record !== null && Number.isInteger(record.epoch) ? record.epoch : 1)
export const isCurrentLine = (record, app = 'launcher') => RELEASE_APPS.includes(app) && epochOf(record) >= RELEASE_EPOCH
export const hasCurrentEpochMeta = (object) => Number(object?.customMetadata?.epoch) >= RELEASE_EPOCH

/** A current release replaces any retired pointer. Within a line, compare only numeric versions. */
export function supersedes(candidate, current, app = 'launcher') {
  if (!isCurrentLine(candidate, app) || typeof candidate.tag !== 'string' || !TAG.test(candidate.tag)) return false
  if (!current) return true
  const prevEpoch = epochOf(current)
  if (candidate.epoch !== prevEpoch) return candidate.epoch > prevEpoch
  const prevTag = current.tag
  return typeof prevTag === 'string' && TAG.test(prevTag) ? newer(candidate.tag, prevTag) : true
}

async function sha256Of(bytes) {
  return hex(await crypto.subtle.digest('SHA-256', bytes))
}

export function isGitHubApiUrl(url) {
  try {
    const parsed = new URL(url)
    return parsed.protocol === 'https:' && parsed.hostname === 'api.github.com' && (parsed.port === '' || parsed.port === '443')
  } catch {
    return false
  }
}

/** A request to GitHub with a time limit; null when it fails or takes too long. Sends GitHub API headers only to api.github.com. */
function withStage(timings, stage, fn) {
  return timings ? timings.time(stage, fn) : fn()
}

async function ask(url, init = {}, timings = null) {
  const signal = typeof AbortSignal.timeout === 'function' ? AbortSignal.timeout(ASK_MS) : undefined
  const baseHeaders = isGitHubApiUrl(url) ? HEADERS : AGENT
  return withStage(timings, 'github', async () => {
    try {
      return await fetch(url, { ...init, headers: { ...baseHeaders, ...(init.headers ?? {}) }, signal })
    } catch {
      return null
    }
  })
}

/** A response's bytes, or null when it is not 200 or longer than limit. */
async function bytesOf(response, limit) {
  if (!response || response.status !== 200) return null
  const declared = Number(response.headers.get('content-length'))
  if (declared > limit) return null
  const bytes = new Uint8Array(await response.arrayBuffer())
  return bytes.byteLength > limit ? null : bytes
}

function decodeUtf8(bytes) {
  if (!bytes) return null
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes)
  } catch {
    return null
  }
}

/** Keep only stable vX.Y.Z releases published on or after the cutover.
 * GitHub supplies the publication instant, not an Exo epoch. */
export function compactRelease(json, app = 'launcher') {
  const { repo } = appConfig(app)
  if (!json || json.draft !== false || json.prerelease !== false || typeof json.tag_name !== 'string' || !TAG.test(json.tag_name)) return null
  const publishedMs = typeof json.published_at === 'string' ? Date.parse(json.published_at) : Number.NaN
  if (!Number.isFinite(publishedMs) || publishedMs < RELEASE_CUTOVER_MS) return null
  const assets = {}
  for (const asset of Array.isArray(json.assets) ? json.assets : []) {
    if (asset?.state !== 'uploaded' || typeof asset.name !== 'string' || !Number.isSafeInteger(asset.size)) continue
    if (typeof asset.browser_download_url !== 'string' || !asset.browser_download_url.startsWith(`https://github.com/${repo}/releases/download/`)) continue
    assets[asset.name] = { size: asset.size, sha256: digestOf(asset), url: asset.browser_download_url }
  }
  return { tag: json.tag_name, epoch: RELEASE_EPOCH, publishedAt: json.published_at, assets }
}

/** The release's GitHub asset for each mirror name, or null for a name the release doesn't carry. */
export function assetsOf(release, app = 'launcher') {
  const cfg = appConfig(app)
  const names = cfg.names
  const version = release.tag.slice(1)
  const pick = (...list) => list.map((name) => (release.assets[name] ? { name, ...release.assets[name] } : null)).find(Boolean) ?? null
  // The versioned installer name is what Build-Release attaches; the plain one is accepted too. Its .sha256 sits beside it.
  const setup = pick(`${cfg.setupPrefix}-${version}-Setup.exe`, names.setup)
  const base = {
    setup,
    sha256: setup ? pick(setup.name + '.sha256') : null,
    whatsNew: pick(names.whatsNew),
  }
  if (!cfg.supportsDelta) return base
  return {
    ...base,
    filesJson: pick(names.filesJson),
    filesPack: pick(names.filesPack),
    packSha256: pick(names.filesPack + '.sha256'),
    deltaPack: pick(names.deltaPack),
    deltaSig: pick(names.deltaSig),
    fullPack: pick(names.fullPack),
    fullSig: pick(names.fullSig),
  }
}

/**
 * GitHub's newest stable release, compacted, or the last one known when GitHub can't be asked. Each edge keeps the answer
 * CHECK_SECONDS and then serves it once more while it asks again in the background (stale-while-revalidate); R2 holds the
 * time GitHub was last asked, so all edges together ask about once every CHECK_SECONDS.
 */
export async function peekReleaseCache(app = 'launcher', timings = null) {
  const cache = globalThis.caches?.default
  if (!cache) {
    timings?.setDesc('release-cache', 'miss')
    return { hit: false, fresh: false, release: null }
  }
  const edgeKey = edgeKeyOf(app)
  const matchFn = () => cache.match(edgeKey)
  const kept = await (timings ? timings.time('release-cache', matchFn) : matchFn()).then((r) => r?.json()).catch(() => null)
  if (!kept || typeof kept.at !== 'number' || (kept.release && !isCurrentLine(kept.release, app))) {
    timings?.setDesc('release-cache', 'miss')
    return { hit: false, fresh: false, release: null }
  }
  const fresh = now() - kept.at < CHECK_SECONDS * 1000
  timings?.setDesc('release-cache', fresh ? 'fresh' : 'stale')
  return { hit: true, fresh, release: kept.release ?? null }
}

export async function latestRelease(env, ctx, { app = 'launcher', maxAge = CHECK_SECONDS, bypassStaleEdge = false, awaitLease = false, timings = null } = {}) {
  const edgeKey = edgeKeyOf(app)
  const cache = globalThis.caches?.default
  if (cache && !awaitLease) {
    const kept = await withStage(timings, 'release-cache', () => cache.match(edgeKey)).then((r) => r?.json()).catch(() => null)
    if (kept && typeof kept.at === 'number' && (!kept.release || isCurrentLine(kept.release, app))) {
      if (now() - kept.at < maxAge * 1000) {
        timings?.setDesc('release-cache', 'fresh')
        return kept.release ?? null
      }
      if (maxAge === CHECK_SECONDS && !bypassStaleEdge) {
        timings?.setDesc('release-cache', 'stale')
        ctx?.waitUntil?.(checkGitHub(env, ctx, maxAge, app, false, timings).catch(() => {}))
        return kept.release ?? null
      }
    }
  }
  timings?.setDesc('release-cache', 'miss')
  return checkGitHub(env, ctx, maxAge, app, awaitLease, timings)
}

/**
 * Takes the lease on asking GitHub (R2 conditional writes, so only one request holds it), or false when another request
 * holds a fresh one.
 */
async function takeLease(mirror, leaseKey) {
  if (typeof mirror?.put !== 'function') return false
  const body = JSON.stringify({ at: now() })
  if (await mirror.put(leaseKey, body, { onlyIf: { etagDoesNotMatch: '*' } }).catch(() => null)) return true
  const held = await mirror.get(leaseKey).catch(() => null)
  if (!held) return false
  const at = await held.json().then((lease) => lease?.at).catch(() => null)
  if (typeof at === 'number' && now() - at < LEASE_SECONDS * 1000) return false
  return Boolean(await mirror.put(leaseKey, body, { onlyIf: { etagMatches: held.etag } }).catch(() => null))
}

const usableState = (state, app) => (state && (!state.release || isCurrentLine(state.release, app)) ? state : null)

async function checkGitHub(env, ctx, maxAge, app, awaitLease, timings) {
  const stateKey = stateKeyOf(app)
  const leaseKey = leaseKeyOf(app)
  const edgeKey = edgeKeyOf(app)
  const state = usableState(await readJson(env.MIRROR, stateKey, timings), app)
  let release = state?.release ?? null
  const due = !(typeof state?.checkedAt === 'number' && now() - state.checkedAt < maxAge * 1000)
  if (due && !(await withStage(timings, 'r2', () => takeLease(env.MIRROR, leaseKey)))) {
    // Cron can wait for the holder's result while a client poll keeps using the last published release.
    return awaitLease ? holderRelease(env.MIRROR, app, stateKey, leaseKey, release, timings) : release
  }
  if (due) {
    try {
      // Read again under the lease: a request that held it a moment ago may have just asked.
      const fresh = usableState(await readJson(env.MIRROR, stateKey, timings), app)
      release = typeof fresh?.checkedAt === 'number' && now() - fresh.checkedAt < maxAge * 1000 ? fresh.release ?? null : await askGitHub(env, fresh, app, timings)
    } finally {
      await env.MIRROR.delete(leaseKey).catch(() => {})
    }
  }
  const cache = globalThis.caches?.default
  if (cache) {
    const put = cache.put(edgeKey, new Response(JSON.stringify({ at: now(), release }), { headers: { 'cache-control': 'max-age=86400' } }))
    ctx?.waitUntil ? ctx.waitUntil(put.catch(() => {})) : await put.catch(() => {})
  }
  return release
}

async function holderRelease(mirror, app, stateKey, leaseKey, fallback, timings) {
  for (const delay of [10, 25, 50, 100, 200, 400]) {
    await new Promise((resolve) => setTimeout(resolve, delay))
    if (await mirror.head(leaseKey)) continue
    const state = usableState(await readJson(mirror, stateKey, timings), app)
    return state && Object.hasOwn(state, 'release') ? state.release ?? null : fallback
  }
  return fallback
}

/** One conditional ask for the newest release; the state it leaves in R2 names the release (the old one when the ask failed). */
async function askGitHub(env, state, app, timings) {
  const { repo } = appConfig(app)
  const stateKey = stateKeyOf(app)
  const validState = usableState(state, app)
  let release = validState?.release ?? null
  const response = await ask(`${API}/repos/${repo}/releases/latest`, {
    headers: { accept: 'application/vnd.github+json', ...(validState?.etag ? { 'if-none-match': validState.etag } : {}) },
  }, timings)
  let etag = validState?.etag ?? null
  if (response?.status === 200) {
    const bytes = await bytesOf(response, LIMITS.release).catch(() => null)
    let parsed = null
    try {
      const decoded = decodeUtf8(bytes)
      parsed = decoded !== null ? compactRelease(JSON.parse(decoded), app) : null
    } catch {}
    if (parsed) {
      release = parsed
      etag = response.headers.get('etag')
    }
  }
  // A failed ask still counts as a check: GitHub is not asked again for CHECK_SECONDS, and the last release stands.
  await env.MIRROR.put(stateKey, JSON.stringify({ checkedAt: now(), etag, release, ok: response?.status === 200 || response?.status === 304 }))
    .catch(() => {})
  return release
}

/** A tag's release from GitHub (any stable tag, not only the newest), kept at the edge CHECK_SECONDS unless `fresh` bypasses the read cache. */
export async function releaseForTag(tag, env, ctx, { app = 'launcher', fresh = false, timings = null } = {}) {
  const { repo } = appConfig(app)
  const releaseKey = releaseKeyOf(app, tag)
  if (!fresh) {
    const latest = await latestRelease(env, ctx, { app, timings })
    if (latest?.tag === tag && isCurrentLine(latest, app)) return latest
  }
  const cache = globalThis.caches?.default
  if (!fresh) {
    const kept = await cache?.match(releaseKey).then((r) => r?.json()).catch(() => null)
    if (kept && now() - kept.at < CHECK_SECONDS * 1000 && (!kept.release || isCurrentLine(kept.release, app))) return kept.release ?? null
  }
  const response = await ask(`${API}/repos/${repo}/releases/tags/${tag}`, { headers: { accept: 'application/vnd.github+json' } }, timings)
  let release = null
  try {
    const bytes = await bytesOf(response, LIMITS.release)
    const decoded = decodeUtf8(bytes)
    release = decoded !== null ? compactRelease(JSON.parse(decoded), app) : null
  } catch {}
  if (release?.tag !== tag || !isCurrentLine(release, app)) release = null
  if (cache && response && (response.status === 200 || response.status === 404)) {
    const put = cache.put(releaseKey, new Response(JSON.stringify({ at: now(), release }), { headers: { 'cache-control': 'max-age=86400' } }))
    ctx?.waitUntil ? ctx.waitUntil(put.catch(() => {})) : await put.catch(() => {})
  }
  return release
}

/** A "<hex> [*name]" .sha256 file's hash when it names one of the names (or none), else null. */
export function parseSha256File(content, names) {
  const tokens = content.trim().split(/\s+/)
  if (tokens.length < 1 || tokens.length > 2 || !tokens[0]) return null
  if (tokens.length === 2 && !names.includes(tokens[1].replace(/^\*/, ''))) return null
  const hash = tokens[0].toLowerCase().replace(/^sha256:/, '')
  return SHA256.test(hash) ? hash : null
}

/** A GitHub asset's bytes, held to its recorded size and, when GitHub recorded one, its SHA-256. */
async function assetBytesDetail(asset, limit, timings) {
  if (!asset || asset.size > limit) return { bytes: null, reason: asset ? `size=${asset.size}>${limit}` : 'missing' }
  const response = await ask(asset.url, {}, timings)
  if (!response) return { bytes: null, reason: 'net' }
  if (response.status !== 200) {
    await response.body?.cancel().catch(() => {})
    return { bytes: null, reason: `status=${response.status}` }
  }
  const bytes = await bytesOf(response, limit)
  if (!bytes || bytes.byteLength !== asset.size) return { bytes: null, reason: `len=${bytes?.byteLength ?? 'null'}/${asset.size}` }
  if (asset.sha256 && (await sha256Of(bytes)) !== asset.sha256) return { bytes: null, reason: 'digest-mismatch' }
  return { bytes, reason: null }
}

async function assetBytes(asset, limit, timings) {
  return (await assetBytesDetail(asset, limit, timings)).bytes
}

/** A file from the tag's committed tree, through raw.githubusercontent.com. */
async function tagFile(cfg, tag, path, limit, timings) {
  return bytesOf(await ask(`${RAW}/${cfg.repo}/${tag}/${path}`, {}, timings), limit)
}

export const isPruned = async (mirror, app, tag) => Boolean(await mirror?.head(`_pruned/${app}/${tag}.json`))

class PrunedTagError extends Error {}

async function retryTagOperation(operation) {
  for (let attempt = 1; ; attempt++) {
    try {
      return await operation()
    } catch (error) {
      if (attempt === 3) throw error
      await new Promise((resolve) => setTimeout(resolve, 10 * attempt))
    }
  }
}

async function putTagObject(mirror, app, tag, key, bytes, options) {
  const written = await mirror.put(key, bytes, options)
  const pruned = await retryTagOperation(() => isPruned(mirror, app, tag)).catch(() => null)
  if (pruned === false) return written
  if (written) {
    try {
      await retryTagOperation(() => mirror.delete(key))
    } catch (error) {
      console.error(`Could not undo the write to ${key} after checking revocation for ${app}/${tag}.`, error)
      throw error
    }
  }
  if (pruned) throw new PrunedTagError(`${app}/${tag} is pruned`)
  throw new Error(`Could not verify revocation for ${app}/${tag} after writing ${key}`)
}

/**
 * Writes a current-line key once: keep its bytes unless the object is from a retired line.
 * Null when R2 can't be written or read; a put that lands after revocation is undone by its writer.
 */
async function putOnce(mirror, app, tag, key, bytes, contentType) {
  try {
    const written = await putTagObject(mirror, app, tag, key, bytes, { onlyIf: { etagDoesNotMatch: '*' }, httpMetadata: { contentType }, customMetadata: epochMetadata })
    if (written) return bytes
    const kept = await mirror.get(key)
    if (!kept) return null
    if (!hasCurrentEpochMeta(kept)) {
      const replaced = await putTagObject(mirror, app, tag, key, bytes, { onlyIf: { etagMatches: kept.etag }, httpMetadata: { contentType }, customMetadata: epochMetadata })
      if (replaced) return bytes
      const after = await mirror.get(key)
      return after && hasCurrentEpochMeta(after) ? new Uint8Array(await after.arrayBuffer()) : null
    }
    return new Uint8Array(await kept.arrayBuffer())
  } catch {
    return null
  }
}

async function check(name, bytes) {
  return { name, size: bytes.byteLength, sha256: await sha256Of(bytes) }
}

/**
 * The release's manifest (schema 2, the shape publish-release.ps1 writes), with its small files in R2 under
 * <app>/<tag>/. Returns { manifest } or { error } (a reason for the log). Checks, in order:
 *   - the installer and its .sha256 are attached; the .sha256 names the installer's SHA-256, and GitHub's own digest and
 *     size for the installer agree with it (GitHub records a SHA-256 for every upload; a release without one is refused);
 *   - the tag's VERSION file is the tag's version;
 *   - What's New: the release's whats-new.json asset (held to GitHub's digest), else the version's entry in the tag's
 *     whats-new.json source;
 *   - when Launcher has files.json and files.pack (file-level updates): files.json held to GitHub's digest, and the
 *     pack's SHA-256 from files.pack.sha256, else files.json's own "pack" header, agreeing with GitHub's digest.
 * Keep immutable tag files even after a failed promotion: another promoter may have already adopted them.
 */
const absentKeyOf = (app, tag) => `_absent/${appConfig(app).app}/${tag}.json`
const OPTIONAL_PARTS = ['filesJson', 'filesPack', 'deltaPack', 'deltaSig', 'fullPack', 'fullSig']

export async function recordAbsentParts(mirror, app, tag, presentFiles) {
  const cfg = appConfig(app)
  if (!mirror || typeof mirror.put !== 'function' || !cfg.supportsDelta) return
  const parts = OPTIONAL_PARTS.filter((part) => !presentFiles?.[part])
  await putTagObject(mirror, cfg.app, tag, absentKeyOf(cfg.app, tag), JSON.stringify({ at: now(), parts }), {
    httpMetadata: { contentType: 'application/json' },
    customMetadata: epochMetadata,
  }).catch(() => {})
}

export async function readAbsentParts(mirror, app, tag, maxAgeSeconds) {
  const cfg = appConfig(app)
  if (!mirror || !cfg.supportsDelta) return null
  const record = await readJson(mirror, absentKeyOf(cfg.app, tag))
  if (!record || typeof record.at !== 'number' || now() - record.at >= maxAgeSeconds * 1000 || !Array.isArray(record.parts)) return null
  return new Set(record.parts)
}

async function prepareRelease(release, env, { app = 'launcher', timings = null, expectedSetupHash = null } = {}) {
  const cfg = appConfig(app)
  if (!isCurrentLine(release, cfg.app)) return { error: `${release?.tag ?? 'release'} is from a retired release line` }
  const names = cfg.names
  const mirror = env.MIRROR
  const tag = release.tag
  const version = tag.slice(1)
  const assets = assetsOf(release, app)
  if (!assets.setup || !assets.sha256) return { error: `${tag} has no installer and .sha256 attached` }
  if (assets.setup.size <= 0 || assets.setup.size > MAX_FILE_BYTES) return { error: `${tag}'s installer size is out of range` }
  if (!assets.setup.sha256) return { error: `GitHub recorded no SHA-256 for ${tag}'s installer` }
  const shaResult = await assetBytesDetail(assets.sha256, LIMITS.sha256, timings)
  const shaBytes = shaResult.bytes
  const shaText = decodeUtf8(shaBytes)
  const hash = shaText !== null ? parseSha256File(shaText, [assets.setup.name, names.setup]) : null
  if (!hash) return { error: `${tag}'s .sha256 could not be read (${shaResult.reason ?? 'bad-parse'}) or does not name the installer` }
  if (assets.setup.sha256 !== hash) return { error: `${tag}'s .sha256 is not GitHub's digest of the installer` }
  if (expectedSetupHash && hash !== expectedSetupHash) return { error: `the mirror already holds another build of ${tag}` }

  const prefix = `${cfg.app}/${tag}/`
  const keptObj = await mirror.get(prefix + names.sha256).catch(() => null)
  const kept = keptObj && hasCurrentEpochMeta(keptObj) ? await keptObj.text().catch(() => null) : null
  if (kept !== null && parseSha256File(kept, [names.setup]) !== hash) return { error: `the mirror already holds another build of ${tag}` }

  const versionBytes = await tagFile(cfg, tag, cfg.versionPath, LIMITS.version, timings)
  const versionText = decodeUtf8(versionBytes)
  if (versionText === null || versionText.trim() !== version) return { error: `${tag}'s ${cfg.versionPath} is not ${version}` }

  let notes = null
  if (assets.whatsNew) {
    const bytes = await assetBytes(assets.whatsNew, LIMITS.whatsNew, timings)
    try {
      const decoded = decodeUtf8(bytes)
      if (decoded !== null && JSON.parse(decoded)?.version === version) notes = bytes
    } catch {}
    if (!notes) return { error: `${tag}'s whats-new.json asset is unreadable or for another version` }
  } else {
    let bytes = null
    for (const p of cfg.whatsNewPaths) {
      bytes = await tagFile(cfg, tag, p, LIMITS.whatsNewSource, timings)
      if (bytes) break
    }
    let entry = null
    try {
      const decoded = decodeUtf8(bytes)
      entry = decoded !== null ? JSON.parse(decoded).find((item) => item?.version === version) : null
    } catch {}
    if (!entry) return { error: `${cfg.whatsNewPaths[0]} at ${tag} has no ${version} entry` }
    notes = new TextEncoder().encode(JSON.stringify(entry, null, 2))
  }

  let delta = null
  if (cfg.supportsDelta && assets.filesJson && assets.filesPack) {
    delta = await deltaFiles(assets, tag, timings)
    if (delta.error) return delta
  }
  let exoDelta = null
  if (cfg.supportsDelta && assets.deltaPack && assets.deltaSig) {
    exoDelta = await exoPackFiles(assets.deltaPack, assets.deltaSig, names.deltaPack, tag, timings)
    if (exoDelta.error) return exoDelta
  }
  let exoFull = null
  if (cfg.supportsDelta && assets.fullPack && assets.fullSig) {
    exoFull = await exoPackFiles(assets.fullPack, assets.fullSig, names.fullPack, tag, timings)
    if (exoFull.error) return exoFull
  }

  return {
    prepared: { cfg, names, mirror, tag, version, assets, hash, prefix, notes, delta, exoDelta, exoFull },
  }
}

async function verifyRetainedInstaller(mirror, key, size, hash) {
  const head = await mirror.head(key)
  if (!head || !hasCurrentEpochMeta(head)) return true
  if (head.size !== size) return false
  if (head.checksums?.sha256) return hex(head.checksums.sha256) === hash

  const object = await mirror.get(key, { onlyIf: { etagMatches: head.etag } })
  if (!object?.body) return false
  const digest = new crypto.DigestStream('SHA-256')
  const [, sha256] = await Promise.all([object.body.pipeTo(digest), digest.digest])
  return hex(sha256) === hash
}

async function commitPreparedRelease(prepared) {
  const { cfg, names, mirror, tag, version, assets, hash, prefix, notes, delta, exoDelta, exoFull } = prepared
  const app = cfg.app
  const sha256Bytes = await putOnce(mirror, app, tag, prefix + names.sha256, new TextEncoder().encode(`${hash}  ${names.setup}`), 'text/plain; charset=utf-8')
  const checksum = decodeUtf8(sha256Bytes)
  if (checksum === null || parseSha256File(checksum, [names.setup]) !== hash) {
    return { error: `${tag}'s .sha256 could not be written to the mirror or names another build` }
  }
  const notesBytes = await putOnce(mirror, app, tag, prefix + names.whatsNew, notes, 'application/json; charset=utf-8')
  if (!notesBytes) return { error: `${tag}'s files could not be written to the mirror` }
  const files = {
    setup: { name: names.setup, size: assets.setup.size, sha256: hash },
    sha256: await check(names.sha256, sha256Bytes),
    whatsNew: await check(names.whatsNew, notesBytes),
  }
  const coupledFiles = [
    [delta, 'filesJson', 'filesPack', 'application/json; charset=utf-8'],
    [exoDelta, 'deltaSig', 'deltaPack', 'text/plain; charset=utf-8'],
    [exoFull, 'fullSig', 'fullPack', 'text/plain; charset=utf-8'],
  ]
  for (const [pair, metadataPart, packPart, type] of coupledFiles) {
    if (!pair) continue
    const metadata = await storeCoupledMetadata(mirror, app, tag, names[metadataPart], pair.list ?? pair.sigBytes, type)
    if (metadata.error) return metadata
    files[metadataPart] = metadata.file
    files[packPart] = { name: names[packPart], size: assets[packPart].size, sha256: pair.packSha256 }
  }
  return { manifest: { schema: 2, epoch: RELEASE_EPOCH, app: cfg.app, tag, version, files } }
}

async function storeCoupledMetadata(mirror, app, tag, name, candidate, type) {
  const key = `${app}/${tag}/${name}`
  const bytes = await putOnce(mirror, app, tag, key, candidate, type)
  if (!bytes) return { error: `${key} could not be written to the mirror` }
  if (bytes.byteLength !== candidate.byteLength || !bytes.every((byte, index) => byte === candidate[index])) {
    return { error: `${key} differs from the metadata verified for the candidate pack` }
  }
  return { file: await check(name, bytes) }
}

export async function materialize(release, env, { app = 'launcher', expectedSetupHash = null } = {}) {
  const ready = await prepareRelease(release, env, { app, expectedSetupHash })
  if (ready.error) return { error: ready.error }
  return commitPreparedRelease(ready.prepared)
}

const ED25519_SIG_HEX = /^[0-9a-f]{128}$/i

async function exoPackFiles(packAsset, sigAsset, label, tag, timings) {
  if (!packAsset.sha256 || !sigAsset.sha256) return { error: `${tag}'s ${label} or signature has no GitHub digest` }
  if (packAsset.size <= 0 || packAsset.size > MAX_FILE_BYTES) return { error: `${tag}'s ${label} size is out of range` }
  const sigBytes = await assetBytes(sigAsset, LIMITS.sig, timings)
  if (!sigBytes) return { error: `${tag}'s ${label}.sig could not be read` }
  const validRaw = sigBytes.byteLength === 64
  let validHex = false
  if (!validRaw) {
    const sigText = decodeUtf8(sigBytes)
    validHex = sigText !== null && ED25519_SIG_HEX.test(sigText.trim())
  }
  if (!validRaw && !validHex) return { error: `${tag}'s ${label}.sig is not a valid Ed25519 signature` }
  return { sigBytes, packSha256: packAsset.sha256 }
}

async function materializeDelta(release, current, env, app, timings) {
  const cfg = appConfig(app)
  const tag = release.tag
  const assets = assetsOf(release, app)
  if (!assets.filesJson || !assets.filesPack) return { error: `${tag} has no delta assets` }
  if (!assets.setup?.sha256 || assets.setup.sha256 !== current.files?.setup?.sha256) {
    return { error: `${tag}'s installer digest differs from mirror` }
  }
  const delta = await deltaFiles(assets, tag, timings)
  if (delta.error) return delta
  const metadata = await storeCoupledMetadata(env.MIRROR, cfg.app, tag, NAMES.filesJson, delta.list, 'application/json; charset=utf-8')
  if (metadata.error) return metadata
  return {
    manifest: {
      ...current,
      files: {
        ...current.files,
        filesJson: metadata.file,
        filesPack: { name: NAMES.filesPack, size: assets.filesPack.size, sha256: delta.packSha256 },
      },
    },
  }
}

async function deltaFiles(assets, tag, timings) {
  if (!assets.filesJson.sha256 || !assets.filesPack.sha256) return { error: `${tag}'s files.json or files.pack has no GitHub digest` }
  if (assets.filesPack.size <= 0 || assets.filesPack.size > MAX_FILE_BYTES) return { error: `${tag}'s files.pack size is out of range` }
  const list = await assetBytes(assets.filesJson, LIMITS.filesJson, timings)
  let header = null
  try {
    const decoded = decodeUtf8(list)
    header = decoded !== null ? JSON.parse(decoded) : null
  } catch {}
  if (!header || typeof header !== 'object') return { error: `${tag}'s files.json is unreadable` }
  if (header.version !== undefined && header.version !== tag.slice(1)) return { error: `${tag}'s files.json is for another version` }
  let packSha256 = null
  if (assets.packSha256) {
    const bytes = await assetBytes(assets.packSha256, LIMITS.sha256, timings)
    const packShaText = decodeUtf8(bytes)
    packSha256 = packShaText !== null ? parseSha256File(packShaText, [NAMES.filesPack]) : null
    if (!packSha256) return { error: `${tag}'s files.pack.sha256 does not name files.pack` }
  } else if (typeof header.pack?.sha256 === 'string' && SHA256.test(header.pack.sha256)) {
    packSha256 = header.pack.sha256
  }
  if (!packSha256) return { error: `${tag} gives no SHA-256 for files.pack` }
  if (packSha256 !== assets.filesPack.sha256) return { error: `${tag}'s files.pack is not the pack its SHA-256 names` }
  if (header.pack?.size !== undefined && header.pack.size !== assets.filesPack.size) return { error: `${tag}'s files.pack is not the size files.json gives` }
  return { list, packSha256 }
}

export function needsSameTagDelta(app, release, current) {
  const cfg = appConfig(app)
  return Boolean(
    cfg.supportsDelta && release && current && isCurrentLine(release, cfg.app) && isCurrentLine(current, cfg.app) &&
    release.tag === current.tag && current.schema === 2 &&
    !current.files?.filesJson && assetsOf(release, app).filesJson && assetsOf(release, app).filesPack
  )
}

export async function promote(env, ctx, { app = 'launcher', current, maxAge = CHECK_SECONDS, hintTag, bypassStaleEdge = false, awaitLease = false, timings = null } = {}) {
  const cfg = appConfig(app)
  const latestKey = `${cfg.app}/latest.json`
  const published = async (result = { promoted: false }) => ({
    ...result,
    manifest: (await readPointer(cfg.app, env, timings)).manifest,
  })
  let release = await latestRelease(env, ctx, { app, maxAge, bypassStaleEdge, awaitLease, timings })
  const hintedCandidate = typeof hintTag === 'string' && TAG.test(hintTag) ? { tag: hintTag, epoch: RELEASE_EPOCH } : null
  if (hintedCandidate && (!current || supersedes(hintedCandidate, current, cfg.app)) && (!release || supersedes(hintedCandidate, release, cfg.app))) {
    const hinted = await releaseForTag(hintTag, env, ctx, { app, fresh: true, timings })
    if (hinted) release = hinted
  }
  const sameTagNeedsDelta = needsSameTagDelta(app, release, current)
  if (!release || (!sameTagNeedsDelta && !supersedes(release, current, cfg.app))) return published()
  if (sameTagNeedsDelta) {
    const { manifest: deltaManifest, error: deltaError } = await materializeDelta(release, current, env, app, timings)
    if (!deltaManifest) {
      console.warn(`GitHub delta backfill skipped: ${deltaError}.`)
      return published()
    }
    const mirror = env.MIRROR
    for (let attempt = 0; attempt < 3; attempt++) {
      const { manifest: seen, etag } = await readPointer(cfg.app, env, timings)
      if (!seen || !etag) return published()
      if (seen.tag !== release.tag || !isCurrentLine(seen, cfg.app)) return { manifest: seen, promoted: false }
      if (seen.files?.filesJson && seen.files?.filesPack) return { manifest: seen, promoted: false }
      const updated = {
        ...seen,
        files: { ...seen.files, filesJson: deltaManifest.files.filesJson, filesPack: deltaManifest.files.filesPack },
      }
      const written = await mirror.put(latestKey, JSON.stringify(updated), {
        httpMetadata: { contentType: 'application/json' },
        customMetadata: epochMetadata,
        onlyIf: { etagMatches: etag },
      })
      if (written) {
        await recordAbsentParts(mirror, cfg.app, updated.tag, updated.files)
        return published({ promoted: false, updated: true, release, releaseManifest: updated })
      }
    }
    return published()
  }
  const ready = await prepareRelease(release, env, { app, timings })
  if (ready.error) {
    console.warn(`GitHub release not offered: ${ready.error}.`)
    return published()
  }
  const changelog = await tagFile(cfg, release.tag, cfg.changelogPath, LIMITS.changelog, timings)
  const version = release.tag.slice(1)
  const changelogText = decodeUtf8(changelog)
  if (changelogText === null || !changelogText.split('\n').some((line) => line.startsWith(`## ${version} `) || line.trim() === `## ${version}`)) {
    console.warn(`GitHub release not offered: ${cfg.changelogPath} at ${release.tag} has no ${version} entry.`)
    return published()
  }
  const { prefix, names, assets, hash } = ready.prepared
  const installerKey = prefix + names.setup
  const installerVerified = await verifyRetainedInstaller(env.MIRROR, installerKey, assets.setup.size, hash).catch(() => false)
  if (!installerVerified) {
    console.warn(`GitHub release ${release.tag} not offered: could not verify retained installer ${installerKey} against the candidate size and SHA-256.`)
    return published()
  }
  const committed = await commitPreparedRelease(ready.prepared)
  if (committed.error) {
    console.warn(`GitHub release not offered: ${committed.error}.`)
    return published()
  }
  const { manifest } = committed
  const mirror = env.MIRROR
  for (let attempt = 0; attempt < 3; attempt++) {
    const { status, manifest: seen, etag } = await readPointer(cfg.app, env, timings)
    if (status !== 'missing' && (!seen || !etag)) return published()
    if (seen && !supersedes(release, seen, cfg.app)) {
      return { manifest: seen, promoted: false }
    }
    const written = await mirror.put(latestKey, JSON.stringify(manifest), {
      httpMetadata: { contentType: 'application/json' },
      customMetadata: epochMetadata,
      onlyIf: seen ? { etagMatches: etag } : { etagDoesNotMatch: '*' },
    }).catch(() => null)
    if (!written) continue
    await recordAbsentParts(mirror, cfg.app, release.tag, manifest.files)
    await writeChangelog(mirror, cfg.app, release.tag, changelog)
    return published({ promoted: true, updated: true, release, releaseManifest: manifest })
  }
  return published()
}

export async function readPointer(app, env, timings = null) {
  return withStage(timings, 'r2', async () => {
    const unavailable = { status: 'unavailable', manifest: null }
    const invalid = { status: 'invalid', manifest: null }
    if (!env.MIRROR) return unavailable
    try {
      const object = await env.MIRROR.get(`${app}/latest.json`)
      if (object === null) return { status: 'missing', manifest: null }
      if (!object || object.status >= 500) return unavailable
      if (object.status !== undefined && object.status !== 200) return invalid
      const manifest = await object.json()
      if (!validPointer(app, manifest)) return invalid
      const etag = typeof object.etag === 'string' ? object.etag : null
      // Preserve the tag and ETag for cron's conditional replacement; a client poll must not contact GitHub.
      if (app !== 'launcher' && (manifest.schema !== 2 || !isCurrentLine(manifest, app) || !hasCurrentEpochMeta(object))) {
        return { status: 'retired', manifest: { tag: manifest.tag }, etag }
      }
      return { status: 'valid', manifest, etag }
    } catch (error) {
      return error instanceof SyntaxError ? invalid : unavailable
    }
  })
}

function validPointer(app, manifest) {
  if (!manifest || typeof manifest.tag !== 'string' || !TAG.test(manifest.tag)) return false
  if (manifest.schema !== 2 && (manifest.files === undefined || manifest.files === null)) return true
  const good = (part, name) => {
    const file = manifest.files?.[part]
    return file?.name === name && Number.isSafeInteger(file.size) && file.size > 0 && SHA256.test(file.sha256 ?? '')
  }
  const pairValid = (group) => {
    const present = Object.keys(group).filter((part) => manifest.files?.[part] !== undefined)
    return present.length === 0 || (app === 'launcher' && present.length === 2 && Object.entries(group).every(([part, name]) => good(part, name)))
  }
  return Object.entries(filesOf(app)).every(([part, name]) => good(part, name)) &&
    pairValid(DELTA) && pairValid(EXOPACK_DELTA) && pairValid(EXOPACK_FULL)
}
const changelogMetaOf = (head) => {
  const tag = head?.customMetadata?.tag
  if (typeof tag !== 'string' || !TAG.test(tag)) return null
  const epoch = Number(head?.customMetadata?.epoch)
  return { tag, epoch: Number.isInteger(epoch) ? epoch : 1 }
}

/**
 * Repairs a missed <app>/CHANGELOG.md write when promote committed the pointer but all three changelog writes failed.
 * Keeps the conditional write and newer-tag check so recovery never overwrites a newer changelog.
 */
export async function reconcileChangelog(env, tag, app = 'launcher') {
  const cfg = appConfig(app)
  const mirror = env?.MIRROR
  if (!mirror || typeof tag !== 'string' || !TAG.test(tag)) return
  const head = await mirror.head(`${cfg.app}/CHANGELOG.md`).catch(() => undefined)
  if (head === undefined) return
  const kept = changelogMetaOf(head)
  const candidate = { tag, epoch: RELEASE_EPOCH }
  if (kept && !supersedes(candidate, kept, cfg.app)) return
  const changelog = await tagFile(cfg, tag, cfg.changelogPath, LIMITS.changelog).catch(() => null)
  if (!changelog) return
  const version = tag.slice(1)
  const changelogText = decodeUtf8(changelog)
  if (changelogText === null || !changelogText.split('\n').some((line) => line.startsWith(`## ${version} `) || line.trim() === `## ${version}`)) return
  await writeChangelog(mirror, cfg.app, tag, changelog)
}

/**
 * <app>/CHANGELOG.md for tag, unless the one there is already for a newer tag (its customMetadata names the tag it is
 * for), with the same conditional write as the pointer, so the change list never ends up older than the release offered.
 */
async function writeChangelog(mirror, app, tag, bytes) {
  const key = `${app}/CHANGELOG.md`
  const candidate = { tag, epoch: RELEASE_EPOCH }
  for (let attempt = 0; attempt < 3; attempt++) {
    const head = await mirror.head(key).catch(() => null)
    const kept = changelogMetaOf(head)
    if (kept && !supersedes(candidate, kept, app)) return
    const written = await mirror.put(key, bytes, {
      httpMetadata: { contentType: 'text/markdown; charset=utf-8' },
      customMetadata: { tag, ...epochMetadata },
      onlyIf: head ? { etagMatches: head.etag } : { etagDoesNotMatch: '*' },
    }).catch(() => null)
    if (written) return
  }
}

/**
 * Copies a large file (the installer or files.pack) from GitHub into R2 at key, once. R2 checks the SHA-256 as it
 * stores the bytes (put's sha256 option) and the stored object is checked again; a copy that doesn't match is deleted
 * and never served. Never replaces a current-line object that is there. Returns what happened, for tests and the log.
 */
export async function fill(env, key, asset, expected, options) {
  const { outcome, pending } = await startFill(env, key, asset, expected, options)
  return pending ?? outcome
}

export async function startFill(env, key, asset, expected, { app = 'launcher', timings = null } = {}) {
  const start = performance.now()
  const recordDuration = () => {
    const elapsed = Math.max(0, performance.now() - start)
    lastFillDurationMs.set(app, elapsed)
    timings?.add('binary-fill', elapsed)
  }
  const result = await claimFill(env.MIRROR, app, key).catch((error) => {
    recordDuration()
    throw error
  })
  if (!result.lock) {
    recordDuration()
    return { outcome: result.outcome }
  }
  const { tag, lock, existing } = result
  return { pending: copyFill(env.MIRROR, app, tag, key, lock, existing, asset, expected).finally(recordDuration) }
}

async function isLiveFill(lock) {
  const at = (await lock?.json().catch(() => null))?.at
  return typeof at === 'number' && now() - at < FILL_LOCK_SECONDS * 1000
}

export async function isFillBusy(mirror, key) {
  return isLiveFill(await mirror.get(`_fill/${key}`))
}

async function claimFill(mirror, app, key) {
  const tag = key.split('/')[1]
  if (await isPruned(mirror, app, tag)) return { outcome: 'pruned' }
  const existing = await mirror.head(key).catch(() => null)
  if (existing && hasCurrentEpochMeta(existing)) return { outcome: 'present' }
  const lock = `_fill/${key}`
  try {
    const state = JSON.stringify({ at: now() })
    const held = await putTagObject(mirror, app, tag, lock, state, { onlyIf: { etagDoesNotMatch: '*' } })
    if (!held) {
      const previous = await mirror.get(lock)
      if (await isLiveFill(previous)) return { outcome: 'busy' }
      const taken = await putTagObject(mirror, app, tag, lock, state, {
        onlyIf: previous ? { etagMatches: previous.etag } : { etagDoesNotMatch: '*' },
      })
      if (!taken) return { outcome: 'busy' }
    }
  } catch (error) {
    return { outcome: error instanceof PrunedTagError ? 'pruned' : 'unavailable' }
  }
  return { tag, lock, existing }
}

async function copyFill(mirror, app, tag, key, lock, existing, asset, expected) {
  try {
    const response = await fetch(asset.url, { headers: HEADERS, signal: AbortSignal.timeout(FILL_TIMEOUT_MS) })
    if (response.status !== 200 || !response.body) return 'unavailable'
    const declared = response.headers.get('content-length')
    if (declared !== null && Number(declared) !== expected.size) {
      await response.body.cancel()
      return 'wrong-size'
    }
    const body = globalThis.FixedLengthStream ? response.body.pipeThrough(new FixedLengthStream(expected.size)) : response.body
    let stored
    try {
      stored = await putTagObject(mirror, app, tag, key, body, {
        sha256: expected.sha256,
        onlyIf: existing ? { etagMatches: existing.etag } : { etagDoesNotMatch: '*' },
        httpMetadata: { contentType: 'application/octet-stream' },
        customMetadata: epochMetadata,
      })
    } catch (error) {
      // R2 refused the bytes, the stream broke, or prune revoked the write.
      return error instanceof PrunedTagError ? 'pruned' : 'refused'
    }
    if (!stored) return 'present'
    const sha = stored.checksums?.sha256 ? hex(stored.checksums.sha256) : expected.sha256
    if (stored.size !== expected.size || sha !== expected.sha256) {
      await mirror.delete(key)
      return 'mismatch'
    }
    return 'stored'
  } finally {
    await mirror.delete(lock).catch(() => {})
  }
}

/**
 * A large file R2 doesn't hold yet, passed through from GitHub: the whole file, or the one byte range asked for (GitHub's
 * download host answers ranges). No ETag, so a client never resumes against it; the next request is served from R2.
 */
export async function stream(asset, request) {
  const heading = request.method === 'HEAD'
  const range = request.headers.get('range')
  const headers = { 'content-type': 'application/octet-stream', 'cache-control': 'no-store', 'accept-ranges': 'bytes' }
  if (heading) return new Response(null, { headers: { ...headers, 'content-length': String(asset.size) } })
  const single = range && /^bytes=\d*-\d*$/.test(range.trim()) ? range.trim() : null
  const upstream = await fetch(asset.url, { headers: { ...HEADERS, ...(single ? { range: single } : {}) } }).catch(() => null)
  if (!upstream || (upstream.status !== 200 && upstream.status !== 206 && upstream.status !== 416)) {
    await upstream?.body?.cancel().catch(() => {})
    return new Response('Not available', { status: 503, headers: { 'cache-control': 'no-store' } })
  }
  const out = new Headers(headers)
  for (const name of ['content-length', 'content-range']) if (upstream.headers.has(name)) out.set(name, upstream.headers.get(name))
  if (upstream.status === 200) out.set('content-length', String(asset.size))
  return new Response(upstream.status === 416 ? null : upstream.body, { status: upstream.status, headers: out })
}

export async function readJson(mirror, key, timings = null) {
  return withStage(timings, 'r2', async () => {
    try {
      const object = await mirror.get(key)
      return object ? await object.json() : null
    } catch {
      return null
    }
  })
}
