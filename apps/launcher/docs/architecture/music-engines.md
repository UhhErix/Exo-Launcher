# Music engines

Exo's Music room is Exo's own player (`ui/src/components/music/`, one adapter per service in
`ui/src/lib/musicAdapters.ts`). Behind it, the chosen service has one hidden engine, chosen for what
the service can do there. It starts with Exo (the room is preloaded behind the splash); switching
services closes the previous engine. An idle engine is suspended, so waiting costs memory, not
processor time, and after 15 idle minutes it is closed; opening Music starts it again (`MainWindow.Music.cs`).

| Service | Engine | Why |
|---|---|---|
| Spotify | open.spotify.com, hidden (`Helpers/SpotifyNative.cs`, through the page's own platform APIs) | Exo's own player, nothing to install. Exo signs in through Spotify's own page. Exo never starts, hosts, installs or prompts for the Spotify desktop app, and one the user runs is closed whenever Exo starts Spotify's player (WM_CLOSE, then the processes that stay after 3 s are ended; `Helpers/SpotifyApp.cs`), because a running app takes the Connect device and the player's play is refused. The page's audio settings answer nothing, which the Sound panel reads as none. |
| Apple Music | Native by default (`Services/AppleMusicApiClient.cs` + `Helpers/AppleMusicPage.cs`): catalogue and library from the official Apple Music API in the host, sign-in and playback in Exo's own minimal MusicKit page (hidden WebView2, `music.exo.local`); fallback music.apple.com, hidden (`Helpers/AppleMusicNative.cs`) | The owner's MusicKit key signs one-hour developer tokens at Exo's covers address (`cloud/covers`, `GET /v1/apple-music/token`); the key never ships. The Windows Apple Music app is still undriveable (no library/queue/quality API, checked at 1.1540), so playback stays in MusicKit: AAC at 256 kbps (High) or 64 kbps (Standard), no lossless or Dolby Atmos. The native engine is used only when a developer token can be had and `EXO_APPLE_MUSIC_ENGINE` is not `web`; otherwise the web engine runs, silently. Lost versus the web page (live-checked against the public API): the editorial groupings (Home falls back to recommendations/charts, Browse and Radio are charts plus live stations), the `audioTraits`/`editorialArtwork`/`hero` extends (400, insufficient permissions: no format badges or artist banners unless Apple sends them unasked), and direct lyrics (40012 even when signed in). MusicKit is tried first. Missing lyrics use LRCLIB automatically unless disabled; see `music-native.md`. |
| YouTube Music | music.youtube.com, hidden (`Helpers/YouTubeMusicNative.cs`) | There is no desktop app and no lossless; the web page is the best engine. |

One client: the service is chosen in Settings › General (the room's screens without a player link there). Web players share Exo's embedded profile, so each keeps its sign-in; one engine runs at a time. Exo never decrypts audio itself: protected streams play through each service's licensed player, in the page's Widevine module or in Spotify's app.

Shared on top, for every service: one queue, Now Playing, library views, the bar's mini player, and
Exo's own sleep timer (the player's Sound panel, `SoundPanel.tsx`).

Why no native (browserless) engine and the licensing and ban-risk research: `music-native.md`.
