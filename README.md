<p align="center"><img src="apps/launcher/docs/media/logo.png" alt="Exo Launcher" width="88"></p>
<h1 align="center">Exo Launcher Beta 0.1.0</h1>
<p align="center"><strong>Games from different stores in one library, plus Discord and Music rooms, on Windows 11.</strong></p>
<p align="center">
  <a href="https://getexo.app/download/launcher"><strong>Download for Windows 11</strong></a>
  · <a href="https://getexo.app">getexo.app</a>
  · <a href="https://discord.gg/44mXWhaHP4">Discord</a>
</p>

![Exo Launcher Library with THE FINALS selected above the game carousel](apps/launcher/docs/media/beta-0.1.0/library.jpg)

Exo Launcher is a native Windows 11 app on pure AMOLED `#000000` black. Beta 0.1.0 is an early release, so expect some bugs.

## Screenshots

**Discord.** The official Discord desktop app in its own room, with Friends and Active Now open.

![Discord running inside Exo Launcher with Friends and Active Now open](apps/launcher/docs/media/beta-0.1.0/discord.jpg)

**Music.** Exo's own player for Spotify, Apple Music or YouTube Music, with Home, search, library, queue and lyrics.

**Lyrics.** Immersive view with synced lyrics beside the current cover.

![Daft Punk playing in Immersive view with synced lyrics beside the Discovery cover](apps/launcher/docs/media/beta-0.1.0/lyrics.jpg)

## The Exo suite

- **Exo Launcher** (this repository) — games from different stores in one library, plus Discord and Music rooms. Source is in [apps/launcher](apps/launcher).
- **Exo Browser** — [UhhErix/Exo-Browser](https://github.com/UhhErix/Exo-Browser): side tabs, Spaces and split view.
- **Exo Cinema** — [UhhErix/Exo-Cinema](https://github.com/UhhErix/Exo-Cinema): your Jellyfin films and shows.

## Download

Download the [Exo Launcher Beta 0.1.0 installer](https://getexo.app/download/launcher) for Windows 11 x64.
See [RELEASES.md](RELEASES.md) for how installer releases and checksums are published.

## What's in this snapshot

The Launcher host, the native Rust UI (in `apps/launcher/native-ui`) and
Exo Capture (MIT, in `apps/launcher/capture`;
bundled OBS Studio game capture files are GPL-2.0-or-later) source are included.

The snapshot also leaves out internal security test harnesses and production
Cloudflare deployment configuration. See the [source import notes](SECURITY-SCRUB.md)
and [third-party notices](THIRD_PARTY_NOTICES.md) for details.

See the [Rooms roadmap](ROADMAP.md) for what's implemented and who owns it.

## Build and test

Use Windows 11 x64, the [.NET SDK pinned in global.json](apps/launcher/global.json),
the Windows 11 SDK, Node.js, the stable Rust toolchain, and Visual Studio or
Build Tools with the .NET desktop and C++ desktop workloads. The host builds the
Steam IPC helper with Native AOT.
From the repository root:

```powershell
cd apps/launcher
npm ci --prefix tools
cargo build --release --locked --bin exo-ui --manifest-path native-ui/Cargo.toml
pwsh -File Run-ExoLauncher.ps1
dotnet build ExoLauncher.sln -c Release -p:Platform=x64
dotnet test --project ExoLauncher.Tests -c Release -p:Platform=x64
```

See [BUILDING.md](apps/launcher/BUILDING.md) for development commands and add-on
requirements.

First-party source is [MIT licensed](LICENSE). Third-party components retain their
own terms; see [third-party notices](THIRD_PARTY_NOTICES.md).
