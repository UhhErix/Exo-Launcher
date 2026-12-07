import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import zlib from 'node:zlib'
import crypto from 'node:crypto'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

export const APP_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
export const TOOL_DIR = path.join(APP_ROOT, 'tools', 'discord-parity')
export const EXE = path.join(APP_ROOT, 'native-ui', 'target', 'debug', 'exo-ui.exe')
export const DEFAULT_OUT = path.join(os.tmpdir(), 'exo-discord-parity')
export const DEFAULT_PHOENIX = path.join(os.homedir(), 'AppData', 'Local', 'Temp', 'opencode', 'phoenix-spec')
export const REFERENCE_SIZE = '2560x1440'
export const RENDER_SIZES = ['2560x1440', '1920x1080']
export const PHOENIX_PNG_INSET = 8
export const TOLERANCE = { rect: 1, colour: 2 }
const SURFACE_KEYS = ['surface', 'scene', 'phoenix', 'elements', 'colours', 'allowed']
const AXES = ['dx', 'dy', 'dw', 'dh']

export function normaliseBounds(bounds) {
  if (Array.isArray(bounds) && bounds.length >= 4) return { x: bounds[0], y: bounds[1], w: bounds[2], h: bounds[3] }
  if (bounds && typeof bounds.x === 'number') return { x: bounds.x, y: bounds.y, w: bounds.w, h: bounds.h }
  return null
}

export function walkKeyed(node, out = []) {
  if (!node || typeof node !== 'object') return out
  if (typeof node.key === 'string' && node.key.length > 0) {
    out.push({ key: node.key, role: node.role ?? '', name: node.name ?? '', bounds: normaliseBounds(node.bounds) })
  }
  const children = node.children
  if (Array.isArray(children)) for (const child of children) walkKeyed(child, out)
  return out
}

export function loadExoTree(file) {
  const tree = JSON.parse(fs.readFileSync(file, 'utf8'))
  const list = walkKeyed(tree.accessibility ?? tree)
  const map = new Map()
  for (const item of list) if (!map.has(item.key)) map.set(item.key, item)
  return map
}

export function loadPhoenix(file) {
  const list = JSON.parse(fs.readFileSync(file, 'utf8'))
  if (!Array.isArray(list)) throw new Error(file + ' is not an array')
  return list
}

