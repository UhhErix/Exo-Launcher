import { test } from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  parseBoard,
  errorLines,
  parseGitStatus,
  buildLauncherGates,
  selectGates,
  classifyChangedFiles,
  formatFailureMessage,
} from './exo.mjs'
import {
  parseCompiledTestExecutables,
  parseTestSummary,
  runPool,
} from './run-rust-tests.mjs'

const TOOLS_DIR = dirname(fileURLToPath(import.meta.url))

test('board rows carry their tier and drop the header and rule', () => {
  const md = '## Tier 1: biggest\n\n| ID | Idea | Owner | Status |\n| --- | --- | --- | --- |\n| O6 | Glass | launcher | doing (x) |\n\n## Tier 2: next\n| L9 | Thing | browser | todo |\n'
  assert.deepEqual(parseBoard(md), [
    { id: 'O6', idea: 'Glass', owner: 'launcher', status: 'doing (x)', tier: 1 },
    { id: 'L9', idea: 'Thing', owner: 'browser', status: 'todo', tier: 2 },
  ])
})

test('error lines keep failures and drop warnings, capped', () => {
  const out = 'ok\nwarning CS1: meh\nsrc/a.ts(3,1): error TS2322: bad\n  failed: 2\nfailed: 0\n' + 'error x\n'.repeat(20)
  const lines = errorLines(out, 5)
  assert.equal(lines.length, 5)
  assert.equal(lines[0], 'src/a.ts(3,1): error TS2322: bad')
  assert.equal(lines[1], 'failed: 2')
  assert.ok(!lines.some(l => /warning/.test(l)))
})

test('git porcelain v2 gives branch, head, ahead, behind and dirty count', () => {
  const s = '# branch.oid 0123456789abcdef\n# branch.head launcher/batch1\n# branch.upstream source/x\n# branch.ab +3 -1\n1 .M N... 1 1 1 a b f.ts\n? new.txt\n'
  assert.deepEqual(parseGitStatus(s), { branch: 'launcher/batch1', head: '01234567', ahead: 3, behind: 1, dirty: 2 })
})

test('buildLauncherGates puts fast gates before heavy Rust and host gates', () => {
  const gates = buildLauncherGates()
  const names = gates.map(g => g.name)
  assert.deepEqual(names, [
    'fmt',
    'comments',
    'contracts',
    'icons',
    'tools',
    'clippy',
    'rust-test',
    'host-build',
    'host-test',
    'deps-security',
  ])
  assert.match(gates.find(g => g.name === 'clippy').cmd, /-D warnings/)
  assert.match(gates.find(g => g.name === 'rust-test').cmd, /run-rust-tests\.mjs/)
  assert.match(buildLauncherGates(undefined, { serial: true }).find(g => g.name === 'rust-test').cmd, /cargo test --workspace --locked/)
})

test('selectGates filters by preset, only, skip, changedFiles, and rejects unknown names', () => {
  const all = buildLauncherGates()
  assert.deepEqual(selectGates(all, { preset: 'fast' }).map(g => g.name), ['fmt', 'comments', 'contracts', 'icons', 'tools'])
  assert.deepEqual(selectGates(all, { only: ['clippy', 'fmt'] }).map(g => g.name), ['fmt', 'clippy'])
  assert.deepEqual(selectGates(all, { preset: 'rust', skip: ['rust-test'] }).map(g => g.name), ['fmt', 'comments', 'contracts', 'icons', 'tools', 'clippy'])
  assert.deepEqual(
    selectGates(all, { changedFiles: ['apps/launcher/ExoLauncher/Program.cs'] }).map(g => g.name),
    ['comments', 'contracts', 'icons', 'tools', 'host-build', 'host-test', 'deps-security'],
  )
  assert.deepEqual(
    selectGates(all, { changedFiles: ['apps/launcher/native-ui/crates/exo-ui/src/main.rs'] }).map(g => g.name),
    ['fmt', 'comments', 'contracts', 'icons', 'tools', 'clippy', 'rust-test'],
  )
  assert.throws(() => selectGates(all, { only: ['nonexistent'] }), /unknown gate/)
  assert.throws(() => selectGates(all, { skip: ['nonexistent'] }), /unknown gate/)
})

test('classifyChangedFiles routes contract changes to both Rust and host', () => {
  assert.deepEqual(classifyChangedFiles(['apps/launcher/contracts/host-v1.json']), { rust: true, host: true })
  assert.deepEqual(classifyChangedFiles(['apps/launcher/docs/README.md']), { rust: false, host: false })
})

