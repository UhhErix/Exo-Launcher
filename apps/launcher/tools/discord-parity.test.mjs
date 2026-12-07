import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import zlib from 'node:zlib'
import { spawnSync } from 'node:child_process'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import {
  APP_ROOT,
  TOLERANCE,
  colourDelta,
  colourFails,
  decodePng,
  formatSigned,
  judgeSurface,
  loadExoTree,
  loadSurface,
  phoenixRectToExo,
  rectDeltas,
  samplePixel,
  verifyReference,
} from './discord-parity.mjs'

const TOOL = path.join(APP_ROOT, 'tools', 'discord-parity.mjs')

function crc32(buffer) {
  let crc = 0xffffffff
  for (let i = 0; i < buffer.length; i++) {
    crc ^= buffer[i]
    for (let bit = 0; bit < 8; bit++) crc = crc & 1 ? (crc >>> 1) ^ 0xedb88320 : crc >>> 1
  }
  return (crc ^ 0xffffffff) >>> 0
}

function chunk(type, data) {
  const length = Buffer.alloc(4)
  length.writeUInt32BE(data.length)
  const body = Buffer.concat([Buffer.from(type, 'ascii'), data])
  const crc = Buffer.alloc(4)
  crc.writeUInt32BE(crc32(body))
  return Buffer.concat([length, body, crc])
}

export function buildPng(width, height, at) {
  const raw = Buffer.alloc(height * (width * 4 + 1))
  for (let y = 0; y < height; y++) {
    const row = y * (width * 4 + 1)
    raw[row] = 0
    for (let x = 0; x < width; x++) {
      const [r, g, b, a] = at(x, y)
      const off = row + 1 + x * 4
      raw[off] = r
      raw[off + 1] = g
      raw[off + 2] = b
      raw[off + 3] = a ?? 255
    }
  }
  const ihdr = Buffer.alloc(13)
  ihdr.writeUInt32BE(width, 0)
  ihdr.writeUInt32BE(height, 4)
  ihdr[8] = 8
  ihdr[9] = 6
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', zlib.deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ])
}

function flat(rgb) {
  return () => [rgb[0], rgb[1], rgb[2], 255]
}

function exoMap(bounds) {
  const [x, y, w, h] = bounds
  return new Map([['probe', { key: 'probe', role: 'button', name: '', bounds: { x, y, w, h } }]])
}

function surfaceWith(extra = {}) {
  return {
    surface: 'probe',
    scene: 'fake',
    phoenix: 'fake-ref',
    phoenixOffsetY: 28,
    allowed: [{ id: 'kept-band', axes: ['dy'], reason: 'synthetic allowance for the test' }],
    elements: [{ key: 'probe', phoenix: { index: 0, role: 'Button', rect: [10, 32, 40, 20] } }],
    colours: [],
    ...extra,
  }
}

test('the matcher moves the Phoenix y by the top-bar offset', () => {
  assert.deepEqual(phoenixRectToExo([10, 32, 40, 20], 28), { x: 10, y: 60, w: 40, h: 20 })
  assert.equal(phoenixRectToExo([10, 32, 40, 20], 60).y, 92)
  assert.deepEqual(rectDeltas({ x: 10, y: 60, w: 40, h: 20 }, { x: 10, y: 60, w: 40, h: 20 }), { dx: 0, dy: 0, dw: 0, dh: 0 })
})

test('a bottom-anchored box keeps the reference y and compares the bottom edge', () => {
  assert.equal(phoenixRectToExo([8, 1374, 359, 58], 28, 'bottom').y, 1374)
  assert.equal(phoenixRectToExo([8, 1374, 359, 58], 28).y, 1402)
  const deltas = rectDeltas({ x: 8, y: 1374, w: 359, h: 58 }, { x: 8, y: 1374, w: 359, h: 58 }, 'bottom')
  assert.equal(deltas.dy, 0)
  assert.equal(deltas.dh, null)
  const shorter = rectDeltas({ x: 8, y: 1374, w: 359, h: 58 }, { x: 8, y: 1374, w: 359, h: 30 }, 'bottom')
  assert.equal(shorter.dy, 28)
})

