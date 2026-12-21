#!/usr/bin/env node
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const TOOLS_DIR = dirname(fileURLToPath(import.meta.url))
export const APP_ROOT = resolve(TOOLS_DIR, '..')
export const DEFAULT_BASELINE = join(TOOLS_DIR, 'spacing-baseline.json')

export const SPACING_METHODS = new Set([
  'gap',
  'gap_x',
  'gap_y',
  'padding',
  'pad',
  'pad_x',
  'pad_y',
  'px',
  'py',
  'pl',
  'pr',
  'pt',
  'pb',
  'margin',
  'mx',
  'my',
  'ml',
  'mr',
  'mt',
  'mb',
  'body_gap',
  'body_padding',
])

export const DEFAULT_CRATES = ['exo-ui', 'exo-kit']

export function isTestOrProofFile(relPath) {
  const norm = relPath.replaceAll('\\', '/')
  const base = norm.slice(norm.lastIndexOf('/') + 1)
  if (base === 'kit_proof.rs') return true
  if (base.endsWith('_proof.rs')) return true
  if (base.endsWith('_tests.rs')) return true
  if (base.endsWith('_proptests.rs')) return true
  if (norm.includes('/icons/generated.rs') || norm.includes('/icons/sources.rs')) return true
  return false
}

function buildLineStarts(src) {
  const starts = [0]
  for (let i = 0; i < src.length; i++) {
    if (src.charCodeAt(i) === 10) starts.push(i + 1)
  }
  return starts
}

function lineAt(starts, offset) {
  let lo = 0
  let hi = starts.length - 1
  while (lo <= hi) {
    const mid = (lo + hi) >> 1
    if (starts[mid] <= offset) lo = mid + 1
    else hi = mid - 1
  }
  return hi + 1
}

function isIdentChar(ch) {
  if (!ch) return false
  const c = ch.charCodeAt(0)
  return (c >= 48 && c <= 57) || (c >= 65 && c <= 90) || (c >= 97 && c <= 122) || c === 95
}

export function maskRustTrivia(src) {
  const out = new Array(src.length)
  let i = 0
  const n = src.length
  while (i < n) {
    const ch = src[i]
    const next = src[i + 1]
    if (ch === '/' && next === '/') {
      while (i < n && src[i] !== '\n') {
        out[i] = ' '
        i++
      }
      continue
    }
    if (ch === '/' && next === '*') {
      let depth = 1
      out[i] = ' '
      out[i + 1] = ' '
      i += 2
      while (i < n && depth > 0) {
        if (src[i] === '/' && src[i + 1] === '*') {
          depth++
          out[i] = ' '
          out[i + 1] = ' '
          i += 2
        } else if (src[i] === '*' && src[i + 1] === '/') {
          depth--
          out[i] = ' '
          out[i + 1] = ' '
          i += 2
        } else {
          out[i] = src[i] === '\n' ? '\n' : ' '
          i++
        }
      }
      continue
    }
    if ((ch === 'r' || (ch === 'b' && next === 'r')) && !isIdentChar(src[i - 1])) {
      let j = ch === 'b' ? i + 2 : i + 1
      let hashes = 0
      while (j < n && src[j] === '#') {
        hashes++
        j++
      }
      if (j < n && src[j] === '"') {
        for (let k = i; k <= j; k++) out[k] = ' '
        i = j + 1
        while (i < n) {
          if (src[i] === '"') {
            let h = 0
            while (h < hashes && src[i + 1 + h] === '#') h++
            if (h === hashes) {
              for (let k = 0; k <= hashes; k++) out[i + k] = ' '
              i += hashes + 1
              break
            }
          }
          out[i] = src[i] === '\n' ? '\n' : ' '
          i++
        }
        continue
      }
    }
    if (ch === '"') {
      out[i] = ' '
      i++
      while (i < n) {
        if (src[i] === '\\' && i + 1 < n) {
          out[i] = ' '
          out[i + 1] = src[i + 1] === '\n' ? '\n' : ' '
          i += 2
          continue
        }
        if (src[i] === '"') {
          out[i] = ' '
          i++
          break
        }
        out[i] = src[i] === '\n' ? '\n' : ' '
        i++
      }
      continue
    }
    if (ch === "'") {
      if (src[i + 1] === '\\') {
        let j = i + 2
        while (j < n && src[j] !== "'" && src[j] !== '\n') j++
        if (j < n && src[j] === "'") {
          for (let k = i; k <= j; k++) out[k] = ' '
          i = j + 1
          continue
        }
      } else if (i + 2 < n && src[i + 2] === "'" && src[i + 1] !== '\n') {
        out[i] = ' '
        out[i + 1] = ' '
        out[i + 2] = ' '
        i += 3
        continue
      }
    }
    out[i] = ch
    i++
  }
  return out.join('')
}

