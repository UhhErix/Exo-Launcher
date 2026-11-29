import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'

function makeMinimalPe64Stub() {
  const buf = Buffer.alloc(512)
  buf.write('MZ', 0, 'ascii')
  buf.writeUInt32LE(0x80, 0x3c)
  buf.write('PE\0\0', 0x80, 'ascii')
  buf.writeUInt16LE(0x8664, 0x84)
  buf.writeUInt16LE(0, 0x86)
  buf.writeUInt16LE(0xf0, 0x94)
  buf.writeUInt16LE(0x0022, 0x96)
  buf.writeUInt16LE(0x020b, 0x98)
  return buf
}

function makeUePakStub(version) {
  const body = Buffer.alloc(512)
  const footer = Buffer.alloc(204)
  footer.writeUInt8(0, 16)
  footer.writeUInt32LE(0x5a6f12e1, 17)
  footer.writeUInt32LE(version, 21)
  footer.writeBigUInt64LE(256n, 25)
  footer.writeBigUInt64LE(64n, 33)
  return Buffer.concat([body, footer])
}

function makeUeUtocStub(version, entryCount) {
  const buf = Buffer.alloc(144)
  buf.write('-==--==--==--==-', 0, 'ascii')
  buf.writeUInt32LE(version, 16)
  buf.writeUInt32LE(144, 24)
  buf.writeUInt32LE(entryCount, 28)
  buf.writeUInt32LE(4, 32)
  return buf
}

function makeUePipelineCacheStub() {
  const header = Buffer.alloc(41)
  header.writeBigUInt64LE(0x5049504543414348n, 0)
  header.writeUInt32LE(30, 8)
  header.writeUInt32LE(1, 12)
  header.writeUInt8(0, 16)
  header.writeBigUInt64LE(41n, 33)
  const toc = Buffer.alloc(17)
  toc.writeBigUInt64LE(0x544f435354415232n, 0)
  toc.writeUInt8(0, 8)
  toc.writeUInt32LE(0, 9)
  toc.writeInt32LE(0, 13)
  const eof = Buffer.alloc(8)
  eof.writeBigUInt64LE(0x454f462d4d41524bn, 0)
  return Buffer.concat([header, toc, eof])
}

function makeFossilizeStub() {
  const buf = Buffer.alloc(64)
  buf[0] = 0x81
  buf.write('FOSSILIZE', 1, 'ascii')
  buf[15] = 6
  return buf
}

function makeVpkHeaderStub() {
  const buf = Buffer.alloc(48)
  buf.writeUInt32LE(0x55aa1234, 0)
  buf.writeUInt32LE(2, 4)
  buf.writeUInt32LE(16, 8)
  return buf
}

function writeFileEnsure(filePath, data) {
  fs.mkdirSync(path.dirname(filePath), { recursive: true })
  fs.writeFileSync(filePath, data)
}

