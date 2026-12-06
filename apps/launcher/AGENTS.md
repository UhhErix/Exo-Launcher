# Exo Launcher — working rules

Exo is a Windows 11 desktop app: one native UI over the official store clients, which stay installed where the vendor put them and become invisible backends. Rooms (`native-ui/crates/exo-ui/src/state.rs`, `Room`): Library, Discord (Exo's own client) and Music (Spotify, Apple Music and YouTube Music, each its own web player); Captures opens as a sheet and Settings holds the gear. There is no Store, PC, Notes or Apps room. `CONTEXT.md` has the domain, `ARCHITECTURE.md` the shape, `DESIGN.md` the look; read the one you need, not all three.

## Hard stops

- Never fake store replacement, edit game binaries, or touch anti-cheat (the one exception: the user may take Vanguard's tray icon, vgtray, out of startup and put it back; vgc and vgk are never touched). Never kill anti-cheat (Vanguard, EAC, BattlEye, FACEIT, PunkBuster, XIGNCODE, GameGuard, ACE, a game's `_BE`/`_EAC` launcher), at the root or anywhere in a tree. Exo never changes Riot's games or Vanguard's driver and service. It may hide and close the Riot Client's windows, ask it to quit, switch its signed-in account, and, if you choose, take Vanguard's tray icon out of start-up. Nothing is injected into or placed in a game with anti-cheat, and a game whose anti-cheat Exo cannot read counts as having it (`Services/AntiCheatCheck.cs` is the one answer every place asks). Exo only writes what the game itself offers (its own settings file, launch options without anything that switches the anti-cheat off or loads a file) and places no file or hook.
- Steam install/update/uninstall goes through `ExoLauncher.SteamIpc`. Epic = Legendary, GOG = gogdl. Documented exception: the Steam Beta switch (writes `package\beta`, then closes Steam with its own `-shutdown` and starts it again) runs in Exo's own code (`WebHostBridge.Clients.cs`, `SteamBetaFile`) for Game clients' Fix, and puts the old branch file back on any exit that does not reach Beta. No OCR, DepotDownloader or CDN scraping. Commands, progress parsing and Steam helper internals: `docs/architecture/vendors.md`.
- Exo has no accounts: everything stays local to this PC. Store sign-ins (Steam, Epic, GOG, Riot) and the Discord and music sign-ins belong to those services, not to Exo. No Exo login, session or account server.
- Exo asks the player before any download, install or elevated action. No ads, tray agents or third-party analytics. Data collection is opt-in (`docs/decisions/2026-12-06-local-only-opt-in-data.md`): usage data, crash reports and diagnostic logs are off by default, chosen at the first run and by three switches in Settings › About › Privacy (which also keeps What's sent and Delete my data); nothing is sent until the player turns one on. What is sent stays anonymous (a random install ID, schema-checked and scrubbed on the PC, never an account, a name or hardware), and PRIVACY.md lists exactly what it is. Exo's own notification-area icon is allowed: it exists only while Exo runs, keeps nothing running, and starts with Windows only when the player turns on Settings › General › Open Exo when Windows starts (one HKCU Run value, off by default).
- Secrets and filesystem paths stay in the host. The UI gets bounded DTOs.
- Never drive VALORANT, League or another anti-cheat game from an agent session: scripted input there can get the account banned.
- No emoji in chrome.

## Enforced rules

These rules are enforced by the checks named below. Fix the code, not the check; an exception goes in the check's own config with a reason. Native rules name their real check; where no static Rust check exists, `native-ui/` follows them by review, and `tools/check-agent-docs.mjs` fails when the count of rows that say so grows.

| Rule | Enforced by |
| --- | --- |
| No screen capture (`PrintWindow`, `BitBlt`, `Graphics.CopyFromScreen`, Windows.Graphics.Capture) or synthetic input (`SendInput`, `mouse_event`, `keybd_event`, `SendKeys`) in Exo itself; capture lives only in the separate Exo Capture add-on (`capture/`) | `BannedSymbols.txt` (RS0030, an error) for .NET APIs; `ExoLauncher.Tests/BannedNativeImportsTests.cs` for P/Invokes. Not enforced in Rust: `exo-capture` (`wgc.rs`, `dxgi_dup.rs`) captures screens |
| No `new HttpClient(...)`: use `ExoHttp.Create` | `BannedSymbols.txt` (RS0030). Not enforced in Rust: WinHTTP requests are made by `native-ui/crates/exo-installer/src/fetch.rs`, `native-ui/crates/exo-rpc/src/remote_art.rs` (host allowlist) and `exo-ui` (`state.rs`, `main.rs`, `discord_state.rs`, `discord_chat_state.rs`) |
| Every file Exo keeps is in `ExoLauncher/Services/PlayerData.cs`: the player's choice (backed up or synced by the store where it can be) or why not; UI choices live in Settings, never only in local storage | `ExoLauncher.Tests/PlayerDataTests.cs` reads every file name compiled into Exo |
| No `Process.Kill`: close normally; last resort `ProcessTermination.Kill`, which refuses anti-cheat at the root and in every tree member and returns false when it refuses | `BannedSymbols.txt` (RS0030), `ExoLauncher.Tests/ProcessTerminationTests.cs`. Rust `native-ui/crates/exo-ui/src/web_host.rs` uses a `KILL_ON_JOB_CLOSE` Job Object rather than `TerminateProcess` |
| Every host native code contacts is in `ExoLauncher/NetworkDestinations.cs`, mapped to its PRIVACY.md "Other network requests" row (WebView pages are out of scope) | `ExoLauncher.Tests/NetworkDestinationsTests.cs`. Rust `native-ui/crates/exo-rpc/src/remote_art.rs` enforces the same host allowlist and validates every redirect hop |
| Hover background is the hover token, never a literal: `hover_fill()` (white 8%) or a control's own `control_hover()` | Native tokens and the fill ladder are in `native-ui/crates/exo-kit/src/tokens.rs`; `native-ui/crates/exo-ui/src/shell.rs` tests top-bar hover fills. No static Rust check covers every call site |
| A control's fill is a token (DESIGN.md › Controls), never a literal gray | Native control fills come from `native-ui/crates/exo-kit/src/tokens.rs`; `native-ui/crates/exo-ui/src/settings_shell.rs` tests selected and resting control fills. No static Rust check covers every call site |
| One slider: a range is drawn only by the shared slider | Native uses `native-ui/crates/exo-kit/src/slider.rs`, with its interaction tests |
| Blur only where something is behind it (Stage, `docs/decisions/2026-11-30-stage.md`): Smoke on what floats, on-art glass on controls over art, the bar capsules over art, the scroll header; never glass on plain black, never Liquid Glass optics | `native-ui/crates/exo-kit/src/material.rs` (`material(node, surface, Ground)`: a `Material`, or `Material::X.shaped(Shape)` for another radius; never set a radius or clip on a surface by hand) and its tests (no refraction, rim or specular; only floating layers blur over plain black), `native-ui/crates/exo-kit/src/kit_proof.rs` (blur budget), `native-ui/crates/exo-ui/src/glass_proof.rs` (clean interiors, white words over bright art), `native-ui/crates/exo-ui/src/shell.rs` bounds room blur draws, and `native-ui/crates/exo-ui/src/settings.rs` requires zero blur over black |
| Every native colour is a token from `native-ui/crates/exo-kit/src/tokens.rs` | `tools/check-agent-docs.mjs` counts `hex()` literals in `native-ui/crates/exo-ui/src` and fails when the count grows (the baseline is `tools/agent-docs-ratchet.json`); token tests check the Void background, known token values and contrast |
| Art has no ring, border or inset shadow on its edge; rings are an outline outside it | `art_selection` in `native-ui/crates/exo-kit/src/art.rs`; no static Rust check covers every art surface |
| No outlined boxes or outline pills: the only line around a shape is a status dot's cutout or a solid 2 px selection or speaking ring; dividers are one side | `native-ui/crates/exo-ui/src/shell.rs` `rooms_draw_no_outlined_shapes` walks every room, Settings and Discord settings; `native-ui/crates/exo-kit/src/kit_proof.rs` `gallery_emits_no_border_outside_rings_and_dividers` walks the kit gallery |
| Proof PNGs show the window's colours: rendered with sRGB blending like Rune's window surface | `native-ui/crates/exo-kit/src/proof.rs` (`Proof`, `window_renderer`, `as_window`) and its tests against a real window capture |
| No opacity fade on hover | Native hover uses `hover_fill()`; no static Rust check covers every hover transition |
| Font sizes: only the scaled `type_*` styles in `native-ui/crates/exo-kit/src/tokens.rs` | Native type styles and embedded-font tests are in `native-ui/crates/exo-kit/src/tokens.rs`; no static Rust check covers every call site |
| One button set: exo-kit `Btn` and `IconBtn`; no raw retired button classes | Native button behavior is tested in `native-ui/crates/exo-kit/src/button.rs` and `native-ui/crates/exo-kit/src/kit_proof.rs`; no static Rust check covers every call site |
| No prose comments in code: cleaned/new files allow 0 comments (only machine directives such as `// Generated from `, `design-disable-next-line`, `eslint-disable`, `@ts-*`, license headers); legacy files follow the shrinking ratchet; record excuses as GitHub issues and non-obvious design rationale in `docs/adr/` | `tools/check-comments.mjs` + `tools/comments-ratchet.json` for the files they scan, and the `/delete-comment` skill. `check-comments.mjs` does not scan `.rs`; `native-ui/` still has `//` comments |

## Stack (shipping now)

Exo is Windows 11 x64: a headless .NET 11 Win32 + WebView2 COM service host, with no WinUI 3 and no Win2D. The shipping UI is native Rust on Rune in `native-ui/`, built as `exo-ui.exe` with wgpu DX12. Our Rune fork `UhhErix/rune` is pinned to `b6b6ce3` in `native-ui/Cargo.toml`.

`ExoLauncher/Services/RuneHostSession.cs` spawns `exo-ui.exe`. `ExoLauncher/Services/NamedPipeHostTransport.cs` carries `IHostTransport` messages over named pipes. `contracts/host-v1.json` is the host-v1 contract, checked by `tools/check-contracts.mjs`. `ExoLauncher/ExoLauncher.csproj` publishes `exo-ui.exe` beside the host. A shipped build without it says "Exo is missing a file. Reinstall Exo to repair it." and exits with code 2.

The `native-ui` workspace holds the crates the app ships: the wire schema and pipe client (`exo-wire`, `exo-rpc`), the kit and the rooms (`exo-kit`, `exo-ui`), `exo-capture`, `exo-voice-ml`, `exo-delta` (the updater) and `exo-installer`.

WebView2 is not the app shell. It remains only for browser-hosted pages: the Spotify, Apple Music and YouTube Music web players, and store sign-in. New UI work lands in `native-ui/`.

## How to work

1. **Evidence before opinion.** Screenshot the running app, read `%LOCALAPPDATA%\ExoLauncher\logs\app.log`, and run the analyzers. The native UI exposes automation ids as Rune keys. Do not diagnose from memory of the code.
2. **Size it, say it.** One line before starting: `small | medium | large — why`. Small (copy, one-file fix): touch it, build, ship. Large (contract, cross-layer, design): plan first, then build.
3. **Deterministic work is a script.** Counting, diffing, dead-code detection and contract checks: run the tool named in Gates, never reason it out.
4. **Delete, don't flag.** If it is not reachable in the shipped app, remove it: the code, its CSS, its RPC, its mock, its doc line. No feature flags for retired code, no "keep for later".
5. **Simplest thing that is correct.** No new abstraction until the third caller. Inline one-branch wrappers. Prefer a hairline to a card, a row to a dropdown, a constant to a setting nobody can change.
6. **Fix the cause.** A misleading label is renamed to what it does. An error the user waited on reaches them as one status line and reaches `app.log` via `report()`/`AppLog`.
7. **Verify on the real thing.** A clean build is not done. Done is the installed exe running the change with the room on screen. Crew threads run on Erix's Windows 11 PC, so the installed app can run, but never while Erix is in a game or on a Discord call. For anything you did not see there, mark the CHANGELOG entry `_Checked in code only._` and list it in the PR.
8. **Code beats docs.** When this file, another document or a comment disagrees with the existing code, follow the code and its conventions, and say what disagreed in your final reply so the document gets fixed.

A WebView screenshot shows only a browser-hosted page, not Exo's native room. Every embedded client session is Exo's: the music service you chose starts hidden with its room, and it closes with Exo, on a provider switch, or after it goes to sleep. The achievement banner is drawn by Exo itself, not by a loopback page.

Exo Capture (`capture/`) is MIT licensed (`capture/LICENSE`), while its bundled OBS Studio game capture binaries in `capture/third_party/obs/` remain GPL-2.0-or-later (`capture/third_party/obs/README.md`). It is the only add-on: Exo Mouse (AGPL) and Exo Shaders (GPL) are gone.

Switching music providers closes the previous page; leaving Music for another room only hides it. Exo never starts, hosts, installs or prompts for the Spotify app; one the user runs is closed (then ended if it stays in the tray) when Exo starts Spotify's player, because it keeps the player from loading (`ExoLauncher/Helpers/SpotifyApp.cs`).

Code style: the smallest complete change, reuse before adding, delete what a change replaces (never leave it flagged). Review a diff against How to work 3 to 6 and the Enforced rules table. Reverse engineering uses plain CLI tools; a client's settings or config file can hold account names and tokens, so read it only on the PC it came from and never paste it into a commit, PR, log or another agent's task.

## Design

One look, Stage (`docs/decisions/2026-11-30-stage.md`): the art is the stage, and Exo's own UI is quiet, white and typographic on top of it. Void `#070707` for the page; the native palette is neutral monochrome, and game art supplies colour. A view about one item (a game, an album, a store game) is ambient: its art, blurred and darkened, behind the whole page. Every native colour, size, radius and motion is a token from `native-ui/crates/exo-kit/src/tokens.rs`. Type: Katagami Sans and Katagami Mono, embedded from `native-ui/crates/exo-kit/assets/fonts`. Tokens, materials, grammar, motion and every look rule: `DESIGN.md`, with the detail in `.impeccable/design-full.md`.

- Icons: Exo's own set, minimal, with filled twins for selected states, generated into `native-ui/crates/exo-kit/src/icons/generated.rs` from the SVG sources in `native-ui/crates/exo-kit/assets/icons` by `node tools/gen-icons.mjs` (`npm ci --prefix tools` first; `--check` fails when the two drift; `--verify`, which CI runs, fails when a generated glyph does not match its source or a 16 px source breaks its drawing rules, with exceptions and their reasons in `tools/icons/verify.mjs`; never edit the generated glyphs by hand). 16 px has its own drawings, used at 16 px and below; the 20 px masters above.
- One Bar of three capsules (Search, the rooms as words, Tools with the window controls). In native it stays put while pages scroll and hides only over full-size media that is open and not paused, after 2.5 seconds without input, coming back when the pointer moves; a menu, a dialog or an unfocused window keeps it shown (`native-ui/crates/exo-ui/src/shell.rs`).
- Discord is Exo's own client, 1:1 with Discord's Phoenix client on Discord's own gateway (`native-ui/crates/exo-ui/src/discord.rs`, `ExoLauncher/Services/DiscordClient/`): a minimal UI, animations on hover only, and no purchases (Shop, Nitro), Quests, Activities or "Open in Discord" link-out; Exo never hosts or patches the Discord app. Music is Exo's own player (`native-ui/crates/exo-ui/src/music.rs`): the service runs hidden as the engine and Exo draws home, search, library, pages, queue, lyrics, and for Spotify devices, Jam and Friend activity, through the service's own APIs (`ExoLauncher/Helpers/SpotifyNative.cs`, `ExoLauncher/Helpers/YouTubeMusicNative.cs`, `ExoLauncher/Helpers/AppleMusicNative.cs`: music.apple.com's own MusicKit instance, never its tokens); its own UI shows only to sign in. Exo always optimizes a hosted page (no setting): it declutters YouTube Music.
- The kit gallery (`cargo run -p exo-kit --example exo_gallery`, add `--art` for the art ground) shows every component.

Read the relevant `SKILL.md` before starting: this repo's skills are in `.agents/skills/` (sources: `SOURCES.md`) and the Home project lists its own. `exo-design` for UI, `native-ui` for the Rust/Rune UI, `delete-comment` for the comment ratchet; for a visual change `exo-design` first, then `native-ui`, with DESIGN.md as the brief; reviewing UI: `web-design-guidelines` and `impeccable`.

## Gates

Native, from `native-ui/`: `cargo fmt --all`, `cargo clippy --workspace --locked` (no new warnings), `cargo test --workspace --locked`, `cargo build --release --locked --bin exo-ui`.

Host: `dotnet build ExoLauncher\ExoLauncher.csproj -c Release -p:Platform=x64`, then `dotnet test --project ExoLauncher.Tests -c Release -p:Platform=x64` (xunit v4 on Microsoft.Testing.Platform, set in global.json; pure logic only; verification is still the running app).

Contracts, comments and agent text, from `apps/launcher/`: `node tools/check-contracts.mjs`, `node --test tools/check-contracts.test.mjs`, `node tools/check-comments.mjs`, `node --test tools/check-comments.test.mjs`, `node tools/check-agent-docs.mjs`, `node --test tools/check-agent-docs.test.mjs`.

GitHub Actions (`../../.github/workflows/`): `launcher-ci.yml` checks contracts, the icon set, the comment ratchet, Cloud Worker tests and `dotnet test`; its `test` job is required to merge. `native-ui-ci.yml` runs `cargo test --locked` when `native-ui/` or the contracts change. `native-ui-rune-bump.yml` moves the Rune pin. `security.yml` runs zizmor, OSV-Scanner, Trivy secrets, Semgrep and cargo-deny. `release-delta-sign.yml` and `announce-release.yml` run at release.

Everything else runs locally before a commit or release: the native gates, the host tests, the contract, comment and agent-text checks, and verification in the installed app.

## Testing

- `ExoLauncher.Tests` (xUnit) is for pure logic whose failure is silent in the app: parsers, process ownership, update and network policy. Each test class opens with the ways the code could fail.
- Highly prefer end-to-end tests as the sole testing mechanism. At the end of end-to-end tests, produce a verifiable and repeatable artifact.
- If you must test a system in isolation, first write down all the ways it could fail, then write the code.
- Native UI tests run with `cargo test --workspace --locked` in `native-ui/`. Rendered Rune Runtime tests cover layout, input, accessibility and room transitions; proof tests keep repeatable rendered evidence.
- A failed check must be an app bug, so fix the check if it is not. New features add their check to the suite they belong to. Verification still ends with the installed exe running the change with the room on screen.

## Ship

Iteration only: build `exo-ui` (`cargo build --release --locked --bin exo-ui` in `native-ui/`), then `pwsh -File Run-ExoLauncher.ps1`. The script builds the host; it does not build `exo-ui`.

Shipping: delete the Release `win-x64\publish` and `win-x64\R2R` folders under `ExoLauncher\bin` and `ExoLauncher\obj` first (an incremental publish once shipped plain IL instead of ReadyToRun), build `exo-ui` (the publish copies `native-ui\target\release\exo-ui.exe`), then `dotnet publish` (Release, x64, self-contained), then `pwsh -File tools\swap-dev.ps1` (it closes Exo normally and keeps the previous build; never force-kills), launch `%LOCALAPPDATA%\ExoLauncher\app\ExoLauncher.exe`, then verify the installed app on screen. Never run it while the user is in a game; it restarts Exo and drives the window. Memory: `pwsh -File tools\measure-memory.ps1` on the installed exe, 3 minutes after launch, sitting on Library.

Releasing is publishing a stable GitHub release with the installer, its `.sha256` and `whats-new.json` attached: the exo-updates Worker reads it from GitHub itself, writes it into the update mirror (R2 `exo-releases`), copies the installer into R2 with its SHA-256 checked, and posts the Discord release card once (root `RELEASES.md`, `cloud/updates/README.md`). There is no upload step for the launcher; `cloud\updates\publish-release.ps1` stays for Exo Cinema (and can still put a launcher build into the mirror by hand). Help links point to getexo.app/help.

CHANGELOG entry under the current version, in product voice. Every entry ends with how it was checked, in italics: `_Verified: on screen._` (seen working in the installed app), `_Verified: end-to-end._` (an end-to-end check covers it), or `_Checked in code only._` (anything not seen on this PC: other stores, services, hardware, sign-in flows). Unsure means code only. Release headings read `## X.Y.Z — Month D, YYYY`. Each release also adds its What's New items to `contracts/whats-new.json` under its version, beside the CHANGELOG: the changes a user will notice, each a plain-words title and one sentence on what it does for them (no jargon, Exo's own icons). `tools/Build-Release.ps1` writes that entry to `artifacts\whats-new.json`; upload it to the release beside the installer and its `.sha256`, so the version before shows it while offering the update. Commit in small steps; never force-push. Never merge your own PR.

