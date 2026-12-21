import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  deleteObject,
  deletePrefix,
  encodeS3Key,
  getObject,
  headObject,
  listObjects,
  putObject,
  s3ObjectUrl,
  signS3Request,
  validateAccountId,
  validateLoopbackEndpoint,
} from '../r2-s3.mjs'
import { readObjectMeta, startFakeR2S3, writeObjectWithMeta } from './fixtures/fake-r2-s3.mjs'

const r2s3Script = fileURLToPath(new URL('../r2-s3.mjs', import.meta.url))
const ACCOUNT_ID = '0123456789abcdef0123456789abcdef'

test('encodeS3Key keeps slashes literal and RFC3986-encodes reserved characters', () => {
  assert.equal(encodeS3Key('launcher/v0.1.0/ExoLauncher-Setup.exe'), 'launcher/v0.1.0/ExoLauncher-Setup.exe')
  assert.equal(encodeS3Key("launcher/v0.1.0/file (1)!'.txt"), 'launcher/v0.1.0/file%20%281%29%21%27.txt')
})

test('s3ObjectUrl validates accountId and restricts --endpoint to loopback hosts', () => {
  assert.equal(
    s3ObjectUrl({ accountId: ACCOUNT_ID, bucket: 'exo-releases', key: 'launcher/latest.json' }).href,
    `https://${ACCOUNT_ID}.r2.cloudflarestorage.com/exo-releases/launcher/latest.json`,
  )
  assert.equal(
    s3ObjectUrl({ endpoint: 'http://127.0.0.1:9000/', bucket: 'exo-releases', key: 'launcher/CHANGELOG.md' }).href,
    'http://127.0.0.1:9000/exo-releases/launcher/CHANGELOG.md',
  )
  assert.equal(validateLoopbackEndpoint('http://localhost:8080/'), 'http://localhost:8080')
  assert.equal(validateLoopbackEndpoint('http://[::1]:8080/'), 'http://[::1]:8080')
  assert.equal(validateAccountId(ACCOUNT_ID.toUpperCase()), ACCOUNT_ID)

  for (const badAccount of ['evil.com#', 'abc123', `${ACCOUNT_ID}/x`, `${ACCOUNT_ID}?x`, 'zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz']) {
    assert.throws(() => s3ObjectUrl({ accountId: badAccount, bucket: 'exo-releases', key: 'a/b' }), /invalid CLOUDFLARE_ACCOUNT_ID/)
  }
  for (const badEndpoint of ['https://evil.example.com', 'http://127.0.0.1.evil.com', 'http://user:pass@127.0.0.1:9000', 'ftp://127.0.0.1:9000']) {
    assert.throws(() => s3ObjectUrl({ endpoint: badEndpoint, bucket: 'exo-releases', key: 'a/b' }), /invalid --endpoint/)
  }
})

test('signS3Request matches exact deterministic R2 digest and official AWS S3 SigV4 vector', () => {
  const r2Headers = signS3Request({
    method: 'PUT',
    url: `https://${ACCOUNT_ID}.r2.cloudflarestorage.com/exo-releases/launcher/CHANGELOG.md`,
    accessKeyId: 'AKIAEXAMPLE',
    secretAccessKey: 'SECRETEXAMPLE',
    contentType: 'text/markdown; charset=utf-8',
    payloadSha256: 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
    customMetadata: { epoch: '2', tag: 'v0.1.0' },
    date: new Date('2026-12-09T12:00:00Z'),
  })
  assert.equal(r2Headers['x-amz-date'], '20261209T120000Z')
  assert.equal(r2Headers['x-amz-meta-epoch'], '2')
  assert.equal(r2Headers['x-amz-meta-tag'], 'v0.1.0')
  assert.equal(
    r2Headers.authorization,
    'AWS4-HMAC-SHA256 Credential=AKIAEXAMPLE/20261209/auto/s3/aws4_request, SignedHeaders=content-type;host;x-amz-content-sha256;x-amz-date;x-amz-meta-epoch;x-amz-meta-tag, Signature=645862f50b00f7ca30088823a0e34e698b14e183d5cb58ca4139bcfecbb243f5',
  )

  const awsHeaders = signS3Request({
    method: 'GET',
    url: 'https://examplebucket.s3.amazonaws.com/test.txt',
    accessKeyId: 'AKIAIOSFODNN7EXAMPLE',
    secretAccessKey: 'wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY',
    payloadSha256: 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
    extraHeaders: { range: 'bytes=0-9' },
    region: 'us-east-1',
    date: new Date('2013-05-24T00:00:00Z'),
  })
  assert.equal(
    awsHeaders.authorization,
    'AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41',
  )
})

