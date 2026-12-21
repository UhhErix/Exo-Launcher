#!/usr/bin/env node
import crypto from 'node:crypto'
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import zlib from 'node:zlib'

function decodePng(buffer) {
  if (buffer.readUInt32BE(0) !== 0x89504e47) throw new Error('not a png')
  let pos = 8
  let width = 0
  let height = 0
  let depth = 0
  let colourType = 0
  const idat = []
  while (pos + 8 <= buffer.length) {
    const length = buffer.readUInt32BE(pos)
    const type = buffer.toString('ascii', pos + 4, pos + 8)
    const data = buffer.subarray(pos + 8, pos + 8 + length)
    if (type === 'IHDR') {
      width = data.readUInt32BE(0)
      height = data.readUInt32BE(4)
      depth = data[8]
      colourType = data[9]
      if (data[12] !== 0) throw new Error('interlaced png unsupported')
    } else if (type === 'IDAT') {
      idat.push(data)
    } else if (type === 'IEND') break
    pos += 12 + length
  }
  if (depth !== 8 || (colourType !== 6 && colourType !== 2)) throw new Error('png must be 8-bit rgb or rgba')
  const bpp = colourType === 6 ? 4 : 3
  const raw = zlib.inflateSync(Buffer.concat(idat))
  const stride = width * bpp
  const pixels = Buffer.alloc(width * height * bpp)
  let prev = Buffer.alloc(stride)
  for (let y = 0; y < height; y++) {
    const base = y * (stride + 1)
    const filter = raw[base]
    const line = raw.subarray(base + 1, base + 1 + stride)
    const cur = pixels.subarray(y * stride, y * stride + stride)
    for (let i = 0; i < stride; i++) {
      const a = i >= bpp ? cur[i - bpp] : 0
      const b = prev[i]
      const c = i >= bpp ? prev[i - bpp] : 0
      const x = line[i]
      let v
      if (filter === 0) v = x
      else if (filter === 1) v = x + a
      else if (filter === 2) v = x + b
      else if (filter === 3) v = x + ((a + b) >> 1)
      else if (filter === 4) {
        const p = a + b - c
        const pa = Math.abs(p - a)
        const pb = Math.abs(p - b)
        const pc = Math.abs(p - c)
        v = x + (pa <= pb && pa <= pc ? a : pb <= pc ? b : c)
      } else throw new Error('bad png filter ' + filter)
      cur[i] = v & 255
    }
    prev = cur
  }
  return { width, height, bpp, pixels }
}

const TOOLS_DIR = dirname(fileURLToPath(import.meta.url))
export const DEFAULT_MANIFEST = join(TOOLS_DIR, 'ci-baselines', 'proof-baseline.json')

export const DEFAULT_PROOF_TOLERANCE = {
  maxChannelDiff: 2,
  maxChangedPixelsPct: 0.1,
  tileCols: 16,
  tileRows: 9,
  maxTileChannelDiff: 3,
  maxChangedTilesPct: 1.0,
}

function listPngs(rootDir, currentDir = rootDir, out = []) {
  for (const entry of readdirSync(currentDir)) {
    const full = join(currentDir, entry)
    const st = statSync(full)
    if (st.isDirectory()) listPngs(rootDir, full, out)
    else if (entry.toLowerCase().endsWith('.png')) out.push(relative(rootDir, full).replaceAll('\\', '/'))
  }
  return out.sort()
}

