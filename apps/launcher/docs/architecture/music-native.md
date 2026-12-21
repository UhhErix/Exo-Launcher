# Music: native engines and the plan

Research for "the best music player that shares one native client". Written 2026-11-03; web pages were read that day.
Every claim carries a grade: **solid** (read in the source named, or in this repo's code), **inferred** (follows from
solid facts, not stated by a source), **unknown** (not found; do not build on it). Nothing here was tried against a
real account. Web content was read as data. Search-engine summaries are marked where a claim rests only on one.

## 1. What Exo does today

| Fact | Grade | Source |
|---|---|---|
| Exo's player (`ui/src/components/music/`) is one UI over one hidden web engine at a time: open.spotify.com, music.apple.com or music.youtube.com in the shared WebView2 profile, each driven through the page's own APIs (`Helpers/SpotifyNative.cs`, `AppleMusicNative.cs`, `YouTubeMusicNative.cs`) | solid | `docs/architecture/music-engines.md`, the helpers |
| One adapter per service answers the same shapes (`ui/src/lib/musicAdapters.ts`, `player.ts`); one `MusicPlayback` (now playing), one queue, library views, lyrics lines and the bar's mini player sit above all three. So the "one Exo-owned now-playing/queue/lyrics layer" already exists; what differs per service is a feature set (`MusicFeature`) | solid | `musicAdapters.ts`, `music.ts` |
| Idle policy: a paused hidden engine gets a final idle wait, then `TrySuspendAsync`; memory target goes to Low when suspended or silent; closed after 15 minutes asleep; woken when the pointer nears a music control | solid | `MainWindow.Music.cs` (`SuspendIdleMusicAsync`, `SetWebViewMemoryTarget`) |
| YouTube Music has no synced lyrics on the web: Exo asks LRCLIB (title, artists, album, length; no cookies) | solid | `Helpers/SyncedLyrics.cs` |
| **Cost per web player (RAM, CPU)** | **unknown** | No number is in the repo's docs, and none was measured here (no e2e runs, no audio). `tools/e2e/suites/music.mjs` is where a number belongs |

Reference point for the native claim: a press test reported Spotifast peaking at 168 MB against 1,124 MB for the
official Spotify client (PC Games Hardware, via search summary; the page itself was not read). That compares a native
client with Spotify's own Electron-style app, not with a suspended Exo engine. **Inferred**: Exo's idle engine is
already far below the official client, and a native client mainly helps while playing.

## 2. What a native, browserless client could use, per service

### Spotify

- **librespot** (Rust): MIT, "only works with Spotify Premium", acts as a Spotify Connect receiver, and its README says
  "using this code to connect to Spotify's API is probably forbidden by them. Use at your own risk." **Solid**
  (github.com/librespot-org/librespot README). 0.8.0 added `OAuthClient`/`OAuthClientBuilder` and login5 token retrieval
  (release notes, search summary). Spotify's audio here is not Widevine: librespot speaks Spotify's own protocol and
  decrypts with a key Spotify's servers hand out to a logged-in Premium session. **Inferred** from its feature list; the
  wiki pages on authentication and reverse engineering did not load, so the key mechanics are **unknown** to this note.
- **Clients built on it**: ncspot (BSD-2-Clause, Premium only, Windows via Scoop/WinGet; README) **solid**; Spotifast
  (MIT, egui/Rust, no browser engine, librespot player, Connect device and controller, 168 MB peak per press, Premium
  only, no video podcasts or Canvas; spotifast.rocks and its README) **solid**. Its Windows Media Player `.wmz` and
  Winamp `.wsz` skins and a MilkDrop visualizer with 10,000+ presets (downloaded on first use, not on Windows ARM) are
  on its page; whether skins run scripts, and which visualizer engine it uses, are **unknown**.
  **solid**. spotify-player and spotatui were not read; **unknown**.
- **How Spotifast signs in** is the part worth copying: the user registers their own Spotify developer app (redirect
  `http://127.0.0.1:8989/login`, Web API ticked), pastes the Client ID, and approves in their browser; the registering
  account needs Premium. **Solid** (README). Spotify's February 2026 change reportedly caps Development Mode apps at
  5 users and ties them to the owner's Premium, with Extended Quota reserved for established apps. **Inferred / weak**:
  community posts and secondary news, not Spotify's own page (a developer.spotify.com blog from April 2025 confirms
  extended access is criteria-gated). So a shipped Exo could not use one Exo-owned client id for everyone.
- **Web Playback SDK** (official): Premium only, desktop/mobile browsers, needs encrypted-media in the page, and "must
  not be used in commercial projects without Spotify's prior written approval" (developer.spotify.com/documentation/web-playback-sdk).
  **Solid.** It is the sanctioned way to play in a web view; Exo's current engine is the player Spotify ships itself, not
  this SDK.