export function decodePng(buffer) {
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

export function loadPng(file) {
  return decodePng(fs.readFileSync(file))
}

export function samplePixel(image, x, y) {
  const px = Math.max(0, Math.min(image.width - 1, Math.round(x)))
  const py = Math.max(0, Math.min(image.height - 1, Math.round(y)))
  const off = (py * image.width + px) * image.bpp
  return [image.pixels[off], image.pixels[off + 1], image.pixels[off + 2]]
}

export function hex(rgb) {
  return '#' + rgb.map((v) => v.toString(16).padStart(2, '0')).join('')
}

export function phoenixRectToExo(rect, offsetY, anchor = 'top') {
  return { x: rect[0], y: anchor === 'bottom' ? rect[1] : rect[1] + offsetY, w: rect[2], h: rect[3] }
}

export function rectDeltas(exo, reference, anchor = 'top') {
  const dx = exo.x - reference.x
  const dw = exo.w - reference.w
  if (anchor === 'bottom') {
    const exoBottom = exo.y + exo.h
    const refBottom = reference.y + reference.h
    return { dx, dy: exoBottom - refBottom, dw, dh: null }
  }
  return { dx, dy: exo.y - reference.y, dw, dh: exo.h - reference.h }
}

export function exceeds(value, tolerance) {
  return value !== null && value !== undefined && Math.abs(value) > tolerance
}

export function colourDelta(a, b) {
  return [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

export function colourFails(a, b, tolerance = TOLERANCE.colour) {
  return colourDelta(a, b).some((d) => Math.abs(d) > tolerance)
}

export function allowedSet(definitions, ids) {
  const known = new Map((definitions ?? []).map((d) => [d.id, d]))
  const out = new Map()
  const names = ids ?? []
  if (names.length === 0) return out
  const declared = new Set(names.map((id) => id === 'colour' ? 'colour' : id))
  for (const name of declared) {
    const def = known.get(name)
    if (!def) throw new Error('allowed id is not declared: ' + name)
    if (!def.reason || String(def.reason).trim().length === 0) throw new Error('allowed id has no reason: ' + name)
    const axes = def.axes ?? []
    if (axes.length === 0) throw new Error('allowed id has no axes: ' + name)
    for (const axis of axes) if (!AXES.includes(axis) && axis !== 'colour') throw new Error('allowed id ' + name + ' has an unknown axis ' + axis)
    out.set(name, def)
  }
  return out
}

export function allowedCovers(surface, ids, axis) {
  const declared = allowedSet(surface.allowed, ids)
  for (const id of declared.keys()) {
    const axes = declared.get(id).axes ?? []
    if (axes.includes(axis)) return id
  }
  return null
}

export function judgeSurface(surface, inputs) {
  const tolerance = { ...TOLERANCE, ...(inputs.tolerance ?? {}) }
  const offsetY = surface.phoenixOffsetY ?? 28
  const failures = []
  const rows = []
  for (const element of surface.elements ?? []) {
    const exoNode = inputs.exo.get(element.key)
    if (!exoNode || !exoNode.bounds) {
      rows.push({ key: element.key, exo: null, reference: null, deltas: null, failures: ['missing in Exo tree'], allowed: new Map() })
      failures.push(element.key + ': missing in Exo tree')
      continue
    }
    const anchor = element.anchor ?? 'top'
    const reference = phoenixRectToExo(element.phoenix.rect, offsetY, anchor)
    const exo = exoNode.bounds
    const deltas = rectDeltas(exo, reference, anchor)
    const allowed = allowedSet(surface.allowed, element.allowed)
    const rowFailures = []
    const covered = []
    for (const axis of AXES) {
      const value = deltas[axis]
      if (value === null || value === undefined) continue
      if (!exceeds(value, tolerance.rect)) continue
      const id = allowedCovers(surface, element.allowed, axis)
      if (id) covered.push(axis + ' ' + formatSigned(value) + ' (' + id + ')')
      else rowFailures.push(axis + ' ' + formatSigned(value))
    }
    if (covered.length > 0) element.allowedAxes = covered
    rows.push({ key: element.key, exo, reference, deltas, failures: rowFailures, allowed })
    for (const failure of rowFailures) failures.push(element.key + ': ' + failure + ' exceeds ' + tolerance.rect + ' px')
  }
  const colours = []
  for (const point of surface.colours ?? []) {
    const exoRgb = inputs.exoPng ? samplePixel(inputs.exoPng, point.exo[0], point.exo[1]) : null
    const referenceRgb = inputs.phxPng ? samplePixel(inputs.phxPng, point.phoenix[0] + PHOENIX_PNG_INSET, point.phoenix[1] + PHOENIX_PNG_INSET) : null
    const allowed = allowedSet(surface.allowed, point.allowed)
    const delta = exoRgb && referenceRgb ? colourDelta(exoRgb, referenceRgb) : null
    const covered = allowedCovers(surface, point.allowed, 'colour')
    const failed = delta ? colourFails(exoRgb, referenceRgb, tolerance.colour) && !covered : false
    colours.push({ name: point.name, exo: exoRgb, reference: referenceRgb, delta, failed })
    if (failed) failures.push('colour ' + point.name + ': ' + hex(exoRgb) + ' vs ' + hex(referenceRgb) + ' exceeds ' + tolerance.colour + ' per channel')
  }
  return { rows, colours, failures, tolerance }
}

export function formatSigned(value) {
  if (value === null || value === undefined) return '  -  '
  const rounded = Math.round(value * 10) / 10
  if (Number.isInteger(rounded)) return (rounded > 0 ? '+' : '') + String(rounded)
  return (rounded > 0 ? '+' : '') + rounded.toFixed(1)
}

export function formatNumber(value) {
  if (value === null || value === undefined) return '-'
  const rounded = Math.round(value * 10) / 10
  return Number.isInteger(rounded) ? String(rounded) : rounded.toFixed(1)
}

export function formatRect(rect) {
  if (!rect || typeof rect.x !== 'number') return '-'
  return formatNumber(rect.x) + ',' + formatNumber(rect.y) + ' ' + formatNumber(rect.w) + 'x' + formatNumber(rect.h)
}

function pad(value, width) {
  const text = String(value)
  return text.length >= width ? text : text + ' '.repeat(width - text.length)
}

function padLeft(value, width) {
  const text = String(value)
  return text.length >= width ? text : ' '.repeat(width - text.length) + text
}

export function renderTable(surface, result) {
  const lines = []
  lines.push(surface.surface + '  scene ' + surface.scene + '  reference ' + surface.phoenix)
  lines.push(pad('element', 34) + padLeft('Exo rect', 22) + padLeft('Phoenix rect', 22) + padLeft('dx', 7) + padLeft('dy', 7) + padLeft('dw', 7) + padLeft('dh', 7) + '  verdict')
  for (const row of result.rows) {
    const d = row.deltas
    const verdict = row.failures.length > 0 ? 'FAIL ' + row.failures.join(' ') : row.allowedAxes && row.allowedAxes.length > 0 ? 'ok, allowed ' + row.allowedAxes.join(', ') : 'ok'
    lines.push(
      pad(row.key, 34) +
        padLeft(formatRect(row.exo), 22) +
        padLeft(formatRect(row.reference), 22) +
        padLeft(d ? formatSigned(d.dx) : '-', 7) +
        padLeft(d ? formatSigned(d.dy) : '-', 7) +
        padLeft(d ? formatSigned(d.dw) : '-', 7) +
        padLeft(d ? formatSigned(d.dh) : '-', 7) +
        '  ' +
        verdict,
    )
  }
  if (result.colours.length > 0) {
    lines.push('')
    lines.push(pad('colour point', 34) + padLeft('Exo', 10) + padLeft('Phoenix', 10) + padLeft('dR', 6) + padLeft('dG', 6) + padLeft('dB', 6) + '  verdict')
    for (const point of result.colours) {
      const d = point.delta
      lines.push(
        pad(point.name, 34) +
          padLeft(point.exo ? hex(point.exo) : '-', 10) +
          padLeft(point.reference ? hex(point.reference) : '-', 10) +
          padLeft(d ? formatSigned(d[0]) : '-', 6) +
          padLeft(d ? formatSigned(d[1]) : '-', 6) +
          padLeft(d ? formatSigned(d[2]) : '-', 6) +
          '  ' +
          (point.failed ? 'FAIL' : 'ok'),
      )
    }
  }
  lines.push('')
  lines.push(result.failures.length === 0 ? 'PASS ' + surface.surface : 'FAIL ' + surface.surface + ' (' + result.failures.length + ' failures)')
  return lines.join('\n')
}

export function surfaceFiles(dir = process.env.PARITY_DIR || TOOL_DIR) {
  if (!fs.existsSync(dir)) return []
  return fs
    .readdirSync(dir)
    .filter((name) => name.endsWith('.json'))
    .map((name) => path.join(dir, name))
    .sort()
}

export function loadSurface(file) {
  const surface = JSON.parse(fs.readFileSync(file, 'utf8'))
  for (const key of SURFACE_KEYS) if (surface[key] === undefined) throw new Error(path.basename(file) + ' misses ' + key)
  if (!Array.isArray(surface.elements) || surface.elements.length === 0) throw new Error(path.basename(file) + ' maps no elements')
  allowedSet(surface.allowed, (surface.allowed ?? []).map((d) => d.id))
  for (const element of surface.elements) allowedSet(surface.allowed, element.allowed)
  for (const point of surface.colours ?? []) allowedSet(surface.allowed, point.allowed)
  return surface
}

export function renderSuffix(surface) {
  if (!surface.script || surface.script.length === 0) return ''
  const digest = crypto.createHash('sha1').update(JSON.stringify(surface.script)).digest('hex').slice(0, 8)
  return '-' + digest
}

export function renderPaths(surface, size, outDir = DEFAULT_OUT) {
  const stem = surface.scene + renderSuffix(surface) + '.' + size
  return { png: path.join(outDir, stem + '.png'), tree: path.join(outDir, stem + '.tree.txt'), script: path.join(outDir, surface.scene + renderSuffix(surface) + '.script.json') }
}

export function renderSurface(surface, options = {}) {
  const outDir = options.outDir ?? DEFAULT_OUT
  const sizes = options.sizes ?? RENDER_SIZES
  fs.mkdirSync(outDir, { recursive: true })
  if (!fs.existsSync(EXE)) throw new Error('missing exo-ui.exe at ' + EXE)
  const written = []
  for (const size of sizes) {
    const target = renderPaths(surface, size, outDir)
    const args = ['--scene', surface.scene, '--size', size, '--scale', '1']
    if (surface.script && surface.script.length > 0) {
      fs.writeFileSync(target.script, JSON.stringify({ events: surface.script }, null, 2) + '\n')
      args.push('--script', target.script, '--at', String(options.at ?? 1))
    }
    args.push('--snap', target.png, '--tree', target.tree)
    const run = spawnSync(EXE, args, { encoding: 'utf8' })
    if (run.status !== 0) throw new Error('exo-ui failed for ' + surface.scene + ' ' + size + ': ' + (run.stderr || run.stdout).slice(-400))
    written.push(target)
  }
  return written
}

export function ensureRendered(surface, options = {}) {
  const size = options.size ?? REFERENCE_SIZE
  const target = renderPaths(surface, size, options.outDir ?? DEFAULT_OUT)
  if (!fs.existsSync(target.png) || !fs.existsSync(target.tree)) renderSurface(surface, { ...options, sizes: [size] })
  return target
}

export function verifyReference(surface, phoenix) {
  for (const element of surface.elements ?? []) {
    const entry = phoenix[element.phoenix.index]
    if (!entry) throw new Error(surface.surface + '/phoenix index ' + element.phoenix.index + ' does not exist')
    if (element.phoenix.role && entry.t !== element.phoenix.role) {
      throw new Error(surface.surface + '/phoenix index ' + element.phoenix.index + ' is ' + entry.t + ', mapping says ' + element.phoenix.role)
    }
    const expected = element.phoenix.rect
    if (!expected) continue
    const actual = [entry.x, entry.y, entry.w, entry.h]
    if (expected.some((value, i) => Math.round(value) !== Math.round(actual[i]))) {
      throw new Error(surface.surface + '/' + element.key + ' reference rect drifted: ' + JSON.stringify(actual) + ' != ' + JSON.stringify(expected))
    }
  }
}

export function compareSurface(surface, options = {}) {
  const phoenixDir = options.phoenixDir ?? DEFAULT_PHOENIX
  const phoenixFile = path.join(phoenixDir, surface.phoenix + '.uia.json')
  if (!fs.existsSync(phoenixFile)) throw new Error('missing Phoenix reference ' + phoenixFile)
  const phoenix = loadPhoenix(phoenixFile)
  verifyReference(surface, phoenix)
  for (const element of surface.elements ?? []) {
    const entry = phoenix[element.phoenix.index]
    element.phoenix.rect = [entry.x, entry.y, entry.w, entry.h]
  }
  const target = ensureRendered(surface, options)
  const exo = loadExoTree(target.tree)
  const exoPng = loadPng(target.png)
  const phxPngFile = path.join(phoenixDir, surface.phoenix + '.png')
  const phxPng = fs.existsSync(phxPngFile) ? loadPng(phxPngFile) : null
  const result = judgeSurface(surface, { exo, exoPng, phxPng, tolerance: options.tolerance })
  return { surface, result, target }
}

function parseArgs(argv) {
  const args = { command: argv[0], rest: [], outDir: process.env.PARITY_OUT || DEFAULT_OUT, phoenixDir: process.env.PHOENIX_SPEC || DEFAULT_PHOENIX, tolerance: null, scenes: null, sizes: null }
  for (let i = 1; i < argv.length; i++) {
    const token = argv[i]
    if (token === '--out') args.outDir = argv[++i]
    else if (token === '--phoenix') args.phoenixDir = argv[++i]
    else if (token === '--tolerance') args.tolerance = Number(argv[++i])
    else if (token === '--scenes') args.scenes = argv[++i].split(',').map((s) => s.trim()).filter(Boolean)
    else if (token === '--sizes') args.sizes = argv[++i].split(',').map((s) => s.trim()).filter(Boolean)
    else args.rest.push(token)
  }
  return args
}

function surfacesFor(args) {
  const files = surfaceFiles()
  if (args.rest.length === 0) return files
  const wanted = new Set(args.rest)
  return files.filter((file) => wanted.has(path.basename(file, '.json')) || wanted.has(loadSurface(file).surface))
}

function main() {
  const args = parseArgs(process.argv.slice(2))
  const tolerance = args.tolerance ? { rect: args.tolerance, colour: args.tolerance } : undefined
  if (args.command === 'render') {
    const surfaces = surfaceFiles().map(loadSurface)
    const seen = new Set()
    for (const surface of surfaces) {
      if (args.scenes && !args.scenes.includes(surface.scene)) continue
      const stem = surface.scene + renderSuffix(surface)
      if (seen.has(stem)) continue
      seen.add(stem)
      const written = renderSurface(surface, { outDir: args.outDir, sizes: args.sizes ?? RENDER_SIZES })
      for (const target of written) console.log('rendered ' + target.png)
    }
    return 0
  }
  if (args.command === 'compare') {
    const surfaces = surfacesFor(args).map(loadSurface)
    if (surfaces.length === 0) throw new Error('no surface matched')
    let failed = 0
    for (const surface of surfaces) {
      const { result } = compareSurface(surface, { outDir: args.outDir, phoenixDir: args.phoenixDir, tolerance })
      console.log(renderTable(surface, result))
      console.log('')
      failed += result.failures.length
    }
    console.log(failed === 0 ? 'compare: all mapped surfaces pass' : 'compare: ' + failed + ' differences over tolerance')
    return 0
  }
  if (args.command === 'check') {
    const surfaces = surfacesFor(args).map(loadSurface)
    if (surfaces.length === 0) throw new Error('no surface matched')
    let failed = 0
    for (const surface of surfaces) {
      const { result } = compareSurface(surface, { outDir: args.outDir, phoenixDir: args.phoenixDir, tolerance })
      console.log(renderTable(surface, result))
      console.log('')
      failed += result.failures.length
    }
    console.log(failed === 0 ? 'check: PASS' : 'check: FAIL - ' + failed + ' differences over tolerance')
    return failed === 0 ? 0 : 1
  }
  console.log('usage: node tools/discord-parity.mjs <render|compare|check> [surface] [--out DIR] [--phoenix DIR] [--tolerance PX]')
  return 2
}

if (process.argv[1] && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url))) {
  try {
    process.exitCode = main()
  } catch (error) {
    console.error('discord-parity: ' + error.message)
    process.exitCode = 2
  }
}