test('putObject, headObject, getObject (streaming + 0-byte), listObjects (paginated), deleteObject, and deletePrefix work with slash keys', async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'exo-r2-s3-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const s3 = await startFakeR2S3(root)
  t.after(() => s3.close())
  const creds = { endpoint: s3.endpoint, accessKeyId: s3.accessKeyId, secretAccessKey: s3.secretAccessKey, bucket: 'exo-releases', retryBaseMs: 1 }

  const changelogPath = join(root, 'src-changelog.md')
  writeFileSync(changelogPath, '# Changelog\n\n## 0.1.0 beta\n')
  const emptyPath = join(root, 'empty.bin')
  writeFileSync(emptyPath, '')

  assert.deepEqual(await headObject({ ...creds, key: 'launcher/CHANGELOG.md' }), { exists: false, customMetadata: {} })

  await putObject({ ...creds, key: 'launcher/CHANGELOG.md', filePath: changelogPath, contentType: 'text/markdown; charset=utf-8', customMetadata: { epoch: '2', tag: 'v0.1.0' } })
  await putObject({ ...creds, key: 'launcher/v0.1.0/empty.bin', filePath: emptyPath, contentType: 'application/octet-stream', customMetadata: { epoch: '2' } })
  assert.deepEqual(readObjectMeta(root, 'launcher/CHANGELOG.md'), {
    contentType: 'text/markdown; charset=utf-8',
    customMetadata: { epoch: '2', tag: 'v0.1.0' },
  })
  assert.deepEqual(await headObject({ ...creds, key: 'launcher/CHANGELOG.md' }), {
    exists: true,
    customMetadata: { epoch: '2', tag: 'v0.1.0' },
  })

  const outFile = join(root, 'downloaded-changelog.md')
  const got = await getObject({ ...creds, key: 'launcher/CHANGELOG.md', filePath: outFile })
  assert.equal(got.exists, true)
  assert.equal(readFileSync(outFile, 'utf8'), '# Changelog\n\n## 0.1.0 beta\n')
  const emptyOut = join(root, 'downloaded-empty.bin')
  const emptyGot = await getObject({ ...creds, key: 'launcher/v0.1.0/empty.bin', filePath: emptyOut })
  assert.equal(emptyGot.exists, true)
  assert.equal(emptyGot.size, 0)
  assert.equal(readFileSync(emptyOut).length, 0)

  const missingFile = join(root, 'missing.bin')
  assert.deepEqual(await getObject({ ...creds, key: 'launcher/does-not-exist', filePath: missingFile }), { exists: false })
  assert.equal(existsSync(missingFile), false)

  writeObjectWithMeta(root, 'launcher/v3.1.0/a.bin', 'a')
  writeObjectWithMeta(root, 'launcher/v3.1.0/b.bin', 'b')
  writeObjectWithMeta(root, 'launcher/v3.2.0/c.bin', 'c')
  writeObjectWithMeta(root, 'cinema/latest.json', '{"tag":"v1.5.0"}')

  const paged = await listObjects({ ...creds, prefix: 'launcher/', maxKeys: 2 })
  assert.deepEqual(paged.map((i) => i.key), [
    'launcher/CHANGELOG.md',
    'launcher/v0.1.0/empty.bin',
    'launcher/v3.1.0/a.bin',
    'launcher/v3.1.0/b.bin',
    'launcher/v3.2.0/c.bin',
  ])

  await deleteObject({ ...creds, key: 'launcher/CHANGELOG.md' })
  assert.equal(existsSync(join(root, 'launcher', 'CHANGELOG.md')), false)

  const pruned = await deletePrefix({ ...creds, prefix: 'launcher/v3.' })
  assert.deepEqual(pruned.deleted, ['launcher/v3.1.0/a.bin', 'launcher/v3.1.0/b.bin', 'launcher/v3.2.0/c.bin'])
  assert.deepEqual((await listObjects({ ...creds, prefix: 'launcher/v3.' })), [])
  assert.equal(existsSync(join(root, 'cinema', 'latest.json')), true)
  assert.equal(existsSync(join(root, 'launcher', 'v0.1.0', 'empty.bin')), true)

  await assert.rejects(() => deletePrefix({ ...creds, prefix: '' }), /non-empty --prefix/)
})

test('deleteObject and deletePrefix fail verification when remote delete silently leaves slash keys behind', async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'exo-r2-s3-noop-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  writeObjectWithMeta(root, 'launcher/latest.json', '{}')
  writeObjectWithMeta(root, 'launcher/v4.1.0/setup.exe', 'bytes')
  const s3 = await startFakeR2S3(root, { noopDelete: true })
  t.after(() => s3.close())
  const creds = { endpoint: s3.endpoint, accessKeyId: s3.accessKeyId, secretAccessKey: s3.secretAccessKey, bucket: 'exo-releases', retryBaseMs: 1 }

  await assert.rejects(
    () => deleteObject({ ...creds, key: 'launcher/latest.json' }),
    /DELETE verification failed: exo-releases\/launcher\/latest\.json still exists/,
  )
  await assert.rejects(
    () => deletePrefix({ ...creds, prefix: 'launcher/v4.' }),
    /delete-prefix verification failed: 1 object\(s\) still remain/,
  )
})

