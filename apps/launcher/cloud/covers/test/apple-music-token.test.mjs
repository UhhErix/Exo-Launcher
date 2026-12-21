import assert from 'node:assert/strict'
import { generateKeyPairSync, verify } from 'node:crypto'
import { test } from 'node:test'
import { mapsAccessToken, mintDeveloperToken, mintWeatherToken, pemToDer } from '../src/apple-music-token.js'

const { publicKey, privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' })
const pem = privateKey.export({ type: 'pkcs8', format: 'pem' })
const NOW = 1700000000

test('a minted token carries the ES256 header and the six-hour claims bound to the Exo page origin, and its signature verifies', async () => {
  const { token, expiresAtSeconds } = await mintDeveloperToken({ teamId: 'TEAM000000', keyId: 'KEY0000000', privateKeyPem: pem }, NOW)
  const [head, body, signature] = token.split('.')
  assert.deepEqual(JSON.parse(Buffer.from(head, 'base64url')), { alg: 'ES256', kid: 'KEY0000000', typ: 'JWT' })
  assert.deepEqual(JSON.parse(Buffer.from(body, 'base64url')), { iss: 'TEAM000000', iat: NOW, exp: NOW + 21600, origin: ['https://music.exo.local'] })
  assert.equal(expiresAtSeconds, NOW + 21600)
  assert.equal(verify('sha256', Buffer.from(`${head}.${body}`), { key: publicKey, dsaEncoding: 'ieee-p1363' }, Buffer.from(signature, 'base64url')), true)
  assert.equal(verify('sha256', Buffer.from(`${head}.forged`), { key: publicKey, dsaEncoding: 'ieee-p1363' }, Buffer.from(signature, 'base64url')), false)
})

test('missing secrets and a non-PEM key are refused instead of signed', async () => {
  await assert.rejects(mintDeveloperToken({ teamId: '', keyId: 'KEY0000000', privateKeyPem: pem }, NOW))
  await assert.rejects(mintDeveloperToken({ teamId: 'TEAM000000', keyId: 'KEY0000000', privateKeyPem: 'not a key' }, NOW))
  await assert.rejects(mintDeveloperToken({ teamId: 'TEAM000000', keyId: 'KEY0000000', privateKeyPem: '' }, NOW))
})

test('pemToDer reads the key out of its PEM lines', () => {
  const der = pemToDer(pem)
  assert.ok(der.length > 100)
  assert.throws(() => pemToDer('-----BEGIN PRIVATE KEY-----\n@@@\n-----END PRIVATE KEY-----'))
})

test('WeatherKit and Maps sign their own ES256 claims, and only the exchanged Maps token is returned', async (t) => {
  const secrets = { teamId: 'TEAM000000', keyId: 'KEY0000000', privateKeyPem: pem, serviceId: 'test.weather' }
  const check = (jwt, header, payload) => {
    const [head, body, signature] = jwt.split('.')
    assert.deepEqual(JSON.parse(Buffer.from(head, 'base64url')), { alg: 'ES256', kid: secrets.keyId, ...header })
    assert.deepEqual(JSON.parse(Buffer.from(body, 'base64url')), { iss: secrets.teamId, iat: NOW, exp: NOW + 3600, ...payload })
    assert.ok(verify('sha256', Buffer.from(`${head}.${body}`), { key: publicKey, dsaEncoding: 'ieee-p1363' }, Buffer.from(signature, 'base64url')))
  }
  const weather = await mintWeatherToken(secrets, NOW)
  check(weather.token, { id: `${secrets.teamId}.${secrets.serviceId}` }, { sub: secrets.serviceId })
  assert.equal(weather.expiresAtSeconds, NOW + 3600)
  const accessToken = crypto.randomUUID()
  t.mock.method(globalThis, 'fetch', async (url, init) => {
    assert.equal(url, 'https://maps-api.apple.com/v1/token')
    assert.ok(init.headers.Authorization.startsWith('Bearer '))
    check(init.headers.Authorization.slice(7), { typ: 'JWT' }, {})
    return Response.json({ accessToken, expiresInSeconds: 1800 })
  })
  const maps = await mapsAccessToken(secrets, NOW)
  assert.ok(maps.token === accessToken)
  assert.equal(maps.expiresAtSeconds, NOW + 1800)
})

test('Maps fails closed on an unsuccessful exchange or an expired access token', async (t) => {
  const secrets = { teamId: 'TEAM000000', keyId: 'KEY0000000', privateKeyPem: pem }
  const mock = t.mock.method(globalThis, 'fetch', async () => new Response(null, { status: 403 }))
  await assert.rejects(mapsAccessToken(secrets, NOW))
  mock.mock.mockImplementation(async () => Response.json({ accessToken: crypto.randomUUID(), expiresInSeconds: 0 }))
  await assert.rejects(mapsAccessToken(secrets, NOW))
})