function skipWs(s, i) {
  while (i < s.length && (s[i] === ' ' || s[i] === '\t' || s[i] === '\r' || s[i] === '\n')) i++
  return i
}

function matchBalanced(s, openIdx, openCh, closeCh) {
  let depth = 1
  let i = openIdx + 1
  while (i < s.length && depth > 0) {
    if (s[i] === openCh) depth++
    else if (s[i] === closeCh) depth--
    i++
  }
  return depth === 0 ? i : s.length
}

export function stripCfgTestItems(masked) {
  const chars = masked.split('')
  const attrRe = /#\[\s*cfg\s*\(\s*test\s*\)\s*\]/g
  let m
  while ((m = attrRe.exec(masked))) {
    const start = m.index
    let i = m.index + m[0].length
    while (true) {
      i = skipWs(masked, i)
      if (masked[i] === '#' && masked[i + 1] === '[') {
        i = matchBalanced(masked, i + 1, '[', ']')
        continue
      }
      break
    }
    let end = i
    let parenDepth = 0
    let bracketDepth = 0
    while (end < masked.length) {
      const ch = masked[end]
      if (ch === '(') parenDepth++
      else if (ch === ')' && parenDepth > 0) parenDepth--
      else if (ch === '[') bracketDepth++
      else if (ch === ']' && bracketDepth > 0) bracketDepth--
      else if (parenDepth === 0 && bracketDepth === 0) {
        if (ch === '{') {
          end = matchBalanced(masked, end, '{', '}')
          break
        }
        if (ch === ';') {
          end++
          break
        }
      }
      end++
    }
    for (let k = start; k < end; k++) {
      if (chars[k] !== '\n') chars[k] = ' '
    }
    attrRe.lastIndex = end
  }
  return chars.join('')
}

function splitTopLevelArgs(argStr) {
  const parts = []
  let depthParen = 0
  let depthBracket = 0
  let depthBrace = 0
  let start = 0
  for (let i = 0; i < argStr.length; i++) {
    const ch = argStr[i]
    if (ch === '(') depthParen++
    else if (ch === ')') depthParen--
    else if (ch === '[') depthBracket++
    else if (ch === ']') depthBracket--
    else if (ch === '{') depthBrace++
    else if (ch === '}') depthBrace--
    else if (ch === ',' && depthParen === 0 && depthBracket === 0 && depthBrace === 0) {
      parts.push(argStr.slice(start, i))
      start = i + 1
    }
  }
  parts.push(argStr.slice(start))
  return parts
}

function parseNumericLiteral(token) {
  const cleaned = token.replace(/_?f(?:32|64)$/, '').replaceAll('_', '')
  if (!/^-?\d+(?:\.\d+)?$/.test(cleaned)) return null
  const value = Number(cleaned)
  return Number.isFinite(value) ? value : null
}

function extractLiteralsFromArg(expr) {
  const trimmed = expr.trim()
  if (!trimmed) return []
  const direct = parseNumericLiteral(trimmed)
  if (direct !== null) {
    return direct === 0 ? [] : [direct]
  }
  const scaledMatch = /^(?:crate::tokens::|exo_kit::)?scaled\(\s*(-?\d+(?:\.\d+)?(?:_?f(?:32|64))?)\s*\)$/.exec(trimmed)
  if (scaledMatch) {
    const v = parseNumericLiteral(scaledMatch[1])
    return v !== null && v !== 0 ? [v] : []
  }
  const found = []
  if (/\bif\b|\bmatch\b/.test(trimmed)) {
    const braceRe = /\{([^{}]+)\}/g
    let bm
    while ((bm = braceRe.exec(trimmed))) {
      for (const v of extractLiteralsFromArg(bm[1])) found.push(v)
    }
    const armRe = /=>\s*([^,{}]+)/g
    let am
    while ((am = armRe.exec(trimmed))) {
      for (const v of extractLiteralsFromArg(am[1])) found.push(v)
    }
    return found
  }
  const addSubRe = /(?:^|([+-]))\s*(-?\d+(?:\.\d+)?(?:_?f(?:32|64))?)\b/g
  let m
  while ((m = addSubRe.exec(trimmed))) {
    const idx = m.index
    const hasOp = Boolean(m[1])
    const before = trimmed.slice(0, idx).trimEnd()
    if (!hasOp && before.length > 0 && isIdentChar(before[before.length - 1])) continue
    if (before.endsWith('*') || before.endsWith('/') || before.endsWith('(') || before.endsWith('[')) continue
    const after = trimmed.slice(idx + m[0].length).trimStart()
    if (after.startsWith('*') || after.startsWith('/')) continue
    const v = parseNumericLiteral(m[2])
    if (v !== null && v !== 0) found.push(v)
  }
  return found
}

