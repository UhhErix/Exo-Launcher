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
console.log(`Host protocol v${version}: ${methods.length} methods are dispatcher arms with handlers, ${events.length} events have native emitters, exo-wire schema ${write ? 'written' : 'ok'} (hash=0x${wire.schemaHashHex}).`)