export function computeTileGrid(img, cols = 16, rows = 9) {
  const bpp = img.bpp ?? (img.pixels.length / (img.width * img.height))
  const out = Buffer.alloc(cols * rows * 3)
  for (let ty = 0; ty < rows; ty++) {
    const y0 = Math.floor((ty * img.height) / rows)
    const y1 = Math.max(y0 + 1, Math.floor(((ty + 1) * img.height) / rows))
    for (let tx = 0; tx < cols; tx++) {
      const x0 = Math.floor((tx * img.width) / cols)
      const x1 = Math.max(x0 + 1, Math.floor(((tx + 1) * img.width) / cols))
      let r = 0
      let g = 0
      let b = 0
      let count = 0
      for (let y = y0; y < y1; y++) {
        const rowOff = y * img.width * bpp
        for (let x = x0; x < x1; x++) {
          const off = rowOff + x * bpp
          r += img.pixels[off]
          g += img.pixels[off + 1]
          b += img.pixels[off + 2]
          count++
        }
      }
      const idx = (ty * cols + tx) * 3
      out[idx] = Math.round(r / count)
      out[idx + 1] = Math.round(g / count)
      out[idx + 2] = Math.round(b / count)
    }
  }
  return out
}

export function fingerprintPngBuffer(buf, cols = 16, rows = 9) {
  const sha256 = crypto.createHash('sha256').update(buf).digest('hex')
  const img = decodePng(buf)
  const tiles = computeTileGrid(img, cols, rows)
  return {
    width: img.width,
    height: img.height,
    sha256,
    tiles: tiles.toString('base64'),
  }
}

export function comparePngBuffers(baseBuf, curBuf, tol = DEFAULT_PROOF_TOLERANCE) {
  const baseSha = crypto.createHash('sha256').update(baseBuf).digest('hex')
  const curSha = crypto.createHash('sha256').update(curBuf).digest('hex')
  if (baseSha === curSha) {
    return { ok: true, exact: true, changedPixels: 0, totalPixels: 0, changedPct: 0, maxChannelDelta: 0 }
  }
  const a = decodePng(baseBuf)
  const b = decodePng(curBuf)
  if (a.width !== b.width || a.height !== b.height) {
    return { ok: false, exact: false, reason: `dimension mismatch ${a.width}x${a.height} vs ${b.width}x${b.height}` }
  }
  const totalPixels = a.width * a.height
  let changedPixels = 0
  let maxChannelDelta = 0
  const bppA = a.bpp ?? (a.pixels.length / totalPixels)
  const bppB = b.bpp ?? (b.pixels.length / totalPixels)
  for (let i = 0; i < totalPixels; i++) {
    const oa = i * bppA
    const ob = i * bppB
    const dr = Math.abs(a.pixels[oa] - b.pixels[ob])
    const dg = Math.abs(a.pixels[oa + 1] - b.pixels[ob + 1])
    const db = Math.abs(a.pixels[oa + 2] - b.pixels[ob + 2])
    const da = bppA === 4 && bppB === 4 ? Math.abs(a.pixels[oa + 3] - b.pixels[ob + 3]) : 0
    const d = Math.max(dr, dg, db, da)
    if (d > maxChannelDelta) maxChannelDelta = d
    if (d > tol.maxChannelDiff) changedPixels++
  }
  const changedPct = totalPixels > 0 ? (changedPixels / totalPixels) * 100 : 0
  const ok = changedPct <= tol.maxChangedPixelsPct
  return {
    ok,
    exact: false,
    changedPixels,
    totalPixels,
    changedPct: Number(changedPct.toFixed(4)),
    maxChannelDelta,
    ...(ok ? {} : { reason: `${changedPixels}/${totalPixels} px (${changedPct.toFixed(4)}%) exceed channel tol ${tol.maxChannelDiff} (max delta ${maxChannelDelta})` }),
  }
}

