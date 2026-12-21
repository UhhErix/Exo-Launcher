import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const TOOLS_DIR = dirname(fileURLToPath(import.meta.url))
const SCRIPT = join(TOOLS_DIR, 'measure-memory.ps1')

function runMeasure(args, extraEnv = {}) {
  return spawnSync('pwsh', ['-NoProfile', '-File', SCRIPT, ...args], {
    encoding: 'utf8',
    timeout: 60000,
    env: { ...process.env, ...extraEnv },
  })
}

test('PowerShell can compile the restart audio guard outside the host project', () => {
  const result = spawnSync('pwsh', ['-NoProfile', '-Command', `
    $ErrorActionPreference = 'Stop'
    Add-Type -CompilerOptions '/nullable:enable' -Path @(
      'ExoLauncher/Helpers/CoreAudioInterop.cs'
      'ExoLauncher/Services/DiscordHost/DiscordAudioBusy.cs'
      'tools/ExoRestartAudio.cs'
    )
    [ExoRestartAudio]::Capture([int[]]@())
  `], { cwd: dirname(TOOLS_DIR), encoding: 'utf8', timeout: 60000 })
  assert.equal(result.status, 0, result.stderr || result.stdout)
  assert.equal(result.stdout.trim(), 'idle')
})

test('measure-memory -Measure refuses to restart when a game is running', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-measure-game-'))
  try {
    const appDir = join(tmp, 'app')
    mkdirSync(appDir, { recursive: true })
    const res = runMeasure(
      ['-Measure', '-AppDir', appDir, '-DataDir', tmp, '-GameSignalName', 'Local\\ExoTest.None', '-VoiceSignalName', 'Local\\ExoTest.VoiceNone'],
      { EXO_MEASURE_FORCE_GAME_RUNNING: '1' },
    )
    assert.equal(res.status, 2)
    assert.match(res.stderr, /Refusing to restart Exo Launcher/i)
    assert.match(res.stderr, /game:/i)
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('measure-memory -Measure refuses to restart when a voice call is running', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-measure-voice-'))
  try {
    const appDir = join(tmp, 'app')
    mkdirSync(appDir, { recursive: true })
    const res = runMeasure(
      ['-Measure', '-AppDir', appDir, '-DataDir', tmp, '-GameSignalName', 'Local\\ExoTest.None', '-VoiceSignalName', 'Local\\ExoTest.VoiceNone'],
      { EXO_MEASURE_FORCE_VOICE_CALL: '1' },
    )
    assert.equal(res.status, 2)
    assert.match(res.stderr, /Refusing to restart Exo Launcher/i)
    assert.match(res.stderr, /voice:/i)
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('measure-memory detects live named EventWaitHandle game and voice signals', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-measure-evt-'))
  try {
    const appDir = join(tmp, 'app')
    mkdirSync(appDir, { recursive: true })
    const gameEvt = `Local\\ExoTestGame_${process.pid}_${Date.now()}`
    const voiceEvt = `Local\\ExoTestVoice_${process.pid}_${Date.now()}`
    const ps = `
      $g = [System.Threading.EventWaitHandle]::new($true, [System.Threading.EventResetMode]::ManualReset, '${gameEvt}')
      try {
        & '${SCRIPT.replaceAll("'", "''")}' -CheckGuardsOnly -AppDir '${appDir.replaceAll("'", "''")}' -DataDir '${tmp.replaceAll("'", "''")}' -GameSignalName '${gameEvt}' -VoiceSignalName '${voiceEvt}'
        exit $LASTEXITCODE
      } finally {
        $g.Dispose()
      }
    `
    const res = spawnSync('pwsh', ['-NoProfile', '-Command', ps], { encoding: 'utf8', timeout: 60000 })
    assert.equal(res.status, 2)
    const parsed = JSON.parse(res.stdout)
    assert.equal(parsed.SafeToRestart, false)
    assert.ok(parsed.Reasons.some(r => r.includes(gameEvt)))
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('measure-memory -CheckGuardsOnly succeeds cleanly when no game or voice call is signaled', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-measure-safe-'))
  try {
    const appDir = join(tmp, 'app')
    mkdirSync(appDir, { recursive: true })
    const res = runMeasure([
      '-CheckGuardsOnly',
      '-AppDir', appDir,
      '-DataDir', tmp,
      '-GameSignalName', `Local\\ExoTestSafeG_${process.pid}`,
      '-VoiceSignalName', `Local\\ExoTestSafeV_${process.pid}`,
    ])
    assert.equal(res.status, 0, res.stderr || res.stdout)
    const parsed = JSON.parse(res.stdout)
    assert.equal(parsed.SafeToRestart, true)
    assert.deepEqual(parsed.Reasons, [])
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})
