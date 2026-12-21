import { test } from 'node:test'
import assert from 'node:assert/strict'
import { REPO, openApp } from './fixtures/feed-sim.ts'
import { CHECK_SECONDS } from '../src/github.js'
import worker from '../src/worker.js'

test('an overlapping clock action cannot drop the cron poll’s pending promotion', async () => {
  const app = openApp()
  const upstreamStarted = Promise.withResolvers()
  const upstream = Promise.withResolvers()
  const scheduledTasks = []
  const scheduled = worker.scheduled
  worker.scheduled = (controller, env, ctx) => scheduled(controller, env, {
    waitUntil(task) {
      scheduledTasks.push(task)
      ctx.waitUntil(task)
    },
  })
  const fetch = globalThis.fetch
  globalThis.fetch = async (input, init) => {
    if (new URL(String(input)).pathname === `/repos/${REPO}/releases/latest`) {
      upstreamStarted.resolve()
      await upstream.promise
    }
    return fetch(input, init)
  }

  try {
    await app.act({ op: 'publish', tag: 'v0.1.0', publishedAt: '2026-12-01T00:00:00Z' })
    const advancing = app.act({ op: 'advance', seconds: 1 })
    const cron = app.act({ op: 'cron' })
    try {
      await advancing
      await upstreamStarted.promise
      const settled = await Promise.race([
        cron.then(() => true),
        new Promise((resolve) => setImmediate(resolve, false)),
      ])
      assert.equal(settled, false, 'cron is still waiting for its own GitHub request')
    } finally {
      upstream.resolve()
      await cron
      while (scheduledTasks.length) await Promise.allSettled(scheduledTasks.splice(0))
    }
    assert.equal((await cron).after?.tag, 'v0.1.0')
    const client = await app.act({ op: 'poll' })
    assert.equal(client.status, 200)
    assert.equal(client.body?.tag, 'v0.1.0')
  } finally {
    worker.scheduled = scheduled
    app.close()
  }
})

test('the feed simulator exercises a successful upstream 304 refresh', async () => {
  const app = openApp()
  try {
    await app.act({ op: 'publish', tag: 'v0.1.0', publishedAt: '2026-12-01T00:00:00Z' })
    const initial = await app.act({ op: 'poll' })
    assert.equal(initial.status, 200)
    assert.equal(initial.body.tag, 'v0.1.0')
    const before = app.observe().githubState
    await app.act({ op: 'advance', seconds: CHECK_SECONDS })
    const refreshed = await app.act({ op: 'poll' })
    const after = app.observe().githubState
    assert.equal(refreshed.status, 200)
    assert.equal(refreshed.apiAsksDelta, 1)
    assert.equal(after.checkedAt, refreshed.startedAt)
    assert.equal(after.etag, before.etag)
    assert.equal(after.ok, true)
  } finally {
    app.close()
  }
})
