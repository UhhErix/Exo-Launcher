import { createHash } from 'node:crypto'
import { host } from '@anomaly/tear/mbt'
import worker from '../../src/worker.js'
import { LAUNCHER_CUTOVER_MS, LAUNCHER_EPOCH, stateKeyOf, newer } from '../../src/github.js'

export type Act =
  | { op: 'publish'; tag: string; publishedAt: string }
  | { op: 'attachDelta'; tag: string }
  | { op: 'outage'; down: boolean }
  | { op: 'manual'; tag: string }
  | { op: 'cron' }
  | { op: 'poll' }
  | { op: 'revalidate'; etag: string }
  | { op: 'head' }
  | { op: 'download'; path: string; part: string; range?: string }
  | { op: 'scan'; tags: string[] }
  | { op: 'advance'; seconds: number }

export interface GithubStateRecord {
  checkedAt: number | null
  etag: string | null
  ok: boolean | null
}

export interface Reply {
  status: number
  etag: string | null
  cacheControl: string | null
  body: any | null
  base64: string
  expectedBase64: string | null
  assetMirroredBefore: boolean
  before: Snapshot | null
  after: Snapshot | null
  now: number
  startedAt: number
  apiAsks: number
  apiAsksDelta: number
  budgetLeft: number
  downBefore: boolean
  down: boolean
  warnings: string[]
  statuses: number[]
}

export interface Snapshot {
  tag: string
  files: Record<string, { name: string; size: number; sha256: string }>
}

export interface Snap {
  keys: string[]
  latest: Snapshot | null
  github: { latest: string | null; down: boolean }
  githubState: GithubStateRecord | null
  now: number
}

export const ORIGIN = 'https://updates.test'
export type App = 'launcher' | 'cinema'
export const feeds = {
  launcher: { repo: 'UhhErix/Exo-Launcher', name: 'ExoLauncher', root: 'apps/launcher/', notes: 'contracts/whats-new.json', legacy: 'v4.1.0', schema: 5 },
  cinema: { repo: 'UhhErix/Exo-Cinema', name: 'ExoCinema', root: '', notes: 'src/ExoCinema/wwwroot/whats-new.json', legacy: 'v1.6.0', schema: 6 },
}
export const REPO = feeds.launcher.repo
export const FRESH_SECONDS = 60
export const TAGS = ['v0.1.0', 'v0.1.1', 'v0.1.2', 'v1.0.0']
export const MANUAL_TAG = 'v0.2.0'
export const SHA256 = /^[0-9a-f]{64}$/

export const sha256 = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex')
const textBytes = (value: string) => new TextEncoder().encode(value)
export const settle = () => new Promise<void>((resolve) => queueMicrotask(resolve))
export const stable = (a: Snapshot | null, b: Snapshot | null) => JSON.stringify(a) === JSON.stringify(b)
export const attains = (tag: string, floor: string | null) => floor === null || tag === floor || newer(tag, floor)
export const accepted = (publishedAt: string) => Date.parse(publishedAt) >= LAUNCHER_CUTOVER_MS

function releaseOf(app: App, tag: string, publishedAt: string, delta = false) {
  const version = tag.slice(1)
  const setupName = `${feeds[app].name}-${version}-Setup.exe`
  const setup = textBytes('installer ' + tag + ' ' + 'x'.repeat(160))
  const notes = textBytes(JSON.stringify({ version, items: [{ icon: 'Sparkle', title: 'Beta ' + version, detail: 'First beta.' }] }))
  const files = new Map<string, Uint8Array>()
  files.set(setupName, setup)
  files.set(setupName + '.sha256', textBytes(sha256(setup) + '  ' + setupName + '\n'))
  files.set('whats-new.json', notes)
  if (delta) {
    const pack = textBytes('pack ' + tag + ' ' + 'p'.repeat(96))
    files.set('files.pack', pack)
    files.set('files.json', textBytes(JSON.stringify({ version, pack: { size: pack.length, sha256: sha256(pack) }, files: [] })))
  }
  return { tag, publishedAt, seq: 0, files }
}
type Release = ReturnType<typeof releaseOf>

