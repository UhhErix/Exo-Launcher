const TOKEN_SECONDS = 21600

function segment(bytes) {
  let binary = ''
  for (const byte of bytes) binary += String.fromCharCode(byte)
  return btoa(binary).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '')
}

export function pemToDer(pem) {
  const base64 = String(pem ?? '')
    .split(/\r?\n/)
    .filter((line) => !line.includes('-----'))
    .join('')
    .replace(/\s+/g, '')
  if (!base64 || !/^[A-Za-z0-9+/]+={0,2}$/.test(base64)) throw new Error('The Apple Music key is not a PEM key.')
  const binary = atob(base64)
  return Uint8Array.from(binary, (c) => c.charCodeAt(0))
}

export async function mintDeveloperToken({ teamId, keyId, privateKeyPem }, nowSeconds = Math.floor(Date.now() / 1000)) {
  if (!teamId || !keyId || !privateKeyPem) throw new Error('Apple Music token secrets are missing.')
  return sign(privateKeyPem, { alg: 'ES256', kid: keyId, typ: 'JWT' },
    { iss: teamId, iat: nowSeconds, exp: nowSeconds + TOKEN_SECONDS, origin: ['https://music.exo.local'] })
}

export async function mintWeatherToken({ teamId, keyId, privateKeyPem, serviceId }, nowSeconds) {
  if (!teamId || !keyId || !privateKeyPem || !serviceId) throw new Error('WeatherKit token secrets are missing.')
  return sign(privateKeyPem, { alg: 'ES256', kid: keyId, id: `${teamId}.${serviceId}` },
    { iss: teamId, iat: nowSeconds, exp: nowSeconds + 3600, sub: serviceId })
}

export async function mapsAccessToken({ teamId, keyId, privateKeyPem }, nowSeconds) {
  if (!teamId || !keyId || !privateKeyPem) throw new Error('Maps token secrets are missing.')
  const jwt = await sign(privateKeyPem, { alg: 'ES256', kid: keyId, typ: 'JWT' },
    { iss: teamId, iat: nowSeconds, exp: nowSeconds + 3600 })
  const response = await fetch('https://maps-api.apple.com/v1/token', {
    headers: { Authorization: `Bearer ${jwt.token}` },
    redirect: 'error',
    signal: AbortSignal.timeout(5000),
  })
  if (!response.ok) throw new Error('Maps token exchange failed.')
  const { accessToken, expiresInSeconds } = await response.json()
  if (typeof accessToken !== 'string' || !accessToken.trim() || accessToken.length > 4096 ||
      !Number.isSafeInteger(expiresInSeconds) || expiresInSeconds <= 0 || expiresInSeconds > 86400)
    throw new Error('Invalid Maps token response.')
  return { token: accessToken, expiresAtSeconds: nowSeconds + expiresInSeconds }
}

async function sign(privateKeyPem, header, claims) {
  const key = await crypto.subtle.importKey(
    'pkcs8',
    pemToDer(privateKeyPem),
    { name: 'ECDSA', namedCurve: 'P-256' },
    false,
    ['sign'],
  )
  const encode = (value) => segment(new TextEncoder().encode(JSON.stringify(value)))
  const head = encode(header)
  const body = encode(claims)
  const signingInput = `${head}.${body}`
  const signature = await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, key, new TextEncoder().encode(signingInput))
  return { token: `${signingInput}.${segment(new Uint8Array(signature))}`, expiresAtSeconds: claims.exp }
}
