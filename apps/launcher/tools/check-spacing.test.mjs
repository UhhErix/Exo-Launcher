import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  buildBaseline,
  classifyRoom,
  compareToBaseline,
  formatMarkdownTable,
  isTestOrProofFile,
  scanRustSource,
  scanWorkspace,
} from './check-spacing.mjs'

const TOOLS_DIR = dirname(fileURLToPath(import.meta.url))

test('scanRustSource flags raw spacing literals and accepts tokens, helpers, zero resets, and shape points', () => {
  const src = `
    fn good(vw: f32) -> El {
      col()
        .px(room_gutter(vw))
        .pt(TOP_BAR_ROOM_INSET)
        .gap(SPACE_16)
        .py(0.0)
        .pb(if first { 0.0 } else { SECTION_GAP })
        .padding(PAGE_X * 0.6)
        .child(Shape::new().pt([0.0, 12.0]))
    }

    fn bad(compact: bool) -> El {
      col()
        .gap(8.0)
        .px(12.0)
        .pt(BAR_CLEAR + 16.0)
        .pb(scaled(24.0))
        .py(if compact { 6.0 } else { 10.0 })
        .body_padding(INSET_X, 14.0)
    }
  `
  const findings = scanRustSource(src)
  assert.equal(findings.length, 6)
  assert.deepEqual(
    findings.map(f => [f.method, f.values]),
    [
      ['gap', [8]],
      ['px', [12]],
      ['pt', [16]],
      ['pb', [24]],
      ['py', [6, 10]],
      ['body_padding', [14]],
    ],
  )
})

test('scanRustSource ignores comments, string literals, raw strings, and cfg(test) items anywhere in file', () => {
  const src = `
    #[cfg(test)]
    fn test_helper() -> El {
      col().gap(99.0).px(88.0)
    }

    fn production() -> El {
      let _s = ".gap(12.0) .px(16.0)";
      let _r = r#".padding(24.0)"#;
      col().gap(8.0)
    }

    #[cfg(test)]
    mod tests {
      fn sample() -> El {
        row().gap(44.0)
      }
    }
  `
  const prod = scanRustSource(src)
  assert.equal(prod.length, 1)
  assert.deepEqual(prod[0].values, [8])

  const all = scanRustSource(src, { includeTests: true })
  assert.equal(all.length, 4)
})

test('isTestOrProofFile excludes proof, test, proptest, and generated icon files', () => {
  assert.equal(isTestOrProofFile('exo-kit/src/kit_proof.rs'), true)
  assert.equal(isTestOrProofFile('exo-ui/src/shell_proof.rs'), true)
  assert.equal(isTestOrProofFile('exo-ui/src/music_host_tests.rs'), true)
  assert.equal(isTestOrProofFile('exo-ui/src/v4_proptests.rs'), true)
  assert.equal(isTestOrProofFile('exo-kit/src/icons/generated.rs'), true)
  assert.equal(isTestOrProofFile('exo-ui/src/library.rs'), false)
  assert.equal(isTestOrProofFile('exo-kit/src/layout.rs'), false)
})

test('compareToBaseline fails only on regressions and reports improvements', () => {
  const base = buildBaseline({
    total: 10,
    files: {
      'exo-ui/src/a.rs': 6,
      'exo-ui/src/b.rs': 4,
    },
  })

  const improved = compareToBaseline(
    { total: 7, files: { 'exo-ui/src/a.rs': 5, 'exo-ui/src/b.rs': 2 } },
    base,
  )
  assert.equal(improved.ok, true)
  assert.equal(improved.improvements.length, 2)
  assert.equal(improved.regressions.length, 0)

  const regressed = compareToBaseline(
    { total: 12, files: { 'exo-ui/src/a.rs': 7, 'exo-ui/src/b.rs': 4, 'exo-ui/src/c.rs': 1 } },
    base,
  )
  assert.equal(regressed.ok, false)
  assert.deepEqual(
    regressed.regressions.map(r => [r.file, r.delta]),
    [
      ['exo-ui/src/a.rs', 1],
      ['exo-ui/src/c.rs', 1],
    ],
  )
})

test('scanWorkspace, formatMarkdownTable, and CLI gate enforce baseline ratchet', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-spacing-test-'))
  try {
    const uiDir = join(tmp, 'native-ui', 'crates', 'exo-ui', 'src')
    const kitDir = join(tmp, 'native-ui', 'crates', 'exo-kit', 'src')
    mkdirSync(uiDir, { recursive: true })
    mkdirSync(kitDir, { recursive: true })
    writeFileSync(join(uiDir, 'library.rs'), 'fn v() { col().gap(12.0).px(SPACE_16); }\n')
    writeFileSync(join(uiDir, 'library_proof.rs'), 'fn p() { col().gap(99.0); }\n')
    writeFileSync(join(kitDir, 'layout.rs'), 'fn l() { row().gap(8.0); }\n')

    const scan = scanWorkspace(tmp)
    assert.equal(scan.total, 2)
    assert.equal(scan.files['exo-ui/src/library.rs'], 1)
    assert.equal(scan.files['exo-kit/src/layout.rs'], 1)
    assert.equal(scan.files['exo-ui/src/library_proof.rs'], undefined)

    const md = formatMarkdownTable(scan)
    assert.match(md, /\| Library & Game Page \| 1 \|/)
    assert.match(md, /\| exo-kit \| 1 \|/)
    assert.equal(classifyRoom('exo-ui/src/discord_chat.rs'), 'Discord')
    assert.equal(classifyRoom('exo-ui/src/music_pages.rs'), 'Music')
    assert.equal(classifyRoom('exo-ui/src/settings_shell.rs'), 'Settings')
    assert.equal(classifyRoom('exo-ui/src/captures_view.rs'), 'Captures')

    const baseFile = join(tmp, 'spacing-baseline.json')
    const writeRes = spawnSync(
      process.execPath,
      [join(TOOLS_DIR, 'check-spacing.mjs'), '--root', tmp, '--write-baseline', '--baseline', baseFile],
      { encoding: 'utf8' },
    )
    assert.equal(writeRes.status, 0, writeRes.stderr)

    const passRes = spawnSync(
      process.execPath,
      [join(TOOLS_DIR, 'check-spacing.mjs'), '--root', tmp, '--baseline', baseFile],
      { encoding: 'utf8' },
    )
    assert.equal(passRes.status, 0, passRes.stderr)
    assert.match(passRes.stdout, /Spacing ratchet ok/)

    const badBase = join(tmp, 'strict-baseline.json')
    writeFileSync(badBase, JSON.stringify({ schemaVersion: 1, total: 0, files: {} }))
    const failRes = spawnSync(
      process.execPath,
      [join(TOOLS_DIR, 'check-spacing.mjs'), '--root', tmp, '--baseline', badBase],
      { encoding: 'utf8' },
    )
    assert.equal(failRes.status, 1)
    assert.match(failRes.stderr, /Spacing ratchet failed/)
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})
