import { createHash } from 'node:crypto'
import { assert, choice, host, test, type Choice } from '@anomaly/tear/mbt'
import worker from '../src/worker.js'
import { LAUNCHER_EPOCH, newer } from '../src/github.js'
import { type App, feeds } from './fixtures/feed-sim.js'

type Act =
  | { op: 'github'; tag: string }
  | { op: 'cron' }
  | { op: 'latest'; head?: boolean; edge?: 'b'; ifNoneMatch?: string; failPointer?: 'throw' | 'corrupt' | 'missing' }
  | { op: 'promoteHold'; compareFault?: 'body' | 'status' }
  | { op: 'releasePromote' }
  | { op: 'download'; tag: string; file: string; range?: string }
  | { op: 'expireEdge' }
  | { op: 'tamperEdge' }
  | { op: 'health' }
type Reply = {
  status: number
  base64?: string
  headers?: Record<string, string>
  tag?: string
  held?: boolean
  outageEntry?: string
  stablePublication?: string | null
}

interface Snap {
  keys: string[]
  released: string | null
  published: string | null
}
type Checks = Record<string, { name: string; size: number; sha256: string }>

interface State {
  releaseCount: number
  pendingTag: string | null
  published: string | null
  publishStep: number
  highest: string | null
  lastTag: string
  promoteHeld: boolean
  edgeEtag: string | null
  publicationsByEtag: Record<string, string>
  checks: Record<string, Checks>
}

const settle = () => new Promise<void>((resolve) => queueMicrotask(resolve))
const sha256 = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex')
const textBytes = (value: string) => new TextEncoder().encode(value)
const publicationOf = (tag: string, checks: Checks = {}) => JSON.stringify([
  tag,
  Object.keys(checks).sort().map((part) => {
    const { name, size, sha256 } = checks[part]
    return [part, name, size, sha256]
  }),
])

function releaseOf(app: App, tag: string) {
  const version = tag.slice(1)
  const setupName = `${feeds[app].name}-${version}-Setup.exe`
  const setup = textBytes('installer ' + version + ' ' + 'x'.repeat(120))
  const shaName = setupName + '.sha256'
  const shaFile = textBytes(sha256(setup) + '  ' + setupName)
  const notes = textBytes(JSON.stringify({ version, items: [{ icon: 'Sparkle', title: 'One', detail: 'Changed' }] }))
  const assets = [
    [setupName, setup], [shaName, shaFile], ['whats-new.json', notes],
  ].map(([name, bytes]) => {
    const body = bytes as Uint8Array
    const digest = sha256(body)
    return { name: name as string, size: body.length, state: 'uploaded', digest: 'sha256:' + digest, body }
  })
  return { tag, version, setupName, assets }
}

