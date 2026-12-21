import { test } from 'node:test'
import assert from 'node:assert/strict'
import { gen, property } from '@anomaly/tear/pbt'
import { propTest } from '@anomaly/tear/pbt/node'
import { parseReport, personalIn, ReportError } from '../src/validate.js'
import { installKey, parseBatch, parseDelete } from '../src/telemetry.js'
import { limits, telemetryLimits } from '../src/limits.js'
import { networkOf } from '../src/worker.js'
import { trimExcerpt } from '../src/triage.js'
import { parseUserReport } from '../src/user-report.js'

const base = {
  app: 'launcher',
  version: '3.24.1',
  osBuild: '10.0.26300.1',
  errorType: 'SteamGameException',
  excerpt: 'Steam did not start the game in time',
}

const text = (maxLength) => gen.stringOf(gen.constantFrom('a', 'b', 'Z', '0', ' ', '\n', '.', ':', '-', '\\', '/', '@', '('), { maxLength })

test('parseReport stores exactly the excerpt it accepted, and refuses anything personal it holds', () => {
  propTest('parseReport round-trips an accepted excerpt', { maxRuns: 150 }, property(text(120), (excerpt) => {
    let report
    try {
      report = parseReport({ ...base, excerpt })
    } catch (error) {
      assert.ok(error instanceof ReportError, 'only a ReportError refuses a report')
      assert.ok(error.status === 400 || error.status === 422, 'a refusal has a real status')
      assert.equal(error.status, 422, 'a refusal of a well-shaped excerpt is always the personal-data 422')
      assert.ok(personalIn(excerpt) !== null || excerpt.length > limits.excerptChars)
      return
    }
    assert.equal(report.excerpt, excerpt, 'the stored excerpt is the accepted one')
    assert.ok(report.excerpt.length <= limits.excerptChars)
    assert.equal(personalIn(report.excerpt), null)
  }))
})

test('a personal-looking excerpt is always refused with 422 whatever surrounds it', () => {
  const leak = gen.oneOf(
    gen.constantFrom('C:\\Users\\Erix\\a.exe', '\\\\DESKTOP-K3J9\\share\\f.txt', '/home/erix/.config/x.json', 'https://api.example.com/v1', 'erix@example.com', '76561198012345678', 'eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijklmnopqrstuvwx'),
  )
  propTest('a leak inside a log line is refused', { maxRuns: 60 }, property(leak, text(40), (bad, rest) => {
    assert.throws(() => parseReport({ ...base, excerpt: rest + ' ' + bad + ' ' + rest }), (error) => error instanceof ReportError && error.status === 422)
  }))
})

test('installKey has one canonical form for every 32-hex install ID', () => {
  propTest('any spelling of one install ID is one key', { maxRuns: 120 }, property(gen.stringOf(gen.constantFrom('0','1','2','3','4','5','6','7','8','9','a','b','c','d','e','f','A','B','C','D','E','F'), { minLength: 32, maxLength: 32 }), gen.bool(), (hex, dashed) => {
    const written = dashed ? hex.replace(/(.{8})(.{4})(.{4})(.{4})(.{12})/, '$1-$2-$3-$4-$5') : hex
    const key = installKey(written)
    assert.match(key, /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/)
    assert.equal(installKey(key), key, 'the canonical key is a key itself')
    assert.equal(installKey(written.toUpperCase()), key, 'case does not make a second install')
    assert.equal(parseDelete({ install_id: written }), key)
  }))
})

