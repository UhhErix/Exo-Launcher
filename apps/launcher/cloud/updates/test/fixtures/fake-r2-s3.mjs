import { createHash, createHmac } from 'node:crypto'
import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { dirname, join, relative } from 'node:path'

const EMPTY_SHA256 = 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855'

function rfc3986(value) {
  return encodeURIComponent(String(value)).replace(/[!'()*]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`)
}

function sha256Hex(buf) {
  return createHash('sha256').update(buf).digest('hex')
}

function hmac(key, data) {
  return createHmac('sha256', key).update(data).digest()
}

function escapeXml(value) {
  return String(value)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&apos;')
}

function verifySigV4(req, bodyBuffer, { accessKeyId, secretAccessKey }) {
  const auth = req.headers.authorization
  if (typeof auth !== 'string') return 'missing authorization header'
  const match = /^AWS4-HMAC-SHA256 Credential=([^/]+)\/(\d{8})\/([^/]+)\/([^/]+)\/aws4_request, SignedHeaders=([^,]+), Signature=([0-9a-f]{64})$/.exec(auth)
  if (!match) return 'malformed authorization header'
  const [, credKey, dateStamp, region, service, signedHeadersRaw, providedSig] = match
  if (credKey !== accessKeyId || region !== 'auto' || service !== 's3') return 'invalid credential scope'
  const amzDate = req.headers['x-amz-date']
  const payloadHash = req.headers['x-amz-content-sha256']
  if (typeof amzDate !== 'string' || !amzDate.startsWith(dateStamp)) return 'x-amz-date mismatch'
  const expectedPayloadHash = req.method === 'HEAD' || req.method === 'GET' || req.method === 'DELETE'
    ? EMPTY_SHA256
    : sha256Hex(bodyBuffer)
  if (payloadHash !== expectedPayloadHash) return 'x-amz-content-sha256 mismatch'
  const signedHeaders = signedHeadersRaw.split(';')
  const parsed = new URL(req.url, `http://${req.headers.host}`)
  const canonicalHeaders = signedHeaders.map((name) => `${name}:${String(req.headers[name] ?? '').trim().replace(/\s+/g, ' ')}\n`).join('')
  const canonicalQuery = [...parsed.searchParams.entries()]
    .sort(([aKey, aVal], [bKey, bVal]) => (aKey === bKey ? (aVal < bVal ? -1 : aVal > bVal ? 1 : 0) : aKey < bKey ? -1 : 1))
    .map(([k, v]) => `${rfc3986(k)}=${rfc3986(v)}`)
    .join('&')
  const canonicalRequest = [req.method, parsed.pathname, canonicalQuery, canonicalHeaders, signedHeadersRaw, payloadHash].join('\n')
  const scope = `${dateStamp}/${region}/${service}/aws4_request`
  const stringToSign = ['AWS4-HMAC-SHA256', amzDate, scope, sha256Hex(canonicalRequest)].join('\n')
  const kDate = hmac(`AWS4${secretAccessKey}`, dateStamp)
  const kRegion = hmac(kDate, region)
  const kService = hmac(kRegion, service)
  const kSigning = hmac(kService, 'aws4_request')
  const expectedSig = createHmac('sha256', kSigning).update(stringToSign).digest('hex')
  if (providedSig !== expectedSig) return 'signature mismatch'
  return null
}

function walkKeys(root, dir = root, acc = []) {
  if (!existsSync(dir)) return acc
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (dir === root && entry.name === '.meta') continue
    const full = join(dir, entry.name)
    if (entry.isDirectory()) {
      walkKeys(root, full, acc)
    } else if (entry.isFile()) {
      const key = relative(root, full).replaceAll('\\', '/')
      const stat = statSync(full)
      acc.push({ key, size: stat.size, mtime: stat.mtime.toISOString(), etag: sha256Hex(readFileSync(full)) })
    }
  }
  return acc
}

export function metaPathFor(root, key) {
  return join(root, '.meta', ...key.split('/')).concat('.json')
}

export function writeObjectWithMeta(root, key, content, customMetadata = {}, contentType = 'application/octet-stream') {
  const filePath = join(root, ...key.split('/'))
  mkdirSync(dirname(filePath), { recursive: true })
  writeFileSync(filePath, content)
  const metaPath = metaPathFor(root, key)
  mkdirSync(dirname(metaPath), { recursive: true })
  writeFileSync(metaPath, JSON.stringify({ contentType, customMetadata }))
}

export function readObjectMeta(root, key) {
  const metaPath = metaPathFor(root, key)
  if (!existsSync(metaPath)) return null
  return JSON.parse(readFileSync(metaPath, 'utf8'))
}

export async function startFakeR2S3(root, {
  log = null,
  accessKeyId = 'test-access-key',
  secretAccessKey = 'test-secret-key',
  dropMetadata = false,
  failPut = null,
  failGet = false,
  noopDelete = false,
  afterDelete = null,
  beforePut = null,
  transientFailures = null,
  disconnects = null,
} = {}) {
  const putCounts = new Map()
  const methodCounts = new Map()
  const requests = []
  const server = createServer(async (req, res) => {
    const chunks = []
    for await (const chunk of req) chunks.push(chunk)
    const body = Buffer.concat(chunks)
    const sigError = verifySigV4(req, body, { accessKeyId, secretAccessKey })
    if (sigError) {
      res.writeHead(403, { 'content-type': 'text/plain' }).end(sigError)
      return
    }
    const parsed = new URL(req.url, `http://${req.headers.host}`)
    const segments = parsed.pathname.split('/').filter(Boolean).map(decodeURIComponent)
    if (segments.length < 1 || segments.some((part) => part === '.' || part === '..')) {
      res.writeHead(400).end('bad path')
      return
    }
    const bucket = segments[0]
    const methodKey = segments.length === 1 ? 'LIST' : req.method
    const mCount = (methodCounts.get(methodKey) ?? 0) + 1
    methodCounts.set(methodKey, mCount)
    if (transientFailures && transientFailures[methodKey] && mCount <= transientFailures[methodKey]) {
      res.writeHead(502, { 'content-type': 'text/plain' }).end(`transient 502 on ${methodKey} attempt ${mCount}`)
      return
    }
    if (disconnects && disconnects[methodKey] && mCount <= disconnects[methodKey]) {
      res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-length': '100' })
      res.write('partial response')
      res.socket.destroy()
      return
    }
    if (segments.length === 1 && req.method === 'GET' && parsed.searchParams.get('list-type') === '2') {
      const prefix = parsed.searchParams.get('prefix') ?? ''
      const maxKeys = Math.max(1, Number(parsed.searchParams.get('max-keys') ?? '1000'))
      const token = parsed.searchParams.get('continuation-token')
      const offset = token ? Number(token) : 0
      const all = walkKeys(root)
        .filter((item) => item.key.startsWith(prefix))
        .sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0))
      const slice = all.slice(offset, offset + maxKeys)
      const isTruncated = offset + maxKeys < all.length
      const nextToken = isTruncated ? String(offset + maxKeys) : ''
      requests.push({ method: 'LIST', bucket, prefix, count: slice.length })
      if (log) appendFileSync(log, `list ${prefix}\n`)
      const bodyXml = [
        '<?xml version="1.0" encoding="UTF-8"?>',
        '<ListBucketResult>',
        `<Name>${escapeXml(bucket)}</Name>`,
        `<Prefix>${escapeXml(prefix)}</Prefix>`,
        `<IsTruncated>${isTruncated ? 'true' : 'false'}</IsTruncated>`,
        ...(isTruncated ? [`<NextContinuationToken>${escapeXml(nextToken)}</NextContinuationToken>`] : []),
        ...slice.map((item) => `<Contents><Key>${escapeXml(item.key)}</Key><LastModified>${escapeXml(item.mtime)}</LastModified><ETag>"${escapeXml(item.etag)}"</ETag><Size>${item.size}</Size></Contents>`),
        '</ListBucketResult>',
      ].join('')
      res.writeHead(200, { 'content-type': 'application/xml' }).end(bodyXml)
      return
    }
    if (segments.length < 2) {
      res.writeHead(400).end('bad path')
      return
    }
    const key = segments.slice(1).join('/')
    const filePath = join(root, ...key.split('/'))
    const metaPath = metaPathFor(root, key)
    if (req.method === 'HEAD') {
      if (!existsSync(filePath) || !statSync(filePath).isFile()) {
        res.writeHead(404).end()
        return
      }
      const stat = statSync(filePath)
      const stored = existsSync(metaPath) ? JSON.parse(readFileSync(metaPath, 'utf8')) : { customMetadata: {} }
      const outHeaders = { 'content-length': String(stat.size) }
      if (stored.contentType) outHeaders['content-type'] = stored.contentType
      for (const [k, v] of Object.entries(stored.customMetadata ?? {})) outHeaders[`x-amz-meta-${k}`] = String(v)
      requests.push({ method: 'HEAD', key, customMetadata: stored.customMetadata ?? {} })
      res.writeHead(200, outHeaders).end()
      return
    }
    if (req.method === 'GET') {
      if (failGet) {
        res.writeHead(403, { 'content-type': 'text/plain' }).end('injected get failure')
        return
      }
      if (log) appendFileSync(log, `get ${key}\n`)
      if (!existsSync(filePath) || !statSync(filePath).isFile()) {
        res.writeHead(404).end()
        return
      }
      const bytes = readFileSync(filePath)
      const stored = existsSync(metaPath) ? JSON.parse(readFileSync(metaPath, 'utf8')) : { customMetadata: {} }
      const outHeaders = { 'content-length': String(bytes.length) }
      if (stored.contentType) outHeaders['content-type'] = stored.contentType
      for (const [k, v] of Object.entries(stored.customMetadata ?? {})) outHeaders[`x-amz-meta-${k}`] = String(v)
      requests.push({ method: 'GET', key, bytes: bytes.length })
      res.writeHead(200, outHeaders).end(bytes)
      return
    }
    if (req.method === 'DELETE') {
      if (log) appendFileSync(log, `delete ${key}\n`)
      requests.push({ method: 'DELETE', key })
      if (!noopDelete) {
        rmSync(filePath, { force: true })
        rmSync(metaPath, { force: true })
      }
      afterDelete?.(key)
      res.writeHead(204).end()
      return
    }
    if (req.method === 'PUT') {
      await beforePut?.(key)
      const count = (putCounts.get(key) ?? 0) + 1
      putCounts.set(key, count)
      if (log) appendFileSync(log, `put ${key}\n`)
      const failSpec = failPut ? failPut.split(':') : null
      const failRange = failSpec?.[1] ? /^(\d+)(?:-(\d+))?$/.exec(failSpec[1]) : null
      const shouldFail = failSpec && failSpec[0] === key && failRange && count >= Number(failRange[1]) && count <= Number(failRange[2] ?? failRange[1])
      if (shouldFail) {
        res.writeHead(500, { 'content-type': 'text/plain' }).end('injected upload failure')
        return
      }
      const customMetadata = {}
      if (!dropMetadata) {
        for (const [name, value] of Object.entries(req.headers)) {
          if (name.startsWith('x-amz-meta-') && typeof value === 'string') {
            customMetadata[name.slice('x-amz-meta-'.length)] = value
          }
        }
      }
      const contentType = typeof req.headers['content-type'] === 'string' ? req.headers['content-type'] : 'application/octet-stream'
      mkdirSync(dirname(filePath), { recursive: true })
      writeFileSync(filePath, body)
      mkdirSync(dirname(metaPath), { recursive: true })
      writeFileSync(metaPath, JSON.stringify({ contentType, customMetadata }))
      requests.push({ method: 'PUT', key, contentType, customMetadata, bytes: body.length })
      res.writeHead(200, { etag: `"${sha256Hex(body)}"` }).end()
      return
    }
    res.writeHead(405).end()
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  return {
    endpoint: `http://127.0.0.1:${server.address().port}`,
    accessKeyId,
    secretAccessKey,
    requests,
    close: () => new Promise((resolve) => server.close(resolve)),
  }
}