export function compareTileBuffers(baseTiles, curTiles, tol = DEFAULT_PROOF_TOLERANCE) {
  if (baseTiles.length !== curTiles.length) {
    return { ok: false, reason: `tile buffer size mismatch (${baseTiles.length} vs ${curTiles.length})` }
  }
  const totalTiles = baseTiles.length / 3
  let changedTiles = 0
  let maxTileDelta = 0
  for (let i = 0; i < totalTiles; i++) {
    const o = i * 3
    const d = Math.max(
      Math.abs(baseTiles[o] - curTiles[o]),
      Math.abs(baseTiles[o + 1] - curTiles[o + 1]),
      Math.abs(baseTiles[o + 2] - curTiles[o + 2]),
    )
    if (d > maxTileDelta) maxTileDelta = d
    if (d > tol.maxTileChannelDiff) changedTiles++
  }
  const changedPct = totalTiles > 0 ? (changedTiles / totalTiles) * 100 : 0
  const ok = changedPct <= tol.maxChangedTilesPct
  return {
    ok,
    changedTiles,
    totalTiles,
    changedPct: Number(changedPct.toFixed(4)),
    maxTileDelta,
    ...(ok ? {} : { reason: `${changedTiles}/${totalTiles} tiles (${changedPct.toFixed(2)}%) exceed tile channel tol ${tol.maxTileChannelDiff} (max delta ${maxTileDelta})` }),
  }
}

export function buildManifest(dir, opts = {}) {
  const cols = opts.tileCols ?? DEFAULT_PROOF_TOLERANCE.tileCols
  const rows = opts.tileRows ?? DEFAULT_PROOF_TOLERANCE.tileRows
  const files = listPngs(dir)
  const entries = {}
  for (const rel of files) {
    const buf = readFileSync(join(dir, rel))
    entries[rel] = fingerprintPngBuffer(buf, cols, rows)
  }
  return {
    schemaVersion: 1,
    commit: opts.commit ?? 'unknown',
    tileCols: cols,
    tileRows: rows,
    count: files.length,
    files: entries,
  }
}

export function compareDirToDir(baselineDir, currentDir, tol = DEFAULT_PROOF_TOLERANCE) {
  const baseFiles = listPngs(baselineDir)
  const curFiles = listPngs(currentDir)
  const baseSet = new Set(baseFiles)
  const curSet = new Set(curFiles)
  const failures = []
  let exactMatches = 0
  let tolerantMatches = 0

  for (const f of baseFiles) {
    if (!curSet.has(f)) {
      failures.push({ file: f, reason: 'missing from current render' })
      continue
    }
    const res = comparePngBuffers(readFileSync(join(baselineDir, f)), readFileSync(join(currentDir, f)), tol)
    if (res.ok) {
      if (res.exact) exactMatches++
      else tolerantMatches++
    } else {
      failures.push({ file: f, reason: res.reason })
    }
  }
  for (const f of curFiles) {
    if (!baseSet.has(f)) failures.push({ file: f, reason: 'unexpected extra PNG not in baseline' })
  }
  return { ok: failures.length === 0, checked: baseFiles.length, exactMatches, tolerantMatches, failures }
}

export function compareDirToManifest(manifest, currentDir, tol = DEFAULT_PROOF_TOLERANCE, opts = {}) {
  const cols = manifest.tileCols ?? tol.tileCols
  const rows = manifest.tileRows ?? tol.tileRows
  const expectedFiles = Object.keys(manifest.files ?? {}).sort()
  const subset = opts.suitePrefix ? expectedFiles.filter(f => f.startsWith(opts.suitePrefix)) : expectedFiles
  const curFiles = listPngs(currentDir)
  const curSet = new Set(curFiles)
  const expectedSet = new Set(subset)
  const failures = []
  let exactMatches = 0
  let tolerantMatches = 0

  for (const f of subset) {
    const exp = manifest.files[f]
    const relOnDisk = opts.suitePrefix ? f.slice(opts.suitePrefix.length) : f
    const diskPath = join(currentDir, relOnDisk)
    if (!existsSync(diskPath)) {
      failures.push({ file: f, reason: 'missing from current render' })
      continue
    }
    const fp = fingerprintPngBuffer(readFileSync(diskPath), cols, rows)
    if (fp.width !== exp.width || fp.height !== exp.height) {
      failures.push({ file: f, reason: `dimension mismatch ${exp.width}x${exp.height} vs ${fp.width}x${fp.height}` })
      continue
    }
    if (fp.sha256 === exp.sha256) {
      exactMatches++
      continue
    }
    if (opts.strictSha) {
      failures.push({ file: f, reason: `sha256 mismatch ${exp.sha256.slice(0, 12)} vs ${fp.sha256.slice(0, 12)}` })
      continue
    }
    const tileRes = compareTileBuffers(Buffer.from(exp.tiles, 'base64'), Buffer.from(fp.tiles, 'base64'), tol)
    if (tileRes.ok) tolerantMatches++
    else failures.push({ file: f, reason: tileRes.reason })
  }
  if (!opts.allowExtra) {
    for (const f of curFiles) {
      const key = opts.suitePrefix ? `${opts.suitePrefix}${f}` : f
      if (!expectedSet.has(key)) failures.push({ file: key, reason: 'unexpected extra PNG not in baseline manifest' })
    }
  }
  return { ok: failures.length === 0, checked: subset.length, exactMatches, tolerantMatches, failures }
}