function github(app: App, budget = 60) {
  const { repo: REPO, root, notes } = feeds[app]
  const releases = new Map<string, Release>()
  const state = {
    down: false,
    seq: 0,
    budget,
    asks: [] as string[],
    revalidations304: 0,
    fetch: null as null | ((input: any, init?: any) => Promise<Response>),
  }
  const latest = () => {
    let best: Release | null = null
    for (const release of releases.values()) if (!best || release.seq > best.seq) best = release
    return best
  }
  const jsonOf = (release: Release) => ({
    draft: false,
    prerelease: false,
    tag_name: release.tag,
    published_at: release.publishedAt,
    assets: [...release.files].map(([name, bytes]) => ({
      name,
      size: bytes.length,
      state: 'uploaded',
      digest: 'sha256:' + sha256(bytes),
      browser_download_url: `https://github.com/${REPO}/releases/download/${release.tag}/${name}`,
    })),
  })
  state.fetch = async (input, init = {}) => {
    const url = new URL(typeof input === 'string' ? input : input instanceof URL ? input.href : input.url)
    const headers = new Headers(init.headers ?? {})
    await settle()
    if (url.hostname === 'api.github.com') {
      state.asks.push(url.pathname)
      if (state.down) throw new TypeError('fetch failed')
      const answer = (body: any, status = 200, etag?: string) =>
        new Response(status === 304 ? null : JSON.stringify(body), { status, headers: etag ? { etag } : {} })
      const limited = () => answer({ message: 'API rate limit exceeded' }, 403)
      const spend = () => {
        if (state.budget <= 0) return false
        state.budget -= 1
        return true
      }
      if (url.pathname === `/repos/${REPO}/releases/latest`) {
        const release = latest()
        if (!release) return spend() ? answer({ message: 'Not Found' }, 404) : limited()
        const etag = '"rel-' + release.tag + '-' + release.seq + '-' + release.files.size + '"'
        if (headers.get('if-none-match') === etag) {
          state.revalidations304 += 1
          return new Response(null, { status: 304, headers: { etag } })
        }
        return spend() ? answer(jsonOf(release), 200, etag) : limited()
      }
      if (!spend()) return limited()
      const byTag = /\/releases\/tags\/(v[\d.]+)$/.exec(url.pathname)
      if (byTag) {
        const release = releases.get(byTag[1])
        return release ? answer(jsonOf(release), 200) : answer({ message: 'Not Found' }, 404)
      }
      return answer({ message: 'Not Found' }, 404)
    }
    if (url.hostname === 'raw.githubusercontent.com') {
      const match = new RegExp(`^/${REPO}/(v[\\d.]+)/${root}(.+)$`).exec(url.pathname)
      const release = match ? releases.get(match[1]) : null
      if (!release) return new Response('not found', { status: 404 })
      if (match![2] === 'VERSION') return new Response(release.tag.slice(1), { status: 200 })
      if (match![2] === 'CHANGELOG.md') return new Response(`# Changelog\n\n## ${release.tag.slice(1)} - A day\n\n- A change.\n`, { status: 200 })
      if (match![2] === notes) {
        return new Response(JSON.stringify([JSON.parse(new TextDecoder().decode(release.files.get('whats-new.json')!))]), { status: 200 })
      }
      return new Response('not found', { status: 404 })
    }
    if (url.hostname === 'github.com') {
      if (state.down) throw new TypeError('fetch failed')
      const name = decodeURIComponent(url.pathname.split('/').pop() ?? '')
      const tag = url.pathname.split('/')[5]
      const release = [...releases.values()].find((r) => r.tag === tag)
      const bytes = release?.files.get(name)
      if (!release || !bytes) return new Response(null, { status: 404 })
      const range = headers.get('range')
      const m = range ? /^bytes=(\d*)-(\d*)$/.exec(range.trim()) : null
      if (m) {
        const start = m[1] === '' ? Math.max(0, bytes.length - Number(m[2])) : Number(m[1])
        const end = m[2] === '' ? bytes.length - 1 : Math.min(Number(m[2]), bytes.length - 1)
        if (start >= bytes.length) return new Response(null, { status: 416, headers: { 'content-range': `bytes */${bytes.length}` } })
        return new Response(bytes.subarray(start, end + 1), {
          status: 206,
          headers: { 'content-range': `bytes ${start}-${end}/${bytes.length}`, 'content-length': String(end - start + 1) },
        })
      }
      return new Response(bytes, { status: 200, headers: { 'content-length': String(bytes.length) } })
    }
    return new Response('not found', { status: 404 })
  }
  return {
    state,
    publish(tag: string, publishedAt: string, delta = false) {
      const release = releaseOf(app, tag, publishedAt, delta)
      release.seq = ++state.seq
      releases.set(tag, release)
    },
    attachDelta(tag: string) {
      const kept = releases.get(tag)
      if (!kept) return
      const replacement = releaseOf(app, tag, kept.publishedAt, true)
      replacement.seq = kept.seq
      releases.set(tag, replacement)
    },
    latest: () => latest()?.tag ?? null,
  }
}

