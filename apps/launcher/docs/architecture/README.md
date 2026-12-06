# Architecture overview

Exo is a Windows 11 launcher: one native UI over the official store clients, which
stay installed where the vendor put them and become invisible backends. Exo does not
replace their ownership checks or DRM. This page maps the shipping runtime: a headless
.NET 11 Win32 + WebView2 COM service host behind the native Rust UI on Rune. The
detailed runtime notes are in [ARCHITECTURE.md](../../ARCHITECTURE.md), the working
rules in [AGENTS.md](../../AGENTS.md).

Paths below are relative to `apps/launcher/` unless marked as installed paths.

## Runtime shape

```mermaid
flowchart TB
    UI["Native UI: Rust on Rune<br/>native-ui/ (exo-ui.exe)<br/>wgpu DX12"]
    HOST["Headless .NET 11 Win32 + WebView2 host<br/>ExoLauncher/Services/RuneHostSession.cs<br/>ExoLauncher/Services/NamedPipeHostTransport.cs"]
    CONTRACT["Named-pipe contract<br/>contracts/host-v1.json (+ exo-wire)"]
    UI <-->|"host-v1 requests, replies and events over named pipes"| HOST
    CONTRACT -.-> UI
    CONTRACT -.-> HOST

    ADAPTERS["Store adapters<br/>ExoLauncher/Adapters/"]
    HOST <--> ADAPTERS
    ADAPTERS <-->|"Steam IPC"| STEAM["Steam client<br/>ExoLauncher.SteamIpc/"]
    ADAPTERS <-->|"Legendary / gogdl / Nile"| TOOLS["Epic / GOG / Amazon<br/>ExoLauncher/Adapters/Cli/"]
    ADAPTERS <--> OTHER["Riot and other official clients<br/>ExoLauncher/Adapters/"]

    HOST <--> CAPTURE["Exo Capture<br/>capture/ (separate program)<br/>NDJSON over stdio"]
    HOST <--> MUSIC["Hidden music engines<br/>ExoLauncher/Services/MusicEngineService.cs"]
    HOST <--> DISCORD["Exo's own Discord client<br/>ExoLauncher/Services/DiscordClient/"]
    DISCORD --- VOICE["Native voice dependencies<br/>voice/build.ps1"]
    DISCORD <-->|"Sealed Exo-to-Exo messages"| RELAY["Cloudflare Worker relay<br/>relay/src/worker.js"]
```

WebView2 is not the app shell. It exists only for browser-hosted pages: the music
web players on the `embedded` profile, and store sign-in windows that make short-lived
environments of their own. The native UI draws every room.

Music draws Exo's own player (`native-ui/crates/exo-ui/src/music.rs`,
`music_pages.rs`) over Spotify, YouTube Music or Apple Music's hidden web engine.
Sign-in uses the service's own page. Playback, tokens and entitlements stay in that
page. Discord is not a hosted Discord desktop app or web page: native services hold the
session, REST, gateway and voice, and `native-ui/crates/exo-ui/src/discord.rs` draws
the client.

Exo Capture is a separate program, not an in-process library: it is reached through
`ExoLauncher/Services/CaptureAddon.cs` over NDJSON/stdio for replay, recording and
snips.

## Layers and components

