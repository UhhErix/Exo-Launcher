import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))

Object.defineProperty(globalThis, 'window', {
  configurable: true,
  value: {
    location: { ancestorOrigins: [], origin: 'http://mouse.exo-launcher.local' },
    addEventListener() {},
    parent: null,
  },
})

const { DRIVER_VENDOR_IDS } = await import('../src/exo-hid.ts')

const read = (...parts: string[]) => readFileSync(join(here, ...parts), 'utf8')
const hexes = (text: string) => [...text.matchAll(/0x([0-9a-f]+)/gi)].map(match => parseInt(match[1], 16))

test('every vendor id a bundled driver loads is in the host and page allow-lists', () => {
  const drivers = read('..', 'vendor', 'openmouse-protocol', 'src', 'drivers', 'registry-lazy.ts')
  const required = new Set([...drivers.matchAll(/slot\(\d+,\s*\[([^\]]*)\]/g)].flatMap(match => hexes(match[1])))
  const page = new Set(DRIVER_VENDOR_IDS)

  const hostSource = read('..', '..', 'ExoLauncher', 'Services', 'Hid', 'HidService.cs')
  const hostStart = hostSource.indexOf('DriverVendors = new HashSet<int>')
  const hostOpen = hostSource.indexOf('{', hostStart)
  const host = new Set(hexes(hostSource.slice(hostOpen + 1, hostSource.indexOf('};', hostOpen))))

  assert.ok(required.size > 40)
  for (const vendor of required) {
    assert.ok(page.has(vendor), `mouse/src/exo-hid.ts is missing 0x${vendor.toString(16)}`)
    assert.ok(host.has(vendor), `HidService.DriverVendors is missing 0x${vendor.toString(16)}`)
  }
  assert.deepEqual([...page].sort((a, b) => a - b), [...host].sort((a, b) => a - b))
  for (const vendor of [0x22d4, 0x248a, 0x2717, 0x30fa, 0x320f]) {
    assert.ok(page.has(vendor), `mouse/src/exo-hid.ts is missing 0x${vendor.toString(16)}`)
    assert.ok(host.has(vendor), `HidService.DriverVendors is missing 0x${vendor.toString(16)}`)
  }
})
