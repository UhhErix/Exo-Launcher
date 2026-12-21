import { createHash } from 'node:crypto'
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { copyFileSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync, existsSync, mkdirSync, utimesSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const TOOLS_DIR = dirname(fileURLToPath(import.meta.url))
const LAUNCHER_DIR = resolve(TOOLS_DIR, '..')
const SCRIPT = join(TOOLS_DIR, 'Build-Exo.ps1')

function runBuildExo(args, cwd = LAUNCHER_DIR, script = SCRIPT) {
  return spawnSync('pwsh', ['-NoProfile', '-File', script, ...args], {
    cwd,
    encoding: 'utf8',
    timeout: 60000,
  })
}

test('dev publishes the host and UI through the non-dry-run path', () => {
  const tmp = realpathSync.native(mkdtempSync(join(tmpdir(), 'exo-build-publish-')))
  try {
    const launcher = join(tmp, 'checkout', 'apps', 'launcher')
    const script = join(launcher, 'tools', 'Build-Exo.ps1')
    mkdirSync(dirname(script), { recursive: true })
    copyFileSync(SCRIPT, script)
    copyFileSync(join(LAUNCHER_DIR, 'VERSION'), join(launcher, 'VERSION'))

    const oldRoot = join(launcher, 'ExoLauncher', 'wwwroot')
    mkdirSync(oldRoot, { recursive: true })
    writeFileSync(join(oldRoot, 'changelog.gz'), 'stale web output')
    const cache = join(tmp, 'cache')
    const report = join(tmp, 'report.json')
    const args = ['-Mode', 'dev', '-IsolatedTarget', '-CacheDir', cache, '-JsonReport', report]
    const plan = runBuildExo([...args, '-DryRun'], launcher, script)
    assert.equal(plan.status, 0, plan.stderr || plan.stdout)
    const { layers } = JSON.parse(readFileSync(report, 'utf8'))
    assert.equal(Object.hasOwn(layers, 'web'), false)
    const seal = (layer, dir, entries) => {
      const digest = createHash('sha256')
      for (const name of entries.sort()) {
        const bytes = readFileSync(join(dir, name))
        const length = Buffer.alloc(8)
        length.writeBigUInt64LE(BigInt(bytes.length))
        digest.update('F:' + name.toLowerCase() + '\0').update(length).update(bytes).update('\0')
      }
      writeFileSync(join(dir, '.complete'), layers[layer].hash + ':' + digest.digest('hex'))
    }
    const seed = (layer, files) => {
      const dir = join(cache, 'layers', layer, layers[layer].hash)
      for (const entry of files) {
        const path = join(dir, entry)
        mkdirSync(dirname(path), { recursive: true })
        writeFileSync(path, 'fixture ' + entry)
      }
      seal(layer, dir, files)
      return dir
    }
    const native = seed('native-release', ['exo-ui.exe'])
    seed('steam-ipc', ['ExoLauncher.SteamIpc.exe'])
    const host = seed('host', ['payload/ExoLauncher.exe'])
    const corelib = spawnSync('pwsh', ['-NoProfile', '-Command', '[object].Assembly.Location'], { encoding: 'utf8' })
    assert.equal(corelib.status, 0, corelib.stderr)
    copyFileSync(corelib.stdout.trim(), join(host, 'payload', 'ExoLauncher.dll'))

    seal('host', host, ['payload/ExoLauncher.exe', 'payload/ExoLauncher.dll'])
    const built = runBuildExo(args, launcher, script)
    assert.equal(built.status, 0, built.stderr + built.stdout)
    assert.match(built.stdout, /Exo One-Shot Pipeline complete/)
    const publish = join(launcher, 'ExoLauncher', 'bin', 'x64', 'Release', 'net11.0-windows10.0.26100.0', 'win-x64', 'publish')
    const verifyReport = () => {
      const result = JSON.parse(readFileSync(report, 'utf8'))
      assert.equal(result.dryRun, false)
      assert.equal(result.publishDir, publish)
      assert.match(result.sourceRevision, /^(?:unversioned|[0-9a-f]{40})$/)
      const files = ['ExoLauncher.exe', 'ExoLauncher.dll', 'exo-ui.exe', 'steam-ipc/ExoLauncher.SteamIpc.exe']
      assert.deepEqual(result.artifacts, files.map(file => {
        const bytes = readFileSync(join(publish, file))
        return { file, bytes: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex') }
      }))
    }
    verifyReport()
    assert.deepEqual(readdirSync(publish).sort(), ['ExoLauncher.dll', 'ExoLauncher.exe', 'exo-ui.exe', 'steam-ipc'])

    const intact = runBuildExo([...args, '-DryRun'], launcher, script)
    assert.equal(intact.status, 0, intact.stderr + intact.stdout)
    assert.equal(JSON.parse(readFileSync(report, 'utf8')).layers.host.status, 'local-hit')
    const extra = join(publish, 'untracked.dll')
    writeFileSync(extra, 'not part of the host')
    const localUi = join(launcher, 'native-ui', 'target', 'release', 'exo-ui.exe')
    const cachedUi = join(native, 'exo-ui.exe')
    const original = readFileSync(cachedUi)
    const corrupt = Buffer.alloc(original.length, 1)
    writeFileSync(localUi, corrupt)
    writeFileSync(join(publish, 'exo-ui.exe'), corrupt)
    const recovered = runBuildExo(args, launcher, script)
    assert.equal(recovered.status, 0, recovered.stderr + recovered.stdout)
    assert.equal(JSON.parse(readFileSync(report, 'utf8')).layers['native-release'].status, 'cache-hit')
    assert.equal(JSON.parse(readFileSync(report, 'utf8')).layers.host.status, 'cache-hit')
    assert.equal(existsSync(extra), false)
    verifyReport()
    assert.deepEqual(readFileSync(join(publish, 'exo-ui.exe')), original)

    writeFileSync(localUi, corrupt)
    writeFileSync(cachedUi, corrupt)
    writeFileSync(join(host, 'payload', 'unexpected.dll'), 'unexpected')
    writeFileSync(join(publish, 'ExoLauncher.dll'), '')
    const rejected = runBuildExo([...args, '-DryRun'], launcher, script)
    assert.equal(rejected.status, 0, rejected.stderr + rejected.stdout)
    const planAfterDamage = JSON.parse(readFileSync(report, 'utf8')).layers
    assert.equal(planAfterDamage['native-release'].status, 'miss')
    assert.equal(planAfterDamage.host.status, 'miss')
    assert.equal(planAfterDamage['steam-ipc'].status, 'local-hit')
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('dry-run produces deterministic content hashes and valid JSON report with zero writes', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-build-test-'))
  try {
    const r1Path = join(tmp, 'r1.json')
    const r2Path = join(tmp, 'r2.json')
    const cacheDir = join(tmp, 'empty-cache')

    const res1 = runBuildExo(['-DryRun', '-CacheDir', cacheDir, '-JsonReport', r1Path])
    assert.equal(res1.status, 0, res1.stderr || res1.stdout)
    const res2 = runBuildExo(['-DryRun', '-CacheDir', cacheDir, '-JsonReport', r2Path])
    assert.equal(res2.status, 0, res2.stderr || res2.stdout)

    const r1 = JSON.parse(readFileSync(r1Path, 'utf8'))
    const r2 = JSON.parse(readFileSync(r2Path, 'utf8'))

    assert.equal(r1.dryRun, true)
    assert.equal(r1.publishDir, null)
    assert.deepEqual(r1.artifacts, [])
    assert.equal(r1.mode, 'dev')
    assert.equal(existsSync(cacheDir), false)

    for (const layer of ['native-release', 'steam-ipc', 'host']) {
      assert.match(r1.layers[layer].hash, /^[0-9a-f]{24}$/, `expected 24-hex hash for ${layer}`)
      assert.equal(r1.layers[layer].hash, r2.layers[layer].hash, `hash for ${layer} must be deterministic`)
    }
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('rejects invalid flag combinations cleanly', () => {
  const fastRelease = runBuildExo(['-Mode', 'release', '-Fast', '-DryRun'])
  assert.notEqual(fastRelease.status, 0)
  assert.match(fastRelease.stderr + fastRelease.stdout, /-Fast cannot be used with -Mode release/)

  const noR2rRelease = runBuildExo(['-Mode', 'release', '-NoR2R', '-DryRun'])
  assert.notEqual(noR2rRelease.status, 0)
  assert.match(noR2rRelease.stderr + noR2rRelease.stdout, /-NoR2R cannot be used with -Mode release/)
})

test('setup/build.ps1 -JoinOnly concatenates shell + engine + trailer without rebuilding', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-setup-join-'))
  const setupOutDir = join(LAUNCHER_DIR, 'setup', 'out')
  const shellPath = join(setupOutDir, 'ExoSetup.exe')
  const createdStub = !existsSync(shellPath)
  try {
    if (createdStub) {
      mkdirSync(setupOutDir, { recursive: true })
      writeFileSync(shellPath, Buffer.from('STUBSHELL'))
    }
    const shellLen = readFileSync(shellPath).length
    const enginePath = join(tmp, 'engine.bin')
    const outPath = join(tmp, 'joined.exe')
    const engineBytes = Buffer.from('FAKE_NSIS_ENGINE_PAYLOAD')
    writeFileSync(enginePath, engineBytes)

    const res = spawnSync('pwsh', [
      '-NoProfile', '-File', join(LAUNCHER_DIR, 'setup', 'build.ps1'),
      '-JoinOnly', '-Engine', enginePath, '-AppBytes', '123456', '-Out', outPath,
    ], { cwd: LAUNCHER_DIR, encoding: 'utf8', timeout: 30000 })
    assert.equal(res.status, 0, res.stderr || res.stdout)

    const joined = readFileSync(outPath)
    assert.equal(joined.length, shellLen + engineBytes.length + 24)
    assert.equal(joined.subarray(joined.length - 8).toString('ascii'), 'EXOSETUP')
    assert.equal(joined.readBigUInt64LE(joined.length - 24), BigInt(engineBytes.length))
    assert.equal(joined.readBigUInt64LE(joined.length - 16), 123456n)
  } finally {
    if (createdStub && existsSync(shellPath)) rmSync(shellPath, { force: true })
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('NoCache forces miss across all layers even when local stamps exist', () => {
  const tmp = mkdtempSync(join(tmpdir(), 'exo-nocache-test-'))
  try {
    const repPath = join(tmp, 'nocache.json')
    const res = runBuildExo(['-DryRun', '-NoCache', '-JsonReport', repPath])
    assert.equal(res.status, 0, res.stderr || res.stdout)
    const rep = JSON.parse(readFileSync(repPath, 'utf8'))
    for (const layer of ['native-release', 'steam-ipc', 'host']) {
      assert.equal(rep.layers[layer].status, 'miss', `expected miss for ${layer} under -NoCache`)
    }
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('the Steam helper fingerprint follows linked source files in its project', () => {
  const tmp = realpathSync.native(mkdtempSync(join(tmpdir(), 'exo-steam-inputs-')))
  try {
    const launcher = join(tmp, 'checkout', 'apps', 'launcher')
    const script = join(launcher, 'tools', 'Build-Exo.ps1')
    const project = join(launcher, 'ExoLauncher.SteamIpc', 'ExoLauncher.SteamIpc.csproj')
    const linked = join(launcher, 'ExoLauncher', 'Adapters', 'Linked Steam Input.cs')
    for (const file of [script, project, linked]) mkdirSync(dirname(file), { recursive: true })
    copyFileSync(SCRIPT, script)
    copyFileSync(join(LAUNCHER_DIR, 'VERSION'), join(launcher, 'VERSION'))
    const report = join(tmp, 'report.json')
    const args = ['-Mode', 'dev', '-DryRun', '-IsolatedTarget', '-CacheDir', join(tmp, 'cache'), '-JsonReport', report]
    const hash = () => {
      const run = runBuildExo(args, launcher, script)
      assert.equal(run.status, 0, run.stderr || run.stdout)
      return JSON.parse(readFileSync(report, 'utf8')).layers['steam-ipc'].hash
    }
    writeFileSync(project, '<Project><ItemGroup><Compile Include="..\\ExoLauncher\\Adapters\\Linked Steam Input.cs" Link="Input.cs" /></ItemGroup></Project>')
    writeFileSync(linked, 'before')
    const first = hash()
    writeFileSync(linked, 'after')
    const second = hash()
    assert.notEqual(first, second, 'linked helper source did not change the fingerprint')
    writeFileSync(join(dirname(linked), 'HostOnly.cs'), 'unrelated')
    assert.equal(hash(), second)
    rmSync(linked)
    const missing = runBuildExo(args, launcher, script)
    assert.notEqual(missing.status, 0)
    assert.match(missing.stderr + missing.stdout, /Invalid Steam helper source/)
    writeFileSync(project, '<Project><ItemGroup><Compile Include="../../outside.cs" /></ItemGroup></Project>')
    writeFileSync(join(launcher, '..', 'outside.cs'), 'outside')
    const invalid = runBuildExo(args, launcher, script)
    assert.notEqual(invalid.status, 0)
    assert.match(invalid.stderr + invalid.stdout, /Invalid Steam helper source/)
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('MSBuild prepares the Steam helper when a linked file or shared target changes', () => {
  const tmp = realpathSync.native(mkdtempSync(join(tmpdir(), 'exo-steam-msbuild-')))
  try {
    const host = join(tmp, 'ExoLauncher')
    const project = join(host, 'Inputs.proj')
    const helper = join(tmp, 'ExoLauncher.SteamIpc')
    const linked = join(host, 'Adapters', 'Linked Steam Input.cs')
    const shared = join(tmp, 'Directory.Build.targets')
    const stamp = join(host, 'ExoLauncher.SteamIpc.exe')
    const source = readFileSync(join(LAUNCHER_DIR, 'ExoLauncher', 'ExoLauncher.csproj'), 'utf8')
    const collect = source.match(/<Target Name="CollectSteamIpcInputs"[^>]*>[\s\S]*?<\/Target>/)?.[0]
    const prepare = source.match(/<Target Name="PrepareSteamIpc"[^>]*>/)?.[0]
    assert.ok(collect && prepare)
    mkdirSync(helper, { recursive: true })
    for (const name of ['app.manifest', 'Program.cs']) {
      writeFileSync(join(helper, name), '')
    }
    for (const name of [linked, join(host, 'Assets', 'ExoLauncher.ico'), ...['Directory.Build.props', 'global.json', 'VERSION'].map(file => join(tmp, file))]) {
      mkdirSync(dirname(name), { recursive: true })
      writeFileSync(name, name.endsWith('.json') ? '{}' : '')
    }
    writeFileSync(shared, '<Project />')
    writeFileSync(join(helper, 'ExoLauncher.SteamIpc.csproj'), '<Project><ItemGroup><Compile Include="..\\ExoLauncher\\Adapters\\Linked Steam Input.cs" Link="Input.cs" /></ItemGroup></Project>')
    writeFileSync(project, `<Project>
      <PropertyGroup><_SteamIpcPub>$(MSBuildThisFileDirectory)</_SteamIpcPub></PropertyGroup>
      ${collect}
      ${prepare}
        <WriteLinesToFile File="$(_SteamIpcPub)ExoLauncher.SteamIpc.exe" Lines="built" Overwrite="false" />
      </Target>
    </Project>`)
    const builds = () => {
      const run = spawnSync('dotnet', ['msbuild', project, '-nologo', '-t:PrepareSteamIpc'], {
        cwd: host, encoding: 'utf8', timeout: 60000,
      })
      assert.equal(run.status, 0, run.stderr || run.stdout)
      return readFileSync(stamp, 'utf8').trim().split(/\r?\n/).length
    }
    assert.equal(builds(), 1)
    assert.equal(builds(), 1, 'unchanged inputs must stay cached')
    const advance = file => {
      const next = new Date(Date.now() + 10000)
      utimesSync(file, next, next)
    }
    const hostOnly = join(host, 'Adapters', 'HostOnly.cs')
    writeFileSync(hostOnly, 'host only')
    advance(hostOnly)
    assert.equal(builds(), 1)
    advance(linked)
    assert.equal(builds(), 2, 'a linked adapter invalidates the helper')
    utimesSync(linked, new Date(0), new Date(0))
    assert.equal(builds(), 2)
    advance(shared)
    assert.equal(builds(), 3, 'the shared build targets invalidate the helper')
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})
