import { assert, choice, host, test } from '@anomaly/tear/mbt'
import { promote } from '../src/github.js'
import worker from '../src/worker.js'
import { type App, feeds, openApp, ORIGIN, sha256 } from './fixtures/feed-sim.js'

type Action =
  | { race: 'overlapping clients' | 'historical miss' }
  | { race: 'prune during background fill'; markerFailures: 1 | 3 }
const tag = 'v0.1.0'

async function raceRecovery(target: App, action: Action) {
  const name = feeds[target].name
  const installer = name + '-Setup.exe'
  const prefix = `${target}/${tag}/`
  const setup = prefix + installer
  const path = `/v1/${target}/download/${tag}/`
  const upstreamSetup = `/releases/download/${tag}/${name}-0.1.0-Setup.exe`
  const { race } = action
  const app = openApp({ app: target })
  const { mirror } = app
  const started = Promise.withResolvers<void>()
  const resume = Promise.withResolvers<void>()
  const pending: Promise<unknown>[] = []
  const env = { MIRROR: mirror }
  const ctx = { waitUntil: (promise) => pending.push(promise) }
  const get = (name = installer) => worker.fetch(new Request(ORIGIN + path + name), env, ctx)
  const document = async (response: Response) => ({
    status: response.status,
    cache: response.headers.get('cache-control'),
    retry: response.headers.get('retry-after'),
    etag: response.headers.get('etag'),
    digest: sha256(new Uint8Array(await response.arrayBuffer())),
  })
  let first: Promise<Response> | undefined
  try {
    await app.act({ op: 'publish', tag, publishedAt: '2026-12-01T00:00:00Z' })
    const { manifest } = await promote(env, ctx, { app: target })
    assert(manifest?.epoch === 2, 'recovery-uses-current-epoch', String(manifest?.epoch))
    const digest = manifest.files.setup.sha256
    const fetch = globalThis.fetch
    const put = mirror.put
    let paused = false
    let checksumOutage = false
    let checksumCallsDuringOutage = 0
    globalThis.fetch = async (input, init) => {
      if (checksumOutage && String(input).endsWith(upstreamSetup + '.sha256')) {
        checksumCallsDuringOutage++
        return new Response(null, { status: 503 })
      }
      if (race === 'overlapping clients' && !paused && String(input).endsWith(upstreamSetup)) {
        paused = true
        started.resolve()
        await resume.promise
      }
      return fetch(input, init)
    }

    if (race === 'overlapping clients') {
      first = get()
      const pendingFill = await Promise.race([started.promise.then(() => true), first.then(() => false)])
      assert(pendingFill && mirror.objects.has(`_fill/${setup}`), 'first-client-holds-the-fill-lock')
      checksumOutage = true
      const second = await document(await get())
      checksumOutage = false
      const streamed = await document(await first)
      resume.resolve()
      while (pending.length) await Promise.all(pending.splice(0))
      const third = await document(await get())
      return { race, second, streamed, third, digest, checksumCallsDuringOutage }
    }

    if (race === 'historical miss') {
      await app.act({ op: 'manual', tag: 'v0.1.1' })
      mirror.set(`_published/${target}/${tag}.json`, JSON.stringify(manifest), { epoch: '2' })
      let upstream = 0
      let writes = 0
      globalThis.fetch = (input, init) => {
        upstream++
        return fetch(input, init)
      }
      mirror.put = (key, bytes, options) => {
        writes++
        return put(key, bytes, options)
      }
      const misses = []
      for (const name of [installer, installer + '.sha256', 'whats-new.json']) {
        await mirror.delete(prefix + name)
        misses.push(await document(await get(name)))
      }
      while (pending.length) await Promise.all(pending.splice(0))
      return { race, misses, upstream, writes }
    }

    const marker = `_pruned/${target}/${tag}.json`
    const { head, delete: remove } = mirror
    let setupWritten = false
    let markerReads = 0
    let deletes = 0
    mirror.put = async (key, bytes, options) => {
      if (key !== setup) return put(key, bytes, options)
      started.resolve()
      await resume.promise
      const written = await put(key, bytes, options)
      setupWritten = Boolean(written)
      return written
    }
    mirror.head = async (key) => {
      if (setupWritten && key === marker && ++markerReads <= action.markerFailures) throw new Error('marker HEAD failed')
      return head(key)
    }
    mirror.delete = async (key) => {
      if (setupWritten && key === setup && ++deletes === 1) throw new Error('cleanup DELETE failed')
      await remove(key)
    }
    first = get()
    const streamed = await document(await first)
    await started.promise
    assert(mirror.objects.has(`_fill/${setup}`), 'background-fill-started-under-the-lock')
    await app.act({ op: 'manual', tag: 'v0.1.1' })
    mirror.set(marker, '{}')
    const revokedKeys = () => [...mirror.objects.keys()].filter((key) =>
      key.startsWith(prefix) || key.startsWith(`_fill/${prefix}`) ||
      key === `_absent/${target}/${tag}.json`)
    for (const key of revokedKeys()) await mirror.delete(key)
    resume.resolve()
    while (pending.length) await Promise.all(pending.splice(0))
    const postWriteReads = markerReads
    const afterPrune = await document(await get())
    return { race, streamed, digest, afterPrune, recreated: revokedKeys(), postWriteReads, deletes, markerFailures: action.markerFailures }
  } finally {
    resume.resolve()
    await first?.catch(() => {})
    while (pending.length) await Promise.allSettled(pending.splice(0))
    app.close()
  }
}