function parseCli(argv) {
  const opts = {
    mode: 'compare',
    manifest: DEFAULT_MANIFEST,
    baselineDir: null,
    currentDir: null,
    out: null,
    commit: 'unknown',
    suitePrefix: '',
    strictSha: false,
    allowExtra: false,
    json: false,
    tol: { ...DEFAULT_PROOF_TOLERANCE },
  }
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i]
    if (a === '--generate') opts.mode = 'generate'
    else if (a === '--manifest') opts.manifest = resolve(argv[++i])
    else if (a === '--baseline-dir') opts.baselineDir = resolve(argv[++i])
    else if (a === '--current-dir') opts.currentDir = resolve(argv[++i])
    else if (a === '--out') opts.out = resolve(argv[++i])
    else if (a === '--commit') opts.commit = argv[++i]
    else if (a === '--suite-prefix') opts.suitePrefix = argv[++i]
    else if (a === '--strict-sha') opts.strictSha = true
    else if (a === '--allow-extra') opts.allowExtra = true
    else if (a === '--json') opts.json = true
    else if (a === '--max-channel-diff') opts.tol.maxChannelDiff = Number(argv[++i])
    else if (a === '--max-diff-pct') opts.tol.maxChangedPixelsPct = Number(argv[++i])
    else if (a === '--max-tile-channel-diff') opts.tol.maxTileChannelDiff = Number(argv[++i])
    else if (a === '--max-diff-tiles-pct') opts.tol.maxChangedTilesPct = Number(argv[++i])
    else throw new Error(`unknown option: ${a}`)
  }
  return opts
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const opts = parseCli(process.argv.slice(2))
    if (opts.mode === 'generate') {
      if (!opts.currentDir || !opts.out) throw new Error('--generate requires --current-dir and --out')
      const manifest = buildManifest(opts.currentDir, { commit: opts.commit, tileCols: opts.tol.tileCols, tileRows: opts.tol.tileRows })
      writeFileSync(opts.out, JSON.stringify(manifest, null, 2) + '\n', 'utf8')
      process.stdout.write(`Generated proof baseline manifest: ${manifest.count} PNG(s) -> ${opts.out}\n`)
    } else {
      if (!opts.currentDir) throw new Error('missing required --current-dir <dir>')
      const res = opts.baselineDir
        ? compareDirToDir(opts.baselineDir, opts.currentDir, opts.tol)
        : compareDirToManifest(JSON.parse(readFileSync(opts.manifest, 'utf8')), opts.currentDir, opts.tol, opts)
      if (opts.json) {
        process.stdout.write(JSON.stringify(res) + '\n')
      } else {
        const status = res.ok ? 'PASS' : 'FAIL'
        process.stdout.write(`Proof gate ${status}: ${res.checked} PNG(s) (${res.exactMatches} exact, ${res.tolerantMatches} within tolerance, ${res.failures.length} failed)\n`)
        for (const f of res.failures) {
          process.stderr.write(`  FAIL [${f.file}] ${f.reason}\n`)
        }
      }
      if (!res.ok) process.exitCode = 1
    }
  } catch (e) {
    process.stderr.write(`Proof gate error: ${e.message}\n`)
    process.exitCode = 2
  }
}