function openApp(app: App) {
  const { repo: REPO, root, schema } = feeds[app]
  const latestKey = `${app}/latest.json`
  const latestPath = `/v1/${app}/latest`
  const edgePath = `${latestPath}?schema=${schema}`
  const objects = new Map<string, { bytes: Uint8Array; etag: string; contentType?: string; customMetadata?: Record<string, string> }>()
  const realNow = Date.now
  let time = 1_800_000_000_000
  Date.now = () => time
  let etagCounter = 0
  const nextEtag = () => '"etag-' + (++etagCounter) + '"'
  let changelogGate: Promise<void> = Promise.resolve()
  let openChangelogGate: (() => void) | null = null
  let heldPromote: { response: Promise<Response>; pending: Promise<unknown>[]; wroteAfterFault: () => boolean } | null = null

  const objectOf = (key: string, range?: string, onlyIf?: string) => {
    const kept = objects.get(key)
    if (!kept) return null
    const { bytes, etag, contentType, customMetadata } = kept
    const make = (body: Uint8Array | null, status = 200, ranged?: { offset: number; length: number }) => ({
      status,
      etag,
      checksums: { sha256: Buffer.from(sha256(bytes), 'hex') },
      httpEtag: etag,
      size: bytes.length,
      customMetadata,
      range: ranged,
      body: body === null ? null : new Blob([body]).stream(),
      writeHttpMetadata(headers: Headers) {
        if (contentType) headers.set('content-type', contentType)
      },
      async json() { return JSON.parse(new TextDecoder().decode(bytes)) },
      async text() { return new TextDecoder().decode(bytes) },
      async arrayBuffer() { return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) },
    })
    if (onlyIf && onlyIf.split(',').map((v) => v.trim()).includes(etag)) return make(null, 304)
    if (!range) return make(bytes)
    const match = /^bytes=(\d*)-(\d*)$/.exec(range.trim())
    if (!match) return make(bytes)
    const size = bytes.length
    let start: number
    let length: number
    if (match[1] === '') {
      length = Math.min(Number(match[2] || 0), size)
      start = size - length
    } else {
      start = Number(match[1])
      const end = match[2] === '' ? size - 1 : Math.min(Number(match[2]), size - 1)
      length = end - start + 1
    }
    const unsatisfiable = start >= size
    if (unsatisfiable) throw new RangeError('range past the end')
    return make(bytes.subarray(start, start + length), 206, { offset: start, length })
  }

  const MIRROR = {
    async get(key: string, opts?: { onlyIf?: Headers; range?: Headers }) {
      await settle()
      const onlyIf = opts?.onlyIf ? opts.onlyIf.get('if-none-match') ?? undefined : undefined
      const range = opts?.range ? opts.range.get('range') ?? undefined : undefined
      return objectOf(key, range, onlyIf)
    },
    async head(key: string) {
      await settle()
      return objectOf(key)
    },
    async put(key: string, value: unknown, opts?: { onlyIf?: Record<string, string>; httpMetadata?: { contentType?: string }; customMetadata?: Record<string, string>; sha256?: string }) {
      await settle()
      const kept = objects.get(key)
      if (opts?.onlyIf?.etagDoesNotMatch === '*' && kept) return null
      if (opts?.onlyIf?.etagMatches !== undefined && kept?.etag !== opts.onlyIf.etagMatches) return null
      let bytes: Uint8Array
      if (typeof value === 'string') bytes = textBytes(value)
      else if (value instanceof Uint8Array) bytes = value
      else bytes = new Uint8Array(await new Response(value as BodyInit).arrayBuffer())
      if (opts?.sha256 && sha256(bytes) !== opts.sha256) throw new Error('R2 refused: the SHA-256 does not match')
      const etag = nextEtag()
      objects.set(key, { bytes, etag, contentType: opts?.httpMetadata?.contentType, customMetadata: opts?.customMetadata })
      return { etag, httpEtag: etag, size: bytes.length, checksums: { sha256: Buffer.from(sha256(bytes), 'hex') } }
    },
    async delete(key: string) {
      await settle()
      objects.delete(key)
    },
  }

  const mirrorFor = (fault?: 'throw' | 'corrupt' | 'missing') => {
    if (!fault) return MIRROR
    return {
      ...MIRROR,
      async get(key: string, opts?: { onlyIf?: Headers; range?: Headers }) {
        if (key === latestKey) {
          await settle()
          if (fault === 'throw') throw new Error('simulated pointer read failure')
          if (fault === 'missing') return null
          return {
            etag: '"bad"',
            httpEtag: '"bad"',
            size: 3,
            body: new Blob([textBytes('{{{')]).stream(),
            writeHttpMetadata() {},
            async json() { throw new SyntaxError('bad pointer json') },
            async text() { return '{{{' },
            async arrayBuffer() { return textBytes('{{{').buffer },
          }
        }
        return MIRROR.get(key, opts)
      },
    }
  }

  let current: ReturnType<typeof releaseOf> | null = null

  const realFetch = globalThis.fetch
  globalThis.fetch = (async (input: string | URL | Request, init?: RequestInit) => {
    const url = new URL(typeof input === 'string' ? input : input instanceof URL ? input.href : input.url)
    await settle()
    if (url.hostname === 'api.github.com') {
      if (url.pathname === `/repos/${REPO}/releases/latest`) {
        if (!current) return new Response('{"message":"Not Found"}', { status: 404 })
        return new Response(JSON.stringify({
          draft: false,
          prerelease: false,
          published_at: '2026-12-02T00:00:00Z',
          tag_name: current.tag,
          assets: current.assets.map((a) => ({ name: a.name, size: a.size, state: a.state, digest: a.digest, browser_download_url: `https://github.com/${REPO}/releases/download/${current!.tag}/${a.name}` })),
        }), { status: 200, headers: { etag: 'gi-' + current.tag, 'content-type': 'application/json' } })
      }
      if (url.pathname.startsWith(`/repos/${REPO}/releases/tags/`)) {
        const tag = decodeURIComponent(url.pathname.split('/').pop() ?? '')
        if (!current || current.tag !== tag) return new Response('{"message":"Not Found"}', { status: 404 })
        return new Response(JSON.stringify({
          draft: false, prerelease: false, tag_name: current.tag,
          assets: current.assets.map((a) => ({ name: a.name, size: a.size, state: a.state, digest: a.digest, browser_download_url: `https://github.com/${REPO}/releases/download/${current!.tag}/${a.name}` })),
        }), { status: 200, headers: { etag: 'gi-' + current.tag } })
      }
      return new Response('{}', { status: 404 })
    }
    if (url.hostname === 'raw.githubusercontent.com' && current) {
      const prefix = `/${REPO}/${current.tag}/`
      if (url.pathname === prefix + root + 'VERSION') return new Response(current.version, { status: 200 })
      if (url.pathname === prefix + root + 'CHANGELOG.md') return new Response('# Changes\n\n## ' + current.version + '\n\n- fixed\n', { status: 200 })
      return new Response('not found', { status: 404 })
    }
    if (url.hostname === 'github.com' && current) {
      const name = decodeURIComponent(url.pathname.split('/').pop() ?? '')
      const asset = current.assets.find((a) => a.name === name)
      if (!asset || init?.method === 'HEAD') return new Response(null, { status: asset ? 200 : 404, headers: { 'content-length': String(asset?.size ?? 0) } })
      const range = new Headers(init?.headers).get('range')
      if (range) {
        const match = /^bytes=(\d*)-(\d*)$/.exec(range.trim())
        if (match) {
          const size = asset.body.length
          const start = match[1] === '' ? size - Number(match[2]) : Number(match[1])
          const end = match[2] === '' ? size - 1 : Math.min(Number(match[2]), size - 1)
          return new Response(asset.body.subarray(start, end + 1), { status: 206, headers: { 'content-length': String(end - start + 1), 'content-range': `bytes ${start}-${end}/${size}` } })
        }
      }
      return new Response(asset.body, { status: 200, headers: { 'content-length': String(asset.body.length) } })
    }
    return new Response('not found', { status: 404 })
  }) as typeof fetch

  const cached = new Map<string, { response: Response; expires: number; tampered?: boolean }>()
  const edgeEntry = (url: string) => {
    const entry = cached.get(url)
    return entry && time < entry.expires ? entry : undefined
  }
  const edgeA = 'https://updates.test' + edgePath
  const pointer = (): { tag: string; files?: Checks } | null => {
    const bytes = objects.get(latestKey)?.bytes
    return bytes ? JSON.parse(new TextDecoder().decode(bytes)) : null
  }
  const published = () => pointer()?.tag ?? null
  const publication = () => {
    const current = pointer()
    return current ? publicationOf(current.tag, current.files) : null
  }
  const served = /^https:\/\/(edge-b\.)?updates\.test\/v1\/(launcher|cinema)\/latest\?schema=\d+$/
  globalThis.caches = {
    default: {
      async match(request: Request) {
        await settle()
        return edgeEntry(request.url)?.response.clone()
      },
      async put(request: Request, response: Response) {
        await settle()
        if (!served.test(request.url)) return
        const maxAge = Number(/max-age=(\d+)/.exec(response.headers.get('cache-control') ?? '')?.[1] ?? 0)
        cached.set(request.url, { response: response.clone(), expires: time + maxAge * 1000 })
      },
      async delete(request: Request) {
        return cached.delete(request.url)
      },
    },
  } as never

  const readReply = async (response: Response, pending: Promise<unknown>[], parseTag: boolean, held = false): Promise<Reply> => {
    while (pending.length) await pending.shift()
    const bytes = new Uint8Array(await response.arrayBuffer())
    const headers: Record<string, string> = {}
    for (const name of ['cache-control', 'etag', 'content-range']) {
      const value = response.headers.get(name)
      if (value !== null) headers[name] = value
    }
    let tag: string | undefined
    if (parseTag && response.status === 200) tag = JSON.parse(new TextDecoder().decode(bytes)).tag
    return { status: response.status, base64: Buffer.from(bytes).toString('base64'), headers, tag, held }
  }

  return {
    objects,
    async close() {
      openChangelogGate?.()
      if (heldPromote) await readReply(await heldPromote.response, heldPromote.pending, true).catch(() => {})
      globalThis.fetch = realFetch
      Date.now = realNow
      delete (globalThis as { caches?: unknown }).caches
    },
    setRelease(tag: string) {
      current = releaseOf(app, tag)
      objects.delete('_github/launcher.json')
      objects.delete('_github/cinema.json')
    },
    async act(action: Act): Promise<Reply> {
      const pending: Promise<unknown>[] = []
      const ctx = { waitUntil: (p: Promise<unknown>) => pending.push(p) }
      const env = { MIRROR }
      if (action.op === 'github') {
        this.setRelease(action.tag)
        return { status: 204 }
      }
      if (action.op === 'cron') {
        await worker.scheduled({}, env as never, ctx as never)
        while (pending.length) await pending.shift()
        const tag = published()
        assert(!current || tag === current.tag, 'cron-publishes-the-release', String(tag) + ' vs ' + current?.tag)
        return { status: 200, tag: tag ?? undefined }
      }
      if (action.op === 'expireEdge') {
        time += 60_000
        return { status: 204 }
      }
      if (action.op === 'tamperEdge') {
        const entry = edgeEntry(edgeA)
        if (entry) {
          const text = await entry.response.clone().text()
          entry.response = new Response(text + ' ', { headers: entry.response.headers })
          entry.tampered = true
        }
        return { status: 204 }
      }
      if (action.op === 'promoteHold') {
        if (heldPromote) return { status: 0, held: false }
        let gatedOnce = true
        let pointerReads = 0
        let comparisonFailed = false
        let wroteAfterFault = false
        changelogGate = new Promise<void>((resolve) => { openChangelogGate = resolve })
        let arrived: () => void = () => {}
        const atGate = new Promise<void>((resolve) => { arrived = resolve })
        const gatedMirror = {
          ...MIRROR,
          async get(key: string, opts?: { onlyIf?: Headers; range?: Headers }) {
            if (!action.compareFault || key !== latestKey || ++pointerReads !== 2) return MIRROR.get(key, opts)
            arrived()
            await changelogGate
            const object = await MIRROR.get(key, opts)
            if (!object) return null
            comparisonFailed = true
            if (action.compareFault === 'status') return { ...object, status: 502 }
            return { ...object, async json() { throw new SyntaxError('unreadable comparison body') } }
          },
          async put(key: string, value: unknown, opts?: { onlyIf?: Record<string, string>; httpMetadata?: { contentType?: string }; customMetadata?: Record<string, string>; sha256?: string }) {
            if (comparisonFailed && key === latestKey) wroteAfterFault = true
            if (!action.compareFault && gatedOnce && key === `${app}/CHANGELOG.md`) {
              gatedOnce = false
              arrived()
              await changelogGate
            }
            return MIRROR.put(key, value, opts)
          },
        }
        const request = new Request('https://updates.test' + latestPath)
        let response: Promise<Response>
        if (published() || action.compareFault) {
          response = (async () => {
            await worker.scheduled({}, { MIRROR: gatedMirror }, ctx)
            while (pending.length) await pending.shift()
            return worker.fetch(request, env, ctx)
          })()
        } else {
          response = worker.fetch(request, { MIRROR: gatedMirror }, ctx)
        }
        heldPromote = { response, pending, wroteAfterFault: () => wroteAfterFault }
        const which = await Promise.race([atGate.then(() => 'held' as const), response.then(() => 'done' as const)])
        if (which === 'done') {
          gatedOnce = false
          openChangelogGate?.()
          openChangelogGate = null
          heldPromote = null
          return readReply(await response, pending, true, false)
        }
        return { status: 0, held: true, tag: published() ?? undefined }
      }
      if (action.op === 'releasePromote') {
        openChangelogGate?.()
        openChangelogGate = null
        const held = heldPromote
        heldPromote = null
        if (!held) return { status: 0, held: false }
        const response = await held.response
        assert(!held.wroteAfterFault(), 'failed-comparison-cannot-write-pointer', 'wrote latest.json using an unreadable comparison')
        return readReply(response, held.pending, true, false)
      }
      let response: Response
      if (action.op === 'latest') {
        const origin = action.edge === 'b' ? 'https://edge-b.updates.test' : 'https://updates.test'
        const headers: Record<string, string> = action.ifNoneMatch ? { 'if-none-match': action.ifNoneMatch } : {}
        const request = new Request(origin + latestPath, { method: action.head ? 'HEAD' : 'GET', headers })
        const entry = action.failPointer === 'throw' ? edgeEntry(origin + edgePath) : undefined
        const outageEntry = !entry?.tampered ? entry?.response.headers.get('etag') ?? undefined : undefined
        const before = publication()
        response = await worker.fetch(request, { MIRROR: mirrorFor(action.failPointer) } as never, ctx as never)
        const reply = await readReply(response, pending, !action.head)
        return { ...reply, outageEntry, stablePublication: before === publication() ? before : undefined }
      }
      if (action.op === 'download') {
        const request = new Request(`https://updates.test/v1/${app}/download/${action.tag}/${action.file}`, { headers: action.range ? { range: action.range } : {} })
        response = await worker.fetch(request, env as never, ctx as never)
      } else {
        response = await worker.fetch(new Request('https://updates.test/health'), env as never, ctx as never)
      }
      return readReply(response, pending, false)
    },
    observe(): Snap {
      return { keys: [...objects.keys()].sort(), released: current?.tag ?? null, published: published() }
    },
  }
}