test('quick isolates working edits from branch history and sees both sides of a staged move', () => {
  const root = mkdtempSync(join(tmpdir(), 'exo quick '))
  const app = join(root, 'apps', 'launcher')
  const git = (...args) => execFileSync('git', [
    '-c', 'user.name=Fixture', '-c', 'user.email=test@example.invalid',
    '-c', 'commit.gpgSign=false', '-c', `core.hooksPath=${join(root, 'no-hooks')}`,
    ...args,
  ], { cwd: root, stdio: 'pipe' })
  const plan = () => JSON.parse(execFileSync(process.execPath, [join(TOOLS_DIR, 'exo.mjs'), 'quick', app, '--list'], { encoding: 'utf8' }))
  try {
    mkdirSync(join(app, 'native-ui'), { recursive: true })
    mkdirSync(join(app, 'ExoLauncher'), { recursive: true })
    git('init', '-q')
    writeFileSync(join(root, '.gitignore'), 'ignored.rs')
    writeFileSync(join(app, 'native-ui/Cargo.toml'), '[workspace]')
    writeFileSync(join(app, 'ExoLauncher/ExoLauncher.csproj'), '<Project />')
    writeFileSync(join(app, 'ExoLauncher/Host.cs'), 'class Host {}')
    git('add', '.')
    git('commit', '-qm', 'base')
    git('update-ref', 'refs/remotes/origin/main', 'HEAD')
    writeFileSync(join(app, 'native-ui/old.rs'), 'fn old() {}')
    git('add', '.')
    git('commit', '-qm', 'already reviewed')
    writeFileSync(join(app, 'native-ui/ignored.rs'), 'ignored')
    assert.equal(plan().list.length, 0)

    git('mv', 'apps/launcher/ExoLauncher/Host.cs', 'apps/launcher/notes.md')
    const moved = plan()
    assert.ok(moved.pending.includes('host-test'))
    assert.ok(!moved.pending.includes('rust-test'))
    writeFileSync(join(app, 'native-ui/新 file.rs'), 'fn new_file() {}')
    writeFileSync(join(app, 'ExoLauncher/ExoLauncher.csproj'), '<Project></Project>')
    const mixed = plan()
    assert.equal(mixed.changed, 4)
    assert.ok(mixed.list.some(g => g.name === 'fmt'))
    assert.ok(mixed.pending.includes('rust-test'))
    assert.ok(!mixed.list.some(g => /cargo (?:test|build|clippy)|dotnet /.test(g.cmd)))
  } finally {
    rmSync(root, { recursive: true, force: true })
  }
})

test('exo gates stops at the first failing gate with a clear error message', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-gates-fail-'))
  try {
    writeFileSync(join(tmp, 'exo.json'), JSON.stringify({
      gates: [
        { name: 'first', cmd: 'node -e "process.exit(0)"' },
        { name: 'second', cmd: 'node -e "console.error(\'error: boom\'); process.exit(3)"' },
        { name: 'third', cmd: 'node -e "console.log(\'should-not-run\')"' },
      ],
    }))
    const res = spawnSync(process.execPath, [join(TOOLS_DIR, 'exo.mjs'), 'gates', tmp], { encoding: 'utf8' })
    assert.equal(res.status, 1)
    assert.match(res.stderr, /Gate 'second' failed \(exit 3/)
    assert.match(res.stderr, /error: boom/)
    const parsed = JSON.parse(res.stdout)
    assert.equal(parsed.ok, false)
    assert.equal(parsed.failedGate, 'second')
    assert.equal(parsed.steps.length, 2)
    assert.equal(parsed.steps[0].ok, true)
    assert.equal(parsed.steps[1].ok, false)
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('formatFailureMessage includes gate name, exit code, cmd and errors', () => {
  const msg = formatFailureMessage({ name: 'clippy', cmd: 'cargo clippy' }, 101, 1500, ['error: unused'])
  assert.match(msg, /Gate 'clippy' failed \(exit 101, 1\.50s\): cargo clippy/)
  assert.match(msg, /error: unused/)
})

test('run-rust-tests parses cargo json test executables and runs pool with bounded concurrency', async () => {
  const jsonLines = [
    JSON.stringify({ reason: 'compiler-artifact', package_id: 'path+file:///C:/repo/crates/exo-ui#0.1.0', target: { name: 'exo-ui', kind: ['bin'] }, profile: { test: true }, executable: '/tmp/exo-ui.exe' }),
    JSON.stringify({ reason: 'compiler-artifact', package_id: 'exo-rpc 0.1.0', target: { name: 'exo-rpc', kind: ['lib'] }, profile: { test: false }, executable: '/tmp/not-a-test.exe' }),
    JSON.stringify({ reason: 'compiler-artifact', package_id: 'exo-rpc 0.1.0', target: { name: 'v4_proptests', kind: ['test'] }, profile: { test: true }, executable: '/tmp/v4_proptests.exe' }),
  ].join('\n')
  const bins = parseCompiledTestExecutables(jsonLines)
  assert.equal(bins.length, 2)
  assert.equal(bins[0].name, 'exo-ui:exo-ui')
  assert.equal(bins[0].executable, '/tmp/exo-ui.exe')
  assert.equal(bins[1].name, 'exo-rpc:v4_proptests')
  assert.equal(bins[1].executable, '/tmp/v4_proptests.exe')

  assert.deepEqual(
    parseTestSummary('test result: ok. 12 passed; 0 failed; 2 ignored; 0 measured\ntest result: ok. 5 passed; 1 failed; 0 ignored'),
    { passed: 17, failed: 1, ignored: 2 },
  )

  let active = 0
  let maxActive = 0
  const out = await runPool([1, 2, 3, 4, 5], 2, async n => {
    active++
    maxActive = Math.max(maxActive, active)
    await new Promise(r => setTimeout(r, 15))
    active--
    return n * 10
  })
  assert.deepEqual(out, [10, 20, 30, 40, 50])
  assert.ok(maxActive <= 2)
})