function r2() {
  const objects = new Map<string, Uint8Array>()
  const metas = new Map<string, Record<string, string>>()
  const etagOf = (bytes: Uint8Array) => sha256(bytes).slice(0, 32)
  const objectOf = (key: string, range?: Headers | null) => {
    const bytes = objects.get(key)
    if (!bytes) return null
    let part = bytes
    let span: { offset?: number; suffix?: number; length?: number } | undefined
    const header = range?.get?.('range')
    if (header) {
      const m = /^bytes=(\d*)-(\d*)$/.exec(header.trim())
      if (m) {
        if (m[1] === '') {
          const suffix = Number(m[2] || 0)
          span = { suffix }
          part = bytes.subarray(Math.max(0, bytes.length - suffix))
        } else {
          const offset = Number(m[1])
          if (offset >= bytes.length) throw new RangeError('range not satisfiable')
          const end = m[2] ? Math.min(Number(m[2]), bytes.length - 1) : bytes.length - 1
          span = { offset, length: end - offset + 1 }
          part = bytes.subarray(offset, end + 1)
        }
      }
    }
    const etag = etagOf(bytes)
    return {
      key,
      size: bytes.length,
      etag,
      httpEtag: '"' + etag + '"',
      range: span,
      customMetadata: metas.get(key) ?? {},
      checksums: { sha256: Buffer.from(sha256(bytes), 'hex') },
      body: new Blob([part]).stream(),
      writeHttpMetadata: (headers: Headers) => {
        if (key.endsWith('.json')) headers.set('content-type', 'application/json')
      },
      json: async () => JSON.parse(new TextDecoder().decode(bytes)),
      text: async () => new TextDecoder().decode(bytes),
      arrayBuffer: async () => bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength),
    }
  }
  return {
    objects,
    metas,
    set(key: string, value: string | Uint8Array, metadata: Record<string, string> = {}) {
      objects.set(key, typeof value === 'string' ? textBytes(value) : value)
      metas.set(key, metadata)
    },
    text: (key: string) => (objects.has(key) ? new TextDecoder().decode(objects.get(key)) : null),
    get: async (key: string, options: { onlyIf?: Headers; range?: Headers } = {}) => {
      await settle()
      if (!objects.has(key)) return null
      const onlyIf = options.onlyIf?.get?.('if-none-match')
      if (onlyIf && onlyIf.split(',').map((v) => v.trim()).includes('"' + etagOf(objects.get(key)!) + '"')) {
        const { body: _body, ...meta } = objectOf(key)!
        return meta as any
      }
      return objectOf(key, options.range ?? null)
    },
    head: async (key: string) => {
      await settle()
      const object = objectOf(key)
      return object ? ({ ...object, body: undefined } as any) : null
    },
    put: async (
      key: string,
      value: any,
      options: {
        onlyIf?: { etagMatches?: string; etagDoesNotMatch?: string }
        httpMetadata?: { contentType?: string }
        customMetadata?: Record<string, string>
        sha256?: string
      } = {},
    ) => {
      await settle()
      const kept = objects.get(key)
      if (options.onlyIf?.etagDoesNotMatch === '*' && kept) return null
      if (options.onlyIf?.etagMatches !== undefined && (!kept || etagOf(kept) !== options.onlyIf.etagMatches.replace(/^"|"$/g, ''))) return null
      let bytes: Uint8Array
      if (typeof value === 'string') bytes = textBytes(value)
      else if (value instanceof Uint8Array) bytes = value
      else bytes = new Uint8Array(await new Response(value as BodyInit).arrayBuffer())
      if (options.sha256 && sha256(bytes) !== options.sha256) throw new Error('put: The SHA-256 checksum did not match')
      objects.set(key, bytes)
      metas.set(key, options.customMetadata ?? {})
      return objectOf(key)
    },
    delete: async (key: string) => {
      await settle()
      objects.delete(key)
      metas.delete(key)
    },
    list: async ({ prefix }: { prefix: string }) => ({
      objects: [...objects.keys()].filter((k) => k.startsWith(prefix)).map((key) => ({ key })),
    }),
  }
}

