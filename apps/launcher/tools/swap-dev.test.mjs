import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { once } from 'node:events'
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const TOOLS_DIR = dirname(fileURLToPath(import.meta.url))
const SCRIPT = join(TOOLS_DIR, 'swap-dev.ps1')

function seedDir(dir, contentTag) {
  mkdirSync(dir, { recursive: true })
  writeFileSync(join(dir, 'ExoLauncher.exe'), `HOST-${contentTag}`)
  writeFileSync(join(dir, 'ExoLauncher.dll'), `DLL-${contentTag}`)
  writeFileSync(join(dir, 'exo-ui.exe'), `UI-${contentTag}`)
}

function runSwap(args, extraEnv = {}) {
  return spawnSync('pwsh', ['-NoProfile', '-File', SCRIPT, ...args], {
    encoding: 'utf8',
    timeout: 60000,
    env: { ...process.env, ...extraEnv },
  })
}

test('swap-dev prints swapped files, sizes, backup folder, and never bare True', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-swap-test-'))
  try {
    const pub = join(tmp, 'publish')
    const app = join(tmp, 'install', 'app')
    const nativeUi = join(tmp, 'exo-ui-new.exe')
    seedDir(app, 'old')
    seedDir(pub, 'new')
    writeFileSync(nativeUi, 'UI-NEW-RELEASE-BINARY-PAYLOAD')

    const res = runSwap(['-PublishDir', pub, '-AppDir', app, '-NativeUiPath', nativeUi])
    assert.equal(res.status, 0, res.stderr || res.stdout)
    assert.doesNotMatch(res.stdout.trim(), /^True$/i)
    assert.match(res.stdout, /Swapped Exo Launcher into:/)
    assert.match(res.stdout, /Backup folder:.*app\.previous-dev-/)
    assert.match(res.stdout, /ExoLauncher\.exe/)
    assert.match(res.stdout, /exo-ui\.exe/)
    assert.match(res.stdout, /\[updated\]/)
    assert.equal(readFileSync(join(app, 'exo-ui.exe'), 'utf8'), 'UI-NEW-RELEASE-BINARY-PAYLOAD')
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('swap-dev keeps the published UI and the newest rollback, archives older builds and leaves other swaps alone', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-swap-archive-'))
  try {
    const pub = join(tmp, 'publish')
    const root = join(tmp, 'ExoLauncher')
    const app = join(root, 'app')
    const older = 'app.previous-dev-' + 'a'.repeat(32)
    const other = join(root, 'app.incoming-dev-' + 'b'.repeat(32))
    seedDir(app, 'current')
    seedDir(pub, 'next')
    seedDir(join(root, older), 'older')
    seedDir(other, 'another')
    seedDir(join(root, 'app.previous-dev-custom'), 'custom')

    const res = runSwap(['-PublishDir', pub, '-AppDir', app], { LOCALAPPDATA: tmp })
    assert.equal(res.status, 0, res.stderr || res.stdout)
    const previous = res.stdout.match(/Backup folder: ([^\r\n]+)/)?.[1]
    assert.ok(previous)
    assert.equal(readFileSync(join(app, 'exo-ui.exe'), 'utf8'), 'UI-next')
    assert.equal(readFileSync(join(previous, 'ExoLauncher.exe'), 'utf8'), 'HOST-current')
    assert.equal(readFileSync(join(tmp, 'ExoLauncher-backups', older, 'ExoLauncher.exe'), 'utf8'), 'HOST-older')
    assert.equal(readFileSync(join(other, 'ExoLauncher.exe'), 'utf8'), 'HOST-another')
    assert.equal(readFileSync(join(root, 'app.previous-dev-custom', 'ExoLauncher.exe'), 'utf8'), 'HOST-custom')
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('swap-dev asks a tray UI to exit for an update and leaves a different install running', async () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-tray-'))
  const app = join(tmp, 'app')
  const other = join(tmp, 'other')
  const pub = join(tmp, 'publish')
  const fixtures = []
  try {
    seedDir(app, 'old')
    seedDir(pub, 'new')
    mkdirSync(other)
    const src = join(tmp, 'Window.cs')
    writeFileSync(src, `
      using System;
      using System.IO;
      using System.Windows.Forms;
      class Window : Form {
        protected override void WndProc(ref Message m) {
          if (m.Msg == 0x10) { Hide(); return; }
          if (m.Msg == 0x16 && m.WParam != IntPtr.Zero && (m.LParam.ToInt64() & 1) != 0) {
            File.WriteAllText(Environment.GetCommandLineArgs()[1], "update");
            Application.ExitThread();
            return;
          }
          base.WndProc(ref m);
        }
        [STAThread] static void Main() {
          var form = new Window();
          var handle = form.Handle;
          form.BeginInvoke(new Action(() => Console.WriteLine("ready")));
          System.Threading.ThreadPool.QueueUserWorkItem(_ => {
            Console.ReadLine();
            if (form.IsHandleCreated) form.BeginInvoke(new Action(Application.ExitThread));
          });
          Application.Run();
        }
      }`)
    const csc = join(process.env.SystemRoot, 'Microsoft.NET', 'Framework64', 'v4.0.30319', 'csc.exe')
    const exe = join(app, 'exo-ui.exe')
    const build = spawnSync(csc, ['/nologo', '/target:winexe', '/r:System.Windows.Forms.dll', `/out:${exe}`, src], { encoding: 'utf8' })
    assert.equal(build.status, 0, build.stderr || build.stdout)
    copyFileSync(exe, join(other, 'exo-ui.exe'))
    for (const dir of [app, other]) {
      const child = spawn(join(dir, 'exo-ui.exe'), [join(tmp, dir === app ? 'quit' : 'other-quit')], { cwd: tmp, windowsHide: true })
      const exited = once(child, 'exit')
      fixtures.push({ child, exited })
      const ready = await Promise.race([once(child.stdout, 'data'), exited])
      assert.equal(String(ready[0]).trim(), 'ready')
    }
    const args = ['-PublishDir', pub, '-AppDir', app]
    const blocked = runSwap(args, { EXO_MEASURE_FORCE_VOICE_CALL: '1' })
    assert.equal(blocked.status, 2, blocked.stderr)
    assert.ok(!existsSync(join(tmp, 'quit')))
    const res = runSwap(args)
    assert.equal(res.status, 0, res.stderr || res.stdout)
    assert.equal(readFileSync(join(tmp, 'quit'), 'utf8'), 'update')
    assert.equal(readFileSync(exe, 'utf8'), 'UI-new')
    assert.ok(!existsSync(join(tmp, 'other-quit')))
  } finally {
    for (const { child, exited } of fixtures) {
      child.stdin.end()
      await exited
    }
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('swap-dev rejects a publish with no UI before touching the installed host', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-swap-no-ui-'))
  try {
    const pub = join(tmp, 'publish')
    const app = join(tmp, 'install', 'app')
    seedDir(app, 'working')
    mkdirSync(pub)
    writeFileSync(join(pub, 'ExoLauncher.exe'), 'HOST-new')
    const res = runSwap(['-PublishDir', pub, '-AppDir', app, '-Force'])
    assert.notEqual(res.status, 0)
    assert.match(res.stderr, /missing exo-ui\.exe/i)
    assert.equal(readFileSync(join(app, 'ExoLauncher.exe'), 'utf8'), 'HOST-working')
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('swap-dev rechecks call safety before closing or replacing the app, even with Force', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-swap-call-'))
  try {
    const pub = join(tmp, 'publish')
    const app = join(tmp, 'install', 'app')
    seedDir(app, 'old')
    seedDir(pub, 'new')
    const res = runSwap(['-PublishDir', pub, '-AppDir', app, '-NativeUiPath', join(pub, 'exo-ui.exe'), '-Force'], {
      EXO_MEASURE_FORCE_VOICE_CALL: '1',
    })
    assert.equal(res.status, 2)
    assert.match(res.stderr, /Restart blocked:.*voice:/i)
    assert.equal(readFileSync(join(app, 'exo-ui.exe'), 'utf8'), 'UI-old')
    assert.equal(readFileSync(join(app, 'ExoLauncher.exe'), 'utf8'), 'HOST-old')
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('swap-dev exits non-zero with reason when staged files are identical to installed app', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-swap-noop-'))
  try {
    const pub = join(tmp, 'publish')
    const app = join(tmp, 'install', 'app')
    seedDir(app, 'same')
    seedDir(pub, 'same')

    const res = runSwap(['-PublishDir', pub, '-AppDir', app, '-NativeUiPath', join(tmp, 'missing-ui.exe')])
    assert.equal(res.status, 2)
    assert.match(res.stderr, /no files changed/i)

    const forced = runSwap(['-PublishDir', pub, '-AppDir', app, '-NativeUiPath', join(tmp, 'missing-ui.exe'), '-Force'])
    assert.equal(forced.status, 0, forced.stderr || forced.stdout)
    assert.match(forced.stdout, /Swapped Exo Launcher into:/)
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('swap-dev exits non-zero when ExoLauncher.exe is missing', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-swap-missing-'))
  try {
    const pub = join(tmp, 'publish')
    const app = join(tmp, 'install', 'app')
    seedDir(app, 'old')
    mkdirSync(pub, { recursive: true })

    const res = runSwap(['-PublishDir', pub, '-AppDir', app])
    assert.notEqual(res.status, 0)
    assert.match(res.stderr, /publish output is missing ExoLauncher\.exe/)
    assert.equal(existsSync(join(app, 'ExoLauncher.exe')), true)
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})
