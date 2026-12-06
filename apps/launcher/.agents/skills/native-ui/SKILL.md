---
name: native-ui
description: "Exo's native Rust UI on Rune (anomalyco/rune, wgpu DX12) in apps/launcher/native-ui: the exo-rpc, exo-kit and exo-ui crates. Use for any change to a .rs file, Cargo.toml or Cargo.lock there, a native room (Library, Discord, Music, Settings, Bar, palette, tour), its tokens, components or icons, or the host-v1 named-pipe client. Not for the .NET host."
---

# native-ui

The native UI is the only UI; the .NET host spawns `exo-ui.exe` (`Services/RuneHostSession.cs`) and talks to it over the `host-v1.json` named-pipe contract (`docs/decisions/2026-11-20-native-ui-rune.md`, `docs/architecture/host-transport.md`). Run every cargo command from `apps/launcher/native-ui/`.

## Layout

`crates/exo-rpc` is the pipe client and the DTOs the host sends, with no Rune dependency; its tests load `contracts/host-v1.json` with `include_str!`, the source of truth for every method and field. `crates/exo-kit` is the shared look Stage uses (tokens, materials, buttons, controls, layout, art, menus, select, slider, scrollbar, icons, proof, gallery). `crates/exo-ui` is the binary and the rooms. `exo-capture`, `exo-voice-ml`, `exo-delta` (the updater) and `exo-installer` are the services the UI and installer use.

## Rune API

Exo pins the `exo` branch of our Rune fork (`https://github.com/UhhErix/rune`, upstream `anomalyco/rune` plus Exo's features) to one git rev in `Cargo.toml`; `[workspace.dependencies]` and every `[patch.crates-io]` entry use the same rev. Never guess its API. Read the source cargo already fetched in the fork's checkout folder under `%USERPROFILE%\.cargo\git\checkouts\rune-*\<first 7 characters of the rev>\` (pick the `rune-*` folder for the fork's URL, and read its `crates/`, `examples/`, and `AGENTS.md`). The `.github/workflows/native-ui-rune-bump.yml` workflow bumps the pin when the fork's `exo` branch moves; a manual bump changes every entry at once.

## Rules

- DESIGN.md is the brief and `exo-design` is the checklist. Every colour, size and motion comes from `exo-kit/src/tokens.rs` and every material from `material.rs`; a new value is a new token there, never a literal in `exo-ui` (nothing enforces it; `hex()` literals remain). Build rooms from kit components rather than raw `el()` styling. Void page, Katagami Sans, sentence case, no emoji in chrome, no outlined boxes (`shell.rs` `rooms_draw_no_outlined_shapes` fails them).
- Proofs: render with `exo_kit::proof` (`Proof`, or `window_renderer` plus `as_window`) so the PNG's colours are the window's; write them under `EXO_PROOF_DIR`.
- The host keeps secrets, filesystem paths and store work. `exo-ui` shows bounded DTOs from `exo-rpc`. A new pipe method or field needs the host side and `contracts/host-v1.json` in the same change; `node tools/check-contracts.mjs --write` then regenerates the `exo-wire` schema from it.
- No prose comments (AGENTS.md's comment ban). `tools/check-comments.mjs` doesn't scan `.rs`, so remove the ones you touch.
- AGENTS.md's hard stops and enforced rules apply here too; most checks don't reach Rust, so review for them. Smallest complete change; delete what it replaces.

## Gates

From `apps/launcher/native-ui/`:

1. `cargo fmt --all`
2. `cargo clippy --workspace --locked`: add no new warnings.
3. `cargo test --workspace --locked` (what CI, `.github/workflows/native-ui-ci.yml`, and `tools/Build-Release.ps1` run).
4. `cargo build --release --locked --bin exo-ui`

A clean build is not done. Done is the room on screen: with the host's publish output in place, `tools\swap-dev.ps1` puts `native-ui\target\release\exo-ui.exe` into the installed app (`%LOCALAPPDATA%\ExoLauncher\app`); then look at the room you changed and read `%LOCALAPPDATA%\ExoLauncher\logs\app.log`. `pwsh -File tools\Build-Exo.ps1 -Mode ship -Swap` runs the whole Ship sequence in one command. The native UI exposes automation ids as Rune keys for UI Automation, but the repository has no scripted installed-app runner: the rendered Runtime and proof tests are the scripted checks. Where the installed app cannot run, say so and list what still needs a look.