- **DRM limits**: Spotify's own web player plays through the browser's Widevine; Exo never touches the audio
  (`music-engines.md`) **solid**. A native client replaces Widevine with librespot's key flow, i.e. a path Spotify did
  not intend for third parties. **Inferred.**
- **ToS and ban risk**: librespot's authors call it probably forbidden **solid**. The Spotify User Agreement (read via a
  summarizer) allows personal, non-commercial use, says third-party apps are the user's own risk, and lets Spotify
  suspend access at any time if it believes the terms are breached **solid**; whether it names reverse engineering or
  DRM circumvention could not be confirmed (that is likely in the Platform Rules / Developer Terms) **unknown**. Reports
  of real bans for librespot-class clients were not found **unknown**; "no reports found" is not "safe". The owner has
  accepted account-ban risk for himself; a public default for everyone is a different decision.
- **What a native path would lose**: Exo gets library, home, search and lyrics from the web
  player's internals today. A librespot-based engine plays audio and is a Connect device but has no lyrics or library
  API; those would come from the Web API, now gated by Development/Extended quota rules. **Inferred.**

### Apple Music

- The Windows Apple Music app cannot be driven (no library/queue/quality API, link protocols did not start it, no media
  session until playback) **solid** (`music-engines.md`, checked at app 1.1540).
