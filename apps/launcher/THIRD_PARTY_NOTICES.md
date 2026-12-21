# Third-party notices

Exo Launcher's own code is MIT licensed (see [LICENSE](LICENSE)). The installer also carries the components below, each under its own terms, and Exo downloads a few tools at run time. Nothing here changes those licenses; where a license needs its full text, the text ships next to the component or is linked.

## Separate programs shipped with Exo

These run as their own programs. Exo talks to them only through messages, and Exo Launcher is not covered by their licenses.

| Program | License | Source |
| --- | --- | --- |
| **Exo Capture** (instant replay, recording and snips; `addons\capture`), separate program in `capture/` | MIT (`capture/LICENSE`); versions up to Exo Launcher 3.17.1 were GPL-3.0-or-later | `capture/`; up to 3.17.1 at [github.com/UhhErix/exo-capture](https://github.com/UhhErix/exo-capture) |
| **OBS Studio game capture files** 33.0.3 (`graphics-hook`, `inject-helper`, `get-graphics-offsets`; 32- and 64-bit), OBS Project and contributors, unmodified and signed by OBS Project, LLC, used by Exo Capture only for a game Windows capture gets no picture from | GPL-2.0-or-later | [github.com/obsproject/obs-studio/tree/33.0.3](https://github.com/obsproject/obs-studio/tree/33.0.3) (`plugins/win-capture`) |
| **Exo Shield** 2026.1026.1812.7267, Exo's blocker, made from [uBlock Origin Lite](https://github.com/uBlockOrigin/uBOL-home) 2026.1026.1812 (Raymond Hill and contributors) and [HaGeZi](https://github.com/hagezi/dns-blocklists)'s Multi PRO DNS blocklist, loaded into the embedded music browser | GPL-3.0 (full text in the extension's `LICENSE.txt`, its changes in `NOTICE.txt`) | [getexo.app/source](https://getexo.app/source) |
| **SponsorBlock** 6.1.7, Ajay Ramachandran and contributors, unmodified, loaded into the embedded music browser for YouTube Music | GPL-3.0 | [github.com/ajayyy/SponsorBlock/tree/6.1.7](https://github.com/ajayyy/SponsorBlock/tree/6.1.7) |

The source for every build of these programs that Exo ships is published at the links above, at the version in that release.

## Libraries and assets inside Exo

| Component | Version | License |
| --- | --- | --- |
| .NET runtime (self-contained) | 11 | MIT |
| Windows App SDK (WebView2, base and foundation components; no WinUI) | 2.x | Microsoft Software License Terms |
| Microsoft Edge WebView2 SDK | 1.0.4370.26 | BSD-3-Clause |
| Microsoft.Data.Sqlite | 11.0.0 | MIT |
| SQLitePCLRaw | 3.0.5 | Apache-2.0 |
| SQLite | bundled with SQLitePCLRaw | Public domain |
| mimalloc (`mimalloc` / `libmimalloc-sys`, global allocator in `exo-ui.exe`) | 0.1.52 (mimalloc v3) | MIT |
| Abseil C++ (Google, linked into `exo_apm.dll`) | 20240722.0 | Apache-2.0 |
| Exo Launcher Sans and Exo Launcher Mono, Exo's interface typefaces: modified versions of Katagami Sans and Katagami Mono 1.910 (The Katagami Project Authors, Kevin Liu), themselves derived from Inter (The Inter Project Authors). The proportional and monospace variable typefaces (`ExoLauncherSans-Variable.ttf` and `ExoLauncherMono-Variable.ttf` in `native-ui/crates/exo-kit/assets/fonts`); the license text (`OFL.txt`) and the list of changes (`FONTLOG.txt`) ship beside each copy | 1.000 | SIL Open Font License 1.1 |
| Noto Sans SC Regular by Adobe (Noto Sans CJK), read only when a line has Chinese or Japanese characters that no installed Windows font covers (`NotoSansSC-Regular.otf` in `native-ui/crates/exo-ui/assets/fonts`, installed to `Assets/Fonts`; license in `LICENSE-NotoSansCJK.txt` beside it) | 2.004 | SIL Open Font License 1.1 |
| Exo's own icon set (20-unit masters and pixel-snapped 16 px drawings, motion data and the kit's generated Rust glyphs in `native-ui/crates/exo-kit/assets/icons`), drawn for Exo; no third-party glyphs | 1.0 | Exo's own work, MIT with the rest of Exo Launcher |

The WebView2 Runtime itself is Microsoft's, installed and updated by Windows.

## Downloaded by Exo

Exo does not ship these in its installer file; it downloads a fixed release and checks its size and SHA-256 first. The store tools run as their own programs.

| Tool | Used for | License |
| --- | --- | --- |
| [Legendary](https://github.com/derrod/legendary) | Epic Games library, installs and launches | GPL-3.0 |
| [gogdl](https://github.com/Heroic-Games-Launcher/heroic-gogdl) | GOG library, installs and launches | GPL-3.0 |
| [Nile](https://github.com/imLinguin/nile) | Amazon Games library, installs and launches | GPL-3.0 |

## Trademarks

Steam, Valve, Epic Games, GOG, Riot Games, VALORANT, League of Legends, Xbox, Microsoft Store, EA, Ubisoft, Battle.net, Amazon Games, Discord, Spotify, Apple Music, YouTube Music, NVIDIA and the other names, logos and game art shown in Exo or in these documents belong to their owners. Exo Launcher is an independent product and is not affiliated with, endorsed by or sponsored by any of them. Game covers, trailers and store data are shown as the stores and services provide them.