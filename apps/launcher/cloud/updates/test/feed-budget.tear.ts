import { assert, choice, test, type Choice } from '@anomaly/tear/mbt'
import { CHECK_SECONDS } from '../src/github.js'
import { FRESH_SECONDS, feedFor } from './fixtures/feed-sim.js'
import type { Act, App, Reply } from './fixtures/feed-sim.js'

interface State {
  scansSent: number
  scansDone: number
  scanGitHubCalls: number
  publishedDone: boolean
  advancedDone: boolean
  postScanPolls: number
  firstPostScanOffered: boolean
  latePolls: number
  latePollStep: number | null
  availableAt: number | null
}

const MAX_STEPS = 9
const POST_SCAN_DEADLINE_SECONDS = CHECK_SECONDS + FRESH_SECONDS + 40

const fiveTags = (scan: number) => Array.from({ length: 5 }, (_, i) => `v9.${scan}.${i}`)

const budgetModel = (app: App) => test<Act, State, { feed: ReturnType<typeof feedFor> }>({
  id: `${app}-feed-budget`,
  maxSteps: MAX_STEPS,
  concurrency: 2,
  hosts: { feed: feedFor(app, { budget: 12, empty: app === 'cinema' }) },
  state: () => ({
    scansSent: 0,
    scansDone: 0,
    scanGitHubCalls: 0,
    publishedDone: false,
    advancedDone: false,
    postScanPolls: 0,
    firstPostScanOffered: false,
    latePolls: 0,
    latePollStep: null,
    availableAt: null,
  }),
  choices(w): Choice<Act>[] {
    if (w.state.scansDone < 3) return [choice<Act>({ op: 'scan', tags: fiveTags(w.state.scansSent) }, 1)]
    if (!w.state.publishedDone) return [choice<Act>({ op: 'publish', tag: 'v0.1.0', publishedAt: '2026-12-01T00:00:00Z' }, 1)]
    if (!w.state.advancedDone) return [choice<Act>({ op: 'advance', seconds: POST_SCAN_DEADLINE_SECONDS }, 1)]
    return [choice<Act>({ op: 'poll' }, 1)]
  },
  act(w, action) {
    if (action.op === 'scan') w.state.scansSent += 1
    w.hosts.feed.send(action)
  },
  reply(w, sent, reply) {
    const r = reply as Reply
    const action = sent.action
    if (action.op === 'scan') {
      w.state.scansDone += 1
      w.state.scanGitHubCalls += r.apiAsksDelta
      assert(r.statuses.every((status) => status === 404), 'an-unknown-tag-answers-404', JSON.stringify(r.statuses))
      assert(r.apiAsksDelta === 0 && r.apiAsks === 0, 'scans-made-zero-github-calls', 'apiAsks=' + r.apiAsks)
    }
    if (action.op === 'publish') {
      w.state.publishedDone = true
      if (w.state.availableAt === null) w.state.availableAt = r.now
    }
    if (action.op === 'advance' && w.state.publishedDone) {
      w.state.advancedDone = true
    }
    if (action.op === 'poll' && r.status === 503) {
      assert(r.cacheControl === 'no-store', 'a-503-is-never-kept', String(r.cacheControl))
      assert(r.budgetLeft > 0, 'a-published-release-reaches-the-feed', 'GitHub budget was exhausted')
    }
    const deadline = w.state.availableAt === null ? null : w.state.availableAt + POST_SCAN_DEADLINE_SECONDS * 1000
    if ((action.op === 'poll' || action.op === 'revalidate') && deadline !== null && r.startedAt >= deadline) {
      if (w.state.latePollStep !== w.step) {
        w.state.latePolls += 1
        w.state.latePollStep = w.step
      }
      w.state.postScanPolls += 1
      if (w.state.postScanPolls === 1) {
        assert(
          r.status === 200 && r.body?.tag === 'v0.1.0',
          'first-post-scan-poll-offered-the-release',
          'status=' + r.status + ' tag=' + String(r.body?.tag) + ' budgetLeft=' + r.budgetLeft,
        )
        w.state.firstPostScanOffered = true
      }
      assert(
        r.status === 200 && r.body?.tag === 'v0.1.0',
        'a-published-release-reaches-the-feed',
        'status=' + r.status + ' budgetLeft=' + r.budgetLeft,
      )
    }
    if ((action.op === 'poll' || action.op === 'revalidate') && r.status === 200 && r.body) {
      assert(r.body.tag === 'v0.1.0', 'the-published-release-is-the-one-offered', r.body.tag)
      assert(r.body.epoch === 2, 'only-current-epoch', String(r.body.epoch))
    }
  },
  check(w) {
    const snap = w.snapshots.feed
    if (w.state.publishedDone && w.state.latePolls >= 1 && !snap.github.down) {
      const latest = snap.latest as any
      assert(
        Boolean(latest && latest.tag === 'v0.1.0'),
        'a-published-release-reaches-the-feed',
        'mirror holds ' + String(latest?.tag),
      )
    }
    if (w.step >= MAX_STEPS - 1) {
      assert(w.state.scansDone >= 3 && w.state.scanGitHubCalls === 0, 'scans-made-zero-github-calls', String(w.state.scanGitHubCalls))
      assert(w.state.firstPostScanOffered, 'first-post-scan-poll-offered-the-release')
      assert(snap.latest?.tag === 'v0.1.0', 'a-published-release-reaches-the-feed', String(snap.latest?.tag))
    }
  },
})

export default budgetModel('launcher')
export const cinema = budgetModel('cinema')