Public pages and license: Exo Launcher is open source under MIT at github.com/UhhErix/Exo-Launcher; getexo.app is the public face (download, help, changelog, feed, source, privacy). All changes land through pull requests against `main`, squash-merged by Exo (the "Protect main" ruleset requires a PR and blocks direct pushes, merge commits and force-pushes). Never commit secrets, tokens, personal data or unblurred screenshots. Reader docs: README, CHANGELOG, PRIVACY, LICENSE, THIRD_PARTY_NOTICES, BUILDING, CONTRIBUTING (the repository's own is the root `../../CONTRIBUTING.md`), TRADEMARKS, `docs/HELP.md`, `docs/SUPPORT_MATRIX.md`, `docs/VENDORS.md`, `docs/rooms/`, `docs/RELEASE_<v>.md` and `docs/media` are for users (a link from them points to getexo.app, never to GitHub, and to a repo file only if that file is in this list); developer detail goes under `docs/architecture/`. Those are the only files the docs check reads (`tools\Publish-Docs.ps1`, run locally). At release, after VERSION and the CHANGELOG entry: `pwsh -File tools\Publish-Docs.ps1` writes `docs/RELEASE_<v>.md` (the release page: date and download only, no notes; what changed reaches users through the What's New sheet) (never edit it by hand), and removes older release files; the script checks its own invariants and fails the release. The README's download table (version and SHA-256) is updated from `artifacts\ExoLauncher-Setup.exe.sha256` after the build.

## Reviews

Focus on correctness, security (secrets or paths reaching the UI or browser-hosted pages, anti-cheat and process-kill rules, new network hosts, raw-HTML sinks) and the Hard stops and Enforced rules above. Skip what the `check` scripts, analyzers and formatters already enforce, and generated files and lockfiles.

## Talk

Direct and short. File and line, not "somewhere in the bridge". Say what was verified and how; say plainly what was not. End with the next action or the open decision, not a recap.
