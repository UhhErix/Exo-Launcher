import { appendFileSync, copyFileSync, existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs'
import { dirname, join } from 'node:path'

const [area, kind, verb, target, ...rest] = process.argv.slice(2)
const root = process.env.FAKE_R2_DIR
const slash = String(target ?? '').indexOf('/')
if (area !== 'r2' || kind !== 'object' || !root || slash <= 0 || !rest.includes('--remote')) {
  console.error('fake wrangler: unsupported command')
  process.exit(2)
}

function flagValue(list, name) {
  const idx = list.indexOf(name)
  return idx >= 0 ? list[idx + 1] : undefined
}

const key = target.slice(slash + 1)
const file = flagValue(rest, '--file')
const objectPath = join(root, ...key.split('/'))
const metaPath = join(root, '.meta', ...key.split('/')).concat('.json')
if (process.env.FAKE_R2_LOG) appendFileSync(process.env.FAKE_R2_LOG, `${verb} ${key}\n`)

if (verb === 'get' && process.env.FAKE_R2_GET_ERROR) {
  console.error('X [ERROR] Authentication error (403 Forbidden)')
  process.exit(1)
}

const failPut = process.env.FAKE_R2_FAIL_PUT?.split(':')
if (verb === 'put' && failPut && failPut[0] === key && process.env.FAKE_R2_LOG) {
  const puts = readFileSync(process.env.FAKE_R2_LOG, 'utf8').split('\n').filter((line) => line === `put ${key}`).length
  if (puts === Number(failPut[1])) {
    console.error('upload failed')
    process.exit(1)
  }
}

if (verb === 'put') {
  if (!file) {
    console.error('fake wrangler: --file is required for put')
    process.exit(2)
  }
  mkdirSync(dirname(objectPath), { recursive: true })
  copyFileSync(file, objectPath)
  console.log(`Upload complete: ${target}`)
} else if (verb === 'get') {
  if (!file) {
    console.error('fake wrangler: --file is required for get')
    process.exit(2)
  }
  if (!existsSync(objectPath)) {
    console.error('X [ERROR] The specified key does not exist.')
    process.exit(1)
  }
  mkdirSync(dirname(file), { recursive: true })
  copyFileSync(objectPath, file)
  console.log(`Download complete: ${target}`)
} else if (verb === 'delete') {
  if (!process.env.FAKE_R2_NOOP_DELETE) {
    rmSync(objectPath, { force: true })
    rmSync(metaPath, { force: true })
  }
  console.log(`Delete complete: ${target}`)
} else {
  console.error('fake wrangler: unsupported verb')
  process.exit(2)
}