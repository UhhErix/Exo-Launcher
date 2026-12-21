import assert from 'node:assert/strict'
import { test } from 'node:test'
import { SAMPLE_EVERY, record } from '../src/signal.js'

test('successful token asks count at weight 1 instead of the 2xx sample', () => {
  const points = []
  const env = { SIGNAL: { writeDataPoint: (point) => points.push(point) } }
  record(env, 'covers', 'apple-music-token', 200)
  assert.equal(points.length, 1)
  assert.deepEqual(points[0].doubles, [1])
  assert.deepEqual(points[0].blobs, ['covers', 'apple-music-token', '2xx'])
})

test('other routes keep their sampling table', () => {
  assert.equal(SAMPLE_EVERY['2xx'], 100)
  assert.equal(SAMPLE_EVERY['4xx'], 5)
})