function mirrorFiles(app: App, tag: string) {
  const setupName = feeds[app].name + '-Setup.exe'
  const version = tag.slice(1)
  const setup = textBytes('installer ' + tag + ' ' + 'x'.repeat(160))
  const shaFile = textBytes(sha256(setup) + '  ' + setupName + '\n')
  const notes = textBytes(JSON.stringify({ version, items: [{ icon: 'Sparkle', title: 'Beta ' + version, detail: 'First beta.' }] }))
  return { setup, shaFile, notes, setupName, shaName: setupName + '.sha256', notesName: 'whats-new.json' }
}

function manifestOf(app: App, tag: string, epoch: number | null) {
  const files = mirrorFiles(app, tag)
  return {
    schema: 2,
    ...(epoch === null ? {} : { epoch }),
    app,
    tag,
    version: tag.slice(1),
    files: {
      setup: { name: files.setupName, size: files.setup.length, sha256: sha256(files.setup) },
      sha256: { name: files.shaName, size: files.shaFile.length, sha256: sha256(files.shaFile) },
      whatsNew: { name: files.notesName, size: files.notes.length, sha256: sha256(files.notes) },
    },
  }
}

type Options = { app?: App; budget?: number; empty?: boolean }
export function openApp(options: Options = {}) {
  const APP = options.app ?? 'launcher'
  const LEGACY = feeds[APP].legacy
  const STATE_KEY = stateKeyOf(APP)
  const mirror = r2()
  const gh = github(APP, options.budget)
  const clock = { now: LAUNCHER_CUTOVER_MS }
  const realFetch = globalThis.fetch
  const realNow = Date.now
  const realCaches = (globalThis as any).caches
  const warnings: string[] = []
  const realWarn = console.warn
  console.warn = (...args: any[]) => {
    if (warnings.length < 50) warnings.push(args.map(String).join(' '))
    realWarn(...args)
  }
  globalThis.fetch = gh.state.fetch as typeof fetch
  Date.now = () => clock.now
  const edge = new Map<string, { response: Response; expires: number }>()
  ;(globalThis as any).caches = {
    default: {
      match: async (request: any) => {
        const kept = edge.get(typeof request === 'string' ? request : request.url)
        return kept && clock.now < kept.expires ? kept.response.clone() : undefined
      },
      put: async (request: any, response: Response) => {
        const age = Number(/max-age=(\d+)/.exec(response.headers.get('cache-control') ?? '')?.[1] ?? 0)
        edge.set(typeof request === 'string' ? request : request.url, { response, expires: clock.now + age * 1000 })
      },
    },
  }
  if (!options.empty) {
    const legacyFiles = mirrorFiles(APP, LEGACY)
    mirror.set(`${APP}/${LEGACY}/${legacyFiles.setupName}`, legacyFiles.setup)
    mirror.set(`${APP}/${LEGACY}/${legacyFiles.shaName}`, legacyFiles.shaFile)
    mirror.set(`${APP}/${LEGACY}/${legacyFiles.notesName}`, legacyFiles.notes)
    mirror.set(`${APP}/latest.json`, JSON.stringify(manifestOf(APP, LEGACY, null)))
    mirror.set(`${APP}/CHANGELOG.md`, `# Changelog\n\n## ${LEGACY.slice(1)} - November 29, 2026\n\n- Legacy.\n`, { tag: LEGACY })
    mirror.set(STATE_KEY, JSON.stringify({ checkedAt: clock.now, etag: '"rel-legacy"', release: { tag: LEGACY, assets: {} }, ok: true }))
    gh.publish(LEGACY, '2026-11-29T12:00:00Z')
  }

  const snapshot = (): Snapshot | null => {
    const text = mirror.text(`${APP}/latest.json`)
    if (!text) return null
    try {
      const parsed = JSON.parse(text)
      return typeof parsed?.tag === 'string' ? { tag: parsed.tag, files: parsed.files ?? {} } : null
    } catch {
      return null
    }
  }

  const readGithubState = (): GithubStateRecord | null => {
    const raw = mirror.text(STATE_KEY)
    if (!raw) return null
    try {
      const parsed = JSON.parse(raw)
      return {
        checkedAt: typeof parsed?.checkedAt === 'number' ? parsed.checkedAt : null,
        etag: typeof parsed?.etag === 'string' ? parsed.etag : null,
        ok: typeof parsed?.ok === 'boolean' ? parsed.ok : null,
      }
    } catch {
      return null
    }
  }

  const run = async (action: Act): Promise<Reply> => {
    const startedAt = clock.now
    const asksBefore = gh.state.asks.length
    const downBefore = gh.state.down
    const calls: Promise<unknown>[] = []
    const ctx = {
      waitUntil: (p: Promise<unknown>) => {
        calls.push(p)
      },
    }
    const env = { MIRROR: mirror }
    const before = snapshot()
    let response: Response | null = null
    let expectedBase64: string | null = null
    let assetMirroredBefore = false
    const statuses: number[] = []
    if (action.op === 'publish') {
      gh.publish(action.tag, action.publishedAt)
      response = new Response(null, { status: 204 })
    } else if (action.op === 'attachDelta') {
      gh.attachDelta(action.tag)
      response = new Response(null, { status: 204 })
    } else if (action.op === 'outage') {
      gh.state.down = action.down
      response = new Response(null, { status: 204 })
    } else if (action.op === 'manual') {
      const files = mirrorFiles(APP, action.tag)
      const meta = { epoch: String(LAUNCHER_EPOCH) }
      mirror.set(`${APP}/${action.tag}/${files.setupName}`, files.setup, meta)
      mirror.set(`${APP}/${action.tag}/${files.shaName}`, files.shaFile, meta)
      mirror.set(`${APP}/${action.tag}/${files.notesName}`, files.notes, meta)
      mirror.set(`${APP}/CHANGELOG.md`, `# Changelog\n\n## ${action.tag.slice(1)} - A day\n\n- A change.\n`, {
        tag: action.tag,
        epoch: String(LAUNCHER_EPOCH),
      })
      mirror.set(`${APP}/latest.json`, JSON.stringify(manifestOf(APP, action.tag, LAUNCHER_EPOCH)), meta)
      response = new Response(null, { status: 204 })
    } else if (action.op === 'cron') {
      await worker.scheduled({}, env as never, ctx as never)
      response = new Response(null, { status: 200 })
    } else if (action.op === 'advance') {
      clock.now += action.seconds * 1000
      response = new Response(null, { status: 204 })
    } else if (action.op === 'poll' || action.op === 'revalidate' || action.op === 'head') {
      const headers: Record<string, string> = action.op === 'revalidate' ? { 'if-none-match': action.etag } : {}
      response = await worker.fetch(
        new Request(ORIGIN + `/v1/${APP}/latest`, { method: action.op === 'head' ? 'HEAD' : 'GET', headers }),
        env as never,
        ctx as never,
      )
    } else if (action.op === 'download') {
      const parts = action.path.split('/')
      const key = `${APP}/${parts[4]}/${decodeURIComponent(parts[parts.length - 1] ?? '')}`
      const preKept = mirror.objects.get(key)
      assetMirroredBefore = Boolean(preKept && Number(mirror.metas.get(key)?.epoch ?? 0) >= LAUNCHER_EPOCH)
      response = await worker.fetch(
        new Request(ORIGIN + action.path, { headers: action.range ? { range: action.range } : {} }),
        env as never,
        ctx as never,
      )
      const kept = mirror.objects.get(key)
      if (kept) expectedBase64 = Buffer.from(kept).toString('base64')
    } else if (action.op === 'scan') {
      for (const tag of action.tags) {
        const answer = await worker.fetch(new Request(`${ORIGIN}/v1/${APP}/download/${tag}/${feeds[APP].name}-Setup.exe`), env as never, ctx as never)
        statuses.push(answer.status)
      }
      response = new Response(null, { status: 200 })
    }
    while (calls.length > 0) {
      const batch = calls.splice(0, calls.length)
      await Promise.allSettled(batch)
    }
    const bytes = response ? new Uint8Array(await response.arrayBuffer()) : new Uint8Array()
    const type = response?.headers.get('content-type') ?? ''
    const body =
      response && response.status === 200 && type.includes('application/json') && action.op !== 'download' && action.op !== 'head'
        ? JSON.parse(new TextDecoder().decode(bytes))
        : null
    return {
      status: response?.status ?? 0,
      etag: response?.headers.get('etag') ?? null,
      cacheControl: response?.headers.get('cache-control') ?? null,
      body,
      base64: Buffer.from(bytes).toString('base64'),
      expectedBase64,
      assetMirroredBefore,
      before,
      after: snapshot(),
      now: clock.now,
      startedAt,
      apiAsks: gh.state.asks.length,
      apiAsksDelta: gh.state.asks.length - asksBefore,
      budgetLeft: gh.state.budget,
      downBefore,
      down: gh.state.down,
      warnings: warnings.splice(0, warnings.length),
      statuses,
    }
  }

  return {
    clock,
    gh,
    mirror,
    async act(action: Act): Promise<Reply> {
      return run(action)
    },
    observe(): Snap {
      return {
        keys: [...mirror.objects.keys()].sort(),
        latest: snapshot(),
        github: { latest: gh.latest(), down: gh.state.down },
        githubState: readGithubState(),
        now: clock.now,
      }
    },
    close() {
      console.warn = realWarn
      globalThis.fetch = realFetch
      Date.now = realNow
      if (realCaches === undefined) delete (globalThis as any).caches
      else (globalThis as any).caches = realCaches
    },
  }
}

export const feedFor = (app: App, options: Omit<Options, 'app'> = {}) => host<ReturnType<typeof openApp>, Act, Reply, Snap>({
  open: () => openApp({ app, ...options }),
  act: (app, action) => app.act(action),
  observe: (app) => app.observe(),
  close: (app) => app.close(),
})