const recoveryFor = (target: App) => host({
  open: () => (action: Action) => raceRecovery(target, action),
  act: (run, action: Action) => run(action),
  async round(run, actions) {
    const replies = []
    for (const action of actions) replies.push(await run(action))
    return replies
  },
  observe: () => ({}),
})

const recoveryModel = (app: App) => test({
  id: `${app}-feed-recovery-races`,
  maxSteps: 1,
  concurrency: 2,
  hosts: { recovery: recoveryFor(app) },
  choices: () => [
    choice<Action>({ race: 'overlapping clients' }),
    choice<Action>({ race: 'prune during background fill', markerFailures: 1 }),
    choice<Action>({ race: 'prune during background fill', markerFailures: 3 }),
    choice<Action>({ race: 'historical miss' }),
  ],
  act(w, action: Action) {
    w.hosts.recovery.send(action)
  },
  reply(_w, _sent, result) {
    if (result.race === 'overlapping clients') {
      const { second, streamed, third, digest } = result
      assert(second.status === 503 && second.retry === '5' && second.cache === 'no-store', 'busy-fill-is-explicitly-retryable', JSON.stringify(second))
      assert(result.checksumCallsDuringOutage === 0, 'busy-client-skips-upstream-checksum')
      assert(streamed.status === 200 && streamed.digest === digest, 'first-client-gets-verified-installer')
      assert(third.status === 200 && third.etag && third.digest === digest, 'retry-gets-verified-installer-from-R2')
    } else if (result.race === 'historical miss') {
      assert(result.misses.every((r) => r.status === 404 && r.cache === 'no-store'), 'missing-history-is-not-cacheable', JSON.stringify(result.misses))
      assert(result.upstream === 0, 'no-upstream-for-historical-misses', String(result.upstream))
      assert(result.writes === 0, 'no-R2-writes-for-historical-misses', String(result.writes))
    } else {
      assert(result.streamed.status === 200 && result.streamed.digest === result.digest, 'download-started-before-prune')
      assert(result.afterPrune.status === 404, 'pruned-download-is-denied')
      assert(result.recreated.length === 0, 'background-fill-does-not-recreate-tag-keys', JSON.stringify(result.recreated))
      const expectedReads = result.markerFailures === 1 ? 2 : 3
      assert(result.postWriteReads === expectedReads && result.deletes === 2, 'background-fill-retries-marker-and-cleanup')
    }
  },
})

export default recoveryModel('launcher')
export const cinema = recoveryModel('cinema')
