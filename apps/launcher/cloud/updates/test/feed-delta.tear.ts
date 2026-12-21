import { assert, choice, test, type Choice } from '@anomaly/tear/mbt'
import { LAUNCHER_EPOCH } from '../src/github.js'
import { feedFor, stable } from './fixtures/feed-sim.js'
import type { Act, App, Reply } from './fixtures/feed-sim.js'

interface State {
  held: { etag: string; body: any } | null
  oldValidator: string | null
  oldValidatorReceivedBackfill200: boolean
  publishedDone: boolean
  deltaDone: boolean
  advancedDone: boolean
  revalidatedAfterAdvance: boolean
  waitedDone: boolean
  finalPollsDone: number
}

const TAG = 'v0.1.0'
const MAX_STEPS = 10

const deltaModel = (app: App) => test<Act, State, { feed: ReturnType<typeof feedFor> }>({
  id: `${app}-feed-delta-backfill`,
  maxSteps: MAX_STEPS,
  concurrency: 2,
  hosts: { feed: feedFor(app, { empty: app === 'cinema' }) },
  state: () => ({
    held: null,
    oldValidator: null,
    oldValidatorReceivedBackfill200: false,
    publishedDone: false,
    deltaDone: false,
    advancedDone: false,
    revalidatedAfterAdvance: false,
    waitedDone: false,
    finalPollsDone: 0,
  }),
  choices(w): Choice<Act>[] {
    if (!w.state.publishedDone) return [choice<Act>({ op: 'publish', tag: TAG, publishedAt: '2026-12-01T00:00:00Z' }, 1)]
    if (!w.state.held) return [choice<Act>({ op: 'poll' }, 1)]
    if (!w.state.deltaDone) {
      if (w.step >= 3) return [choice<Act>({ op: 'attachDelta', tag: TAG }, 1)]
      return [
        choice<Act>({ op: 'attachDelta', tag: TAG }, 3),
        choice<Act>({ op: 'poll' }, 1),
      ]
    }
    if (!w.state.advancedDone) return [choice<Act>({ op: 'advance', seconds: 301 }, 1)]
    const targetEtag = w.state.oldValidatorReceivedBackfill200
      ? w.state.held.etag
      : (w.state.oldValidator ?? w.state.held.etag)
    if (!w.state.revalidatedAfterAdvance) return [choice<Act>({ op: 'revalidate', etag: targetEtag }, 1)]
    if (!w.state.waitedDone) return [choice<Act>({ op: 'advance', seconds: 61 }, 1)]
    return [choice<Act>({ op: 'revalidate', etag: targetEtag }, 1)]
  },
  act(w, action) {
    w.hosts.feed.send(action)
  },
  reply(w, sent, reply) {
    const r = reply as Reply
    const action = sent.action
    if (action.op === 'publish') w.state.publishedDone = true
    if (action.op === 'attachDelta') w.state.deltaDone = true
    if (action.op === 'advance' && action.seconds === 301 && w.state.deltaDone) w.state.advancedDone = true
    if (action.op === 'advance' && action.seconds === 61 && w.state.revalidatedAfterAdvance) w.state.waitedDone = true

    if ((action.op === 'poll' || action.op === 'revalidate') && r.status === 200 && r.body) {
      assert(r.body.tag === TAG, 'the-offered-release-is-the-published-one', r.body.tag)
      assert(Number.isInteger(r.body.epoch) && r.body.epoch >= LAUNCHER_EPOCH, 'the-epoch-is-current-line', String(r.body.epoch))
      if (!r.body.files?.filesJson && w.state.oldValidator === null && typeof r.etag === 'string') {
        w.state.oldValidator = r.etag
      }
      if (
        action.op === 'revalidate' &&
        w.state.oldValidator !== null &&
        action.etag === w.state.oldValidator &&
        typeof r.body.files?.filesJson === 'string' &&
        typeof r.body.files?.filesPack === 'string'
      ) {
        assert(r.etag !== w.state.oldValidator, 'backfill-200-moves-the-etag', String(r.etag))
        assert(
          Boolean(r.body.checks?.filesJson?.sha256 && r.body.checks?.filesPack?.sha256),
          'backfill-200-carries-both-delta-checks',
        )
        w.state.oldValidatorReceivedBackfill200 = true
      }
      w.state.held = { etag: r.etag as string, body: r.body }
    }
    if (action.op === 'revalidate' && r.status === 304) {
      const held = w.state.held
      assert(held !== null, 'a-304-is-only-for-an-etag-the-client-sent')
      if (held && r.before && r.after && stable(r.before, r.after) && r.after.tag === held.body.tag) {
        for (const [part, file] of Object.entries(r.after.files)) {
          assert(
            typeof held.body.files?.[part] === 'string',
            'a-304-names-every-file-the-manifest-has',
            part + ' is in ' + r.after.tag + ' manifest and the client was told its copy is current',
          )
          assert(
            held.body.checks?.[part]?.sha256 === (file as any).sha256 && held.body.checks?.[part]?.size === (file as any).size,
            'a-304-carries-the-manifests-checks',
            part,
          )
        }
      }
    }
    if (action.op === 'revalidate' && w.state.advancedDone) {
      w.state.revalidatedAfterAdvance = true
    }
    if (action.op === 'revalidate' && w.state.waitedDone) {
      w.state.finalPollsDone += 1
    }
    if ((action.op === 'poll' || action.op === 'revalidate') && r.before?.tag === TAG && r.before?.files?.filesJson && r.before?.files?.filesPack) {
      assert(
        typeof w.state.held?.body?.files?.filesJson === 'string' && typeof w.state.held?.body?.files?.filesPack === 'string',
        'a-client-that-kept-polling-holds-the-file-level-update',
        'the mirror already served filesJson and filesPack before this request started',
      )
    }
  },
  check(w) {
    const snap = w.snapshots.feed
    const latest = snap.latest as any
    if (w.state.publishedDone && snap.githubState && !snap.github.down) {
      assert(snap.githubState.ok === true, 'upstream-github-check-recorded-ok')
    }
    if (w.state.finalPollsDone >= 1 || w.step >= MAX_STEPS - 1) {
      if (app === 'cinema') {
        assert(latest?.tag === TAG && w.state.held?.body?.epoch === 2, 'cinema-keeps-its-epoch-two-offer')
        assert(!latest.files?.filesJson && !latest.files?.filesPack, 'launcher-delta-is-never-offered-to-cinema')
        assert(w.state.held.etag === w.state.oldValidator, 'unrelated-assets-preserve-the-cinema-etag')
        return
      }
      assert(
        Boolean(
          latest?.tag === TAG &&
          latest?.files?.filesJson &&
          latest?.files?.filesPack &&
          snap.keys.includes('launcher/v0.1.0/files.json') &&
          snap.keys.includes('launcher/v0.1.0/files.pack'),
        ),
        'mirror-gained-both-delta-files',
        JSON.stringify({ latest, keys: snap.keys }),
      )
      assert(
        w.state.oldValidatorReceivedBackfill200,
        'old-validator-received-200-with-both-delta-files',
        'oldValidator=' + String(w.state.oldValidator),
      )
      assert(
        typeof w.state.held?.body?.files?.filesJson === 'string' && typeof w.state.held?.body?.files?.filesPack === 'string',
        'a-client-that-kept-polling-holds-the-file-level-update',
      )
    }
  },
})

export default deltaModel('launcher')
export const cinema = deltaModel('cinema')
