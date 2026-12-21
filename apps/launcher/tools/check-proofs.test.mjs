import { test } from 'node:test'
import assert from 'node:assert/strict'
import zlib from 'node:zlib'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import {
  buildManifest,
  compareDirToDir,
  compareDirToManifest,
  comparePngBuffers,
} from './check-proofs.mjs'

function crc32(buf) {
  let c = 0xffffffff
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i]
    for (let k = 0; k < 8; k++) c = (c >>> 1) ^ (0xedb88320 & -(c & 1))
  }
  return (c ^ 0xffffffff) >>> 0
}

function pngChunk(type, data) {
  const len = Buffer.alloc(4)
  len.writeUInt32BE(data.length, 0)
  const typeBuf = Buffer.from(type, 'ascii')
  const crc = Buffer.alloc(4)
  crc.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0)
  return Buffer.concat([len, typeBuf, data, crc])
}

function makeSolidPng(width, height, r, g, b, a = 255) {
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10])
  const ihdr = Buffer.alloc(13)
  ihdr.writeUInt32BE(width, 0)
  ihdr.writeUInt32BE(height, 4)
  ihdr[8] = 8
  ihdr[9] = 6
  const stride = width * 4 + 1
  const raw = Buffer.alloc(stride * height)
  for (let y = 0; y < height; y++) {
    const row = y * stride
    raw[row] = 0
    for (let x = 0; x < width; x++) {
      const o = row + 1 + x * 4
      raw[o] = r
      raw[o + 1] = g
      raw[o + 2] = b
      raw[o + 3] = a
    }
  }
  return Buffer.concat([
    sig,
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', zlib.deflateSync(raw)),
    pngChunk('IEND', Buffer.alloc(0)),
  ])
}

test('comparePngBuffers passes exact and small-delta images and fails large color or size drift', () => {
  const a = makeSolidPng(32, 18, 10, 20, 30)
  const exact = makeSolidPng(32, 18, 10, 20, 30)
  const slight = makeSolidPng(32, 18, 11, 20, 30)
  const drifted = makeSolidPng(32, 18, 50, 20, 30)
  const resized = makeSolidPng(16, 18, 10, 20, 30)

  assert.equal(comparePngBuffers(a, exact).exact, true)
  assert.equal(comparePngBuffers(a, slight).ok, true)
  assert.equal(comparePngBuffers(a, drifted).ok, false)
  assert.equal(comparePngBuffers(a, resized).ok, false)
})

test('manifest generation and comparison detect exact match, tolerance match, drift, missing and extra files', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-proof-test-'))
  const baseDir = join(tmp, 'base')
  const curDir = join(tmp, 'cur')
  try {
    writeFileSync(join(tmp, 'dummy'), '')
    const fs = requireDir(baseDir, curDir)
    writeFileSync(join(baseDir, 'scene.png'), makeSolidPng(32, 18, 12, 24, 36))
    writeFileSync(join(curDir, 'scene.png'), makeSolidPng(32, 18, 12, 24, 36))

    const manifest = buildManifest(baseDir, { commit: 'abc12345' })
    assert.equal(manifest.count, 1)
    assert.equal(compareDirToManifest(manifest, curDir).exactMatches, 1)
    assert.equal(compareDirToDir(baseDir, curDir).exactMatches, 1)

    writeFileSync(join(curDir, 'scene.png'), makeSolidPng(32, 18, 14, 24, 36))
    const tolRes = compareDirToManifest(manifest, curDir)
    assert.equal(tolRes.ok, true)
    assert.equal(tolRes.tolerantMatches, 1)
    assert.equal(compareDirToManifest(manifest, curDir, undefined, { strictSha: true }).ok, false)

    writeFileSync(join(curDir, 'scene.png'), makeSolidPng(32, 18, 90, 24, 36))
    assert.equal(compareDirToManifest(manifest, curDir).ok, false)

    writeFileSync(join(curDir, 'scene.png'), makeSolidPng(32, 18, 12, 24, 36))
    writeFileSync(join(curDir, 'extra.png'), makeSolidPng(32, 18, 12, 24, 36))
    assert.equal(compareDirToManifest(manifest, curDir).ok, false)
    assert.ok(fs)
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

import { mkdirSync } from 'node:fs'
function requireDir(...dirs) {
  for (const d of dirs) mkdirSync(d, { recursive: true })
  return true
}
