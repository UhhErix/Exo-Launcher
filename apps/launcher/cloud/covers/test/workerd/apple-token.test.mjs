import { env } from 'cloudflare:test'
import { beforeAll, describe, expect, it } from 'vitest'
import worker from '../../src/worker.js'

let secretEnv

async function throwawayPem() {
  const pair = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify'])
  const der = new Uint8Array(await crypto.subtle.exportKey('pkcs8', pair.privateKey))
  let binary = ''
  for (const byte of der) binary += String.fromCharCode(byte)
  const base64 = btoa(binary).match(/.{1,64}/g).join('\n')
  return `-----BEGIN PRIVATE KEY-----\n${base64}\n-----END PRIVATE KEY-----\n`
}

beforeAll(async () => {
  secretEnv = {
    ...env,
    APPLE_MUSIC_TEAM_ID: 'TEAM000000',
    APPLE_MUSIC_KEY_ID: 'KEY0000000',
    APPLE_MUSIC_PRIVATE_KEY_PEM: await throwawayPem(),
  }
})

const ask = (path, headers = {}, overrides = {}) => {
  const pending = []
  const ctx = { waitUntil: (p) => pending.push(p), passThroughOnException() {} }
  const request = new Request(`https://covers.getexo.app${path}`, { headers })
  return worker.fetch(request, { ...secretEnv, ...overrides }, ctx).then(async (response) => {
    await Promise.allSettled(pending)
    return response
  })
}

describe('GET /v1/apple-music/token', () => {
  it('answers a signed developer token when Exo asks with its header', async () => {
    const response = await ask('/v1/apple-music/token', { 'x-exo-apple-music-token': '1', 'CF-Connecting-IP': '203.0.113.9' })
    expect(response.status).toBe(200)
    const body = await response.json()
    expect(body.ok).toBe(true)
    expect(body.token.split('.')).toHaveLength(3)
    const payload = JSON.parse(atob(body.token.split('.')[1].replaceAll('-', '+').replaceAll('_', '/')))
    expect(payload.iss).toBe('TEAM000000')
    expect(payload.exp - payload.iat).toBe(21600)
    expect(payload.origin).toEqual(['https://music.exo.local'])
    expect(new Date(body.expiresAt).getTime()).toBe(payload.exp * 1000)
  })

  it('answers 404 without Exo header, and the covers route is untouched', async () => {
    expect((await ask('/v1/apple-music/token')).status).toBe(404)
    const cover = await ask('/v1/cover')
    expect(cover.status).toBe(400)
  })

  it('answers 503 and signs nothing when the secrets are absent', async () => {
    const response = await ask('/v1/apple-music/token', { 'x-exo-apple-music-token': '1', 'CF-Connecting-IP': '203.0.113.10' },
      { APPLE_MUSIC_TEAM_ID: undefined, APPLE_MUSIC_KEY_ID: undefined, APPLE_MUSIC_PRIVATE_KEY_PEM: undefined })
    expect(response.status).toBe(503)
    expect(await response.json()).toEqual({ ok: false, message: 'Apple Music tokens are not configured here.' })
  })

  it('preserves the deployed per-address and global rate-limit keys', async () => {
    const keys = []
    const limit = async ({ key }) => { keys.push(key); return { success: true } }
    const address = '203.0.113.14'
    const response = await ask('/v1/apple-music/token', { 'x-exo-apple-music-token': '1', 'CF-Connecting-IP': address },
      { APPLE_TOKEN_LIMIT: { limit }, APPLE_TOKEN_GLOBAL_LIMIT: { limit } })
    expect(response.status).toBe(200)
    expect(keys).toEqual([address, 'apple-token-global'])
  })

  it('answers 429 past the token rate limit', async () => {
    const limited = { limit: async () => ({ success: false }) }
    const response = await ask('/v1/apple-music/token', { 'x-exo-apple-music-token': '1', 'CF-Connecting-IP': '203.0.113.11' },
      { APPLE_TOKEN_LIMIT: limited })
    expect(response.status).toBe(429)
  })

  it('answers 429 past the global token ceiling', async () => {
    const limited = { limit: async () => ({ success: false }) }
    const response = await ask('/v1/apple-music/token', { 'x-exo-apple-music-token': '1', 'CF-Connecting-IP': '203.0.113.12' },
      { APPLE_TOKEN_GLOBAL_LIMIT: limited })
    expect(response.status).toBe(429)
  })

  it('answers 503 instead of signing when a limit binding is unbound', async () => {
    const response = await ask('/v1/apple-music/token', { 'x-exo-apple-music-token': '1', 'CF-Connecting-IP': '203.0.113.13' },
      { APPLE_TOKEN_LIMIT: undefined })
    expect(response.status).toBe(503)
  })
})