| Component | Path | Role |
| --- | --- | --- |
| Native services and bridge | `ExoLauncher/Services/`, `ExoLauncher/Services/WebHostBridge.cs` | Dispatches typed UI requests; owns discovery, installs, launch and native state. |
| Pipe host | `ExoLauncher/Services/RuneHostSession.cs`, `ExoLauncher/Services/NamedPipeHostTransport.cs` | Spawns and frames the native UI over named pipes. |
| Contract | `contracts/host-v1.json`, `native-ui/crates/exo-wire` | Typed requests, results and events across the native boundary. |
| Native kit | `native-ui/crates/exo-kit/` | Tokens, material, controls, icons, fonts and proof tests. |
| Native UI | `native-ui/crates/exo-ui/` | The binary: rooms, Bar, Settings and their state. |
| Store backends | `ExoLauncher/Adapters/`, `ExoLauncher.SteamIpc/` | Official-client integration and external CLI orchestration. |
| Music | `ExoLauncher/Services/MusicEngineService.cs`, `ExoLauncher/Helpers/SpotifyNative.cs`, `YouTubeMusicNative.cs`, `AppleMusicNative.cs` | Exo player over service-owned web engines. |
| Discord | `ExoLauncher/Services/DiscordClient/`, `native-ui/crates/exo-ui/src/discord.rs` | Exo's own native Discord client. |
| Capture integration | `ExoLauncher/Services/CaptureAddon.cs`, `capture/` | Controls the separate capture program. |
| Relay | `relay/src/worker.js`, `relay/README.md` | Worker/Durable Object topics forward opaque, end-to-end encrypted Exo messages for calls and friend links. |
| Voice dependencies | `voice/build.ps1`, `voice/apm/`, `voice/deepfilter/` | Builds native Discord voice dependencies, including DAVE, Opus and audio processing. |

Steam install, update and uninstall go through `ExoLauncher.SteamIpc`; Epic uses
Legendary, GOG uses gogdl, and Amazon uses Nile when present. Riot has its own wired
actions. Other adapters expose proven on-disk installs and hand work back to the
official client or Windows uninstaller rather than inventing ownership.
See [vendor backends](vendors.md) for the supported actions and exceptions.

## Trust boundaries

- **Native authority.** Secrets and filesystem paths stay in the host; the native UI
  gets bounded DTOs over `contracts/host-v1.json`.
- **Browser profiles.** Embedded service views get no host objects and no virtual
  hosts. Extensions belong only to the `embedded` profile.
- **Anti-cheat.** `ExoLauncher/Services/AntiCheatCheck.cs` is the shared decision
  point; unreadable installs count as unknown, not safe. Exo never changes Riot games
  or Vanguard's driver/service, and never kills anti-cheat. Process termination is
  guarded by `ProcessTermination`.
- **Network.** `ExoLauncher/NetworkDestinations.cs` maps native network hosts to
  `PRIVACY.md`. Hosted pages' requests are outside that native-host inventory.
- **Add-on process.** Capture work crosses a process boundary over stdio. Exo's core
  does not capture the screen; capture is the add-on's job.

## Where to read next

Start with [ARCHITECTURE.md](../../ARCHITECTURE.md) for detailed runtime behavior,
[AGENTS.md](../../AGENTS.md) for enforced boundaries and checks, and
[CONTEXT.md](../../CONTEXT.md) for domain terms.

- [Capture editor](capture-editor.md): editor implementation review and candidate approaches.
- [Chat rooms](chat-rooms.md): earlier Discord room design, with its replacement noted.
- [Cinema art cache](cinema-art-cache.md): decision on caching art and metadata.
- [Discord client](discord-client.md): native client, protocol and UI responsibilities.
- [Discord remade](discord-remade.md): the 3.26 Discord room redesign.
- [Discord video](discord-video.md): cameras, Go Live and screen sharing.
- [.NET 11 update](dotnet-11-update.md): the host's move to .NET 11.
- [Host transport](host-transport.md): `IHostTransport` abstraction and ACL-hardened `NamedPipeHostTransport` NDJSON framing.
- [Liquid Glass](liquid-glass.md): material decisions, rendering and legibility.
- [Music engines](music-engines.md): current provider engines and lifecycle.
- [Music native](music-native.md): native-engine research, evidence and plan.
- [Rune kit big libs](rune-kit-big-libs-inventory.md): what the native kit carries and why.
- [Store windows](store-windows.md): client identity and safe window hiding.
- [Update manual checks](update-manual-checks.md): installed-app update verification checklist.
- [Vendor backends](vendors.md): store commands, progress parsing and Steam helper internals.
- [Voice and links](voice-and-links.md): speech-enhancement research and local link checks.
- [Architecture decision records](../adr/): the separate ADR directory.
- [Owner decisions](../decisions/): dated rules, reasons and superseded decisions.