test('identical rects pass and a 2 px move fails', () => {
  const ok = judgeSurface(surfaceWith(), { exo: exoMap([10, 60, 40, 20]) })
  assert.deepEqual(ok.failures, [])
  assert.equal(ok.rows[0].failures.length, 0)
  const moved = judgeSurface(surfaceWith(), { exo: exoMap([10, 62, 40, 20]) })
  assert.equal(moved.failures.length, 1)
  assert.equal(moved.rows[0].failures[0], 'dy +2')
  assert.equal(moved.tolerance.rect, TOLERANCE.rect)
  assert.equal(formatSigned(2), '+2')
})

test('a difference inside the tolerance passes', () => {
  const inside = judgeSurface(surfaceWith(), { exo: exoMap([11, 61, 41, 21]) })
  assert.deepEqual(inside.failures, [])
})

test('a declared allowed difference passes and an undeclared one fails', () => {
  const surfaced = surfaceWith({ elements: [{ key: 'probe', phoenix: { index: 0, role: 'Button', rect: [10, 32, 40, 20] }, allowed: ['kept-band'] }] })
  const allowed = judgeSurface(surfaced, { exo: exoMap([10, 62, 40, 20]) })
  assert.deepEqual(allowed.failures, [])
  assert.ok(allowed.rows[0].allowed.has('kept-band'))
  const other = judgeSurface(surfaced, { exo: exoMap([90, 62, 40, 20]) })
  assert.equal(other.failures.length, 1)
  assert.equal(other.rows[0].failures[0], 'dx +80')
  assert.throws(() => judgeSurface(surfaceWith({ elements: [{ key: 'probe', phoenix: { index: 0, role: 'Button', rect: [10, 32, 40, 20] }, allowed: ['not-declared'] }] }), { exo: exoMap([10, 60, 40, 20]) }), /not declared/)
})

test('a colour 3 away fails, 2 away passes, and the png sampler reads the real pixels', () => {
  const png = buildPng(4, 4, (x, y) => (x === 1 && y === 1 ? [200, 100, 50] : [0, 0, 0]))
  assert.deepEqual(samplePixel(decodePng(png), 1, 1), [200, 100, 50])
  assert.deepEqual(samplePixel(decodePng(png), 0, 0), [0, 0, 0])
  assert.ok(colourFails([200, 100, 50], [197, 100, 50]))
  assert.ok(!colourFails([200, 100, 50], [198, 100, 50]))
  assert.deepEqual(colourDelta([200, 100, 50], [198, 100, 50]), [2, 0, 0])
  const point = { name: 'field fill', exo: [1, 1], phoenix: [1, 1] }
  const three = judgeSurface(surfaceWith({ colours: [point] }), { exo: exoMap([10, 60, 40, 20]), exoPng: decodePng(png), phxPng: decodePng(buildPng(4, 4, flat([203, 100, 50]))) })
  assert.equal(three.failures.length, 1)
  assert.match(three.failures[0], /colour field fill/)
  const one = judgeSurface(surfaceWith({ colours: [point] }), { exo: exoMap([10, 60, 40, 20]), exoPng: decodePng(png), phxPng: decodePng(buildPng(4, 4, flat([198, 100, 50]))) })
  assert.deepEqual(one.failures, [])
})

test('a drifted reference rect or a wrong role stops the compare', () => {
  const phoenix = [{ t: 'Button', x: 10, y: 32, w: 40, h: 20 }]
  verifyReference(surfaceWith(), phoenix)
  assert.throws(() => verifyReference(surfaceWith(), [{ t: 'Button', x: 10, y: 33, w: 40, h: 20 }]), /drifted/)
  assert.throws(() => verifyReference(surfaceWith(), [{ t: 'Text', x: 10, y: 32, w: 40, h: 20 }]), /mapping says/)
})

