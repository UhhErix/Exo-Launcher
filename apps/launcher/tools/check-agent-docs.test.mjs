import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import test from 'node:test'
import {
  APP_ROOT,
  backticked,
  bytesOf,
  duplicateSkillBodies,
  enforcedRows,
  evaluate,
  gapRows,
  repoTokens,
  skillBody,
  stubTargets,
} from './check-agent-docs.mjs'

test('enforcedRows reads the table under the Enforced rules heading only', () => {
  const doc = [
    '# t',
    '| Rule | Enforced by |',
    '| --- | --- |',
    '| Not in the table | nope |',
    '',
    '## Enforced rules',
    '',
    '| Rule | Enforced by |',
    '| --- | --- |',
    '| No `Process.Kill` | `BannedSymbols.txt` |',
    '| Colours are tokens | Not enforced: `hex()` literals remain |',
    '',
    '## Stack',
    '| Rule | Enforced by |',
    '| --- | --- |',
    '| After the section | nope |',
  ].join('\n')
  const rows = enforcedRows(doc)
  assert.equal(rows.length, 2)
  assert.equal(rows[0].rule, 'No `Process.Kill`')
  assert.equal(rows[1].check, 'Not enforced: `hex()` literals remain')
  assert.equal(enforcedRows('# t\nno table').length, 0)
})

test('gapRows counts only rows that name a real gap', () => {
  const rows = [
    { rule: 'a', check: '`tools/x.mjs`' },
    { rule: 'b', check: 'Not enforced in Rust: `exo-capture`' },
    { rule: 'c', check: 'tests; no static Rust check covers every call site' },
    { rule: 'd', check: '`check-comments.mjs` does not scan `.rs`' },
  ]
  assert.deepEqual(gapRows(rows).map(row => row.rule), ['b', 'c', 'd'])
})

test('repoTokens keeps paths and drops commands, prose and generated names', () => {
  const text = [
    'Read `DESIGN.md` and `native-ui/crates/exo-kit/src/tokens.rs`.',
    'Run `node tools/check-contracts.mjs` and `pwsh -File tools\\swap-dev.ps1`.',
    'Not a path: `small | medium | large`, `%LOCALAPPDATA%\\ExoLauncher\\logs\\app.log`, `docs/RELEASE_<v>.md`, `16/`.',
  ].join('\n')
  assert.deepEqual(repoTokens(text), [
    'native-ui/crates/exo-kit/src/tokens.rs',
    'tools/check-contracts.mjs',
    'tools/swap-dev.ps1',
  ])
})

test('backticked skips empty spans and modules get a body without frontmatter', () => {
  assert.deepEqual(backticked('a `` b `c`'), ['c'])
  assert.equal(skillBody('---\nname: x\ndescription: y\n---\n\n# x\n\nBody.\n'), '# x\n\nBody.')
  assert.equal(skillBody('No frontmatter.\n'), 'No frontmatter.')
})

test('duplicateSkillBodies reports the same body in two roots and ignores distinct bodies', () => {
  const dir = path.join(APP_ROOT, 'tools', '__agent_docs_fixture__')
  const write = (file, body) => {
    fs.mkdirSync(path.dirname(path.join(APP_ROOT, file)), { recursive: true })
    fs.writeFileSync(path.join(APP_ROOT, file), body, 'utf8')
  }
  try {
    write('tools/__agent_docs_fixture__/a/SKILL.md', '---\nname: a\n---\n\n# a\n\nThis skill lives in `apps/launcher/.agents/skills/nope/SKILL.md`.\n')
    write('tools/__agent_docs_fixture__/b/SKILL.md', '---\nname: b\n---\n\n# a\n\nThis skill lives in `apps/launcher/.agents/skills/nope/SKILL.md`.\n')
    write('tools/__agent_docs_fixture__/c/SKILL.md', '---\nname: c\n---\n\n# c\n\nOther.\n')
    const files = ["tools/__agent_docs_fixture__/a/SKILL.md", "tools/__agent_docs_fixture__/b/SKILL.md", "tools/__agent_docs_fixture__/c/SKILL.md"]
    const copies = duplicateSkillBodies(files)
    assert.equal(copies.length, 1)
    assert.equal(copies[0].length, 2)
    assert.deepEqual(stubTargets(['tools/__agent_docs_fixture__/a/SKILL.md']), [
      'tools/__agent_docs_fixture__/a/SKILL.md points at apps/launcher/.agents/skills/nope/SKILL.md, not apps/launcher/.agents/skills/a/SKILL.md',
    ])
  } finally {
    fs.rmSync(dir, { recursive: true, force: true })
  }
})

test('evaluate fails on growth and passes at the baseline', () => {
  const baseline = { notEnforcedRows: 7, hexLiterals: 53, totalBytes: 100, bytes: { 'a.md': 100 } }
  const actual = { notEnforcedRows: 8, hexLiterals: 54, totalBytes: 101, bytes: { 'a.md': 101 } }
  const problems = evaluate(actual, baseline)
  assert.equal(problems.length, 4)
  assert.match(problems[0], /not-enforced rows grew/)
  assert.match(problems[1], /hex\(\) literals/)
  assert.match(problems[2], /a\.md grew/)
  assert.match(problems[3], /agent text grew/)
  assert.deepEqual(evaluate(baseline, baseline), [])
  assert.match(evaluate({ ...baseline, bytes: {} }, baseline).join('\n'), /no longer exists/)
})

test('bytesOf sums the files it is given', () => {
  const result = bytesOf(['AGENTS.md', 'DESIGN.md'])
  assert.ok(result.total > 1000)
  assert.equal(result.total, result.perFile['AGENTS.md'] + result.perFile['DESIGN.md'])
})