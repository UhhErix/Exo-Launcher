import { createHash } from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { dispatchArms, eventEmitters, isStub, realHandler } from './host-contract-lib.mjs'
import { syncWireSchema } from './generate-exo-wire.mjs'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const read = file => fs.readFileSync(path.join(root, file), 'utf8').replaceAll('\r\n', '\n')

const protocol = read('ExoLauncher/Services/ExoBridgeProtocol.cs')
const version = Number(protocol.match(/const int Version = (\d+)/)?.[1])
if (version !== 1) throw Error('Review the protocol version and contract check before changing the bridge schema.')

const manifestPath = path.join(root, 'contracts/host-v1.json')
const manifestText = fs.readFileSync(manifestPath, 'utf8').replaceAll('\r\n', '\n')
const manifest = JSON.parse(manifestText)
if (manifest.version !== version) {
  throw Error(`contracts/host-v1.json version (${manifest.version}) does not match ExoBridgeProtocol.Version (${version}).`)
}

const STUB_ARMS = new Map([])
const arms = dispatchArms(read('ExoLauncher/Services/WebHostBridge.cs'))
const answeredBeforeSwitch = new Set(['rpc.cancel'])
const problems = []

for (const [method, reason] of STUB_ARMS) {
  if (!/^\S+(\s+\S+){4,}\.$/.test(reason)) problems.push(`STUB_ARMS: the reason for ${method} must be a real sentence`)
  if (!arms.has(method) || !isStub(arms.get(method))) problems.push(`STUB_ARMS lists ${method}, which is no longer a stub arm: remove it`)
}

const methods = Object.keys(manifest.methods ?? {})
for (const method of methods) {
  if (answeredBeforeSwitch.has(method)) continue
  if (!arms.has(method)) problems.push(`Missing native handler: ${method} is not an arm of the dispatcher in WebHostBridge.cs`)
  else if (!realHandler(arms.get(method))) problems.push(`No real handler: ${method} => ${arms.get(method)}`)
  else if (isStub(arms.get(method)) && !STUB_ARMS.has(method)) problems.push(`Stub handler: ${method} => ${arms.get(method)} answers yes without doing anything`)
}

const nativeAll = fs.readdirSync(path.join(root, 'ExoLauncher'), { recursive: true })
  .filter(file => file.endsWith('.cs') && !/(^|[\\/])(bin|obj)[\\/]/.test(file))
  .map(file => read(path.join('ExoLauncher', file))).join('\n')

const events = Object.keys(manifest.events ?? {})
for (const event of events) {
  const emitters = eventEmitters(nativeAll, event)
  if (!emitters.length) problems.push(`Missing native event: ${event} has no sender`)
}

if (problems.length) throw Error(`Host contract:\n  ${problems.join('\n  ')}`)

const write = process.argv.includes('--write')
const wire = syncWireSchema({ write, manifestText })

const WIRE_LAYOUT_RECORDS = [
  'WriteInstallProgress', 'WriteLibraryPayload', 'WriteShellBootstrap',
  'WriteGameGetReply', 'WriteGameExtras', 'WriteGamePage', 'WriteGameVariant', 'WriteGameIncludes',
  'PlaytimeKindBits', 'EntitlementToWire',
]
const WIRE_FRAMES = ['progress', 'library', 'bootstrap', 'libraryUpdated', 'gameGet', 'gameExtras']
const wireLayoutPath = path.join(root, 'ExoLauncher.Tests/Golden/wire.layout.json')

function codecLayout(cs) {
  const parts = WIRE_LAYOUT_RECORDS.map((name) => {
    const at = cs.search(new RegExp(`static (?:void|int|string) ${name}\\(`))
    if (at < 0) throw Error(`exo-wire layout: ExoWireCodec.${name} not found; keep WIRE_LAYOUT_RECORDS in step with the codec.`)
    const open = cs.indexOf('{', at)
    let depth = 0
    let i = open
    for (; i < cs.length; i++) {
      if (cs[i] === '{') depth++
      else if (cs[i] === '}' && --depth === 0) break
    }
    if (depth !== 0) throw Error(`exo-wire layout: ExoWireCodec.${name} has unbalanced braces.`)
    return cs.slice(open + 1, i).split('\n').map(line => line.replace(/\/\/.*$/, '').trim()).filter(Boolean).join('\n')
  })
  return createHash('sha256').update(parts.join('\n--\n')).digest('hex')
}

const layout = codecLayout(read('ExoLauncher/Services/ExoWireCodec.cs'))
const prior = fs.existsSync(wireLayoutPath) ? JSON.parse(fs.readFileSync(wireLayoutPath, 'utf8')) : {}
const sameLayout = prior.codecLayout === layout
const wireLayout = {
  schemaVersion: wire.wireVersion,
  schemaHash: `0x${wire.schemaHashHex}`,
  codecLayout: layout,
  ...Object.fromEntries(WIRE_FRAMES.map(key => [key, sameLayout ? prior[key] ?? '' : ''])),
}

if (write) {
  if (prior.schemaVersion === wire.wireVersion && prior.codecLayout && !sameLayout)
    throw Error('An exo-wire record layout changed without a schema version bump: raise wireVersion in contracts/host-v1.json before regenerating.')
  fs.writeFileSync(wireLayoutPath, JSON.stringify(wireLayout, null, 2) + '\n')
} else {
  const layoutProblems = []
  if (!fs.existsSync(wireLayoutPath)) {
    layoutProblems.push('Golden/wire.layout.json is missing: no golden bytes cover the coded records.')
  } else {
    if (prior.schemaVersion !== wire.wireVersion)
      layoutProblems.push(`Golden/wire.layout.json was recorded at exo-wire schema v${prior.schemaVersion}, the code is v${wire.wireVersion}: run node tools/check-contracts.mjs --write, then regenerate the golden bytes with EXO_UPDATE_GOLDEN=1 dotnet test.`)
    if (prior.schemaHash !== wireLayout.schemaHash)
      layoutProblems.push(`Golden/wire.layout.json holds hash ${prior.schemaHash}, the schema is ${wireLayout.schemaHash}: regenerate it.`)
    if (prior.codecLayout !== layout && prior.schemaVersion === wire.wireVersion)
      layoutProblems.push('An exo-wire record layout changed without a schema version bump: raise wireVersion in contracts/host-v1.json first, so the handshake advertises a new hash and an old peer is refused instead of misread, then run node tools/check-contracts.mjs --write.')
    if (WIRE_FRAMES.some(key => !/^(?:[0-9a-f]{2})+$/u.test(prior[key] ?? '')))
      layoutProblems.push('Golden/wire.layout.json has no golden bytes for the coded records: regenerate it with EXO_UPDATE_GOLDEN=1 dotnet test.')
  }
  if (layoutProblems.length) throw Error(`exo-wire layout (v${wire.wireVersion}):\n  ${layoutProblems.join('\n  ')}`)
}

console.log(`Host protocol v${version}: ${methods.length} methods are dispatcher arms with handlers, ${events.length} events have native emitters, exo-wire schema ${write ? 'written' : 'ok'} (v${wire.wireVersion}, hash=0x${wire.schemaHashHex}, layout=${layout.slice(0, 12)}).`)