export function scanRustSource(src, opts = {}) {
  const includeTests = Boolean(opts.includeTests)
  const starts = buildLineStarts(src)
  const masked = maskRustTrivia(src)
  const code = includeTests ? masked : stripCfgTestItems(masked)
  const findings = []
  const callRe = /\.([a-z_][a-z0-9_]*)\s*\(/g
  let m
  while ((m = callRe.exec(code))) {
    const method = m[1]
    if (!SPACING_METHODS.has(method)) continue
    const prevIdx = m.index - 1
    if (prevIdx >= 0 && code[prevIdx] === '.') continue
    const openIdx = callRe.lastIndex - 1
    const closeEnd = matchBalanced(code, openIdx, '(', ')')
    const rawArgs = code.slice(openIdx + 1, closeEnd - 1)
    const trimmedArgs = rawArgs.trim()
    if (method === 'pt' && trimmedArgs.startsWith('[')) continue
    const args = splitTopLevelArgs(rawArgs)
    const values = []
    for (const arg of args) {
      values.push(...extractLiteralsFromArg(arg))
    }
    if (values.length > 0) {
      findings.push({
        line: lineAt(starts, m.index),
        method,
        values,
        snippet: src.slice(m.index, closeEnd).replace(/\s+/g, ' ').trim(),
      })
    }
  }
  return findings
}

function walkRustFiles(dir, out = []) {
  if (!existsSync(dir)) return out
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry)
    const st = statSync(full)
    if (st.isDirectory()) walkRustFiles(full, out)
    else if (entry.endsWith('.rs')) out.push(full)
  }
  return out
}

export function scanWorkspace(appRoot = APP_ROOT, opts = {}) {
  const crates = opts.crates ?? DEFAULT_CRATES
  const includeTests = Boolean(opts.includeTests)
  const cratesRoot = join(appRoot, 'native-ui', 'crates')
  const files = {}
  const details = {}
  const valueCounts = new Map()
  let total = 0

  for (const crate of crates) {
    const srcDir = join(cratesRoot, crate, 'src')
    const rsFiles = walkRustFiles(srcDir).sort()
    for (const abs of rsFiles) {
      const rel = relative(cratesRoot, abs).replaceAll('\\', '/')
      if (!includeTests && isTestOrProofFile(rel)) continue
      const text = readFileSync(abs, 'utf8')
      const findings = scanRustSource(text, { includeTests })
      if (findings.length > 0) {
        files[rel] = findings.length
        details[rel] = findings
        total += findings.length
        for (const f of findings) {
          for (const v of f.values) {
            const key = String(v)
            valueCounts.set(key, (valueCounts.get(key) ?? 0) + 1)
          }
        }
      }
    }
  }

  const sortedFiles = Object.fromEntries(Object.entries(files).sort((a, b) => a[0].localeCompare(b[0])))
  const topValues = [...valueCounts.entries()]
    .sort((a, b) => b[1] - a[1] || Number(a[0]) - Number(b[0]))
    .map(([value, count]) => ({ value: Number(value), count }))

  return {
    schemaVersion: 1,
    total,
    fileCount: Object.keys(sortedFiles).length,
    files: sortedFiles,
    topValues,
    details,
  }
}

export function buildBaseline(scan) {
  return {
    schemaVersion: 1,
    total: scan.total,
    files: scan.files,
  }
}

export function compareToBaseline(scan, baseline) {
  const baseFiles = baseline?.files ?? {}
  const regressions = []
  const improvements = []

  const allKeys = new Set([...Object.keys(baseFiles), ...Object.keys(scan.files)])
  for (const file of [...allKeys].sort()) {
    const prev = baseFiles[file] ?? 0
    const cur = scan.files[file] ?? 0
    if (cur > prev) {
      regressions.push({ file, baseline: prev, current: cur, delta: cur - prev })
    } else if (cur < prev) {
      improvements.push({ file, baseline: prev, current: cur, delta: cur - prev })
    }
  }

  return {
    ok: regressions.length === 0,
    total: scan.total,
    baselineTotal: baseline?.total ?? Object.values(baseFiles).reduce((a, b) => a + b, 0),
    regressions,
    improvements,
  }
}