describe('weather and place tokens', () => {
  const headers = (service) => ({ [`x-exo-apple-${service}-token`]: '1', 'CF-Connecting-IP': '203.0.113.17' })
  const configured = () => ({
    APPLE_TEAM_ID: 'TEAM000000',
    APPLE_WEATHER_KEY: secretEnv.APPLE_MUSIC_PRIVATE_KEY_PEM,
    APPLE_WEATHER_KEY_ID: 'KEY0000000',
    APPLE_WEATHER_SERVICE_ID: 'test.weather',
  })

  it.each(['weather', 'maps'])('requires the %s header, secrets and both limits', async (service) => {
    const path = `/v1/apple-${service}/token`
    expect((await ask(path, headers('music'), configured())).status).toBe(404)
    expect((await ask(path, headers(service), { APPLE_TEAM_ID: undefined })).status).toBe(503)
    for (const key of ['APPLE_TOKEN_LIMIT', 'APPLE_TOKEN_GLOBAL_LIMIT']) {
      const limited = { limit: async () => ({ success: false }) }
      const allow = { limit: async () => ({ success: true }) }
      expect((await ask(path, headers(service), { ...configured(), [key]: undefined })).status).toBe(503)
      expect((await ask(path, headers(service), { ...configured(), APPLE_TOKEN_LIMIT: allow, [key]: limited })).status).toBe(429)
    }
  })

  it('keeps WeatherKit and Maps separate and exchanges the shared key JWT only once', async () => {
    const original = globalThis.fetch
    const accessToken = crypto.randomUUID()
    const requests = []
    globalThis.fetch = async (url, init) => {
      requests.push({ url, authorization: init.headers.Authorization })
      return Response.json({ accessToken, expiresInSeconds: 1800 })
    }
    try {
      const get = async (service) => {
        const response = await ask(`/v1/apple-${service}/token`, { ...headers(service), 'CF-Connecting-IP': '203.0.113.18' }, configured())
        expect(response.status).toBe(200)
        return response.json()
      }
      const weather = await get('weather')
      expect(weather.ok).toBe(true)
      expect((await get('weather')).token === weather.token).toBe(true)
      const maps = await get('maps')
      expect(maps.ok).toBe(true)
      expect(maps.token === accessToken).toBe(true)
      expect((await get('maps')).token === accessToken).toBe(true)
      expect(requests).toHaveLength(1)
      expect(requests[0].url).toBe('https://maps-api.apple.com/v1/token')
      expect(requests[0].authorization.startsWith('Bearer ')).toBe(true)
      const decode = (part) => JSON.parse(atob(part.replaceAll('-', '+').replaceAll('_', '/')))
      const [head, body] = weather.token.split('.').map((part, i) => i < 2 ? decode(part) : null)
      expect(head).toEqual({ alg: 'ES256', kid: 'KEY0000000', id: 'TEAM000000.test.weather' })
      expect(body.sub).toBe('test.weather')
      expect(body.exp - body.iat).toBe(3600)
      expect(new Date(weather.expiresAt).getTime()).toBe(body.exp * 1000)
      const [mapsHead, mapsBody] = requests[0].authorization.slice(7).split('.')
      expect(decode(mapsHead)).toEqual({ alg: 'ES256', kid: 'KEY0000000', typ: 'JWT' })
      expect(decode(mapsBody).iss).toBe('TEAM000000')
      expect(new Date(maps.expiresAt).getTime()).toBe((decode(mapsBody).iat + 1800) * 1000)
    } finally {
      globalThis.fetch = original
    }
  })
})
