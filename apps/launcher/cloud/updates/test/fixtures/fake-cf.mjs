import { appendFileSync, copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs'
import { dirname, join, relative } from 'node:path'

let args = process.argv.slice(2)
while (args[0] === '-q' || args[0] === '--quiet') args = args.slice(1)
const [area, kind, verb, ...afterVerb] = args
const root = process.env.FAKE_R2_DIR

function flagValue(list, name) {
  const idx = list.indexOf(name)
  return idx >= 0 ? list[idx + 1] : undefined
}

function walkKeys(dir = root, acc = []) {
  if (!existsSync(dir)) return acc
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (dir === root && entry.name === '.meta') continue
    const full = join(dir, entry.name)
    if (entry.isDirectory()) walkKeys(full, acc)
    else if (entry.isFile()) {
      const key = relative(root, full).replaceAll('\\', '/')
      acc.push({ key, size: statSync(full).size })
    }
  }
  return acc
}

const bucket = flagValue(afterVerb, '--bucket-name')
if (area !== 'r2' || kind !== 'objects' || !root || !bucket) {
  console.error('fake cf: unsupported command')
  process.exit(2)
}

if (verb === 'list') {
  const prefix = flagValue(afterVerb, '--prefix') ?? ''
  if (process.env.FAKE_R2_LOG) appendFileSync(process.env.FAKE_R2_LOG, `cf-list ${prefix}\n`)
  const items = walkKeys()
    .filter((item) => item.key.startsWith(prefix))
    .sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0))
  console.log(JSON.stringify(items))
  process.exit(0)
}

if (verb === 'bulk-delete') {
  const rawBody = flagValue(afterVerb, '--body')
  if (!rawBody) {
    console.error('--body is required for this command.')
    process.exit(1)
  }
  const keys = JSON.parse(rawBody)
  if (!Array.isArray(keys)) {
    console.error('fake cf: --body must be a JSON array')
    process.exit(1)
  }
  for (const key of keys) {
    if (process.env.FAKE_R2_LOG) appendFileSync(process.env.FAKE_R2_LOG, `cf-bulk-delete ${key}\n`)
    if (!String(key).includes('/')) {
      rmSync(join(root, ...String(key).split('/')), { force: true })
    }
  }
  console.log(JSON.stringify({ deleted: keys.length }))
  process.exit(0)
}

const [key, ...rest] = afterVerb
if (!key) {
  console.error('fake cf: object key required')
  process.exit(2)
}
const file = flagValue(rest, '--file')
const objectPath = join(root, ...key.split('/'))
if (process.env.FAKE_R2_LOG) appendFileSync(process.env.FAKE_R2_LOG, `cf-${verb} ${key}\n`)

if (verb === 'get' && process.env.FAKE_R2_GET_ERROR) {
  console.error('\n┌ APIError\n│ [10000] Authentication error\n│ 403 Forbidden\n└')
  process.exit(1)
}

if (verb === 'put') {
  if (!file) {
    console.error('fake cf: --file is required for put')
    process.exit(2)
  }
  if (!existsSync(file) || statSync(file).size === 0) {
    console.error(`Cannot read invalid or empty file: ${file}`)
    process.exit(1)
  }
  mkdirSync(dirname(objectPath), { recursive: true })
  copyFileSync(file, objectPath)
  console.log(JSON.stringify({ key }))
} else if (verb === 'get') {
  if (!existsSync(objectPath)) {
    console.error(`\n┌ APIError\n│ [10007] The specified key does not exist.\n│ 404 Not Found · HTTP /accounts/test/r2/buckets/${bucket}/objects/${encodeURIComponent(key)}\n└`)
    process.exit(1)
  }
  await new Promise((resolve, reject) => process.stdout.write(readFileSync(objectPath), (err) => (err ? reject(err) : resolve())))
} else if (verb === 'delete') {
  if (!key.includes('/')) {
    rmSync(objectPath, { force: true })
  }
  console.log(JSON.stringify({ key }))
} else {
  console.error('fake cf: unsupported verb')
  process.exit(2)
}