const hostFor = (app: App) => host<ReturnType<typeof openApp>, Act, Reply, Snap>({
  open: () => openApp(app),
  act: (app, action) => app.act(action),
  async round(app, actions) {
    const isOrdinary = (action: Act) => action.op === 'download' || action.op === 'health' || (action.op === 'latest' && !action.failPointer)
    if (actions.every(isOrdinary)) return Promise.all(actions.map((action) => app.act(action)))
    const replies = []
    for (const action of actions) replies.push(await app.act(action))
    return replies
  },
  observe: (app) => app.observe(),
  close: (app) => app.close(),
})

const FILE_OF = (app: App, tag: string) => `${feeds[app].name}-${tag.slice(1)}-Setup.exe`

const modelFor = (app: App) => test<Act, State, { feed: ReturnType<typeof hostFor> }>({
  id: `${app}-feed`,
  maxSteps: 14,
  concurrency: 2,
  hosts: { feed: hostFor(app) },
  state: () => ({
    releaseCount: 0, pendingTag: null, published: null, publishStep: -1, highest: null,
    lastTag: 'v0.1.1', promoteHeld: false, edgeEtag: null, publicationsByEtag: {}, checks: {},
  }),
  choices(w): Choice<Act>[] {
    if (w.state.promoteHeld) {
      const next = 'v0.1.' + (w.state.releaseCount + 1)
      return [
        choice<Act>({ op: 'releasePromote' }, 4),
        choice<Act>({ op: 'github', tag: next }, 3),
        choice<Act>({ op: 'cron' }, 2),
        choice<Act>({ op: 'latest', edge: 'b' }, 2),
      ]
    }
    const tag = w.state.lastTag
    const list: Choice<Act>[] = [
      choice<Act>({ op: 'latest' }, 4),
      choice<Act>({ op: 'latest', edge: 'b' }, 2),
      choice<Act>({ op: 'latest', head: true }, 1),
      choice<Act>({ op: 'latest', failPointer: 'throw' }, 1),
      choice<Act>({ op: 'latest', failPointer: 'corrupt' }, 1),
      choice<Act>({ op: 'download', tag, file: FILE_OF(app, tag) }, 2),
      choice<Act>({ op: 'download', tag, file: FILE_OF(app, tag), range: 'bytes=0-9' }),
      choice<Act>({ op: 'download', tag, file: feeds[app].name + '-Setup.exe.sha256' }),
      choice<Act>({ op: 'download', tag, file: 'whats-new.json' }),
      choice<Act>({ op: 'health' }),
    ]
    if (w.state.edgeEtag) {
      const ifNoneMatch = w.state.edgeEtag
      list.push(choice<Act>({ op: 'latest', ifNoneMatch }, 2))
      list.push(choice<Act>({ op: 'latest', failPointer: 'throw', ifNoneMatch }, 2))
      list.push(choice<Act>({ op: 'latest', failPointer: 'missing', ifNoneMatch }))
      list.push(choice<Act>({ op: 'expireEdge' }))
      list.push(choice<Act>({ op: 'tamperEdge' }))
    }
    if (w.state.pendingTag === null) {
      const next = 'v0.1.' + (w.state.releaseCount + 1)
      list.push(choice<Act>({ op: 'github', tag: next }, 2))
    } else {
      list.push(choice<Act>({ op: 'cron' }, 4))
      list.push(choice<Act>({ op: 'promoteHold' }, 2))
      if (w.state.highest) {
        list.push(choice<Act>({ op: 'promoteHold', compareFault: 'body' }, 2))
        list.push(choice<Act>({ op: 'promoteHold', compareFault: 'status' }, 2))
      }
    }
    return list
  },
  act(w, action) {
    if (action.op === 'github') {
      const tag = 'v0.1.' + (w.state.releaseCount + 1)
      w.state.releaseCount += 1
      w.state.pendingTag = tag
      w.state.lastTag = tag
      w.hosts.feed.send({ op: 'github', tag })
      return
    }
    if (action.op === 'promoteHold') w.state.promoteHeld = true
    w.hosts.feed.send(action)
  },
  reply(w, sent, reply) {
    const r = reply as Reply
    if (sent.action.op === 'promoteHold') {
      if (r.held) {
        if (!sent.action.compareFault) {
          w.state.published = r.tag ?? w.state.published
          w.state.publishStep = w.step
          if (w.state.pendingTag === r.tag) w.state.pendingTag = null
        }
        return
      }
      w.state.promoteHeld = false
    }
    if (sent.action.op === 'releasePromote') {
      w.state.promoteHeld = false
      if (r.status === 0) return
    }
    if (sent.action.op === 'latest' && sent.action.failPointer) {
      if (r.outageEntry) {
        const expectedStatus = sent.action.ifNoneMatch === r.outageEntry ? 304 : 200
        assert(r.status === expectedStatus, 'outage-uses-unexpired-verified-entry', 'got ' + r.status + ', expected ' + expectedStatus)
        assert(r.headers?.etag === r.outageEntry, 'outage-keeps-the-same-validator', String(r.headers?.etag))
      } else {
        assert(r.status === 503, 'failed-validation-answers-503', 'got ' + r.status + ' on ' + sent.action.failPointer)
        assert(r.headers?.['cache-control'] === 'no-store', 'failed-validation-no-store', String(r.headers?.['cache-control']))
      }
      return
    }
    const isLatestCheck = (sent.action.op === 'latest' && !sent.action.failPointer) || sent.action.op === 'promoteHold' || sent.action.op === 'releasePromote'
    if (isLatestCheck && r.status === 200 && r.tag) {
      const tag = r.tag
      if (!w.state.highest || newer(tag, w.state.highest)) w.state.highest = tag
      if (w.state.pendingTag === tag) w.state.pendingTag = null
      const bytes = Buffer.from(r.base64 ?? '', 'base64')
      const etag = `"${app}-e${LAUNCHER_EPOCH}-${tag}-${sha256(bytes).slice(0, 32)}"`
      assert(r.headers?.etag === etag, 'etag-names-the-exact-answer', String(r.headers?.etag))
      const latest = JSON.parse(bytes.toString())
      w.state.publicationsByEtag[etag] = publicationOf(tag, latest.checks)
      if (sent.action.op === 'latest' && !sent.action.edge) w.state.edgeEtag = etag
      assert(latest.version === tag.slice(1), 'version-is-the-tag-without-v', latest.version + ' for ' + tag)
      assert(latest.source === 'mirror', 'the-source-is-the-mirror', String(latest.source))
      assert(latest.app === app, 'the-app-is-the-one-asked-for', String(latest.app))
      assert(latest.epoch === LAUNCHER_EPOCH, 'only-current-epoch', String(latest.epoch))
      for (const part of Object.keys(latest.checks ?? {})) {
        w.state.checks[tag] = w.state.checks[tag] ?? {}
        w.state.checks[tag][part] = latest.checks[part]
      }
      if (w.state.published && w.step > w.state.publishStep) {
        assert(tag === w.state.published || newer(tag, w.state.published), 'a-finished-promote-is-served', 'published ' + w.state.published + ', answered ' + tag)
      }
    }
    if (sent.action.op === 'latest' && !sent.action.failPointer && r.status === 304) {
      const etag = sent.action.ifNoneMatch
      assert(etag && etag === r.headers?.etag, '304-validates-requested-etag', String(etag) + ' vs ' + String(r.headers?.etag))
      if (r.stablePublication !== undefined) {
        const held = etag && w.state.publicationsByEtag[etag]
        assert(held === r.stablePublication, 'only-current-etag-304s', 'held ' + held + ', published ' + r.stablePublication)
      }
    }
    if (sent.action.op === 'cron' && r.tag) {
      if (!w.state.published || newer(r.tag, w.state.published)) w.state.publishStep = w.step
      w.state.published = r.tag
      if (r.tag === w.state.pendingTag) w.state.pendingTag = null
    }
    if (sent.action.op === 'download' && (r.status === 200 || r.status === 206)) {
      const a = sent.action
      const bytes = Buffer.from(r.base64 ?? '', 'base64')
      const part = a.file.includes('.sha256') ? 'sha256' : a.file === 'whats-new.json' ? 'whatsNew' : 'setup'
      const expected = w.state.checks[a.tag]?.[part]
      if (expected) {
        if (r.status === 206) {
          const m = /^bytes=(\d+)-(\d+)$/.exec(a.range ?? '')
          assert(bytes.length === Number(m?.[2]) - Number(m?.[1]) + 1, 'range-length', 'a range answer is the range asked for')
        } else {
          assert(bytes.length === expected.size, 'download-size', a.file + ': ' + bytes.length + ' bytes, feed says ' + expected.size)
          assert(sha256(bytes) === expected.sha256, 'download-sha256', a.file + ' does not hash to the SHA-256 the feed gave')
        }
      }
    }
    if (sent.action.op === 'latest' && !sent.action.failPointer && r.status === 503 && w.state.published) {
      assert(false, 'feed-answers-after-a-release', '503 while ' + w.state.published + ' is released')
    }
  },
  check(w) {
    const snap = w.snapshots.feed
    assert(snap.released !== null || w.state.releaseCount === 0, 'the-stand-in-knows-its-release')
    if (w.state.published) {
      assert(snap.published && !newer(w.state.published, snap.published), 'feed-never-moves-backwards', w.state.published + ' then ' + snap.published)
    }
    assert(snap.keys.every((key) => !key.startsWith('..')), 'no-key-escapes-the-mirror')
  },
})

