# Exo cover cache (cloud/covers)

One lookup for everyone. `GET https://covers.getexo.app/v1/cover?title=&id=&store=steam|gog` (a store only together with its id) answers
`{"ok":true,"url":"<store picture>","source":"steam|gog"}`, or 404 `{"ok":false,"miss":true}` when no store had it (never final: the Launcher still searches itself; the Worker remembers a clean miss for an hour only to spare the stores; `/health` says whether KV works), or 503 with `Retry-After: 900` when every store asked is backed off or failing. A 404 with `partial:true` means a store could not be asked: it is not remembered and the Launcher may look elsewhere. A 403 from a store counts as that store being unavailable, never as "no art". The Launcher asks it before its own title
lookups (`ExoLauncher/Services/CoverCacheClient.cs`); a miss or an unreachable cache falls through to the Launcher's own
lookups.

## Weather and place names

`GET /v1/apple-weather/token` with `x-exo-apple-weather-token: 1` returns a WeatherKit JWT valid for at
most one hour. `GET /v1/apple-maps/token` with `x-exo-apple-maps-token: 1` returns the access token from
Apple Maps Server API, never the Maps signing JWT. Both reply with `{ ok, token, expiresAt }` (UTC ISO
timestamp). The launcher sends locations and searches directly to Apple. Each service has its own cache
and rate-limit keys, with the same per-address and global limits as Music.

In Apple Developer, register a Services ID and enable WeatherKit, then register a Maps ID. Create a key
with WeatherKit and MapKit JS enabled, configuring MapKit JS with that Maps ID. Download the private key
once. Store these as Worker secrets, never in source or wrangler.toml:

- `APPLE_TEAM_ID`: Apple Developer team ID.
- `APPLE_WEATHER_SERVICE_ID`: the WeatherKit Services ID identifier.
- `APPLE_WEATHER_KEY_ID` and `APPLE_WEATHER_KEY`: the signing key ID and the contents of the .p8 file.
- `APPLE_MAPS_KEY_ID` and `APPLE_MAPS_KEY`: optional separate Maps key ID and .p8 contents. Omit both
  to use the shared key. The Maps ID is associated with the key in Apple Developer.

## Apple Music developer tokens

`GET https://covers.getexo.app/v1/apple-music/token` (with the header `x-exo-apple-music-token: 1`, which Exo
Launcher's token provider sends) answers `{"ok":true,"token":"...","expiresAt":"<ISO time>"}`: a fifteen-minute
Apple Music developer token (an ES256 JWT: header `alg` + `kid`, claims `iss` = team id, `iat`, `exp` and
`origin` = `https://music.exo.local`, the only origin Apple honours such a token from; Exo's own asks send
that `Origin` header, and a token copied into another site's MusicKit page is refused there), signed
by `src/apple-music-token.js` with Exo's MusicKit key. Exo Launcher asks this address for a token instead of
shipping the key, then calls the official Apple Music API itself and configures its own MusicKit page with
the token for sign-in and playback. A personal (Music-User-) token is never involved here: the signed-in
user's token stays on their PC, sealed for that PC.

The key is a Worker secret and never enters git, a test fixture or a shipped file:

- `APPLE_MUSIC_TEAM_ID` - the Apple Developer team id (the JWT `iss`).
- `APPLE_MUSIC_KEY_ID` - the MusicKit key id (the JWT `kid`).
- `APPLE_MUSIC_PRIVATE_KEY_PEM` - the key itself, as PEM (the `.p8` file's contents).

Set them (from this folder, signed in to the account that owns this Worker), then deploy as DEPLOY.md says:

    npx wrangler@4.171.0 secret put APPLE_MUSIC_TEAM_ID
    npx wrangler@4.171.0 secret put APPLE_MUSIC_KEY_ID
    npx wrangler@4.171.0 secret put APPLE_MUSIC_PRIVATE_KEY_PEM
    npx wrangler@4.171.0 deploy

Without the secrets (or without either rate-limit binding in `wrangler.toml`) the route answers 503 and signs
nothing; Exo Launcher then uses Apple's web player as before, with nothing alarming shown. The tests sign with
throwaway keys they make themselves. Do not put the secrets in production or turn this on for users until the
owner has signed in on a subscriber account through Exo and played, edited, deleted and moved a playlist for
real (see the gate in `apps/launcher/docs/architecture/music-native.md`).

### Why this is not a free token tap (and what it still is)

Anyone who reads Exo's code can ask this address, so the header is friction, not authentication: Exo ships
no shared secret that would stay secret. What limits abuse is everything else:

- a token lives fifteen minutes and is bound to Exo's page origin (above), so it cannot be played from
  another site's MusicKit page; this Worker keeps one token per Cloudflare location in the Cache API until
  five minutes before it expires and hands that same token to every ask (concurrent cold-cache asks may
  each mint their own before the first is cached, so a cold start can mint a handful, not one);
- `APPLE_TOKEN_LIMIT` allows 2 asks a minute per address and `APPLE_TOKEN_GLOBAL_LIMIT` 60 a minute per
  location however many addresses ask, both counted at the edge and never stored, and the route fails
  closed (503) when either binding is unbound;
- every ask on this route is counted at weight 1, successes included (route name `apple-music-token` in
  the error counters), so a surge of successful taps shows in the Worker's own health numbers;
- the key is a secret only here, and rotating it (a new key in the Apple Developer portal, then the three
  secrets above again) stops any copied token at the next mint.

So a copied token is useful for at most fifteen minutes of Apple Music catalogue calls under Exo's developer
identity, only when the caller also sends Exo's page origin, and a determined tap would be visible and
rate-limited, not silent or unlimited. If abuse ever shows in the counters, rotate the key first (that is
the runbook, before any tuning), then tighten the limits in `wrangler.toml`.

## Sources (keyless)

- Steam: a store search by title (exact match only), or a Steam app id; the poster is found on Steam's CDN (`library_600x900`).
- GOG: the catalog search by exact title (`catalog.gog.com`), or a GOG product id (`api.gog.com/v2/games`); the vertical cover.
- Epic (title only): the store-content product whose slug is the normalized title, and its first 1200x1600 portrait on Epic's own CDN (the Launcher's EpicCatalogArt path).

Title matching is `src/match.js`, the same rules as `CoverArtService.ScoreTitleMatch` in the Launcher. A sequel
(`Dying Light 2`) never covers its predecessor; an edition (`... Gold Edition`) does.

## Run the tests

    npm install   (once; the test tools are devDependencies)
    npm test

`node --test` checks the title rules (match.js). `vitest run` runs the Worker itself under workerd: SELF.fetch calls the real Worker, KV and the rate limit are miniflare's local stand-ins from wrangler.toml, and the Worker's outbound fetch is routed through rules in test/workerd/cover.test.mjs. No store is contacted.

## Deploy

See `DEPLOY.md` (exact steps; the KV id in `wrangler.toml` is a placeholder until step 3).

## Privacy

Only the title, the store and the id are read. The Launcher's row is in PRIVACY.md ("Exo's cover cache"). The Worker
does not log (`observability` off) and keeps no address; the rate limit counts per address at the edge.