test('transient 502 errors retry cleanly while 403 fails immediately without leaking credentials', async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'exo-r2-s3-retry-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const s3 = await startFakeR2S3(root, { transientFailures: { PUT: 1, HEAD: 1, GET: 1, DELETE: 1 } })
  t.after(() => s3.close())
  const filePath = join(root, 'payload.txt')
  writeFileSync(filePath, 'hello retry')
  const creds = { endpoint: s3.endpoint, accessKeyId: s3.accessKeyId, secretAccessKey: s3.secretAccessKey, bucket: 'exo-releases', retryBaseMs: 1 }

  await putObject({ ...creds, key: 'launcher/retry/test.txt', filePath, customMetadata: { epoch: '2' } })
  assert.equal((await headObject({ ...creds, key: 'launcher/retry/test.txt' })).exists, true)
  const out = join(root, 'retry-out.txt')
  assert.equal((await getObject({ ...creds, key: 'launcher/retry/test.txt', filePath: out })).exists, true)
  assert.equal(readFileSync(out, 'utf8'), 'hello retry')
  await deleteObject({ ...creds, key: 'launcher/retry/test.txt' })

  const secret = 'super-secret-value-never-print'
  await assert.rejects(
    () => putObject({ ...creds, secretAccessKey: secret, key: 'launcher/retry/auth.txt', filePath }),
    (err) => {
      assert.match(err.message, /HTTP 403/)
      assert.equal(err.message.includes(secret), false)
      assert.equal(err.message.includes(s3.accessKeyId), false)
      return true
    },
  )
})

test('a connection dropped mid-stream retries and leaves only the complete downloaded file', { timeout: 10_000 }, async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'exo-r2-s3-disconnect-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  writeObjectWithMeta(root, 'launcher/v0.1.0/setup.exe', 'the complete installer bytes')
  const s3 = await startFakeR2S3(root, { disconnects: { GET: 1 } })
  t.after(() => s3.close())
  const out = join(root, 'downloaded.exe')
  const result = await getObject({
    endpoint: s3.endpoint,
    accessKeyId: s3.accessKeyId,
    secretAccessKey: s3.secretAccessKey,
    bucket: 'exo-releases',
    key: 'launcher/v0.1.0/setup.exe',
    filePath: out,
    retryBaseMs: 1,
  })
  assert.equal(result.exists, true)
  assert.equal(readFileSync(out, 'utf8'), 'the complete installer bytes')
  assert.equal(s3.requests.filter((request) => request.method === 'GET').length, 1, 'only the retry reaches the object handler')
})

test('r2-s3.mjs CLI supports get, list, delete, delete-prefix, and assert-empty', async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'exo-r2-s3-cli-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  writeObjectWithMeta(root, 'launcher/v1.0.0/setup.exe', 'old-installer')
  writeObjectWithMeta(root, '_fill/launcher/lock1', 'lock')
  writeObjectWithMeta(root, 'cinema/latest.json', '{}')
  const s3 = await startFakeR2S3(root)
  t.after(() => s3.close())

  const env = { ...process.env, R2_ACCESS_KEY_ID: s3.accessKeyId, R2_SECRET_ACCESS_KEY: s3.secretAccessKey }
  const run = (args) => new Promise((resolve) => {
    const child = spawn('node', [r2s3Script, ...args, '--bucket', 'exo-releases', '--endpoint', s3.endpoint], { env })
    let stdout = ''
    let stderr = ''
    child.stdout.on('data', (d) => { stdout += d })
    child.stderr.on('data', (d) => { stderr += d })
    child.on('close', (status) => resolve({ status, stdout, stderr }))
  })

  const outFile = join(root, 'got.exe')
  assert.equal((await run(['get', '--key', 'launcher/v1.0.0/setup.exe', '--file', outFile])).status, 0)
  assert.equal(readFileSync(outFile, 'utf8'), 'old-installer')
  assert.equal((await run(['get', '--key', 'launcher/missing', '--file', join(root, 'miss')])).status, 44)

  const listed = await run(['list', '--prefix', 'launcher/'])
  assert.equal(listed.status, 0, listed.stderr)
  assert.deepEqual(JSON.parse(listed.stdout).map((i) => i.key), ['launcher/v1.0.0/setup.exe'])

  assert.equal((await run(['assert-empty', '--prefix', 'launcher/'])).status, 1)
  assert.equal((await run(['delete-prefix', '--prefix', 'launcher/v1.'])).status, 0)
  assert.equal((await run(['assert-empty', '--prefix', 'launcher/'])).status, 0)

  assert.equal((await run(['delete', '--key', '_fill/launcher/lock1'])).status, 0)
  assert.equal((await run(['assert-empty', '--prefix', '_fill/launcher/'])).status, 0)
  assert.equal(existsSync(join(root, 'cinema', 'latest.json')), true)
})