- **Update (2026, owner's Developer Program membership): a native path now exists and is built.** The official Apple Music
  API (`api.music.apple.com`) answers the catalogue with a developer token, and the signed-in library with the user's
  Music-User-Token. Exo signs developer tokens at its covers Worker (`cloud/covers`, secrets
  `APPLE_MUSIC_TEAM_ID`/`APPLE_MUSIC_KEY_ID`/`APPLE_MUSIC_PRIVATE_KEY_PEM`, fifteen-minute tokens bound to the
  `https://music.exo.local` origin claim, cached per location, rate-limited per address and globally per
  location, failing closed when a limit binding is unbound); the key never ships in the app. Sign-in and playback use official MusicKit JS v3 in a minimal page Exo
  owns (`Helpers/AppleMusicPage.cs`, served from `music.exo.local`, title "Exo Apple Music"): `authorize()` hands the
  user token to the host, which seals it with DPAPI; audio and DRM stay in Apple's library. The music.apple.com engine
  remains as the automatic fallback (and the `EXO_APPLE_MUSIC_ENGINE=web` choice). **Solid** (the built code; catalogue
  calls below were verified live with the owner's key through the host's client).
- **Verified live with a developer token** (no user token): catalogue search, charts, song/artist/album reads and
  artist/album views answer 200 in the shapes the room already used **solid**. The editorial groupings the web player
  draws (`/v1/editorial/{storefront}/groupings`) are refused (platform not supported / invalid) **solid, live-checked**,
  so Home uses recommendations/charts and Browse/Radio are charts plus station searches. The `audioTraits`,
  `editorialArtwork` and `hero` extends are refused 400 (insufficient permissions) **solid, live-checked**, so album
  format badges and artist banners are absent in the native engine unless Apple sends them unasked. Lyrics
  (`/syllable-lyrics`, `/lyrics`) returned HTTP 400, code `40012`, even with a signed-in account.
  Try MusicKit first. If it rejects without useful detail, check the signed-in catalog for line lyrics.
  Cache a confirmed entitlement denial for this account until the token changes. Never invalidate playback
  for an optional lyrics failure. When Lyrics is visible, automatically look up missing lyrics on LRCLIB unless disabled in General.
  Match the now-playing item and recheck the opt-out before lookup and on delivery.
  Only an explicit no-match (404) triggers an across-album search. Recheck the current song first;
  require matching title and artist and duration within two seconds. Instrumentals stay empty.
- The engine is chosen once per hidden-core lifetime (never per call) and only re-decided when the core is
  recreated (a negative answer is not latched before a core exists, so a token-endpoint outage in that window
  does not strand the room on the web engine); a slow or failing token address ends in the web engine working,
  never a blank room. Signed-in means Apple accepts the token: the stored user token is cleared (with every
  per-user cache) only on a proven authentication failure - a 401, or a 403 whose error code/detail proves one
  (40300 / "authentication") - and only after one retry with a freshly minted developer token, so an expired
  developer token is never blamed on the user; a 403 for a resource the user may not touch changes nothing.
  Developer tokens rotate every fifteen minutes: the host refreshes ahead of expiry (a loop every thirty seconds
  while the page is up, plus every page call) and hands the new token to the live MusicKit instance in place,
  verifying the instance reports it back; a reload is only needed when that swap cannot be verified, and then
  it is deferred while anything is playing (and over a paused queue) instead of stopping the music - it happens
  at the next safe moment, or just before a new play once the old token has expired.
  An existing web-engine sign-in cannot be read by the new engine, so the room shows one ordinary sign-in prompt on
  first use; that is deliberate, not a failure **solid** (the built code).
- **Not yet verified**: sign-in (`authorize()` popup in the owned page, including that closing the popup settles
  the promise promptly instead of spinning until the host's three-minute wait; the page now signs out first when
  it still holds a session, and the host recovers the page's user token if the popup closes first), playback/queue
  control through the CDN MusicKit build, continuous playback across a developer-token rotation (past fifteen
  minutes), revoked-token re-sign-in, a 403-producing write, and every personal endpoint (library, favourites,
  playlist writes, the `like` on a library song) end-to-end. These are covered by unit tests with hand-written
  fixtures only **solid that tests exist / unknown live**.
  **Gate**: deploying the token route's secrets or any default-on rollout waits until the owner signs in on a
  subscriber account through Exo and plays, edits, deletes and moves a playlist for real.
  `EXO_APPLE_MUSIC_KEY_FILE` (plus `EXO_APPLE_MUSIC_LIVE=1` for the test) exercises the token locally before any deploy.
- Open-source Apple clients (Cider and others) wrap the same web player; the owned-page MusicKit route above is the
  sanctioned-shaped equivalent (Apple's library, Exo's page), with no Apple web UI loaded.

### YouTube Music

- **ytmusicapi** (Python, MIT) emulates the web client with the user's cookies for library, playlists, search and
  lyrics; it does not claim to provide streams **solid** (README). **pear-desktop** (formerly th-ch youtube-music;
  Electron, MIT) wraps the web page with plugins (ad blocking, lyrics, SponsorBlock) **solid** (listings). Exo's engine
  already does the same thing in a hidden WebView2 with its own InnerTube client (`YouTubeMusicNative.cs`) **solid**.
- Stream extraction for a browserless player (yt-dlp-class) means working around YouTube's client checks (PO tokens,
  SABR) and, for ad-free streams, the ad system. Not researched in depth **unknown**; **inferred** to be both ToS-hostile
  and a moving target. Not worth building when the web player is free, licensed and has no DRM.
- Verdict: nothing to gain. Keep the web engine.

### Spotube and the "other sources" family

Spotube (AGPL-3.0-or-later) is plugin-based; its README does not say which audio sources it uses **solid**; that it
streams from non-Spotify sources is widely reported but was not confirmed here **unknown**. Taking Spotify's catalog
and playing another source's audio is the pattern Exo should not copy.

## 3. Licensing: what is legally shippable

- Exo's `LICENSE` is source-available (read and check only), and its add-ons keep their own terms
  (`AGENTS.md`) **solid**.
- **MIT/BSD code** (librespot, ncspot, Spotifast, ytmusicapi, pear-desktop) may be bundled or ported with its notice in
  `THIRD_PARTY_NOTICES.md` **solid** (license texts). Legal to ship is not the same as safe to ship: see ToS above.
- **AGPL code** (Spotube): do not copy into Exo. Anything derived would have to be offered under AGPL, which the
  source-available Exo license does not allow. A separate program reached only by a narrow message bridge is the safe
  shape **inferred** (not legal advice).
- **LGPL** (projectM, the MilkDrop engine; LGPL-2.1, ships no presets, needs OpenGL, Windows frontends exist; its
  README) **solid**. As a replaceable DLL it could ship with the notice. Presets are separate packs with their own
  licenses **unknown** per pack.
- **Keys and ids**: never bundle librespot's built-in Spotify client ids, any Widevine or FairPlay material, or any
  token. A BYO client id (Spotifast's way) is the only honest form. **Solid** as a rule (`AGENTS.md`: secrets stay in
  native code, no keys we have no right to).

## 5. Decisions

**Next, on a real account (the owner)**: the measurements and checks in section 7.

**Do not build**

- A bundled librespot/Spotify native engine in this pass. Reasons: Spotify calls it probably forbidden; Premium only; a
  BYO client id plus Development Mode limits puts a developer-dashboard step in front of every user; it would lose the
  lyrics and library Exo gets from the page today; it adds a Rust sidecar to build, sign and update; and the memory
  win over an already suspended engine is unmeasured. Revisit only as an explicit opt-in "experimental" engine, after the
  numbers in section 7 say the web engine is too heavy while playing.
- Native Apple Music or YouTube Music engines: no legal, stable path (above), and YouTube's web page has no DRM to
  escape from.
- A MilkDrop-class visualizer now. Audio plays inside each service's DRM-protected page; Exo does not receive PCM, and
  a web page cannot route protected media into Web Audio (**inferred**). The one route is a loopback of Exo's own
  audio session, plus an OpenGL host for projectM (LGPL) and a preset licensing review. That is a project, not a cheap
  add. A simple own-shader visualizer on loopback could be a later experiment.
- Spotube-style cross-source playback, anything AGPL in the main program, and any token or key Exo does not own.

## 6. Needs a real account to verify

- Memory and CPU of each hidden engine, playing and suspended (e2e `music` suite): the number that decides whether a
  native Spotify engine is worth a spike.