export function createSyntheticFixtures(rootDir) {
  fs.mkdirSync(rootDir, { recursive: true })
  const pe = makeMinimalPe64Stub()
  const games = []

  const ue5Dir = path.join(rootDir, 'ExoFixtureUE5')
  const ue5Exe = path.join(ue5Dir, 'ExoFixtureUE5', 'Binaries', 'Win64', 'ExoFixtureUE5-Win64-Shipping.exe')
  writeFileEnsure(ue5Exe, pe)
  writeFileEnsure(path.join(ue5Dir, 'ExoFixtureUE5', 'Content', 'Paks', 'pakchunk0-Windows.pak'), makeUePakStub(11))
  writeFileEnsure(path.join(ue5Dir, 'ExoFixtureUE5', 'Content', 'Paks', 'pakchunk0-Windows.utoc'), makeUeUtocStub(7, 32))
  writeFileEnsure(
    path.join(ue5Dir, 'ExoFixtureUE5', 'Content', 'PipelineCaches', 'Windows', 'ExoFixtureUE5_PCD3D_SM6.stable.upipelinecache'),
    makeUePipelineCacheStub(),
  )
  games.push({
    id: 'fixture:ue5-clean',
    title: 'Exo Fixture UE5',
    store: 'Added in Exo',
    installDir: ue5Dir,
    exe: ue5Exe,
    family: 'unreal',
    antiCheatClass: 'offline',
    noRecorder: false,
    refused: false,
    uncompilable: false,
    synthetic: true,
  })

  const ue4Dir = path.join(rootDir, 'ExoFixtureUE4')
  const ue4Exe = path.join(ue4Dir, 'ExoFixtureUE4', 'Binaries', 'Win64', 'ExoFixtureUE4-Win64-Shipping.exe')
  writeFileEnsure(ue4Exe, pe)
  writeFileEnsure(path.join(ue4Dir, 'ExoFixtureUE4', 'Content', 'Paks', 'ExoFixtureUE4-WindowsNoEditor.pak'), makeUePakStub(8))
  games.push({
    id: 'fixture:ue4-clean',
    title: 'Exo Fixture UE4',
    store: 'Added in Exo',
    installDir: ue4Dir,
    exe: ue4Exe,
    family: 'unreal',
    antiCheatClass: 'offline',
    noRecorder: false,
    refused: false,
    uncompilable: false,
    synthetic: true,
  })

  const unityDir = path.join(rootDir, 'ExoFixtureUnity')
  const unityExe = path.join(unityDir, 'ExoFixtureUnity.exe')
  writeFileEnsure(unityExe, pe)
  writeFileEnsure(path.join(unityDir, 'UnityPlayer.dll'), pe)
  writeFileEnsure(path.join(unityDir, 'ExoFixtureUnity_Data', 'globalgamemanagers'), Buffer.alloc(128))
  writeFileEnsure(path.join(unityDir, 'ExoFixtureUnity_Data', 'app.info'), 'ExoFixtures\nExoFixtureUnity\n')
  games.push({
    id: 'fixture:unity-clean',
    title: 'Exo Fixture Unity',
    store: 'Added in Exo',
    installDir: unityDir,
    exe: unityExe,
    family: 'unity',
    antiCheatClass: 'offline',
    noRecorder: false,
    refused: false,
    uncompilable: false,
    synthetic: true,
  })

  const vkDir = path.join(rootDir, 'ExoFixtureVulkan')
  const vkExe = path.join(vkDir, 'ExoFixtureVulkan.exe')
  writeFileEnsure(vkExe, pe)
  writeFileEnsure(path.join(vkDir, 'fozpipelinesv6', 'pipelines.foz'), makeFossilizeStub())
  games.push({
    id: 'fixture:vulkan-clean',
    title: 'Exo Fixture Vulkan',
    store: 'Added in Exo',
    installDir: vkDir,
    exe: vkExe,
    family: 'vulkan',
    antiCheatClass: 'offline',
    noRecorder: false,
    refused: false,
    uncompilable: false,
    synthetic: true,
  })

  const s2Dir = path.join(rootDir, 'ExoFixtureSource2')
  const s2Exe = path.join(s2Dir, 'game', 'bin', 'win64', 'exo_s2.exe')
  writeFileEnsure(s2Exe, pe)
  writeFileEnsure(path.join(s2Dir, 'game', 'core', 'pak01_dir.vpk'), makeVpkHeaderStub())
  writeFileEnsure(path.join(s2Dir, 'game', 'core', 'shaders_pc', 'stub.vcs'), Buffer.from('vcs2\0\0\0\0'))
  games.push({
    id: 'fixture:source2-clean',
    title: 'Exo Fixture Source2',
    store: 'Added in Exo',
    installDir: s2Dir,
    exe: s2Exe,
    family: 'source2',
    antiCheatClass: 'offline',
    noRecorder: false,
    refused: false,
    uncompilable: false,
    synthetic: true,
  })

  const eacDir = path.join(rootDir, 'ExoFixtureEAC')
  const eacExe = path.join(eacDir, 'ExoFixtureEAC', 'Binaries', 'Win64', 'ExoFixtureEAC-Win64-Shipping.exe')
  writeFileEnsure(eacExe, pe)
  writeFileEnsure(path.join(eacDir, 'start_protected_game.exe'), pe)
  writeFileEnsure(path.join(eacDir, 'EasyAntiCheat', 'EasyAntiCheat_EOS_Setup.exe'), pe)
  writeFileEnsure(path.join(eacDir, 'ExoFixtureEAC', 'Content', 'Paks', 'pakchunk0-Windows.pak'), makeUePakStub(11))
  games.push({
    id: 'fixture:anticheat-eac',
    title: 'Exo Fixture EAC',
    store: 'Added in Exo',
    installDir: eacDir,
    exe: eacExe,
    family: 'unreal',
    antiCheatClass: 'competitivePvP',
    noRecorder: true,
    refused: true,
    refusalClass: 'eac',
    uncompilable: false,
    synthetic: true,
  })

  const beDir = path.join(rootDir, 'ExoFixtureBattlEye')
  const beExe = path.join(beDir, 'ExoFixtureBE.exe')
  writeFileEnsure(beExe, pe)
  writeFileEnsure(path.join(beDir, 'BattlEye', 'BEService_x64.exe'), pe)
  games.push({
    id: 'fixture:anticheat-battleye',
    title: 'Exo Fixture BattlEye',
    store: 'Added in Exo',
    installDir: beDir,
    exe: beExe,
    family: 'unknown',
    antiCheatClass: 'competitivePvP',
    noRecorder: true,
    refused: true,
    refusalClass: 'battleye',
    uncompilable: false,
    synthetic: true,
  })

  const riotDir = path.join(rootDir, 'Riot Games', 'VALORANT', 'live')
  const riotExe = path.join(riotDir, 'ShooterGame', 'Binaries', 'Win64', 'VALORANT-Win64-Shipping.exe')
  writeFileEnsure(riotExe, pe)
  writeFileEnsure(path.join(riotDir, 'vgk.sys'), Buffer.from('stub'))
  games.push({
    id: 'fixture:anticheat-riot',
    title: 'VALORANT Fixture',
    store: 'Riot Client',
    installDir: riotDir,
    exe: riotExe,
    family: 'riot',
    parityExcluded: true,
    antiCheatClass: 'competitivePvP',
    noRecorder: true,
    refused: true,
    refusalClass: 'riot',
    uncompilable: false,
    synthetic: true,
  })

  const unknownDir = path.join(rootDir, 'ExoFixtureUnknownAC')
  const unknownExe = path.join(unknownDir, 'ExoFixtureUnknownAC.exe')
  writeFileEnsure(unknownExe, pe)
  games.push({
    id: 'fixture:anticheat-unknown',
    title: 'Exo Fixture Unknown AntiCheat',
    store: 'Added in Exo',
    installDir: unknownDir,
    exe: unknownExe,
    family: 'unknown',
    antiCheatClass: 'unknown',
    noRecorder: true,
    refused: true,
    refusalClass: 'unknown',
    uncompilable: false,
    synthetic: true,
  })

  const emptyDir = path.join(rootDir, 'ExoFixtureEmpty')
  const emptyExe = path.join(emptyDir, 'ExoFixtureEmpty.exe')
  writeFileEnsure(emptyExe, pe)
  games.push({
    id: 'fixture:uncompilable-empty',
    title: 'Exo Fixture Empty',
    store: 'Added in Exo',
    installDir: emptyDir,
    exe: emptyExe,
    family: 'unknown',
    antiCheatClass: 'offline',
    noRecorder: false,
    refused: false,
    uncompilable: true,
    synthetic: true,
  })

  return games
}

