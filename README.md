<p align="center"><img src="apps/launcher/docs/media/logo.png" alt="Exo Launcher logo" width="88"></p>
<h1 align="center">Exo Launcher</h1>
<p align="center">Your PC games in one library, with Discord and music in the same window.</p>
<p align="center">
  <strong>Not out yet.</strong>
  <a href="https://getexo.app/launcher">See what it does</a>
  · <a href="https://discord.gg/44mXWhaHP4">Join the Discord</a>
</p>

![The Library in Exo Launcher, with a made-up game open between slanted strips of others](apps/launcher/docs/media/library.jpg)

![A made-up song in the Music room, with its lyrics beside the cover](apps/launcher/docs/media/lyrics.jpg)

## What it does

- **One library.** It shows your games from Steam, Epic, GOG, Amazon, Riot, Xbox and more. You can add other games yourself.
- **Install and update.** Steam, Epic, GOG and Amazon games install and update from the Library.
- **Three layouts.** Pick Slices, Covers or List.
- **Game pages.** See your playtime. Steam, Epic and GOG games can show achievements too.
- **Discord.** Your Discord desktop app runs in a room of its own.
- **Music.** Play Spotify, Apple Music or YouTube Music, with lyrics.
- **Captures.** Record a game, save the last moments or take a snip. Your microphone is off until you pick one.
- **Search.** Ctrl+K finds games, settings and actions. Ctrl+1, Ctrl+2 and Ctrl+3 open Library, Discord and Music.

## What it needs

- 64-bit Windows 11. It installs for your Windows user only. You don't need admin rights.
- The Discord desktop app, if you want the Discord room.
- A paid plan for music: Spotify Premium, YouTube Music Premium or an Apple Music subscription.

## Privacy

Exo Launcher has no ads, and you don't need an Exo account. It only sends usage data and crash reports if you turn them on ([privacy page](https://getexo.app/privacy)).

## Build and test

The code here is older than the app described above. The newer code comes when the app is out.

You need 64-bit Windows 11, the [.NET SDK named in global.json](apps/launcher/global.json), the Windows 11 SDK, Node.js and stable Rust. You also need Visual Studio or its Build Tools, with the .NET desktop and C++ desktop workloads.

Build and start it from the repository root:

```powershell
cd apps/launcher
npm ci --prefix tools
cargo build --release --locked --bin exo-ui --manifest-path native-ui/Cargo.toml
pwsh -File Run-ExoLauncher.ps1
```

Then, in the same folder, build everything and run the tests:

```powershell
dotnet build ExoLauncher.sln -c Release -p:Platform=x64
dotnet test --project ExoLauncher.Tests -c Release -p:Platform=x64
```

[BUILDING.md](apps/launcher/BUILDING.md) has the other checks and the Exo Capture build. The [import notes](SECURITY-SCRUB.md) list what was left out of this repository.

## License

Exo Launcher's own code is under the [MIT license](LICENSE). Parts made by others keep their own licenses:

- Exo Capture uses [OBS Studio's game capture files](https://github.com/obsproject/obs-studio/tree/33.0.3), unchanged, under GPL-2.0-or-later.
- YouTube Music uses [SponsorBlock](https://github.com/ajayyy/SponsorBlock/tree/6.1.7), under GPL-3.0.
- The fonts are under the [SIL Open Font License 1.1](apps/launcher/native-ui/crates/exo-kit/assets/fonts/OFL.txt).

The [third-party notices](apps/launcher/THIRD_PARTY_NOTICES.md) list every part, including Exo Shield and the store tools.

Exo Launcher isn't affiliated with the stores and services it works with. Their names and logos belong to them.
