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
| [ONNX Runtime](https://github.com/microsoft/onnxruntime) (`onnxruntime.dll`, from the Microsoft.ML.OnnxRuntime package), driven by Exo's native Rust `exo_voice_ml.dll` for voice noise suppression and Only My Voice | 1.32.0 | MIT |
| Microsoft.Data.Sqlite | 11.0.0 | MIT |
| SQLitePCLRaw | 3.0.5 | Apache-2.0 |
| SQLite | bundled with SQLitePCLRaw | Public domain |
| libdave (Discord, DAVE end-to-end encryption for calls; `dave.dll`), with Exo's one addition, an MLS exporter for the call relay (`voice/dave-exporter.patch`) | 1.2.2 (6396c90) | MIT |
| mlspp (Cisco, linked into `dave.dll`) | as pinned by libdave | BSD-2-Clause |
| OpenSSL (linked into `dave.dll`), built with vcpkg's openssl port (MIT, `voice/ports/openssl`) | 3.5.9 | Apache-2.0 |
| Opus (Xiph.Org, `opus.dll`), with Exo's one fix, an unclipped two-channel downmix (`voice/opus-downmix.patch`) | 1.6.1 | BSD-3-Clause |
| webrtc-audio-processing (freedesktop.org's copy of WebRTC's audio processing; its AEC3 echo canceller in calls, built into `exo_apm.dll`), with the code it carries: Ooura's and Mark Olesen's FFTs, pffft, rnnoise and spl_sqrt_floor, each under its own permissive license | 2.1 | BSD-3-Clause |
| Abseil C++ (Google, linked into `exo_apm.dll`) | 20240722.0 | Apache-2.0 |
| [DeepFilterNet](https://github.com/Rikorose/DeepFilterNet) 3 (Hendrik Schröter): `exo-deepfilter.dll`, Exo's build of its C interface, libDF, with the low-latency model and the Rust crates it links (tract, ndarray and the rest, each MIT or Apache-2.0); noise suppression in Discord calls. Its license texts ship beside it (`LICENSE-deepfilternet-mit.txt`, `LICENSE-deepfilternet-apache.txt`) | 0.5.6 | MIT or Apache-2.0 |
| Katagami (Kevin Liu), Exo's typeface wherever it draws words: the proportional and monospace variable typefaces (`KatagamiSans-Variable.ttf`, `KatagamiSans-Italic-Variable.ttf`, `KatagamiMono-Variable.ttf` and `KatagamiMono-Italic-Variable.ttf` in `native-ui/crates/exo-kit/assets/fonts`); license text in `LICENSE-Katagami.txt` beside each copy | 1.9.1 | SIL Open Font License 1.1 |
| Exo's own icon set (20-unit masters and pixel-snapped 16 px drawings, motion data and the kit's generated Rust glyphs in `native-ui/crates/exo-kit/assets/icons`), drawn for Exo; no third-party glyphs | 1.0 | Exo's own work, MIT with the rest of Exo Launcher |

The WebView2 Runtime itself is Microsoft's, installed and updated by Windows.

## Downloaded by Exo

Exo does not ship these in its installer file; it downloads a fixed release and checks its size and SHA-256 first. The store tools run as their own programs.

| Tool | Used for | License |
| --- | --- | --- |
| [Legendary](https://github.com/derrod/legendary) | Epic Games library, installs and launches | GPL-3.0 |
| [gogdl](https://github.com/Heroic-Games-Launcher/heroic-gogdl) | GOG library, installs and launches | GPL-3.0 |
| [Nile](https://github.com/imLinguin/nile) | Amazon Games library, installs and launches | GPL-3.0 |
| [TitaNet-small](https://catalog.ngc.nvidia.com/orgs/nvidia/teams/nemo/models/titanet_small) (NVIDIA NeMo) as sherpa-onnx publishes it in ONNX: `voice\models\nemo_en_titanet_small.onnx`, shipped with Exo from [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx)'s release, checked against its size and SHA-256; attribution in `voice\licenses\LICENSE-titanet-cc-by-4.0.txt` | Only My Voice in Discord calls | CC-BY-4.0 |
| [DPDFNet](https://github.com/Ceva-IP/DPDFNet) (Ceva-IP): `voice\models\dpdfnet_baseline.onnx` and `voice\models\dpdfnet2_48khz_hr.onnx`, Ceva-IP's upstream pretrained ONNX models checked against size and SHA-256; license text ships beside Exo (`voice\licenses\LICENSE-dpdfnet-apache.txt`) | Default and 48 kHz Studio voice noise suppression in Discord calls | Apache-2.0 |
| [Silero VAD](https://github.com/snakers4/silero-vad) v6.3 (Silero Team): `voice\models\silero_vad_16k_op15.onnx`, upstream pretrained 16 kHz ONNX voice activity model checked against size and SHA-256; license text ships beside Exo (`voice\licenses\LICENSE-silero-vad-mit.txt`) | Voice activity gating in Discord calls | MIT |

## Trademarks

Steam, Valve, Epic Games, GOG, Riot Games, VALORANT, League of Legends, Xbox, Microsoft Store, EA, Ubisoft, Battle.net, Amazon Games, Discord, Spotify, Apple Music, YouTube Music, NVIDIA and the other names, logos and game art shown in Exo or in these documents belong to their owners. Exo Launcher is an independent product and is not affiliated with, endorsed by or sponsored by any of them. Game covers, trailers and store data are shown as the stores and services provide them.