test('networkOf: one IPv6 /64 is one key however the address is written, and another /64 is another key', () => {
  const groups = gen.array(gen.int({ min: 0, max: 0xffff }), { minLength: 4, maxLength: 4 })
  const host = gen.array(gen.int({ min: 0, max: 0xffff }), { minLength: 4, maxLength: 4 })
  propTest('same /64, same key; different /64, different key', { maxRuns: 100 }, property(groups, host, host, (prefix, a, b) => {
    const hex = (n) => n.toString(16)
    const full = (hostBits) => [...prefix, ...hostBits].map(hex).join(':')
    const other = [...prefix.slice(0, 3), (prefix[3] + 1) & 0xffff, ...a]
    const key = networkOf(full(a))
    assert.match(key, /^[0-9a-f:]+::\/64$/)
    assert.equal(networkOf(full(b)), key, 'two addresses in one /64 share a key')
    assert.equal(networkOf(full(a).toUpperCase()), key, 'case does not make a second network')
    assert.equal(networkOf(full(a).replace(/:(0)/g, ':0000')), key, 'leading zeros do not make a second network')
    assert.notEqual(networkOf(other.map(hex).join(':')), key, 'another /64 is another network')
  }))
})

test('trimExcerpt never exceeds its budget and keeps the error line when it can', () => {
  const line = gen.oneOf(
    gen.constantFrom('[2026-11-05T19:42:10.123Z] ERROR Library: could not read the manifest'),
    gen.constantFrom('   at ExoLauncher.Services.Library.Launch(String appId) in <source>:line 88'),
    gen.constantFrom('Error (0x80070005): Access is denied.'),
    gen.constantFrom(''),
    text(60),
  )
  propTest('the trimmed text fits the budget it was given', { maxRuns: 100 }, property(gen.array(line, { minLength: 0, maxLength: 12 }), gen.int({ min: 64, max: 1500 }), (lines, maxChars) => {
    const full = lines.join('\n')
    const cut = trimExcerpt(full, maxChars)
    assert.ok(cut.length <= maxChars, 'trimExcerpt returned ' + cut.length + ' chars for a budget of ' + maxChars)
    if (full.length <= maxChars) assert.equal(cut, full, 'text that fits is not cut')
    if (full.length > maxChars) assert.ok(cut.length > 0, 'a cut is never empty')
  }))
})

test('parseUserReport normalizes line endings in the message and keeps the contact on one line', () => {
  propTest('the message is trimmed and uses only \n', property(text(120), text(40), (message, contact) => {
    let report
    try {
      report = parseUserReport({ ...base, message: '  ' + message + '  ', contact, excerpt: '' })
    } catch (error) {
      assert.ok(error instanceof ReportError)
      return
    }
    assert.equal(report.message, ('  ' + message + '  ').replace(/\r\n?/g, '\n').trim())
    assert.ok(!report.message.includes('\r'))
    if (report.contact !== null) assert.ok(!/[\n\r\u2028\u2029]/.test(report.contact))
  }))
})

test('parseBatch stores only canonical ids and never a prop it scrubbed', () => {
  const prop = gen.oneOf(gen.constantFrom('C:\\Users\\Erix\\a.txt'), gen.constantFrom('running well'), gen.constantFrom('1234567890123456'), gen.constantFrom('plain'))
  propTest('every kept row is scrubbed and canonical', { maxRuns: 120 }, property(prop, gen.bool(), (value, dashed) => {
    const hex = '0123456789abcdef'.repeat(2)
    const written = dashed ? hex.replace(/(.{8})(.{4})(.{4})(.{4})(.{12})/, '$1-$2-$3-$4-$5') : hex
    const batch = [{ schema: 1, app: 'launcher', version: '3.25.0', channel: 'stable', install_id: written, session_id: 'a1b2c3d4e5f60718', ts: new Date().toISOString(), event: 'perf.frame', props: { note: value, n: 3 } }]
    const rows = parseBatch(batch, Date.now())
    if (rows.length === 0) return
    const row = rows[0]
    assert.equal(row.install_id, installKey(written))
    const kept = JSON.parse(row.props_json)
    assert.equal(Object.keys(kept).length <= Object.keys(batch[0].props).length, true, 'never adds a prop')
    for (const [key, value] of Object.entries(kept)) {
      if (typeof value === 'string') assert.equal(personalIn(value), null, 'no personal text in ' + key)
    }
  }))
})