const launcher = modelFor('launcher')
export default launcher
export const cinema = modelFor('cinema')

const afterCron = (feedModel: typeof launcher) => test<Act, State, { feed: ReturnType<typeof hostFor> }>({
  ...feedModel,
  id: `${feedModel.id}-revalidate-after-cron`,
  maxSteps: 7,
  choices(w) {
    const ifNoneMatch = w.state.edgeEtag ?? undefined
    const sequence: Act[] = [
      { op: 'github', tag: 'v0.1.1' },
      { op: 'cron' },
      { op: 'latest' },
      { op: 'github', tag: 'v0.1.2' },
      { op: 'cron' },
      { op: 'latest', failPointer: 'throw', ifNoneMatch },
      { op: 'latest', ifNoneMatch },
    ]
    const action = sequence[w.step - 1]
    return action ? [choice(action)] : []
  },
  act(w, action) {
    w.hosts.feed.send(action)
  },
  reply(w, sent, reply) {
    feedModel.reply?.(w, sent, reply)
    const r = reply as Reply
    if (sent.action.op !== 'latest') return
    if (sent.action.failPointer) {
      assert(r.status === 304, 'unexpired-outage-304', String(r.status))
    } else if (sent.action.ifNoneMatch) {
      assert(r.status === 200 && r.tag === 'v0.1.2', 'new-publication-does-not-304', String(r.status) + ' ' + r.tag)
    } else {
      assert(r.status === 200 && r.tag === 'v0.1.1', 'old-edge-gets-a-validator', String(r.status) + ' ' + r.tag)
    }
  },
})

export const revalidateAfterCron = afterCron(launcher)
export const cinemaAfterCron = afterCron(cinema)