export function classifyRoom(relPath) {
  const name = relPath.replaceAll('\\', '/')
  if (name.startsWith('exo-kit/')) return 'exo-kit'
  const base = name.slice(name.lastIndexOf('/') + 1)
  if (base.startsWith('discord')) return 'Discord'
  if (base.startsWith('music')) return 'Music'
  if (base.startsWith('library') || base.startsWith('game_')) return 'Library & Game Page'
  if (base.startsWith('captures')) return 'Captures'
  if (base.startsWith('settings')) return 'Settings'
  return 'Shell & Overlays'
}

export function formatMarkdownTable(scan) {
  const byRoom = new Map()
  const rows = Object.entries(scan.files).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
  for (const [file, count] of rows) {
    const room = classifyRoom(file)
    byRoom.set(room, (byRoom.get(room) ?? 0) + count)
  }
  const lines = [
    '| Room | Spacing literals |',
    '| --- | ---: |',
    ...[...byRoom.entries()]
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
      .map(([room, count]) => `| ${room} | ${count} |`),
    `| **Total** | **${scan.total}** |`,
    '',
    '| File | Room | Count |',
    '| --- | --- | ---: |',
    ...rows.map(([file, count]) => `| \`${file}\` | ${classifyRoom(file)} | ${count} |`),
  ]
  return lines.join('\n')
}

function parseCli(argv) {
  const opts = {
    root: APP_ROOT,
    baseline: DEFAULT_BASELINE,
    writeBaseline: false,
    table: false,
    json: false,
    verbose: false,
    includeTests: false,
  }
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]
    if (arg === '--root' && argv[i + 1]) opts.root = resolve(argv[++i])
    else if (arg === '--baseline' && argv[i + 1]) opts.baseline = resolve(argv[++i])
    else if (arg === '--write-baseline' || arg === '--update-baseline') opts.writeBaseline = true
    else if (arg === '--table') opts.table = true
    else if (arg === '--json') opts.json = true
    else if (arg === '--verbose') opts.verbose = true
    else if (arg === '--include-tests') opts.includeTests = true
    else throw new Error(`Unknown argument: ${arg}`)
  }
  return opts
}

function main() {
  const opts = parseCli(process.argv.slice(2))
  const scan = scanWorkspace(opts.root, { includeTests: opts.includeTests })

  if (opts.writeBaseline) {
    const base = buildBaseline(scan)
    writeFileSync(opts.baseline, `${JSON.stringify(base, null, 2)}\n`, 'utf8')
    process.stdout.write(`Wrote spacing baseline: ${scan.total} literals across ${scan.fileCount} files -> ${opts.baseline}\n`)
    return
  }

  if (opts.table) {
    process.stdout.write(`${formatMarkdownTable(scan)}\n`)
    return
  }

  if (opts.verbose) {
    for (const [file, items] of Object.entries(scan.details)) {
      process.stdout.write(`${file} (${items.length}):\n`)
      for (const item of items) {
        process.stdout.write(`  L${item.line}: ${item.snippet}\n`)
      }
    }
  }

  if (!existsSync(opts.baseline)) {
    const msg = `Spacing baseline missing: ${opts.baseline}. Run with --write-baseline to create it.\n`
    process.stderr.write(msg)
    process.exit(1)
  }

  const baseline = JSON.parse(readFileSync(opts.baseline, 'utf8'))
  const cmp = compareToBaseline(scan, baseline)

  if (opts.json) {
    process.stdout.write(`${JSON.stringify({ ...cmp, files: scan.files, topValues: scan.topValues }, null, 2)}\n`)
  } else if (cmp.ok) {
    const delta = cmp.total - cmp.baselineTotal
    const note = delta < 0 ? ` (${delta} below baseline; run --write-baseline to ratchet down)` : ''
    process.stdout.write(`Spacing ratchet ok: ${cmp.total} literals across ${scan.fileCount} files${note}\n`)
  } else {
    process.stderr.write(`Spacing ratchet failed: ${cmp.regressions.length} file(s) added spacing literals:\n`)
    for (const r of cmp.regressions) {
      process.stderr.write(`  ${r.file}: ${r.baseline} -> ${r.current} (+${r.delta})\n`)
      for (const item of scan.details[r.file] ?? []) {
        process.stderr.write(`    L${item.line}: ${item.snippet}\n`)
      }
    }
  }

  if (!cmp.ok) process.exit(1)
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main()
}