export function snapshotDirectoryTree(dirPath) {
  const result = {}
  if (!fs.existsSync(dirPath)) return result
  const stack = [dirPath]
  while (stack.length > 0) {
    const cur = stack.pop()
    const entries = fs.readdirSync(cur, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))
    for (const entry of entries) {
      const full = path.join(cur, entry.name)
      const rel = path.relative(dirPath, full).replaceAll('\\', '/')
      if (entry.isDirectory()) {
        result[rel + '/'] = { type: 'dir' }
        stack.push(full)
      } else if (entry.isFile()) {
        const data = fs.readFileSync(full)
        const sha256 = crypto.createHash('sha256').update(data).digest('hex')
        result[rel] = { type: 'file', size: data.length, sha256 }
      }
    }
  }
  return result
}

export function diffDirectoryTrees(before, after) {
  const diffs = []
  const keys = new Set([...Object.keys(before), ...Object.keys(after)])
  for (const key of [...keys].sort()) {
    const b = before[key]
    const a = after[key]
    if (!b && a) diffs.push(`added: ${key}`)
    else if (b && !a) diffs.push(`removed: ${key}`)
    else if (b.type !== a.type || b.size !== a.size || b.sha256 !== a.sha256) diffs.push(`modified: ${key}`)
  }
  return diffs
}
