import { assert, choice, host, test } from '@anomaly/tear/mbt'
import { promote } from '../src/github.js'
import { type App, feeds, openApp, sha256 } from './fixtures/feed-sim.js'

type Action = { fail: 'whats-new.json' | 'files.json' }
const TAG = 'v0.1.0'

async function racePromotions(target: App, action: Action) {
  const prefix = `${target}/${TAG}/`
  const app = openApp({ app: target })
  try {
    await app.act({ op: 'publish', tag: TAG, publishedAt: '2026-12-01T00:00:00Z' })
    await app.act({ op: 'attachDelta', tag: TAG })
    const { mirror } = app
    const reachedWrite = Promise.withResolvers<void>()
    const resumeFailure = Promise.withResolvers<void>()
    const put = mirror.put
    let holding = false
    mirror.put = async (key, bytes, options) => {
      if (!holding && key === prefix + action.fail) {
        holding = true
        reachedWrite.resolve()
        await resumeFailure.promise
        throw new Error(`A could not write ${key}`)
      }
      return put(key, bytes, options)
    }
    const env = { MIRROR: mirror }
    const ctx = { waitUntil() {} }
    const a = promote(env, ctx, { app: target })
    let b
    let interrupted = false
    let stagedChecksum = false
    try {
      interrupted = await Promise.race([reachedWrite.promise.then(() => true), a.then(() => false)])
      if (interrupted) {
        stagedChecksum = mirror.objects.has(prefix + feeds[target].name + '-Setup.exe.sha256')
        b = await promote(env, ctx, { app: target })
      }
    } finally {
      resumeFailure.resolve()
      await a
      mirror.put = put
    }

    await app.act({ op: 'outage', down: true })
    globalThis.fetch = async () => { throw new Error('GitHub is offline') }
    const offer = await app.act({ op: 'poll' })
    const files = []
    for (const part of ['sha256', 'whatsNew', 'filesJson']) {
      const advertised = offer.body?.checks?.[part]
      const url = offer.body?.files?.[part]
      if (!advertised || !url) continue
      const path = new URL(url).pathname
      const result = await app.act({ op: 'download', part, path })
      files.push({ part, present: result.assetMirroredBefore, status: result.status, matches: sha256(Buffer.from(result.base64, 'base64')) === advertised.sha256 })
    }
    return { stagedChecksum, aPromoted: (await a).promoted, bPromoted: b?.promoted, offer: offer.body?.tag, epoch: offer.body?.epoch, files }
  } finally {
    app.close()
  }
}

const raceFor = (target: App) => host({
  open: () => (action: Action) => racePromotions(target, action),
  act: (run, action: Action) => run(action),
  async round(run, actions) {
    const replies = []
    for (const action of actions) replies.push(await run(action))
    return replies
  },
  observe: () => ({}),
})

const promotionModel = (app: App) => test({
  id: `${app}-feed-concurrent-promotion`,
  maxSteps: 1,
  concurrency: 2,
  hosts: { race: raceFor(app) },
  choices: () => [
    choice<Action>({ fail: 'whats-new.json' }),
    ...(app === 'launcher' ? [choice<Action>({ fail: 'files.json' })] : []),
  ],
  act(w, action: Action) {
    w.hosts.race.send(action)
  },
  reply(_w, sent, r) {
    assert(r.stagedChecksum, 'A-had-written-the-shared-checksum')
    assert(r.aPromoted === false && r.bPromoted === true, 'B-published-before-A-failed')
    assert(r.offer === TAG && r.epoch === 2 && r.files.length === (app === 'launcher' ? 3 : 2), 'B-advertises-all-its-small-files')
    for (const file of r.files) {
      assert(file.present && file.status === 200 && file.matches, 'published-small-file-survived', `${sent.action.fail}: ${JSON.stringify(file)}`)
    }
  },
})

export default promotionModel('launcher')
export const cinema = promotionModel('cinema')
