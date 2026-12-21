import { assert, choice, test, type Choice } from '@anomaly/tear/mbt'
import { CHECK_SECONDS, LAUNCHER_EPOCH } from '../src/github.js'
import { FRESH_SECONDS, feeds, MANUAL_TAG, SHA256, TAGS, accepted, attains, feedFor, sha256, stable } from './fixtures/feed-sim.js'
import type { Act, App, Reply } from './fixtures/feed-sim.js'

interface State {
  held: { etag: string; body: any } | null
  highest: string | null
  allowed: string[]
  published: string[]
  deltas: string[]
  availableAt: number | null
  latePolls: number
  latePollStep: number | null
  outageAt: number | null
  outageStep: number | null
  mirrorTag: string | null
  mirrorAt: number
  manualDone: boolean
  tailPolledAfterRecovery: boolean
  tailWaitedAfterPoll: boolean
  verifiedInstallers: number
  verifiedInstallerRanges: number
}

const MAX_STEPS = 18

const epochModel = (app: App) => test<Act, State, { feed: ReturnType<typeof feedFor> }>({
  id: `${app}-feed-epoch`,
  maxSteps: MAX_STEPS,
  concurrency: 2,
  hosts: { feed: feedFor(app) },
  state: () => ({
    held: null,
    highest: null,
    allowed: [],
    published: [],
    deltas: [],
    availableAt: null,
    latePolls: 0,
    latePollStep: null,
    outageAt: null,
    outageStep: null,
    mirrorTag: null,
    mirrorAt: 0,
    manualDone: false,
    tailPolledAfterRecovery: false,
    tailWaitedAfterPoll: false,
    verifiedInstallers: 0,
    verifiedInstallerRanges: 0,
  }),
  choices(w): Choice<Act>[] {
    const snap = w.snapshots.feed
    if (w.step >= 10) {
      if (snap.github.down) return [choice<Act>({ op: 'outage', down: false }, 1)]
      if (w.state.allowed.length === 0) {
        return [choice<Act>({ op: 'publish', tag: 'v0.1.0', publishedAt: '2026-12-01T00:00:00Z' }, 1)]
      }
      const floor = Math.max(w.state.availableAt ?? snap.now, w.state.outageAt ?? 0)
      const recoveryDeadline = floor + (CHECK_SECONDS + FRESH_SECONDS + 40) * 1000
      if (snap.now < recoveryDeadline) return [choice<Act>({ op: 'advance', seconds: 401 }, 1)]
      if (app === 'cinema' && snap.latest?.tag === feeds.cinema.legacy) return [choice<Act>({ op: 'cron' })]
      if (!w.state.held) {
        if (!w.state.tailPolledAfterRecovery) return [choice<Act>({ op: 'poll' }, 1)]
        if (!w.state.tailWaitedAfterPoll) return [choice<Act>({ op: 'advance', seconds: 61 }, 1)]
        return [choice<Act>({ op: 'poll' }, 1)]
      }
      const setupUrl = w.state.held.body?.files?.setup
      if (typeof setupUrl === 'string' && w.state.verifiedInstallers === 0) {
        return [choice<Act>({ op: 'download', path: new URL(setupUrl).pathname, part: 'setup' }, 1)]
      }
      if (typeof setupUrl === 'string' && w.state.verifiedInstallerRanges === 0) {
        return [choice<Act>({ op: 'download', path: new URL(setupUrl).pathname, part: 'setup', range: 'bytes=0-9' }, 1)]
      }
    }

    const list: Choice<Act>[] = [
      choice<Act>({ op: 'poll' }, 4),
      choice<Act>({ op: 'cron' }, 2),
      choice<Act>({ op: 'advance', seconds: 1 }, 1),
      choice<Act>({ op: 'advance', seconds: 61 }, 2),
      choice<Act>({ op: 'advance', seconds: 301 }, 2),
      choice<Act>({ op: 'advance', seconds: 901 }, 1),
      choice<Act>({ op: 'head' }, 1),
    ]
    for (const tag of TAGS) {
      if (!w.state.published.includes(tag)) {
        list.push(choice<Act>({ op: 'publish', tag, publishedAt: tag === 'v1.0.0' ? '2026-12-02T00:00:00Z' : '2026-12-01T00:00:00Z' }, 2))
      }
    }
    for (const tag of TAGS) {
      if (w.state.published.includes(tag) && !w.state.deltas.includes(tag)) list.push(choice<Act>({ op: 'attachDelta', tag }, 1))
    }
    if (!w.state.manualDone && attains(MANUAL_TAG, w.state.highest)) list.push(choice<Act>({ op: 'manual', tag: MANUAL_TAG }, 1))
    if (w.step < 10) {
      list.push(choice<Act>({ op: 'outage', down: true }, 1))
    }
    list.push(choice<Act>({ op: 'outage', down: false }, 2))
    if (w.state.held) {
      list.push(choice<Act>({ op: 'revalidate', etag: w.state.held.etag }, 3))
      for (const part of ['setup', 'sha256', 'whatsNew', 'filesJson', 'filesPack']) {
        const url = w.state.held.body.files?.[part]
        if (typeof url === 'string') list.push(choice<Act>({ op: 'download', path: new URL(url).pathname, part }, 2))
      }
      const setup = w.state.held.body.files?.setup
      if (typeof setup === 'string') list.push(choice<Act>({ op: 'download', path: new URL(setup).pathname, part: 'setup', range: 'bytes=0-9' }, 1))
    }
    list.push(choice<Act>({ op: 'download', path: `/v1/${app}/download/${feeds[app].legacy}/${feeds[app].name}-Setup.exe`, part: 'retired' }, 1))
    return list
  },
  act(w, action) {
    if (action.op === 'publish') {
      w.state.published.push(action.tag)
      if (accepted(action.publishedAt)) {
        if (!w.state.allowed.includes(action.tag)) w.state.allowed.push(action.tag)
        if (w.state.availableAt === null) w.state.availableAt = w.apps.feed.clock.now
      }
    }
    if (action.op === 'attachDelta') w.state.deltas.push(action.tag)
    if (action.op === 'manual') {
      w.state.manualDone = true
      if (!w.state.allowed.includes(action.tag)) w.state.allowed.push(action.tag)
      if (w.state.availableAt === null) w.state.availableAt = w.apps.feed.clock.now
    }
    if (action.op === 'outage' && action.down) {
      w.state.outageStep = w.step
    }
    w.hosts.feed.send(action)
  },
  reply(w, sent, reply) {
    const r = reply as Reply
    const action = sent.action
    if (r.downBefore || r.down || (action.op === 'outage' && action.down)) {
      w.state.outageAt = Math.max(w.state.outageAt ?? 0, r.now)
    }
    const priorMirrorAt = w.state.mirrorAt
    const priorMirrorTag = w.state.mirrorTag
    if (r.after && r.after.tag !== w.state.mirrorTag) {
      w.state.mirrorTag = w.state.allowed.includes(r.after.tag) ? r.after.tag : null
      w.state.mirrorAt = r.startedAt
    }
    const feedAnswer = (body: any) => {
      assert(body.app === app, 'the-app-is-requested-app', String(body.app))
      assert(typeof body.tag === 'string' && /^v\d{1,4}\.\d{1,4}\.\d{1,4}$/.test(body.tag), 'the-tag-is-a-release-tag', String(body.tag))
      assert(body.version === body.tag.slice(1), 'the-version-is-the-tag-without-v', body.version + ' for ' + body.tag)
      assert(body.source === 'mirror', 'the-source-is-the-mirror', String(body.source))
      assert(Number.isInteger(body.epoch) && body.epoch >= LAUNCHER_EPOCH, 'the-epoch-is-current-line', String(body.epoch))
      assert(w.state.allowed.includes(body.tag), 'only-a-current-line-release-is-offered', body.tag + ' is not one of [' + w.state.allowed.join(',') + ']')
      assert(attains(body.tag, w.state.highest), 'the-feed-never-moves-backwards', (w.state.highest ?? 'none') + ' then ' + body.tag)
      for (const part of ['setup', 'sha256', 'whatsNew']) {
        assert(typeof body.files?.[part] === 'string' && body.files[part].includes('/download/' + body.tag + '/'), 'the-files-are-under-the-answer-tag', part + '=' + String(body.files?.[part]))
        assert(typeof body.checks?.[part]?.sha256 === 'string' && SHA256.test(body.checks[part].sha256), 'the-checks-name-a-sha256', part)
      }
      if (priorMirrorTag && r.startedAt - priorMirrorAt > FRESH_SECONDS * 1000) {
        assert(attains(body.tag, priorMirrorTag), 'the-feed-is-not-behind-its-mirror', 'mirror ' + priorMirrorTag + ', answer ' + body.tag)
      }
      w.state.highest = body.tag
    }
    if ((action.op === 'poll' || action.op === 'revalidate') && r.status === 200 && r.body) {
      feedAnswer(r.body)
      assert(r.etag !== null, 'a-200-answer-has-an-etag')
      assert(r.etag?.startsWith(`"${app}-e2-`), 'etag-identifies-current-app-and-epoch', String(r.etag))
      w.state.held = { etag: r.etag as string, body: r.body }
    }
    if ((action.op === 'poll' || action.op === 'revalidate') && r.status === 304) {
      const held = w.state.held
      assert(held !== null, 'a-304-is-only-for-an-etag-the-client-sent', 'the client held nothing')
      assert(action.op === 'revalidate', 'a-304-is-only-answered-to-a-conditional-request')
      if (held && r.after && stable(r.before, r.after) && r.after.tag === held.body.tag) {
        for (const [part, file] of Object.entries(r.after.files)) {
          assert(typeof held.body.files?.[part] === 'string', 'a-304-names-every-file-the-manifest-has', part + ' is in ' + r.after.tag + ' manifest')
          assert(held.body.checks?.[part]?.sha256 === (file as any).sha256 && held.body.checks?.[part]?.size === (file as any).size, 'a-304-carries-the-manifests-checks', part)
        }
      }
    }
    const floor = w.state.availableAt === null ? null : Math.max(w.state.availableAt, w.state.outageAt ?? 0)
    const recoveryDeadline = floor === null ? null : floor + (CHECK_SECONDS + FRESH_SECONDS + 40) * 1000
    const waitingForCron = app === 'cinema' && r.before?.tag === feeds.cinema.legacy
    if (waitingForCron && stable(r.before, r.after) && (action.op === 'poll' || action.op === 'head')) {
      assert(r.status === 503 && r.cacheControl === 'no-store', 'retired-pointer-is-never-offered')
    }
    if (!waitingForCron && (action.op === 'poll' || action.op === 'revalidate') && recoveryDeadline !== null && r.startedAt >= recoveryDeadline && !r.downBefore && !r.down && w.state.outageStep !== w.step) {
      if (w.state.latePollStep !== w.step) {
        w.state.latePolls += 1
        w.state.latePollStep = w.step
      }
      if (w.step >= 10) w.state.tailPolledAfterRecovery = true
    }
    if (action.op === 'advance' && w.step >= 10 && w.state.tailPolledAfterRecovery) {
      w.state.tailWaitedAfterPoll = true
    }
    if ((action.op === 'poll' || action.op === 'revalidate') && r.status === 503) {
      assert(r.cacheControl === 'no-store', 'a-503-is-never-kept', String(r.cacheControl))
    }
    if (action.op === 'head' && r.status === 200) {
      assert(r.etag !== null, 'a-head-has-the-get-etag')
      assert(String(r.cacheControl).includes('max-age=' + FRESH_SECONDS), 'a-head-has-the-get-cache-control', String(r.cacheControl))
    }
    if (action.op === 'download') {
      if (action.part === 'retired') {
        assert(r.status === 404, 'a-retired-tags-file-is-refused', r.status + ' for ' + action.path)
        assert(r.cacheControl === 'no-store', 'a-refused-file-is-never-kept', String(r.cacheControl))
      } else {
        const dependenciesHealthy = r.assetMirroredBefore || (!r.downBefore && !r.down && w.state.outageStep !== w.step)
        if (dependenciesHealthy) {
          if (action.range) {
            assert(r.status === 206, 'advertised-range-download-succeeds', action.part + ' answered ' + r.status + ' for ' + action.path)
          } else {
            assert(r.status === 200, 'advertised-asset-download-succeeds', action.part + ' answered ' + r.status + ' for ' + action.path)
          }
        }
        if (r.status === 200 && w.state.held) {
          const bytes = Buffer.from(r.base64, 'base64')
          const downloadTag = action.path.split('/')[4]
          const expected = w.state.held.body.tag === downloadTag ? w.state.held.body.checks?.[action.part] : null
          if (expected) {
            assert(bytes.length === expected.size, 'a-download-is-the-size-the-feed-names', action.part + ': ' + bytes.length + ' vs ' + expected.size)
            assert(sha256(bytes) === expected.sha256, 'a-download-hashes-to-the-feed-sha256', action.part)
          }
          if (action.part === 'setup') w.state.verifiedInstallers += 1
        } else if (r.status === 206 && w.state.held) {
          const bytes = Buffer.from(r.base64, 'base64')
          const m = /^bytes=(\d+)-(\d+)$/.exec(action.range ?? '')
          assert(bytes.length === Number(m?.[2]) - Number(m?.[1]) + 1, 'a-range-is-the-range-asked-for', action.part)
          if (r.expectedBase64) {
            const whole = Buffer.from(r.expectedBase64, 'base64')
            assert(bytes.equals(whole.subarray(Number(m?.[1]), Number(m?.[2]) + 1)), 'a-range-is-those-bytes', action.part)
          }
          if (action.part === 'setup') w.state.verifiedInstallerRanges += 1
        }
      }
    }
  },
  check(w) {
    const snap = w.snapshots.feed
    if (w.state.highest !== null) {
      assert(snap.latest !== null && w.state.allowed.includes(snap.latest.tag), 'the-mirror-holds-a-current-line-release', String(snap.latest?.tag))
      if (w.state.outageAt === null && !snap.github.down && snap.githubState !== null) {
        assert(snap.githubState.ok === true, 'upstream-github-check-recorded-ok', JSON.stringify(snap.githubState))
      }
    }
    if (w.state.latePolls >= 2 && !snap.github.down) {
      assert(snap.latest !== null && w.state.allowed.includes(snap.latest.tag), 'a-published-release-reaches-the-feed', 'mirror holds ' + String(snap.latest?.tag))
    }
    if (w.step >= MAX_STEPS - 1) {
      assert(
        w.state.held !== null && snap.latest !== null && w.state.allowed.includes(snap.latest.tag),
        'a-published-release-reaches-the-feed',
        'terminal held=' + String(w.state.held?.body?.tag) + ' latest=' + String(snap.latest?.tag),
      )
      assert(w.state.verifiedInstallers >= 1, 'advertised-asset-download-succeeds', 'no advertised full download completed')
      assert(w.state.verifiedInstallerRanges >= 1, 'advertised-range-download-succeeds', 'no advertised range download completed')
    }
    assert(snap.keys.every((key) => !key.startsWith('..')), 'no-key-escapes-the-mirror')
  },
})

export default epochModel('launcher')
export const cinema = epochModel('cinema')
