# Building Exo Launcher from source

Exo Launcher's own code is under the [MIT license](LICENSE): you may build, change and share it. This page is the whole path from a clean Windows 11 PC to a running build.

## What you need

- Windows 11 x64.
- Visual Studio 2022 or newer, or its Build Tools, with the **.NET desktop development** workload and the Windows 11 SDK (10.0.26100). Add **Desktop development with C++**: the Steam helper and Exo Capture are built with Native AOT.
- The .NET SDK named in `global.json` (11.0.x; stable releases only).
- The stable Rust toolchain, for `native-ui/`.
- Node.js 24.19 or newer (CI uses 26) with npm, for the contract and comment checks.
- Git.

## Build and run

```powershell
# From the repository root:
cd apps/launcher
npm ci --prefix tools
cargo build --release --locked --bin exo-ui --manifest-path native-ui/Cargo.toml
pwsh -File Run-ExoLauncher.ps1
```

`Run-ExoLauncher.ps1` builds the host, copies `exo-ui.exe` beside it and starts Exo. `-NoBuild` starts the last build; the script does not build `exo-ui`.

## Check an edit before building

From `apps/launcher`, run `node tools/exo.mjs quick`. It chooses checks from staged, unstaged and untracked changes in the working tree. Unlike `gates --changed`, it excludes commits already on the branch. Use `--list` to preview the commands or `--all` to run every quick check, even on a clean checkout.

For a separate Exo Cinema checkout, run `node tools/exo.mjs quick "path/to/Exo Cinema"` from the same directory. Install the target project's locked tool dependencies first (`npm ci --prefix tools` in that project's app directory).

The JSON shows each step's time and stops at the first failure. `build-plan` uses the project's `-DryRun` to show which build outputs can be reused. `pending` lists follow-up checks suggested by the edits. A passing quick check covers the current files, not a staged snapshot or a release build.

## The same checks CI runs

From `native-ui/`:

```powershell
cargo fmt --all
cargo clippy --workspace --locked
cargo test --workspace --locked
```

From `apps/launcher`:

```powershell
dotnet build ExoLauncher.sln -c Release -p:Platform=x64
dotnet test --project ExoLauncher.Tests -c Release -p:Platform=x64
node tools/check-contracts.mjs
node tools/check-comments.mjs
```

The internal security harnesses are omitted from this snapshot. The installer checks (`tools\Test-InstallerPayload.ps1`, `tools\Test-UpdateRollback.ps1`) run without installing anything.

## The add-on

One program ships beside Exo as a separate process, and it is in this repository:

| Add-on | License | Source | Build |
| --- | --- | --- | --- |
| Exo Capture (instant replay, recording and snips), in `capture/` | MIT (`capture/LICENSE`); its bundled OBS game capture files are GPL-2.0-or-later (`capture/third_party/obs/README.md`) | `capture/` | `pwsh -File capture\build.ps1` (the .NET SDK and Visual Studio C++ tools for Native AOT) |

OBS Studio's source for those files is at [obs-studio 33.0.3](https://github.com/obsproject/obs-studio/tree/33.0.3); see the [third-party notices](THIRD_PARTY_NOTICES.md).

## Checking a build against the release

- The installer of each release has a SHA-256 beside it. That checks your download, not your build.
- Builds are not promised to be byte-for-byte reproducible: a different compiler, SDK or ReadyToRun pass changes the bytes. To check the official release against the source, read what it does rather than hash it: [PRIVACY.md](PRIVACY.md) lists every network destination, [SECURITY.md](SECURITY.md) the trust boundaries, and the tests in `ExoLauncher.Tests` (`NetworkDestinationsTests`, `BannedNativeImportsTests`) fail the build when code strays from them.
- The upstream script `tools/Build-Release.ps1` publishes the host and the native UI, builds Exo Capture, and packages them with NSIS.
- Beside the installer it writes `files.json` and `files.pack`, the app folder file by file, which the in-app updater uses to download only the files that changed. Each file's SHA-256 is in `files.json`, so you can compare any file of an installed Exo with the release's list. To see what an update from your installed copy would download: `dotnet run --project tools\AppFiles -- measure --manifest files.json --app %LOCALAPPDATA%\ExoLauncher\app`.

## When something does not build

Send a report through [getexo.app/help](https://getexo.app/help) with the command you ran and the last lines of its output. Leave out tokens, account details and personal paths.
