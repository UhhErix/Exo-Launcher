# Exo Shaders clean-room functional specification

## 0. Purpose, clean-room boundary, and migration order

This document specifies the required inputs, outputs, file formats, safety invariants, performance targets, and observable behaviour of Exo Launcher's native MIT-licensed shader service (`exo-shaders-service.exe`).

Exo uses a **hybrid gradual migration**: Exo Launcher ships both the existing out-of-process GPL-3.0-or-later fork (`apps\launcher\shaders\`) and the clean-room MIT native Rust service (`native-ui\crates\exo-shaders*`) as separate processes. A host-side router sends each capability and game job to the fork by default and switches a capability to the native MIT service only after that capability passes its executable gate in [tools/shaders-gate/](../../tools/shaders-gate/README.md) and owner review.

### 0.1 Clean-room rules

- **Allowed sources for the implementer:** this specification, [exo-shaders-combined-engine.md](exo-shaders-combined-engine.md), Exo Launcher's protocol contract in [CONTRACT.md](../../shaders/engine/CONTRACT.md), Exo Launcher's MIT host and UI code (`ExoLauncher\`, `native-ui\`), the black-box gate in [tools/shaders-gate/](../../tools/shaders-gate/README.md), and the public documentation and permissive (MIT / Apache-2.0) repositories listed in Section 8.
- **Forbidden sources for the implementer:** any copy of SCSKiller's source code, any file under `apps\launcher\shaders\` other than `apps\launcher\shaders\engine\CONTRACT.md`, Epic Games' proprietary Unreal Engine source code (which carries its own EULA), and any notes or reverse-engineering artifacts derived from GPL code.
- **Permissive porting rule:** where an Apache-2.0 or MIT library (such as CUE4Parse, ValveSoftware/Fossilize, ValveResourceFormat, or AMD AGS SDK) is read or ported, include its licence and copyright notices in `THIRD_PARTY_NOTICES` and exclude any game-specific decryption keys.

### 0.2 Migration order (capability IDs match `tools/shaders-gate`)

Sections 1 through 5 are ordered so the implementer can ship and gate one capability at a time:

| Order | Capability ID | Scope | Gate command |
| --- | --- | --- | --- |
| 1 | `driver-cache` | Per-vendor driver cache layout, read-only inventory, safe old-driver cleanup, NVIDIA cache limit, Windows cleanup guard, driver-update detection | `--capability driver-cache` |
| 2 | `scheduling` | `<= 50 ms` pause on input, game launch, GPU temperature, battery, and user control; thread/memory budgets | `--capability scheduling` |
| 3 | `verification` | Out-of-process proof that compiled pipelines landed in the driver disk cache (`game.verify`, `game.verifyStop`, cold-vs-warm probe, cache delta) | `--capability verification` |
| 4a | `unreal-find` | Read-only Unreal 4/5 `.pak`, `.utoc`/`.ucas`, `.ushaderbytecode`, `.upipelinecache` discovery and API detection | `--capability unreal-find` |
| 4b | `unreal-compile` | Unreal 4/5 shader extraction, DXBC/DXIL inspection, staged `exo-shaders-warm.exe` compilation, TDR isolation, local `game.setAesKey` | `--capability unreal-compile` |
| 5a | `vulkan-find` | Steam Fossilize `.foz` archive discovery and validation | `--capability vulkan-find` |
| 5b | `vulkan-compile` | Fossilize / Vulkan pipeline replay and `VK_EXT_pipeline_creation_cache_control` hit check | `--capability vulkan-compile` |
| 6a | `unity-find` | Unity player/data discovery, serialized/`UnityFS` shader discovery, `Player.log` API detection | `--capability unity-find` |
| 6b | `unity-compile` | Unity D3D11 direct staged warm and D3D12 handling | `--capability unity-compile` |
| 7a | `source2-find` | Source 2 `.vpk` / `.vcs` discovery (read-only on VAC titles) | `--capability source2-find` |
| 7b | `source2-compile` | Source 2 shader warming (no in-process recorder on VAC titles) | `--capability source2-compile` |
| 8 | `asd` | Windows 11 24H2+ Advanced Shader Delivery `.sodb` / `.psdb` inspection, refresh, and `--asd-remove-all` | `--capability asd` |
| 9 | `recording` | Optional clean-game MIT D3D12/D3D11/Vulkan recorder (strictly gated; last capability to migrate) | `--capability recording` |

### 0.3 Shared foundation: process, IPC, board honesty, and anti-cheat safety

Every capability must satisfy these shared invariants from day one:

- **Process and transport:** standalone child process (`exo-shaders-service.exe`) speaking UTF-8 newline-delimited JSON (`\n` terminated, no BOM, protocol version 1 of [CONTRACT.md](../../shaders/engine/CONTRACT.md)) over stdin/stdout. Logs go only to `<dataDir>\app.log` (1 MB rotation, 1 archive) and optionally stderr (`--log-stderr`). CLI flags: `--data-dir <dir>`, `--safe`, `--log-stderr`, `--offline-cleanup <gameId>`, `--asd-remove-all`. Single-instance named mutex `Local\ExoShaders.Service.<16-hex-digest-of-canonical-lowercased-data-dir>`. Exit codes: `0` clean, `1` fatal, `2` bad args, `3` instance conflict.
- **Concurrent dispatch:** slow methods (`scan`, `cache.inventory`, `game.compile`, `game.verify`, `game.setAesKey`) must run on worker threads and never block fast control or read methods (`snapshot`, `queue.pause`, `queue.stop`, `ui.visible`, `shutdown`).
- **Lifecycle:** emit `ready` first, then initial `state`; pause `state`/`progress` events while `ui.visible {visible: false}` and emit fresh `state` when `visible: true`; exit cleanly on `exitWhenIdle {seconds}` (`5..3600`, `0` disables), `shutdown`, stdin EOF, or Ctrl+C/Break after waiting for any active compile to flush the driver cache (up to `waitSeconds`, default `120`), writing `<dataDir>\exo-snapshot.json` (`rev: 0`, `app.status: "idle"`, `queue.running: false`, `queue.compiling: false`) and emitting `exiting`.
- **Network policy:** zero network requests by default; zero requests to SCSKiller servers or Patreon; `sharing.*` always refused (`"sharing is off in Exo Shaders: it stays on this PC"`); any future optional third-party codec download listed in [PRIVACY.md](../../PRIVACY.md) must be hash-pinned by SHA-256 and disabled in `--safe`.
- **Board honesty invariants:**
  1. Never emit `app.status == "compiling"`, `queue.compiling == true`, or `game.compiling == true` unless a live worker is actively reading, planning, materializing, or compiling pipelines for `queue.current.id`.
  2. Emit coalesced `progress`/`state` events (`<= 4 Hz`) while compiling, populating `queue.current` with `id`, `name`, `number`, `stage`, `stageText`, `pipelinesFound` (mirrored to `total`), `pipelinesCompiled` (mirrored to `done`), `pipelinesFailed` (mirrored to `failed`), `pipelinesSkipped` (mirrored to `skipped`), `bytesProcessed`, `currentFile` (relative path/basename only), `percent` (omitted when indeterminate), `perSecond`, and `timeLeftSeconds`.
  3. Never return `{"ok": true}` from an unimplemented method; return a clear error (`"not supported yet"` or the specific refusal). Validate all game IDs (`"no game <id>"`), reject empty-queue `queue.start` from entering `compiling`, reject uncompilable games from being marked `status: "ready"`, and reject `game.verify` on uncompiled games.
  4. Always populate required `CONTRACT.md` fields on `queue` (`running`, `compiling`, `paused`, `waiting`, `finished`, `canStart`, `canClear`) and every `games[]` item (`id`, `name`, `status`, `statusText`, `tone`, `queued`, `compiling`, `inAddAllReady`, `recorder.canSet`, `actions.compile`).
- **Non-negotiable anti-cheat safety gate:**
  1. Reading game files is strictly read-only (`FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`) and allowed on all non-Riot installs; never edit game files or open game processes.
  2. In-process recording is allowed **only** when ALL hold: Exo's `AntiCheatCheck` reports no anti-cheat (`noRecorder` false, `antiCheatClass` clean offline; unknown/unreadable/possibly-VAC/Riot/competitive always refused), player explicitly consented for that game, session was launched by Exo, AND the engine's own bounded read-only install walk finds zero anti-cheat markers without unreadable folders, out-of-budget truncation, or symlink escapes.
  3. Zero files may ever be created, modified, renamed, or deleted inside a refused game folder; every file placed for a permitted clean session is tracked by SHA-256 and removed on game exit or next startup.
  4. Non-Riot anti-cheat games still receive read-only file-based shader discovery and out-of-process precompilation. `recorder.offline`, `recorder.startOffline`, `recorder.checkRisk`, and `recorder.startRisk` are permanently refused. `--safe` refuses every mutating method with `"not available in safe mode"`.

## 1. Capability `driver-cache`: per-vendor shader cache layout and safe cleanup

This is the first capability to migrate because it is self-contained, directly useful to every user on every GPU, and carries zero game-folder risk.

### 1.1 Primary GPU and driver identity detection

1. Enumerate hardware adapters via `CreateDXGIFactory1` -> `EnumAdapters1`, skipping adapters with `DXGI_ADAPTER_FLAG_SOFTWARE`.
2. Pick the adapter with the largest `DedicatedVideoMemory` (or the adapter matching a user-selected LUID when specified).
3. Classify `VendorId`: `0x10DE` -> `"nvidia"` (`"NVIDIA"`), `0x1002` / `0x1022` -> `"amd"` (`"AMD"`), `0x8086` -> `"intel"` (`"Intel"`), `0x5143` / `0x4D4F` -> `"qualcomm"` (`"Qualcomm"`), else `"other"` (`"GPU"`).
4. Read the 64-bit UMD version via `IDXGIAdapter1::CheckInterfaceSupport(&IDXGIDevice::IID)`. Format NVIDIA versions using the public NVIDIA five-digit user-facing numbering (`((c % 10) * 10000 + d)` formatted as `MMM.mm`, e.g. `566.36`); format other vendors as `a.b.c.d`.
5. Persist `(adapterVendorId, adapterDeviceId, adapterName, driverVersion, driverRaw)` in `<dataDir>\driver-state.json` (skipped in `--safe`).
6. On startup or `scan`, compare current driver identity against the persisted record:
   - First seen: store current identity, no stale notice.
   - Unchanged: keep existing warm records.
   - Changed (different `driverRaw` or `driverVersion`, or changed adapter): mark every previously warmed game `status: "stale"` (`"Needs rebuilding"`), populate `app.driverStale`, and emit a `driverStale` notice. Never auto-start compilation on startup; let Exo's `ShaderRebuildWatch` or the user trigger `queue.add` / `queue.start`.

### 1.2 Standard Windows shader cache roots by vendor

Enumerate these directories using **directory metadata only** (`FindFirstFileW` / `FindNextFileW` / `std::fs::read_dir` + `metadata()`). **Never open or read cache file contents during inventory** because reading updates last-access timestamps and can disturb driver LRU eviction.

| Vendor / layer | Cache root path | Typical contents | Notes |
| --- | --- | --- | --- |
| NVIDIA D3D12 / D3D11 | `%LOCALAPPDATA%\NVIDIA\DXCache` | Per-application `.nvph` / `.bin` / `.toc` files | Primary NVIDIA DirectX disk cache; size controlled globally by NVAPI DRS `PS_SHADERDISKCACHE_MAX_SIZE_ID` (`0x00AC8497`). |
| NVIDIA OpenGL / Vulkan | `%LOCALAPPDATA%\NVIDIA\GLCache` | Nested hex directories containing `.bin` / `.toc` files | OpenGL and Vulkan pipeline caches. |
| NVIDIA legacy / system | `%PROGRAMDATA%\NVIDIA Corporation\NV_Cache` | Legacy cache files when present | May require elevation to delete; report read-only if not writable. |
| AMD D3D11 / DX9 | `%LOCALAPPDATA%\AMD\DxCache` | Per-application cache files | Read metadata only; never perturb access times. |
| AMD D3D12 | `%LOCALAPPDATA%\AMD\DxcCache` | `.parc` memory-mapped pipeline archive files | Fixed driver-managed folder cap; files grow in size while write timestamps may remain unchanged. |
| AMD Vulkan | `%LOCALAPPDATA%\AMD\VkCache` | Vulkan pipeline cache files | Per-application Vulkan caches. |
| Intel D3D12 / D3D11 / Vulkan | `%USERPROFILE%\AppData\LocalLow\Intel\ShaderCache` | Per-application hex-named cache files | Read metadata only. |
| Microsoft DirectX runtime | `%LOCALAPPDATA%\D3DSCache` | Per-executable subdirectories holding Windows runtime caches and NVIDIA modern staged caches | Targeted by Windows automatic Disk Cleanup unless guarded via `VolumeCaches\D3D Shader Cache`. |

### 1.3 Symlink, junction, and safety rules for inventory and cleanup

- **Root link vs nested link:** if a standard cache root itself is a directory junction/symlink (e.g. a user moved `%LOCALAPPDATA%\NVIDIA\DXCache` to another drive), follow the root link if its target exists; if the target is missing, treat the folder as empty and block deletion. **Never follow symlinks or junctions discovered inside a cache directory.**
- **Grouping (`cache.inventory`):** return `total`, `totalBytes`, `noFolders`, `driverInstalled`, `oldDriver`, `folders[]`, and `groups[]` partitioned into `"installed"`, `"uninstalled"`, `"oldDriver"`, `"oldBuild"`, `"otherVendor"`, and `"unattributed"`.
  - Files in a vendor directory that does not match the active primary GPU vendor belong to `"otherVendor"`.
  - Files with modification timestamps strictly older than the active driver's installation timestamp (determined from the persisted driver change time or the active DriverStore package timestamp) belong to `"oldDriver"`.
  - Files created by Exo's own previous temporary staging directories under `%LOCALAPPDATA%\D3DSCache` belong to `"oldBuild"`.
- **Safe deletion (`cache.delete`, `cache.freeOldDriver`):**
  1. Refuse while any compile or verification job is running (`"Nothing was deleted: a compile is running"`).
  2. Refuse in `--safe` (`"not available in safe mode"`).
  3. Only delete items present in the most recent `cache.inventory` snapshot; unknown keys return `"The cache list changed: refresh it and try again."`.
  4. Before deleting each unit, verify: the path resolves inside an allowed cache root, no path component beneath the root is a reparse point/symlink, the file's size and mtime have not changed since inventory, and no owning game is currently running.
  5. Skip files currently held open by another process (`ERROR_SHARING_VIOLATION`) and report them in `skipped[]` with `warning: true` rather than failing the whole batch.
  6. Never delete files outside the allowed shader cache roots.

### 1.4 Driver cache limit and Windows Disk Cleanup guard

- **NVIDIA shader cache limit (`driver.setCacheLimit`):**
  - Read current global value via NVAPI DRS (`NvAPI_Initialize`, `NvAPI_DRS_CreateSession`, `NvAPI_DRS_LoadSettings`, `NvAPI_DRS_GetCurrentGlobalProfile`, `NvAPI_DRS_GetSetting` for `PS_SHADERDISKCACHE_MAX_SIZE_ID = 0x00AC8497`). Public reference: `NVIDIA/nvapi` SDK headers (`NvApiDriverSettings.h`).
  - Expose `app.cache.configurable: true` on NVIDIA and `settings.meta.cacheSizes` indices (`0..12`: `512 MB`, `1 GB`, `4 GB`, `5 GB`, `10 GB`, `12 GB`, `16 GB (driver default)`, `24 GB`, `32 GB`, `48 GB`, `64 GB`, `100 GB`, `Unlimited`).
  - If the current DRS setting reads `0` (Disabled), populate `app.cache.off` (`"The NVIDIA shader cache is turned off"`) so the UI warns the user immediately and refuses silent no-op compiles.
  - Reject out-of-range `index` values (`< 0` or `> 12`) with an explicit error. When changing the limit requires elevation, spawn an elevated helper process so UAC consent is explicit; return `{ok: false, text: "Cancelled."}` if the user declines UAC.
- **Windows Disk Cleanup guard (`driver.setCleanupGuard`):**
  - Validate `{on: boolean}` strictly (reject non-boolean inputs with an error).
  - Read `Autorun` (`REG_DWORD`) under `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VolumeCaches\D3D Shader Cache`. Public reference: Microsoft Learn Disk Cleanup Handler documentation.
  - `on: true` saves the previous `Autorun` value beside it (e.g. `ExoShadersPrevAutorun`) and sets `Autorun = 0` (elevated), preventing unattended Windows Storage Sense / SilentCleanup runs from wiping `%LOCALAPPDATA%\D3DSCache`.
  - `on: false` restores the saved value (or `1` if none was saved) and deletes the backup value. Report current state in `app.gpu.windowsCleanup = {kept, canUndo, text}`.

## 2. Capability `scheduling`: cooperative pause, thermal guard, and resource budgets

This capability migrates second so that every subsequent compilation or verification job inherits sub-50 ms desktop responsiveness and thermal protection.

### 2.1 Pause and abort triggers (`<= 50 ms` latency budget)

Every archive extraction loop, shader decompression loop, and GPU pipeline submission loop must poll a shared atomic control state (`Run | Pause | Stop`) before each work item and chunk. A dedicated monitor thread evaluates triggers at `<= 10 ms` intervals (and reacts immediately to stdin `queue.pause` / `queue.stop` messages):

| Priority | Trigger | Condition | Action | Resume rule |
| --- | --- | --- | --- | --- |
| 1 (highest) | GPU thermal abort | Primary GPU temperature `>= 80 °C` | `AbortThermal` within `50 ms` (gracefully stop worker, flush cache, surface notice) | Requires cooldown below `70 °C` and user/idle restart |
| 2 | GPU thermal pause | Primary GPU temperature `> 78 °C` | `PauseThermal` within `50 ms` | Auto-resume once GPU drops `<= 72 °C` for `10 s` |
| 3 | User pause / stop | `queue.pause` or `queue.stop` on stdin | Pause / stop within `50 ms` | User `queue.resume` (user choice overrides game-pause until games close) |
| 4 | Library game running | Any process matching an installed library game starts | `PauseGameRunning` within `50 ms` | Auto-resume once all library games exit |
| 5 | Battery power | `GetSystemPowerStatus().ACLineStatus == 0` | `PauseBattery` within `50 ms` | Auto-resume once plugged back in (`ACLineStatus == 1`) |
| 6 | User input (idle-only jobs) | `GetLastInputInfo` idle time `< minIdleSecs` (default `60 s` for idle compiles; `10 min` or `1 min` locked/display-off for background unattended runs), fullscreen app (`SHQueryUserNotificationState`), audio output/mic active, or non-service CPU `> 15%` | `PauseUserActive` within `50 ms` | Auto-resume once PC returns to idle |

- **GPU temperature source:** read via vendor API (NVAPI thermal sensor on NVIDIA, ADL/ADLX on AMD, Intel IGCL on Intel, or host telemetry); if no sensor is readable on a machine, treat temperature as `None` (never invent a fake temperature and never crash).
- **Zero hard kills:** pausing suspends submission of new items while letting the current in-flight driver call complete; stopping signals cooperative exit so the driver flushes its disk cache before the staged worker terminates.

### 2.2 Thread and memory budgets

| Mode | Worker threads | Process / thread priority | Memory budget |
| --- | --- | --- | --- |
| Foreground (`queue.start {}`, `game.compile`) | `max(1, logicalCores - max(1, logicalCores / 4))` | `BELOW_NORMAL_PRIORITY_CLASS` + `THREAD_PRIORITY_BELOW_NORMAL` | `clamp(totalRamGB / 4, 4 GB, 16 GB)` |
| Idle boost (`queue.start {idle: true}`) | `max(1, logicalCores - 1)` | `IDLE_PRIORITY_CLASS` / `BELOW_NORMAL_PRIORITY_CLASS` | `clamp(totalRamGB / 3, 6 GB, 24 GB)` |
| Verification (`game.verify`) | `min(4, foregroundThreads)` | `THREAD_PRIORITY_IDLE` | `<= 2 GB` |

- Monitor worker process private bytes (`GetProcessMemoryInfo`); when memory approaches 85% of the budget, shed active worker threads down to 1 before restarting a fresh staged worker from the last committed pipeline index.
- Integrate cleanly with Exo's `ShaderRebuildWatch` (`docs/architecture/shader-rebuild.md`): `queue.start {idle: true}` activates idle-boost budgets until paused, stopped, or drained.

## 3. Capability `verification`: proving compiled pipelines landed in the driver cache

This capability migrates third so that before any engine-family compiler replaces the fork, the engine has an objective, out-of-process proof that its compiled pipelines actually persist and hit in the GPU driver's disk cache.

### 3.1 Why `CreatePipelineState == S_OK` is not proof

A D3D12 or Vulkan `Create*PipelineState` call returning success proves only that the driver accepted the descriptor in memory. It does **not** prove:
- That the driver wrote the compiled ISA to its persistent disk cache (for example, NVIDIA Shader Cache Size set to `0`, or a hard-killed worker that never flushed).
- That the cache bucket matches the target game's executable filename or package identity (compiling inside `exo-shaders-service.exe` produces `0%` hits for the game).
- That a subsequent process launch reads the cached binary without recompiling.

### 3.2 Out-of-process verification procedure

1. **Pre-warm and post-warm cache directory delta:**
   - Before spawning the staged warm worker (`exo-shaders-warm.exe` copied/hard-linked under `<GameExeName>.exe` inside `<dataDir>\stage\<run-id>\`), snapshot filenames, byte sizes, and write times in the active vendor's shader cache root(s) (metadata only).
   - After the warm worker exits cleanly and flushes, take a second metadata snapshot. Record `cacheFilesTouched` and `cacheDeltaBytes`. If `cacheDeltaBytes == 0` on a previously cold game with `pipelinesCompiled > 0`, flag a warning and require a timing probe before claiming `warmed`.
2. **Fresh-process cold-vs-warm timing probe (`game.verify`):**
   - Refuse with an explicit error if the game has no completed compile on the current driver, if a compile or library game is currently running, if the game is a Riot title, or in `--safe`.
   - Set `app.verifying = <gameId>` in snapshots and return `{ok: true, started: true}` immediately while executing asynchronously on a background worker (`<= 4` threads at idle priority, `5 minute` timeout).
   - Select a bounded deterministic sample of up to `1,200` pipelines from the game's last compiled plan (balancing played pipelines when session data exists and unplayed compiled pipelines).
   - Spawn a **brand-new** staged worker process under the target game's executable filename (so zero in-process driver cache carries over) and time each `Create*PipelineState` call using `QueryPerformanceCounter`.
   - Classify each creation call: latency `< 20 ms` (configurable per vendor once probed via `exo-shaders-probe`) counts as a cache hit; `>= 20 ms` counts as a cache miss/recompile.
   - Compute `sampled`, `hitRate`, `playedHitRate`, `unplayedHitRate`, `warmMedianMs`, and `verdict` (`"helped"` | `"partly"` | `"missed"` | `"noData"`).
   - On completion (or graceful `game.verifyStop`), clear `app.verifying`, persist the verification result in `<dataDir>\games\<id>\verify.json`, and emit `{"event":"notice","data":{"kind":"verifyDone", ...}}` (or `verifyFailed` on error).
3. **Honest `needsFirstLaunch` reporting:**
   - Remember that a staged worker reading back its own staged warm proves **driver persistence under that staged process identity**, not necessarily that the real game uses identical root signatures or vendor flags.
   - If clean-game session diagnostics (or explicit driver constraints) show that a game's first launch after a warm still compiled warmed pipelines cold (`firstLaunchKnownMedianMs >= 20 ms`), set `reaches: false` and `needsFirstLaunch: true` for that `(driverVersion, gameBuild, engineVersion)` tuple so Exo stops wasting time recompiling a game that cannot hit the cache until one of those versions changes.

## 4. Capability group: engine-family before-first-play discovery and compilation

*(Detailed engine-family sections `4.1`–`4.6`, `5` Recording, and `6`–`8` Appendices follow immediately in the next commit.)*

### 4.1 DirectX shader containers (DXBC and DXIL)

- Header (`32` bytes + `N` `u32` part offsets): FourCC `"DXBC"` (`0x43425844`), 16-byte digest, version `1.0`, `u32 containerSize`, `u32 partCount`.
- Key parts: `DXIL` (SM 6.x program header + bitcode), `SHEX`/`SHDR` (SM 4/5 tokenized bytecode), `ISGN`/`ISG1`, `OSGN`/`OSG1`/`OSG5`/`PSG1`, `PSV0` (SM 6.x validation & resource bindings), `RDAT` (SM 6.x DXIL library functions & bindings).
- Public references: LLVM `DXContainer.rst`, Microsoft `DirectXShaderCompiler` (`DxilContainer.h`, `DXIL.rst`).

### 4.2 Unreal Engine 4 and 5 (`unreal-find`, `unreal-compile`)

- Archives: `.pak` (footer magic `0x5A6F12E1`) and IoStore `.utoc`/`.ucas` (magic `"-==--==--==--==-"`), patch precedence `*_P`. Public references: Unreal Engine Packaging/IoStore docs; CUE4Parse (Apache-2.0, excluding game keys).
- Shared shader libraries: `ShaderArchive-<Library>-<Platform>.ushaderbytecode` (pak-era and IoStore group chunks). Public references: Unreal Engine Shared Material Shader Code docs; CUE4Parse `FShaderCodeArchive` / `FIoStoreShaderCodeArchive`.
- Pipeline caches: `<Project>/Content/PipelineCaches/<Platform>/*.stable.upipelinecache` and `%LOCALAPPDATA%/<Project>/Saved/*.upipelinecache` (verified on disk: LE magic `0x5049504543414348` `"HCACEPIP"`, version up to `31`, TOC `0x544F435354415232` `"2RATSCOT"`, trailer `0x454F462D4D41524B` `"KRAM-FOE"`).
- Staged warming: copy/hard-link `exo-shaders-warm.exe` under `<Game>-Win64-Shipping.exe` inside `<dataDir>\stage\<run-id>\` with matching Agility SDK `D3D12\D3D12Core.dll` when present; isolate `DXGI_ERROR_DEVICE_REMOVED` culprits; flush cleanly.

### 4.3 Vulkan / Steam Fossilize (`vulkan-find`, `vulkan-compile`)

- Discovery: `.foz` archives (`0x81 "FOSSILIZE"`, version byte at offset 15) under `<SteamLibrary>\steamapps\shadercache\<AppId>\fozpipelinesv6\` or game directory.
- Replay: `fossilize-replay` (MIT, `ValveSoftware/Fossilize`) or native Vulkan replayer with `VK_EXT_pipeline_creation_cache_control`.

### 4.4 Unity (`unity-find`, `unity-compile`)

- Discovery: `UnityPlayer.dll` + `<Name>_Data\globalgamemanagers` / `data.unity3d`; serialized assets and `UnityFS` bundles (`Shader` class 48, `ComputeShader` class 72); API from `BuildSettings`, `%USERPROFILE%\AppData\LocalLow\<Company>\<Product>\Player.log`, and `-force-d3d11`/`-force-d3d12`/`-force-vulkan`.

### 4.5 Source 2 (`source2-find`, `source2-compile`)

- Discovery and extraction: `.vpk` (`0x55AA1234`) and `.vcs` via MIT `ValveResourceFormat`. Strict read-only on VAC titles (never record).

### 4.6 Microsoft Advanced Shader Delivery (`asd`)

- Windows 11 24H2+ / Agility SDK 1.619+ `.sodb` / `.psdb`, `D3D12StateObjectCompiler`, `ID3D12StateObjectDatabase1`, `ID3D12ShaderCacheSession1`, `--asd-remove-all`, `game.asdUndo`.

## 5. Capability `recording`: optional clean-game recording (last to migrate)

- Strictly gated by Section 0.3 (zero anti-cheat + player consent + Exo-launched session + defence-in-depth engine check).
- Optional MIT `exo-shaders-recorder.dll` (D3D12/D3D11 pass-through) and Vulkan `vk_loader_settings.json` layer, SHA-256 tracked cleanup on exit.

## 6. Independently verified per-game observations

Only facts from public non-GPL docs or direct read-only on-disk inspection are included; all further per-game rules must be discovered empirically with non-GPL citations.

## 7. What I am not telling you and why

Withheld GPL-only details (vendor cache-keying sensitivity matrices, exact UE version/fork root-signature layouts, non-public proprietary engine formats, curated per-game tables, SCSKiller stamp/overlay/internal layouts) must be derived independently via `exo-shaders-probe`, public docs, and clean-room observation.

## 8. Public and permissive references

See the full reference table in the next commit.
