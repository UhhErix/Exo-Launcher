import { createHash, createHmac } from 'node:crypto'
import { createReadStream, createWriteStream, mkdirSync, rmSync, statSync } from 'node:fs'
import { request as httpRequest } from 'node:http'
import { request as httpsRequest } from 'node:https'
import { dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const EMPTY_SHA256 = 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855'
const REGION = 'auto'
const SERVICE = 's3'
const LOOPBACK_HOSTS = new Set(['127.0.0.1', 'localhost', '[::1]'])

export function rfc3986(value) {
  return encodeURIComponent(String(value)).replace(/[!'()*]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`)
}

export function encodeS3Key(key) {
  return String(key).split('/').map(rfc3986).join('/')
}

export function validateAccountId(accountId) {
  const value = String(accountId ?? '').trim()
  if (!/^[0-9a-f]{32}$/i.test(value)) {
    throw new Error('invalid CLOUDFLARE_ACCOUNT_ID: expected 32 hexadecimal characters')
  }
  return value.toLowerCase()
}

export function validateLoopbackEndpoint(endpoint) {
  let parsed
  try {
    parsed = new URL(String(endpoint))
  } catch {
    throw new Error('invalid --endpoint URL')
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    throw new Error(`invalid --endpoint protocol: ${parsed.protocol}`)
  }
  if (parsed.username || parsed.password) {
    throw new Error('invalid --endpoint: embedded credentials are not allowed')
  }
  if (!LOOPBACK_HOSTS.has(parsed.hostname.toLowerCase())) {
    throw new Error(`invalid --endpoint host "${parsed.hostname}": only loopback hosts (127.0.0.1, localhost, [::1]) are allowed`)
  }
  return parsed.href.replace(/\/+$/, '')
}

function validateBucket(bucket) {
  const value = String(bucket ?? '').trim()
  if (!/^[a-z0-9][a-z0-9.-]{1,61}[a-z0-9]$/.test(value)) {
    throw new Error(`invalid R2 bucket name: ${bucket}`)
  }
  return value
}

export function s3BucketUrl({ endpoint, accountId, bucket }) {
  const safeBucket = validateBucket(bucket)
  if (endpoint) {
    const base = validateLoopbackEndpoint(endpoint)
    return new URL(`${base}/${rfc3986(safeBucket)}`)
  }
  const safeAccount = validateAccountId(accountId)
  const expectedHost = `${safeAccount}.r2.cloudflarestorage.com`
  const url = new URL(`https://${expectedHost}/${rfc3986(safeBucket)}`)
  if (url.hostname !== expectedHost) {
    throw new Error(`unexpected R2 S3 hostname: ${url.hostname}`)
  }
  return url
}

export function s3ObjectUrl({ endpoint, accountId, bucket, key }) {
  if (!key || String(key).trim() === '') {
    throw new Error('R2 object key is required')
  }
  const bucketUrl = s3BucketUrl({ endpoint, accountId, bucket })
  return new URL(`${bucketUrl.href}/${encodeS3Key(key)}`)
}

function sha256Hex(input) {
  return createHash('sha256').update(input).digest('hex')
}

function hmac(key, data) {
  return createHmac('sha256', key).update(data).digest()
}

export function formatAmzDate(date = new Date()) {
  const iso = date.toISOString().replace(/[-:]/g, '')
  return `${iso.slice(0, 15)}Z`
}

export function signS3Request({
  method,
  url,
  accessKeyId,
  secretAccessKey,
  contentType,
  payloadSha256,
  customMetadata = {},
  extraHeaders = {},
  region = REGION,
  date = new Date(),
}) {
  const parsed = typeof url === 'string' ? new URL(url) : url
  const amzDate = formatAmzDate(date)
  const dateStamp = amzDate.slice(0, 8)
  const defaultPort = parsed.protocol === 'https:' ? '443' : '80'
  const host = parsed.port && parsed.port !== defaultPort ? `${parsed.hostname}:${parsed.port}` : parsed.hostname
  const headers = {
    host,
    'x-amz-content-sha256': payloadSha256,
    'x-amz-date': amzDate,
  }
  if (contentType) headers['content-type'] = contentType
  for (const [rawKey, rawValue] of Object.entries(extraHeaders)) {
    headers[String(rawKey).trim().toLowerCase()] = String(rawValue).trim()
  }
  for (const [rawKey, rawValue] of Object.entries(customMetadata)) {
    const metaKey = String(rawKey).trim().toLowerCase()
    if (!/^[a-z0-9_-]+$/.test(metaKey)) throw new Error(`invalid custom metadata key: ${rawKey}`)
    headers[`x-amz-meta-${metaKey}`] = String(rawValue).trim()
  }
  const names = Object.keys(headers).sort()
  const canonicalHeaders = names.map((name) => `${name}:${String(headers[name]).trim().replace(/\s+/g, ' ')}\n`).join('')
  const signedHeaders = names.join(';')
  const canonicalQuery = [...parsed.searchParams.entries()]
    .sort(([aKey, aVal], [bKey, bVal]) => (aKey === bKey ? (aVal < bVal ? -1 : aVal > bVal ? 1 : 0) : aKey < bKey ? -1 : 1))
    .map(([k, v]) => `${rfc3986(k)}=${rfc3986(v)}`)
    .join('&')
  const canonicalRequest = [method.toUpperCase(), parsed.pathname, canonicalQuery, canonicalHeaders, signedHeaders, payloadSha256].join('\n')
  const credentialScope = `${dateStamp}/${region}/${SERVICE}/aws4_request`
  const stringToSign = ['AWS4-HMAC-SHA256', amzDate, credentialScope, sha256Hex(canonicalRequest)].join('\n')
  const kDate = hmac(`AWS4${secretAccessKey}`, dateStamp)
  const kRegion = hmac(kDate, region)
  const kService = hmac(kRegion, SERVICE)
  const kSigning = hmac(kService, 'aws4_request')
  const signature = createHmac('sha256', kSigning).update(stringToSign).digest('hex')
  headers.authorization = `AWS4-HMAC-SHA256 Credential=${accessKeyId}/${credentialScope}, SignedHeaders=${signedHeaders}, Signature=${signature}`
  return headers
}

export function sha256File(filePath) {
  return new Promise((resolve, reject) => {
    const hash = createHash('sha256')
    const stream = createReadStream(filePath)
    stream.on('data', (chunk) => hash.update(chunk))
    stream.on('error', reject)
    stream.on('end', () => resolve(hash.digest('hex')))
  })
}

function makeRetryableError(message, status = 0) {
  const err = new Error(message)
  err.retryable = true
  if (status) err.status = status
  return err
}

function isRetryableStatus(status) {
  return status === 429 || (status >= 500 && status <= 599)
}

async function withRetry(fn, { maxAttempts = 3, retryBaseMs = 500 } = {}) {
  const attempts = Math.max(1, Number(maxAttempts) || 1)
  const baseMs = Math.max(0, Number(retryBaseMs) || 0)
  for (let attempt = 1; attempt <= attempts; attempt++) {
    try {
      return await fn(attempt)
    } catch (err) {
      if (!err?.retryable || attempt >= attempts) throw err
      const delay = baseMs * (2 ** (attempt - 1))
      if (delay > 0) await new Promise((resolve) => setTimeout(resolve, delay))
    }
  }
}

function sendSigned({
  method,
  url,
  headers,
  filePath = null,
  contentLength = null,
  destFile = null,
  maxBodyBytes = 16 * 1024 * 1024,
  timeoutMs = 900_000,
}) {
  return new Promise((resolve, reject) => {
    let settled = false
    const done = (value) => {
      if (settled) return
      settled = true
      resolve(value)
    }
    const fail = (err, retryable = false) => {
      if (settled) return
      settled = true
      if (retryable && err && typeof err === 'object') err.retryable = true
      reject(err)
    }
    const requester = url.protocol === 'https:' ? httpsRequest : httpRequest
    const reqHeaders = { ...headers }
    if (contentLength !== null) reqHeaders['content-length'] = String(contentLength)
    const req = requester(url, { method, headers: reqHeaders, timeout: timeoutMs }, (res) => {
      const status = res.statusCode ?? 0
      res.on('error', (err) => fail(err, true))
      res.on('close', () => {
        if (!settled && !res.complete) {
          fail(makeRetryableError(`R2 S3 ${method} connection closed before response completed`))
        }
      })
      if (destFile && status >= 200 && status < 300) {
        mkdirSync(dirname(destFile), { recursive: true })
        const out = createWriteStream(destFile)
        let bytesWritten = 0
        res.on('data', (chunk) => { bytesWritten += chunk.length })
        out.on('error', (err) => {
          rmSync(destFile, { force: true })
          fail(err, false)
        })
        res.on('error', () => {
          out.destroy()
          rmSync(destFile, { force: true })
        })
        res.on('close', () => {
          if (!res.complete) {
            out.destroy()
            rmSync(destFile, { force: true })
          }
        })
        out.on('finish', () => {
          done({ status, headers: res.headers, body: '', bytesWritten })
        })
        res.pipe(out)
        return
      }
      const chunks = []
      let total = 0
      res.on('data', (chunk) => {
        if (total < maxBodyBytes) {
          const remaining = maxBodyBytes - total
          chunks.push(chunk.length <= remaining ? chunk : chunk.subarray(0, remaining))
        }
        total += chunk.length
      })
      res.on('end', () => {
        const buffer = Buffer.concat(chunks)
        done({ status, headers: res.headers, body: buffer.toString('utf8'), buffer })
      })
    })
    req.on('timeout', () => req.destroy(makeRetryableError(`R2 S3 ${method} timed out after ${timeoutMs}ms`)))
    req.on('error', (err) => fail(err, true))
    if (filePath && contentLength > 0) {
      const stream = createReadStream(filePath)
      stream.on('error', (err) => {
        req.destroy()
        fail(err, false)
      })
      stream.pipe(req)
    } else {
      req.end()
    }
  })
}

function extractCustomMetadata(headers) {
  const customMetadata = {}
  for (const [name, value] of Object.entries(headers)) {
    if (name.startsWith('x-amz-meta-') && typeof value === 'string') {
      customMetadata[name.slice('x-amz-meta-'.length)] = value
    }
  }
  return customMetadata
}

function decodeXmlEntities(text) {
  return String(text).replace(/&(#x[0-9a-fA-F]+|#\d+|amp|lt|gt|quot|apos);/g, (_, entity) => {
    if (entity === 'amp') return '&'
    if (entity === 'lt') return '<'
    if (entity === 'gt') return '>'
    if (entity === 'quot') return '"'
    if (entity === 'apos') return "'"
    if (entity.startsWith('#x')) return String.fromCodePoint(Number.parseInt(entity.slice(2), 16))
    return String.fromCodePoint(Number.parseInt(entity.slice(1), 10))
  })
}

function extractXmlTag(xml, tag) {
  const match = new RegExp(`<${tag}>([\\s\\S]*?)</${tag}>`).exec(xml)
  return match ? decodeXmlEntities(match[1]) : null
}

function parseListObjectsXml(xml) {
  const contents = []
  const blockRe = /<Contents>([\s\S]*?)<\/Contents>/g
  for (const match of xml.matchAll(blockRe)) {
    const block = match[1]
    const key = extractXmlTag(block, 'Key')
    if (key === null) continue
    const sizeText = extractXmlTag(block, 'Size')
    const etag = extractXmlTag(block, 'ETag')
    const lastModified = extractXmlTag(block, 'LastModified')
    contents.push({
      key,
      size: sizeText !== null ? Number(sizeText) : 0,
      etag: etag ? etag.replace(/^"|"$/g, '') : '',
      lastModified: lastModified ?? '',
    })
  }
  const isTruncated = extractXmlTag(xml, 'IsTruncated') === 'true'
  const nextContinuationToken = extractXmlTag(xml, 'NextContinuationToken')
  return { contents, isTruncated, nextContinuationToken }
}

export async function putObject({
  endpoint,
  accountId,
  accessKeyId,
  secretAccessKey,
  bucket,
  key,
  filePath,
  contentType = 'application/octet-stream',
  customMetadata = {},
  maxAttempts = 3,
  retryBaseMs = 500,
}) {
  const size = statSync(filePath).size
  const payloadSha256 = size === 0 ? EMPTY_SHA256 : await sha256File(filePath)
  const url = s3ObjectUrl({ endpoint, accountId, bucket, key })
  return withRetry(async () => {
    const headers = signS3Request({ method: 'PUT', url, accessKeyId, secretAccessKey, contentType, payloadSha256, customMetadata })
    const res = await sendSigned({ method: 'PUT', url, headers, filePath, contentLength: size, timeoutMs: 900_000 })
    if (res.status < 200 || res.status >= 300) {
      const msg = `R2 S3 PUT ${bucket}/${key} failed with HTTP ${res.status}: ${res.body.trim().slice(0, 300)}`
      if (isRetryableStatus(res.status)) throw makeRetryableError(msg, res.status)
      throw new Error(msg)
    }
    return res
  }, { maxAttempts, retryBaseMs })
}

export async function headObject({
  endpoint,
  accountId,
  accessKeyId,
  secretAccessKey,
  bucket,
  key,
  maxAttempts = 3,
  retryBaseMs = 500,
}) {
  const url = s3ObjectUrl({ endpoint, accountId, bucket, key })
  return withRetry(async () => {
    const headers = signS3Request({ method: 'HEAD', url, accessKeyId, secretAccessKey, payloadSha256: EMPTY_SHA256 })
    const res = await sendSigned({ method: 'HEAD', url, headers, timeoutMs: 30_000 })
    if (res.status === 404) return { exists: false, customMetadata: {} }
    if (res.status < 200 || res.status >= 300) {
      const msg = `R2 S3 HEAD ${bucket}/${key} failed with HTTP ${res.status}: ${res.body.trim().slice(0, 300)}`
      if (isRetryableStatus(res.status)) throw makeRetryableError(msg, res.status)
      throw new Error(msg)
    }
    return { exists: true, customMetadata: extractCustomMetadata(res.headers) }
  }, { maxAttempts, retryBaseMs })
}

export async function getObject({
  endpoint,
  accountId,
  accessKeyId,
  secretAccessKey,
  bucket,
  key,
  filePath = null,
  maxAttempts = 3,
  retryBaseMs = 500,
}) {
  const url = s3ObjectUrl({ endpoint, accountId, bucket, key })
  return withRetry(async () => {
    const headers = signS3Request({ method: 'GET', url, accessKeyId, secretAccessKey, payloadSha256: EMPTY_SHA256 })
    const res = await sendSigned({ method: 'GET', url, headers, destFile: filePath, timeoutMs: 900_000 })
    if (res.status === 404) {
      if (filePath) rmSync(filePath, { force: true })
      return { exists: false }
    }
    if (res.status < 200 || res.status >= 300) {
      if (filePath) rmSync(filePath, { force: true })
      const msg = `R2 S3 GET ${bucket}/${key} failed with HTTP ${res.status}: ${res.body.trim().slice(0, 300)}`
      if (isRetryableStatus(res.status)) throw makeRetryableError(msg, res.status)
      throw new Error(msg)
    }
    return {
      exists: true,
      size: filePath ? res.bytesWritten : res.buffer.length,
      contentType: typeof res.headers['content-type'] === 'string' ? res.headers['content-type'] : '',
      customMetadata: extractCustomMetadata(res.headers),
      ...(filePath ? {} : { buffer: res.buffer }),
    }
  }, { maxAttempts, retryBaseMs })
}

export async function listObjects({
  endpoint,
  accountId,
  accessKeyId,
  secretAccessKey,
  bucket,
  prefix = '',
  maxKeys = 1000,
  maxAttempts = 3,
  retryBaseMs = 500,
}) {
  const bucketUrl = s3BucketUrl({ endpoint, accountId, bucket })
  const items = []
  let continuationToken = null
  for (;;) {
    const url = new URL(bucketUrl.href)
    url.searchParams.set('list-type', '2')
    url.searchParams.set('max-keys', String(maxKeys))
    if (prefix) url.searchParams.set('prefix', prefix)
    if (continuationToken) url.searchParams.set('continuation-token', continuationToken)
    const page = await withRetry(async () => {
      const headers = signS3Request({ method: 'GET', url, accessKeyId, secretAccessKey, payloadSha256: EMPTY_SHA256 })
      const res = await sendSigned({ method: 'GET', url, headers, timeoutMs: 60_000 })
      if (res.status < 200 || res.status >= 300) {
        const msg = `R2 S3 LIST ${bucket} (prefix="${prefix}") failed with HTTP ${res.status}: ${res.body.trim().slice(0, 300)}`
        if (isRetryableStatus(res.status)) throw makeRetryableError(msg, res.status)
        throw new Error(msg)
      }
      return parseListObjectsXml(res.body)
    }, { maxAttempts, retryBaseMs })
    items.push(...page.contents)
    if (!page.isTruncated) break
    if (!page.nextContinuationToken) {
      throw new Error(`R2 S3 LIST ${bucket} returned IsTruncated=true without NextContinuationToken`)
    }
    continuationToken = page.nextContinuationToken
  }
  return items
}

export async function deleteObject({
  endpoint,
  accountId,
  accessKeyId,
  secretAccessKey,
  bucket,
  key,
  verify = true,
  maxAttempts = 3,
  retryBaseMs = 500,
}) {
  const url = s3ObjectUrl({ endpoint, accountId, bucket, key })
  await withRetry(async () => {
    const headers = signS3Request({ method: 'DELETE', url, accessKeyId, secretAccessKey, payloadSha256: EMPTY_SHA256 })
    const res = await sendSigned({ method: 'DELETE', url, headers, timeoutMs: 30_000 })
    if (res.status !== 204 && res.status !== 200 && res.status !== 404) {
      const msg = `R2 S3 DELETE ${bucket}/${key} failed with HTTP ${res.status}: ${res.body.trim().slice(0, 300)}`
      if (isRetryableStatus(res.status)) throw makeRetryableError(msg, res.status)
      throw new Error(msg)
    }
  }, { maxAttempts, retryBaseMs })
  if (verify) {
    const listed = await listObjects({ endpoint, accountId, accessKeyId, secretAccessKey, bucket, prefix: key, maxAttempts, retryBaseMs })
    if (listed.some((item) => item.key === key)) {
      throw new Error(`R2 S3 DELETE verification failed: ${bucket}/${key} still exists after delete`)
    }
  }
  return { deleted: key }
}

export async function deletePrefix({
  endpoint,
  accountId,
  accessKeyId,
  secretAccessKey,
  bucket,
  prefix,
  maxAttempts = 3,
  retryBaseMs = 500,
}) {
  if (!prefix || String(prefix).trim() === '') {
    throw new Error('delete-prefix requires a non-empty --prefix')
  }
  const existing = await listObjects({ endpoint, accountId, accessKeyId, secretAccessKey, bucket, prefix, maxAttempts, retryBaseMs })
  for (const item of existing) {
    await deleteObject({ endpoint, accountId, accessKeyId, secretAccessKey, bucket, key: item.key, verify: false, maxAttempts, retryBaseMs })
  }
  const remaining = await listObjects({ endpoint, accountId, accessKeyId, secretAccessKey, bucket, prefix, maxAttempts, retryBaseMs })
  if (remaining.length > 0) {
    const sample = remaining.slice(0, 5).map((item) => item.key).join(', ')
    throw new Error(`R2 S3 delete-prefix verification failed: ${remaining.length} object(s) still remain under ${bucket}/${prefix} (${sample})`)
  }
  return { deleted: existing.map((item) => item.key), remaining: [] }
}

function parseArgs(argv) {
  const [command, ...rest] = argv
  const opts = { meta: {} }
  for (let i = 0; i < rest.length; i++) {
    const flag = rest[i]
    const next = rest[i + 1]
    if (flag === '--bucket') { opts.bucket = next; i++ }
    else if (flag === '--key') { opts.key = next; i++ }
    else if (flag === '--prefix') { opts.prefix = next; i++ }
    else if (flag === '--file') { opts.filePath = next; i++ }
    else if (flag === '--content-type') { opts.contentType = next; i++ }
    else if (flag === '--endpoint') { opts.endpoint = next; i++ }
    else if (flag === '--no-verify') { opts.noVerify = true }
    else if (flag === '--meta') {
      const eq = String(next ?? '').indexOf('=')
      if (eq <= 0) throw new Error(`invalid --meta value: ${next}`)
      opts.meta[next.slice(0, eq)] = next.slice(eq + 1)
      i++
    } else {
      throw new Error(`unknown argument: ${flag}`)
    }
  }
  return { command, opts }
}

async function main() {
  const { command, opts } = parseArgs(process.argv.slice(2))
  const accessKeyId = process.env.R2_ACCESS_KEY_ID?.trim()
  const secretAccessKey = process.env.R2_SECRET_ACCESS_KEY?.trim()
  const accountId = process.env.CLOUDFLARE_ACCOUNT_ID?.trim()
  if (!opts.bucket) throw new Error('--bucket is required')
  if (!accessKeyId || !secretAccessKey || (!opts.endpoint && !accountId)) {
    throw new Error('R2 S3 credentials missing: set CLOUDFLARE_ACCOUNT_ID, R2_ACCESS_KEY_ID, and R2_SECRET_ACCESS_KEY')
  }
  const common = {
    endpoint: opts.endpoint,
    accountId,
    accessKeyId,
    secretAccessKey,
    bucket: opts.bucket,
  }
  if (command === 'put') {
    if (!opts.key) throw new Error('--key is required for put')
    if (!opts.filePath) throw new Error('--file is required for put')
    await putObject({
      ...common,
      key: opts.key,
      filePath: opts.filePath,
      contentType: opts.contentType || 'application/octet-stream',
      customMetadata: opts.meta,
    })
    console.log(`Uploaded ${opts.bucket}/${opts.key}`)
  } else if (command === 'head') {
    if (!opts.key) throw new Error('--key is required for head')
    const info = await headObject({ ...common, key: opts.key })
    console.log(JSON.stringify(info))
    if (!info.exists) process.exitCode = 44
  } else if (command === 'get') {
    if (!opts.key) throw new Error('--key is required for get')
    if (!opts.filePath) throw new Error('--file is required for get')
    const info = await getObject({ ...common, key: opts.key, filePath: opts.filePath })
    if (!info.exists) {
      process.exitCode = 44
      return
    }
    console.log(JSON.stringify({ exists: true, size: info.size, contentType: info.contentType, customMetadata: info.customMetadata }))
  } else if (command === 'delete') {
    if (!opts.key) throw new Error('--key is required for delete')
    await deleteObject({ ...common, key: opts.key, verify: !opts.noVerify })
    console.log(`Deleted ${opts.bucket}/${opts.key}`)
  } else if (command === 'list') {
    const items = await listObjects({ ...common, prefix: opts.prefix ?? '' })
    console.log(JSON.stringify(items, null, 2))
  } else if (command === 'delete-prefix') {
    if (!opts.prefix) throw new Error('--prefix is required for delete-prefix')
    const result = await deletePrefix({ ...common, prefix: opts.prefix })
    console.log(JSON.stringify({ bucket: opts.bucket, prefix: opts.prefix, deletedCount: result.deleted.length, remainingCount: 0 }))
  } else if (command === 'assert-empty') {
    if (!opts.prefix) throw new Error('--prefix is required for assert-empty')
    const items = await listObjects({ ...common, prefix: opts.prefix })
    if (items.length > 0) {
      const sample = items.slice(0, 10).map((item) => item.key).join(', ')
      throw new Error(`prefix ${opts.bucket}/${opts.prefix} is not empty: ${items.length} object(s) remain (${sample})`)
    }
    console.log(JSON.stringify({ bucket: opts.bucket, prefix: opts.prefix, count: 0 }))
  } else {
    throw new Error(`unsupported command: ${command}`)
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(err.message)
    process.exit(1)
  })
}