test('check exits 1 on a moved box and 0 with the difference declared', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'parity-test-'))
  const out = path.join(root, 'out')
  const phoenixDir = path.join(root, 'phoenix')
  const surfaces = path.join(root, 'surfaces')
  for (const dir of [out, phoenixDir, surfaces]) fs.mkdirSync(dir, { recursive: true })
  const png = buildPng(8, 8, flat([0, 0, 0]))
  fs.writeFileSync(path.join(phoenixDir, 'fake-ref.png'), png)
  fs.writeFileSync(path.join(phoenixDir, 'fake-ref.uia.json'), JSON.stringify([{ t: 'Button', n: '', x: 10, y: 32, w: 40, h: 20, bg: '#000000', mid: '#000000' }]))
  const element = { key: 'probe', phoenix: { index: 0, role: 'Button', rect: [10, 32, 40, 20] } }
  fs.writeFileSync(path.join(surfaces, 'probe.json'), JSON.stringify({ surface: 'probe', scene: 'fake', phoenix: 'fake-ref', phoenixOffsetY: 28, allowed: [], elements: [element], colours: [] }))
  fs.writeFileSync(path.join(out, 'fake.2560x1440.png'), png)
  const writeTree = (y) => fs.writeFileSync(path.join(out, 'fake.2560x1440.tree.txt'), JSON.stringify({ accessibility: { bounds: [0, 0, 64, 64], children: [{ key: 'probe', role: 'button', bounds: [10, y, 40, 20] }] } }))
  const run = () => spawnSync(process.execPath, [TOOL, 'check', '--out', out, '--phoenix', phoenixDir], { encoding: 'utf8', env: { ...process.env, PARITY_DIR: surfaces } })
  writeTree(60)
  const pass = run()
  assert.equal(pass.status, 0, pass.stdout + pass.stderr)
  writeTree(62)
  const fail = run()
  assert.equal(fail.status, 1, fail.stdout + fail.stderr)
  assert.match(fail.stdout, /dy \+2/)
  fs.writeFileSync(path.join(surfaces, 'probe.json'), JSON.stringify({ surface: 'probe', scene: 'fake', phoenix: 'fake-ref', phoenixOffsetY: 28, allowed: [{ id: 'kept-band', axes: ['dy'], reason: 'synthetic allowance for the test' }], elements: [{ ...element, allowed: ['kept-band'] }], colours: [] }))
  const allowed = run()
  assert.equal(allowed.status, 0, allowed.stdout + allowed.stderr)
})

test('a surface file must declare a reason for every allowed id', () => {
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'parity-surface-')), 'probe.json')
  fs.writeFileSync(file, JSON.stringify({ surface: 'probe', scene: 'fake', phoenix: 'fake-ref', allowed: [{ id: 'x', axes: ['dy'] }], elements: [{ key: 'probe', phoenix: { index: 0, role: 'Button', rect: [0, 0, 1, 1] } }], colours: [] }))
  assert.throws(() => loadSurface(file), /no reason/)
  const mapping = path.join(APP_ROOT, 'tools', 'discord-parity')
  for (const name of fs.readdirSync(mapping).filter((n) => n.endsWith('.json'))) {
    const surface = loadSurface(path.join(mapping, name))
    for (const element of surface.elements) for (const id of element.allowed ?? []) assert.ok(surface.allowed.some((a) => a.id === id && a.reason.length > 10))
  }
  const tree = { accessibility: { bounds: [0, 0, 10, 10], children: [{ key: 'a', role: 'button', bounds: [0, 0, 1, 1] }, { key: 'b', role: 'label', bounds: [1, 1, 2, 2] }] } }
  const path_ = path.join(os.tmpdir(), 'parity-tree-' + process.pid + '.json')
  fs.writeFileSync(path_, JSON.stringify(tree))
  assert.equal(loadExoTree(path_).size, 2)
  fs.rmSync(path_)
})
