# Runtime release readiness

Exo runs on .NET 11. `global.json` (here and in `shaders/`) pins the stable 11.0.100 SDK with
`rollForward: latestFeature` and no prereleases, so any newer 11.0 SDK builds it too, and CI's
`actions/setup-dotnet` installs the newest 11.0 SDK from it (`launcher-ci.yml`, `release-delta-sign.yml`).
Every .NET project targets `net11.0` (`net11.0-windows10.0.26100.0` for the host, its tests and the headless
host; `net11.0-windows` for the Steam helper, Exo Capture and Exo Shaders; `net11.0` for `tools/AppFiles`, the
Linux build of `SCSKiller.Core` and `shaders/tools/keyscan`). The published app carries the .NET 11.0.0
runtime. What the move changed and what it opens up: `docs/architecture/dotnet-11-update.md`.

This file is the checklist for the next runtime (.NET 12 is due in November 2027). A runtime comes in only as a
stable release, never as a preview or release candidate.

## 1. Read before moving

- The release notes and breaking changes (`learn.microsoft.com/dotnet/core/compatibility/<version>`), above all
  the JIT, interop, networking and core library entries.
- The supported OS list (`github.com/dotnet/core/blob/main/release-notes/<version>/supported-os.md`). Exo's
  minimum is Windows 11 build 22000 (`WindowsRequirement.MinimumBuild`, `TargetPlatformMinVersion`, Exo Setup).
  .NET 11 lists Windows 11 24H2 and newer and Windows 10 1607 and newer (Enterprise), so it runs on 22000 but
  Microsoft no longer tests it there: only a run on that build is evidence.
- The minimum hardware. .NET 11 needs x86-64-v2 (Windows 11 needs it too) and compiles ReadyToRun code for
  x86-64-v3 (AVX2). On a CPU without AVX2 the precompiled code is rejected and those methods are compiled at
  start instead: Exo starts, more slowly.
- Which Windows SDK projection (`Microsoft.Windows.SDK.NET.Ref`) and CsWinRT generator the new SDK brings.
  The .NET 11 SDK brought 10.0.26100.87 with CsWinRT 2.3.1, whose new CsWinRT1032 warning is turned off in
  `Directory.Build.props` with its reason.
- Dependabot's `dotnet-sdk` updates move `global.json` to a new major on their own (#280 and #281 took it to
  11.0.100 while every project still targeted .NET 10). A newer SDK builds the older target, so that is harmless;
  the target framework still moves only through this checklist.

## 2. Move the projects, keep the pin

Install the exact reviewed SDK, then change every `TargetFramework` (grep for the old `netN.0`) and every
hard-coded output path (`git grep "net11.0-windows10.0.26100.0"`: `Run-ExoLauncher.ps1`, `tools/swap-dev.ps1`,
`tools/stage-dev.ps1`, `tools/test-instance.ps1`, `tools/Build-Release.ps1`, `tools/e2e`, `tools/parity`,
`tools/rpc-parity`, `tools/exo-agent-kit`, `shaders/build/test.ps1` and the Exo Shaders protocol tests). Leave
`global.json` alone and run the gate from `apps/launcher`:

```powershell
./tools/Test-RuntimeCandidate.ps1 -CandidateSdkVersion <reviewed-SDK-version> `
  -PackageDirectory ./artifacts/runtime-candidate/package -BuildAndPublish
```

It selects the exact SDK from a disposable working directory (the repository's pin stays as it is), publishes
the Steam helper with it first (the host's build would otherwise start a `dotnet publish` that takes the old pin),
builds the Release solution, publishes the self-contained app, checks that the package declares the candidate's
runtime, and writes `artifacts/runtime-candidate/runtime-candidate.json` (SDK, packaged runtime, executable hash,
OS build, CPU and GPU). It runs no tests and does not start the app. Preview SDKs are refused unless
`-AllowPreviewBaseline` records a preview baseline on purpose.

## 3. Pin it and run every gate

- `global.json` here and in `shaders/`: the new SDK, `rollForward: latestFeature`, `allowPrerelease: false`; the
  launcher's keeps `test.runner: Microsoft.Testing.Platform`.
- `dotnet build ExoLauncher\ExoLauncher.csproj -c Release -p:Platform=x64` with no new warnings (fix the code;
  a new analyzer rule that cannot apply here goes off in `Directory.Build.props` with the reason beside it).
- `dotnet test --project ExoLauncher.Tests -c Debug -p:Platform=x64`, `ExoLauncher.Host.Tests`,
  `capture\ExoCapture.Tests`, Exo Shaders' protocol tests
  (`dotnet test --project shaders\engine\tests\ExoShaders.Service.Tests -c Release` after building the service)
  and SCSKiller's own tests (`shaders\build\test.ps1`).
- The full self-contained publish as AGENTS.md › Ship describes, with the Release `publish` and `R2R` folders
  deleted first. `ExoLauncher.dll` and `Microsoft.WinUI.dll` must carry ReadyToRun code (a non-zero
  `ManagedNativeHeader` in the CLI header, which is what E2E `shell.precompiled` reads). Compare the publish
  folder's size with the last one.
- `dotnet list package --outdated` for every project: the runtime's own packages (`Microsoft.Data.Sqlite`,
  `Microsoft.Bcl.Memory`) follow the new train. `Microsoft.ML.OnnxRuntime` is a `PackageDownload`, which the list
  does not show: check nuget.org for it.

## 4. On the target machines

- The installed app on this PC: `tools\swap-dev.ps1`, then `node tools\e2e\run.mjs` (`shell.precompiled`,
  `shell.log-clean` and the rest) and `tools\measure-memory.ps1`.
- Windows 11 build 22000 itself: run the gate there with `-RequireMinimumWindowsBuild`. A newer PC is not
  evidence for the minimum build.
- A CPU without AVX2 (set `DOTNET_EnableAVX2=0` on this PC to imitate one) for the start-up cost. On .NET 11 a
  small tool's start went from 26.8 to 55.7 ms that way, where .NET 10's did not move.

## 5. Docs

AGENTS.md › Stack, BUILDING.md, ARCHITECTURE.md, `docs/architecture/README.md`, THIRD_PARTY_NOTICES.md (the
.NET runtime row), `.github/dependabot.yml` (no hold left behind), `shaders/ARCHITECTURE.md`,
`shaders/engine/CHANGELOG.md`, this file, and a CHANGELOG entry.
