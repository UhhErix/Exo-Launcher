# Exo Shaders clean-room functional specification

## 0. Purpose, clean-room boundary, and implementation order

This document specifies the required inputs, outputs, file formats, safety invariants, performance targets, and observable behaviour of Exo Launcher's native MIT-licensed shader engine (`exo-shaders`).

Exo is **native-only and in-launcher**: there is no hybrid two-engine setup and no host-side router. The native MIT Rust engine runs as a library linked directly into `exo-ui` inside the launcher, spawning only a short-lived MIT worker process of Exo's own code (`exo-shaders-warm.exe`) for GPU pipeline compilation and cold-vs-warm verification (so the driver keys its cache to the target game's executable filename and a GPU driver fault/TDR can never crash the launcher UI). For automated tests and the black-box acceptance gate in [tools/shaders-gate/](../../tools/shaders-gate/README.md) only, the native library also exposes a thin NDJSON stdio adapter binary (`exo-shaders-gate-adapter.exe` / `exo-shaders-service.exe`) so the gate can compare it head-to-head against the built SCSKiller fork as a black-box reference. The native engine is switched on in Exo Launcher only after the owner reviews the complete per-capability gate summary table and real-game checks.

### 0.1 Clean-room rules

Because the native engine links directly into `exo-ui` under the MIT licence, clean-room separation is strict and non-negotiable:

- **Allowed sources for the implementer:** this specification, [exo-shaders-combined-engine.md](exo-shaders-combined-engine.md), Exo Launcher's protocol contract in [CONTRACT.md](../../shaders/engine/CONTRACT.md) (used for the state model and the thin test/gate NDJSON adapter), Exo Launcher's MIT host and UI code (`ExoLauncher\`, `native-ui\`), the black-box gate in [tools/shaders-gate/](../../tools/shaders-gate/README.md), and the public documentation and permissive (MIT / Apache-2.0) repositories listed in Section 8.
- **Forbidden sources for the implementer:** any copy of SCSKiller's source code, any file under `apps\launcher\shaders\` other than `apps\launcher\shaders\engine\CONTRACT.md`, Epic Games' proprietary Unreal Engine source code (which carries its own EULA), and any notes or reverse-engineering artifacts derived from GPL code.
- **Permissive porting rule:** where an Apache-2.0 or MIT library (such as CUE4Parse, ValveSoftware/Fossilize, ValveResourceFormat, or AMD AGS SDK) is read or ported, include its licence and copyright notices in `THIRD_PARTY_NOTICES` and exclude any game-specific decryption keys.

### 0.2 Implementation order (capability IDs match `tools/shaders-gate`)

Sections 1 through 5 are ordered so the implementer builds and verifies one capability at a time against the black-box progress tracker:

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
| 9 | `recording` | Optional clean-game MIT D3D12/D3D11/Vulkan recorder (strictly gated; implemented last) | `--capability recording` |

### 0.3 Shared foundation: in-launcher runtime, thin test/gate adapter, board honesty, and anti-cheat safety

Every capability must satisfy these shared invariants from day one:

- **In-launcher execution:** `exo-shaders-core` and `exo-shaders-readers` run directly inside `exo-ui` as MIT Rust libraries backed by a single data directory (`%LOCALAPPDATA%\ExoShaders` by default, overridable via `--data-dir` in tests) protected by a single-instance named mutex `Local\ExoShaders.Service.<16-hex-digest-of-canonical-lowercased-data-dir>`. All slow work (`scan`, `cache.inventory`, archive extraction, `game.compile`, `game.verify`, `game.setAesKey`) executes on background worker threads and never blocks UI rendering, UI commands, or `queue.pause`/`queue.stop`. GPU pipeline compilation and cold-vs-warm verification always run inside the short-lived staged worker executable (`exo-shaders-warm.exe`). Logs go to `<dataDir>\app.log` (1 MB rotation, 1 archive).
- **Thin NDJSON adapter (tests and gate only):** wrap the exact same in-process Rust engine handle in a minimal CLI adapter binary (`exo-shaders-gate-adapter.exe` / `exo-shaders-service.exe`) speaking UTF-8 newline-delimited JSON (`\n` terminated, no BOM, protocol version 1 of [CONTRACT.md](../../shaders/engine/CONTRACT.md)) over stdin/stdout so unit tests and [tools/shaders-gate/](../../tools/shaders-gate/README.md) can test the real library black-box against the reference fork. Adapter CLI flags: `--data-dir <dir>`, `--safe`, `--log-stderr`, `--offline-cleanup <gameId>`, `--asd-remove-all`. Exit codes: `0` clean, `1` fatal, `2` bad args, `3` instance conflict.
- **Adapter lifecycle and snapshots:** emit `ready` first, then initial `state`; pause `state`/`progress` emission while `ui.visible {visible: false}` and emit fresh `state` when `visible: true`; exit cleanly on `exitWhenIdle {seconds}` (`5..3600`, `0` disables), `shutdown`, stdin EOF, or Ctrl+C/Break after waiting for any active compile worker to flush the driver cache (up to `waitSeconds`, default `120`), writing `<dataDir>\exo-snapshot.json` (`rev: 0`, `app.status: "idle"`, `queue.running: false`, `queue.compiling: false`) and emitting `exiting`. In-launcher shutdown follows the same graceful worker-flush rule.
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

This is the first capability to build and gate because it is self-contained, directly useful to every user on every GPU, and carries zero game-folder risk.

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

This capability is built second so that every subsequent compilation or verification job inherits sub-50 ms desktop responsiveness and thermal protection.

### 2.1 Pause and abort triggers (`<= 50 ms` latency budget)

Every archive extraction loop, shader decompression loop, and GPU pipeline submission loop must poll a shared atomic control state (`Run | Pause | Stop`) before each work item and chunk. A dedicated monitor thread evaluates triggers at `<= 10 ms` intervals (and reacts immediately to `queue.pause` / `queue.stop` calls from `exo-ui` or the test adapter):

| Priority | Trigger | Condition | Action | Resume rule |
| --- | --- | --- | --- | --- |
| 1 (highest) | GPU thermal abort | Primary GPU temperature `>= 80 °C` | `AbortThermal` within `50 ms` (gracefully stop worker, flush cache, surface notice) | Requires cooldown below `70 °C` and user/idle restart |
| 2 | GPU thermal pause | Primary GPU temperature `> 78 °C` | `PauseThermal` within `50 ms` | Auto-resume once GPU drops `<= 72 °C` for `10 s` |
| 3 | User pause / stop | `queue.pause` or `queue.stop` from `exo-ui` / test adapter | Pause / stop within `50 ms` | User `queue.resume` (user choice overrides game-pause until games close) |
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

This capability is built third so that before any engine-family compiler is evaluated against the reference fork, the native engine has an objective, out-of-process proof that its compiled pipelines actually persist and hit in the GPU driver's disk cache.

### 3.1 Why `CreatePipelineState == S_OK` is not proof

A D3D12 or Vulkan `Create*PipelineState` call returning success proves only that the driver accepted the descriptor in memory. It does **not** prove:
- That the driver wrote the compiled ISA to its persistent disk cache (for example, NVIDIA Shader Cache Size set to `0`, or a hard-killed worker that never flushed).
- That the cache bucket matches the target game's executable filename or package identity (compiling directly inside `exo-ui` or the test adapter process produces `0%` hits for the game).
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

## 4. Capability group: engine-family discovery and compilation

Every engine family splits into two independently gated capabilities: **`<family>-find`** (read-only game/archive/shader discovery and API detection) and **`<family>-compile`** (shader extraction, pipeline planning, staged GPU compilation, and honest progress reporting). All archive and shader readers open files strictly read-only (`FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`), validate every count and offset against file length before allocating memory, and obey the cooperative pause and memory limits from Section 2.

### 4.0 Shared discovery, shader container, and staged-warming rules

#### 4.0.1 Library sources and executable selection

- **Primary source:** `exo.library` pushed by Exo Launcher (`{games: [{id, title, store, installDir, exe?, noRecorder?, antiCheatClass?}]}`). Persist the latest list to `<dataDir>\exo-library.json` so it is available immediately on startup before the host re-syncs.
- **Standalone / safety-net store discovery (read-only):** when `scan` runs, the service may also discover games from standard local store metadata without modifying store files:
  - Steam: `HKCU\Software\Valve\Steam\SteamPath`, `steamapps\libraryfolders.vdf`, `steamapps\appmanifest_*.acf`.
  - Epic Games: `ProgramData\Epic\EpicGamesLauncher\Data\Manifests\*.item`, Epic v2 `installations.jsonl`, and Legendary `installed.json`.
  - GOG: `HKLM`/`HKCU` `SOFTWARE\GOG.com\Games\*` and `gogdl` `installed-games.json`.
  - Xbox / Microsoft Store: `.GamingRoot` library roots (`XboxGames`).
- **Deduplication and safety merge:** one entry per canonical install directory. Host `exo.library` safety flags (`noRecorder`, `antiCheatClass`) always merge conservatively (stricter flag wins) onto any entry sharing the same install directory.
- **Invalid folders:** reject drive roots (`C:\`), system directories, and store library parents (`Program Files`, `steamapps\common`) in `exo.library`'s `refused: [{id, title, problem}]` output.
- **Executable selection:** when `exo.library` omits `exe`, pick the primary 64-bit PE game executable inside `installDir` by ignoring uninstallers, crash handlers, redistributables, and anti-cheat launchers (`unins*`, `CrashReport*`, `UE4Prereq*`, `VC_redist*`, `start_protected_game.exe`, `BEService*`, `*_EAC.exe`, `*_BE.exe`), preferring `<Project>\Binaries\Win64\*-Win64-Shipping.exe` for Unreal installs, and otherwise preferring the executable matching the install folder name or the largest non-helper PE64 binary.
- **Engine-family classification:**

| Engine family | On-disk identification signals | Public reference |
| --- | --- | --- |
| Unreal 5 (`unreal`) | `<Project>\Content\Paks\*.utoc` + `*.ucas`, or `.pak` version `>= 11`, or `*-Win64-Shipping.exe` with UE5 version info | Unreal Engine Packaging / IoStore docs; CUE4Parse (Apache-2.0) |
| Unreal 4 (`unreal`) | `<Project>\Content\Paks\*.pak` (versions `<= 10`) or `Engine\Binaries\Win64\` UE4 layout | Unreal Engine Packaging docs; CUE4Parse (Apache-2.0) |
| Vulkan / Fossilize (`vulkan`) | `.foz` archives with magic `0x81 "FOSSILIZE"` in Steam `steamapps\shadercache\<appId>\fozpipelinesv6\` or game directory | ValveSoftware/Fossilize (MIT) |
| Unity (`unity`) | `UnityPlayer.dll` beside `<Game>_Data\globalgamemanagers` or `<Game>_Data\data.unity3d` | Unity Manual: Standalone player file structure |
| Source 2 (`source2`) | `*.vpk` archives (`0x55AA1234`) alongside `shaders_pc\` or `.vcs` shader packages | ValveResourceFormat / ValvePak (MIT) |
| DirectX generic (`generic`) | Loose `.cso`, `.dxil`, `.sodb`, `.psdb`, or D3D12/D3D11 imports without a recognized higher-level engine | Microsoft D3D12 / DXC docs |
| Unknown (`unknown`) | None of the above detected | — |

#### 4.0.2 DirectX shader containers (DXBC and DXIL)

Every Windows DirectX 11 and DirectX 12 shader passed to the driver is wrapped in a DirectX Container (`DXBC` magic):

- **Header layout (32 bytes + offset table):**
  - `0x00..0x04`: FourCC `"DXBC"` (`0x43425844` little-endian).
  - `0x04..0x14`: 16-byte container digest.
  - `0x14..0x18`: container version (`u16 major = 1`, `u16 minor = 0`).
  - `0x18..0x1C`: `u32` total container size in bytes (must be `>= 32` and `<=` enclosing buffer).
  - `0x1C..0x20`: `u32` part count `N` (validate `32 + 4 * N <= containerSize`).
  - `0x20..`: `N` little-endian `u32` offsets from the start of the container to each part.
- **Part header (8 bytes):** FourCC (`4 bytes`) + `u32` payload size, followed by payload bytes.
- **Parts used for pipeline planning:**
  - `DXIL`: SM 6.x program header (word 0 encodes `(shaderKind << 16) | (major << 4) | minor`: `0=PS, 1=VS, 2=GS, 3=HS, 4=DS, 5=CS, 6=Lib, 13=MS, 14=AS`) followed by LLVM 3.7 bitcode.
  - `SHEX` / `SHDR`: SM 4.x / 5.x tokenized bytecode (word 0 encodes shader kind and version; declaration opcodes list CBV/SRV/UAV/sampler register bindings).
  - `ISGN` / `ISG1` and `OSGN` / `OSG1` / `OSG5` / `PSG1`: input, output, and mesh primitive signature elements (semantic name, semantic index, register, component mask, system-value type).
  - `PSV0`: Pipeline State Validation metadata for SM 6.x (runtime info, resource binding ranges by class/space/lower/upper, input interpolation modes, mesh/amplification payload sizes).
  - `RDAT`: Runtime Data for SM 6.x DXIL libraries (exported ray-tracing shader kinds, unmangled names, payload/attribute sizes, and resource bindings).
- **Content identity:** compute a deterministic digest (SHA-1 for cross-tool parity with D3D/UE hashes, plus optional BLAKE3 internally) over the exact `[0..ContainerSizeInBytes]` slice passed to Direct3D.
- **Public references:** LLVM DirectX Container Specification (`llvm/docs/DirectX/DXContainer.rst`, Apache-2.0 with LLVM exception); Microsoft `DirectXShaderCompiler` (`include/dxc/DxilContainer/DxilContainer.h`, `docs/DXIL.rst`, Apache-2.0 with LLVM exception / NCSA).

#### 4.0.3 Short-lived staged warm worker (`exo-shaders-warm.exe`)

Windows GPU drivers partition their persistent disk shader caches by application identity (primarily the executable filename on NVIDIA, AMD, and Intel, plus MSIX/AppX package identity for Xbox/Microsoft Store titles). Compiling directly inside the launcher process (`exo-ui`) or the test adapter populates the wrong cache bucket, produces `0%` hits for the game, and risks taking down the launcher UI on a GPU driver fault or TDR.

Every `*-compile` job that invokes D3D12, D3D11, or Vulkan must therefore:

1. Create a fresh temporary staging directory under `<dataDir>\stage\<run-id>\` (never inside the game's install folder) and remove it on clean completion.
2. Copy or hard-link the small dedicated warm worker binary (`exo-shaders-warm.exe`) under the target game's exact executable filename (for example `<Game>-Win64-Shipping.exe`).
3. If the game ships a DirectX 12 Agility SDK (`D3D12\D3D12Core.dll` beside the game executable), stage a read-only copy beside the staged worker and match `D3D12SDKVersion` and `D3D12SDKPath` so Shader Model 6.x features and pipeline stream subobjects match the game.
4. For packaged (Xbox / AppX) titles, launch the staged worker under the target package identity (AUMID) when supported, or explicitly report if package-identity warming is unavailable rather than warming under the wrong identity.
5. Never run a warm worker while its target game is running (drivers isolate concurrent processes with the same executable name into separate cache files).
6. **Driver crash / TDR isolation:** if `Create*PipelineState` returns `DXGI_ERROR_DEVICE_REMOVED` or the staged worker exits abnormally, record the in-flight item range, restart a fresh staged worker from the last committed index, binary-search or isolate culprits one by one, persist confirmed crash culprits keyed by `(gameId, driverVersion, pipelineHash)` so retries skip them, and continue compiling the remaining pipelines.
7. **Graceful flush:** never call `TerminateProcess` during normal pause or stop. Signal the cooperative stop event so worker threads stop submitting new PSOs, release the graphics device cleanly, and allow background driver threads to flush serialized cache files to disk before process exit.

### 4.1 Unreal Engine 4 and 5 (`unreal-find`, `unreal-compile`)

Unreal Engine 4 and 5 cover the largest share of stutter-prone before-first-play Windows PC titles and come first among engine families.

#### 4.1.1 Capability `unreal-find`

- **Inputs:** game `installDir` (and optional `exe`, store launch options, user `%LOCALAPPDATA%\<Project>\Saved\` folder when readable).
- **Required behaviour (strictly read-only, including on non-Riot anti-cheat games):**
  1. Locate and index `.pak` archives under `<Project>\Content\Paks\`:
     - Footer sits at the end of the file (footer size varies by pak format version `1..11`), identified by little-endian `u32` magic `0x5A6F12E1`, followed by version, `u64 indexOffset`, `u64 indexSize`, 20-byte index SHA-1, encryption flag, and compression method names.
     - Index entries map virtual paths to offsets, compressed/uncompressed sizes, compression blocks (None, Zlib, Gzip, Oodle, Zstd, LZ4), and per-entry encryption flags.
  2. Locate and index IoStore `.utoc` + `.ucas` containers under `<Project>\Content\Paks\`:
     - `.utoc` starts with 16-byte magic `"-==--==--==--==-"`, `u32` version, header size, entry count, compressed block count, compression method table, container flags (compressed/encrypted/indexed), chunk IDs (`FIoChunkId`), offset-and-length tables, compression block table, and optional directory index; chunk payloads live in companion `.ucas` (and `_sN.ucas` partition) files.
  3. Apply Unreal mount precedence: patch archives (`*_P.pak` / `*_P.utoc`) override base archives for identical virtual paths.
  4. Discover shared shader bytecode libraries (`ShaderArchive-<Library>-<Platform>.ushaderbytecode` inside `.pak` or `.utoc`/`.ucas` or IoStore `ShaderCodeLibrary` chunks under `<Project>/Content/`).
  5. Discover bundled and local pipeline caches:
     - Bundled: `<Project>/Content/PipelineCaches/<Platform>/*.stable.upipelinecache`.
     - Local (read-only): `%LOCALAPPDATA%\<Project>\Saved\*.upipelinecache` (verified on disk: LE `u64` header magic `0x5049504543414348` ASCII `"HCACEPIP"`, format version `u32` up to `31`, game version `u32`, platform byte, GUID, `u64` TOC offset pointing to TOC magic `0x544F435354415232` ASCII `"2RATSCOT"`, ending with trailer `0x454F462D4D41524B` ASCII `"KRAM-FOE"`).
  6. Detect graphics API (`PCD3D_SM6` / D3D12, `PCD3D_SM5` / D3D11 or D3D12, or Vulkan) from shipped shader library platforms, public Unreal INI files (`DefaultEngine.ini`, `WindowsEngine.ini`, `%LOCALAPPDATA%\<Project>\Saved\Config\Windows\GameUserSettings.ini`), and Steam launch flags (`-dx11`, `-dx12`, `-vulkan`).
  7. Never ship or embed game AES keys. When encrypted archives block shader indexing, emit `needsAesKey: true` cleanly instead of failing silently or claiming `unsupported`.
- **Outputs:** `games[]` entry with `engineFamily: "unreal"`, detected `api`, `status: "ready"` (when compilable shader archives or pipeline caches are present) or honest `needsAesKey` / `needsRecording` / `unsupported`, `pipelines` estimate/count when known, `actions.compile: true` for ready titles (including non-Riot anti-cheat titles such as EAC/BattlEye), and `recorder.canSet: false` whenever anti-cheat is present.
- **Public references:** Unreal Engine public Packaging, IoStore, Shared Material Shader Code, and Bundled PSO Cache documentation (`dev.epicgames.com/documentation/en-us/unreal-engine/`); `FabianFG/CUE4Parse` (Apache-2.0 — Pak, IoStore, `FShaderCodeArchive`, `FIoStoreShaderCodeArchive` readers may be ported with Apache-2.0 attribution, excluding game keys).

#### 4.1.2 Capability `unreal-compile`

- **Inputs:** game ID via `game.compile` or `queue.add` + `queue.start`; optional user-supplied 256-bit hex AES key via `game.setAesKey`.
- **Required behaviour:**
  1. **Local AES key handling (`game.setAesKey`):** validate 64 hex chars (optional `0x` prefix), test decryption locally against the encrypted archive header before persisting to `<dataDir>\keys.json`, and reject invalid keys with an explicit error (refused in `--safe`).
  2. **Shader library parsing:**
     - **Pak-era `.ushaderbytecode` (version 2):** parse shader map hash table, shader hash table, shader map entries `(shaderIndicesOffset, numShaders)`, shader code entries `(offset, compressedSize, uncompressedSize, frequency)`, preload entries, and flat shader index array, followed by compressed shader payloads.
     - **IoStore `.ushaderbytecode` (UE5):** parse shader map hashes, shader hashes, shader-group chunk IO hashes, map entries, shader entries `(uncompressedOffsetInGroup)`, group entries `(shaderIndicesOffset, numShaders, compressedSize, uncompressedSize)`, and shader indices; decompress each referenced `.ucas` group chunk on demand within the Section 2 memory budget.
     - **Inline fallback:** older UE4 builds cooked with `bShareMaterialShaderCode=False` embed compressed shaders inside Material / Niagara / GlobalShaderCache packages; mark unsupported cleanly until inline package extraction is implemented rather than faking progress.
  3. **Payload extraction and validation:** locate and validate the `DXBC` slice inside each decompressed shader entry (accounting for Unreal's small prefix header and optional metadata trailer), inspect `DXIL`/`SHEX`/`ISGN`/`OSGN`/`PSV0`/`RDAT`, and resolve pipeline pairings from `.stable.upipelinecache` / `.upipelinecache` where present or from validated shader-map pairings.
  4. **Staged compilation:** execute pipeline creation via `exo-shaders-warm.exe` staged under `<Game>-Win64-Shipping.exe` (Section 4.0.3), emitting coalesced `<= 4 Hz` `progress`/`state` events (`pipelinesFound`, `pipelinesCompiled`, `pipelinesFailed`, `pipelinesSkipped`, `bytesProcessed`, `currentFile`, `percent`, `perSecond`, `timeLeftSeconds`) and respecting `<= 50 ms` pause/stop/thermal triggers (Section 2).
  5. **Completion:** flush the driver cache cleanly, run pre/post cache directory metadata delta (Section 3.2), persist warm metadata under `<dataDir>\games\<id>\`, and transition `status` to `"warmed"` only when `pipelinesCompiled > 0`. If zero pipelines could be extracted or compiled, leave `compiling: false` and report an explicit error/status.
- **Limits and timings:** bound decompressed group buffers inside the Section 2.2 memory budget; zero misses vs fork on Unreal fixtures; compile duration must meet or beat the fork on the same fixture corpus.

### 4.2 Vulkan and Steam Fossilize (`vulkan-find`, `vulkan-compile`)

#### 4.2.1 Capability `vulkan-find`

- **Inputs:** game `installDir`, Steam `appId` (from `exo.library` or `appmanifest_*.acf`), and Steam library root(s).
- **Required behaviour:**
  1. Scan `<SteamLibrary>\steamapps\shadercache\<AppId>\fozpipelinesv6\*.foz` and game-local cache directories read-only.
  2. Validate each `.foz` header: 10-byte magic `0x81 "FOSSILIZE"` (`[0x81, 0x46, 0x4F, 0x53, 0x53, 0x49, 0x4C, 0x49, 0x5A, 0x45]`), reserved bytes, and supported Fossilize format version byte at offset `15` (typically version `6`). Reject truncated or corrupt headers cleanly.
  3. Count valid archive entries/pipelines when readable without decompressing full archives on `scan`.
- **Outputs:** `games[]` entry with `engineFamily: "vulkan"` (or Vulkan shader source attached to a multi-API game), `api: "Vulkan"`, `status: "ready"` when valid `.foz` archives exist, and `actions.compile: true`.
- **Public references:** `ValveSoftware/Fossilize` (MIT, `fossilize_db.cpp` / archive specification).

#### 4.2.2 Capability `vulkan-compile`

- **Inputs:** game ID with validated `.foz` archive(s).
- **Required behaviour:**
  1. Replay `.foz` pipelines on a real Vulkan device staged with the target game's executable filename and driver cache environment (`exo-shaders-warm.exe` or bundled MIT `fossilize-replay` built from `ValveSoftware/Fossilize` with MIT notice in `THIRD_PARTY_NOTICES`).
  2. Support `VK_EXT_pipeline_creation_cache_control` (`VK_PIPELINE_CREATE_FAIL_ON_PIPELINE_COMPILE_REQUIRED_BIT`) when available so verification (Section 3) can measure true driver cache hits without recompiling.
  3. Respect cooperative pause/stop (`<= 50 ms`), isolate driver/device-lost crashes by skipping faulted pipeline hashes, emit honest `progress` counters (`pipelinesFound`, `pipelinesCompiled`, `pipelinesFailed`, `pipelinesSkipped`, `currentFile`), and flush `VkPipelineCache` / driver cache cleanly before exit.
- **Public references:** `ValveSoftware/Fossilize` (MIT); Khronos Vulkan Specification (`VkPipelineCache`, `VK_EXT_pipeline_creation_cache_control`, Apache-2.0).

### 4.3 Unity (`unity-find`, `unity-compile`)

#### 4.3.1 Capability `unity-find`

- **Inputs:** game `installDir` and optional `%USERPROFILE%\AppData\LocalLow\<Company>\<Product>\Player.log`.
- **Required behaviour:**
  1. Detect Unity installs by presence of `UnityPlayer.dll` alongside `<Name>_Data\globalgamemanagers` or `<Name>_Data\data.unity3d`.
  2. Read `<Name>_Data\app.info` (line 1 = company name, line 2 = product name) to locate `Player.log` read-only.
  3. Determine active graphics API from `BuildSettings` in `globalgamemanagers`, the renderer line in `Player.log` when present, and Steam/host launch arguments (`-force-d3d11`, `-force-d3d12`, `-force-vulkan`).
  4. Discover serialized asset files (`globalgamemanagers.assets`, `resources.assets`, `sharedassets*`, `level*`, `Resources\unity_builtin_extra`) and `UnityFS` AssetBundles (header magic `"UnityFS"`, LZ4/LZMA compressed block streams) containing `Shader` (class ID `48`) and `ComputeShader` (class ID `72`) objects.
- **Outputs:** `games[]` entry with `engineFamily: "unity"`, detected `api`, `status: "ready"` when compilable D3D11/DXBC shaders are found, or `status: "needsRecording"` when a clean D3D12 Unity title requires runtime root-signature capture (and `unsupported` when an anti-cheat D3D12 Unity title cannot be warmed statically or recorded).
- **Public references:** Unity Manual (`Player.log`, Standalone player layout, CLI arguments, AssetBundles, Graphics APIs); `K0lb3/UnityPy` (MIT).

#### 4.3.2 Capability `unity-compile`

- **Inputs:** Unity game ID via `game.compile` or queue.
- **Required behaviour:**
  1. **Unity D3D11:** extract embedded DXBC subprogram blobs from `Shader` (class 48) and `ComputeShader` (class 72) assets (decompressed from `UnityFS` LZ4/LZMA streams where needed), validate each `DXBC` header (Section 4.0.2), and warm per-stage through staged `exo-shaders-warm.exe` using D3D11 `CreateVertexShader` / `CreatePixelShader` / `CreateComputeShader` / `CreateGeometryShader` / `CreateHullShader` / `CreateDomainShader` plus minimal valid draw/dispatch flushes so the driver writes persistent ISA to disk.
  2. **Unity D3D12:** Unity builds D3D12 root signatures dynamically at runtime. Unless validated root-signature descriptors exist (for example from a prior clean consented recording), do **not** emit fake compiling progress or report `warmed` — return an explicit refusal or `needsRecording` state.
  3. **Progress and safety:** report real `pipelinesFound` / `pipelinesCompiled` / `bytesProcessed` / `currentFile`, isolate driver errors, respect cooperative pause (`<= 50 ms`), and never modify any file under `<Name>_Data\`.
- **Public references:** Microsoft Direct3D 11 shader creation docs; Unity Manual; `K0lb3/UnityPy` (MIT).

### 4.4 Source 2 (`source2-find`, `source2-compile`)

#### 4.4.1 Capability `source2-find`

- **Inputs:** game `installDir` (and Steam `shadercache` when Vulkan/Fossilize caches exist).
- **Required behaviour:**
  1. Detect Source 2 layouts via `*.vpk` directory archives (`u32` magic `0x55AA1234`, version `1` or `2`) paired with `shaders_pc\` directories or compiled `.vcs` shader packages inside VPKs.
  2. Parse VPK directory trees read-only to locate `.vcs` shader packages and determine target graphics API (D3D11, D3D12, or Vulkan).
  3. Enforce anti-cheat safety immediately: Valve multiplayer Source 2 titles (Counter-Strike 2, Dota 2, Deadlock) carry VAC, so `recorder.canSet` must be `false` while read-only file discovery remains enabled.
- **Outputs:** `games[]` entry with `engineFamily: "source2"`, detected `api`, `status: "ready"` when valid `.vcs` or Fossilize `.foz` archives are found, and `recorder.canSet: false` on VAC titles.
- **Public references:** `ValveResourceFormat/ValveResourceFormat` (MIT, VPK and `.vcs` compiled shader format).

#### 4.4.2 Capability `source2-compile`

- **Inputs:** Source 2 game ID via `game.compile` or queue.
- **Required behaviour:**
  1. Extract compiled shader stages (DXBC/DXIL for D3D11/D3D12 or SPIR-V for Vulkan) from `.vcs` files according to the MIT `ValveResourceFormat` specification, strictly read-only.
  2. Warm extracted pipelines out-of-process via staged `exo-shaders-warm.exe` (or replay Steam Fossilize `.foz` archives under `vulkan-compile` for Vulkan Source 2 sessions).
  3. Never launch an in-process recorder or modify any file inside a VAC game directory. Emit honest progress and cache-delta verification (Section 3.2).
- **Public references:** `ValveResourceFormat/ValveResourceFormat` (MIT); `ValveSoftware/Fossilize` (MIT).

### 4.5 Microsoft Advanced Shader Delivery (`asd`)

- **Scope:** Windows 11 24H2+ / DirectX 12 Agility SDK 1.619+ State Object Database (`.sodb`) and Precompiled Shader Database (`.psdb`) inspection, refresh, compilation, and removal.
- **Inputs:** `asd.refresh`, `game.asdUndo`, CLI `--asd-remove-all`, and game install directories containing `.sodb` / `.psdb` assets.
- **Required behaviour:**
  1. Detect OS and Agility SDK ASD support cleanly at runtime; on older Windows versions or GPUs/drivers without ASD support, report `supported: false` and return clear refusal messages (never fake `{ok: true}` on `asd.refresh` or `game.asdUndo`).
  2. When supported, inspect registered `.sodb` / `.psdb` databases for installed games via Microsoft's documented `D3D12StateObjectCompiler`, `ID3D12StateObjectDatabase1`, and `ID3D12ShaderCacheSession1` APIs.
  3. Track every ASD database registration created by Exo in `<dataDir>\asd-registrations.json`.
  4. `game.asdUndo` removes only Exo-created ASD registrations for the specified game (validating game ID first). `--asd-remove-all` removes every Exo-created registration cleanly and exits `0`. Both refuse mutations in `--safe`.
- **Public references:** Microsoft DirectX Developer Blog & Agility SDK 1.619+ Advanced Shader Delivery documentation (`devblogs.microsoft.com/directx/`, `learn.microsoft.com/en-us/windows/win32/direct3d12/`).

## 5. Capability `recording`: optional clean-game recording (built last)

Recording is the **last** capability to implement and gate because it carries the highest safety stakes and is only needed for games whose pipeline state cannot be derived statically from files before first play.

### 5.1 When recording applies

Recording adds value on top of file-based extraction when:

- An engine builds D3D12 root signatures dynamically at runtime in ways not statically derivable from shader containers.
- A GPU vendor caches pipelines keyed on full fixed-function state (rasterizer, blend, depth-stencil, render-target formats, or input layout) where real gameplay recordings provide exact pipeline descriptors.
- A game uses runtime-generated shaders or linked ray-tracing state objects not stored in a static pipeline cache.

### 5.2 Non-negotiable refusal and gating rules

In-process recording may activate **only** when every condition below holds simultaneously:

1. **Host anti-cheat verdict:** Exo Launcher's MIT `AntiCheatCheck` (`ExoLauncher\Services\AntiCheatCheck.cs` / `exo-rpc\src\anticheat.rs`) reports `noRecorder: false` and a clean offline class. Every protected, competitive, unknown, unreadable, VAC, BattlEye, EAC, Ricochet, Javelin, nProtect, XIGNCODE3, or Riot/Vanguard title is permanently refused.
2. **Explicit per-game player consent:** the user explicitly enabled recording for that game via `recorder.set` (`{id, on: true}`). Global opt-in without per-game consent is forbidden.
3. **Exo-launched session:** recording is armed only for a game session launched by Exo Launcher, never attached to an already-running process and never left armed globally for external launches.
4. **Defence-in-depth engine check:** before staging any recorder artifact, the engine performs its own bounded read-only walk of the game install directory (strict depth/file budget, no symlink traversal). If any anti-cheat marker is found, any directory is unreadable, the walk hits its safety budget without finishing, or a symlink escapes the install root, recording is refused with a plain-language reason.
5. **Permanently forbidden methods:** `recorder.offline`, `recorder.startOffline`, `recorder.checkRisk`, and `recorder.startRisk` must always return an explicit refusal error and never write to any game folder.
6. **Zero writes on refusal:** zero files may ever be created, modified, renamed, or deleted inside a refused game folder or `--safe` session.

### 5.3 Clean-room MIT recorder design requirements

- **D3D12 / D3D11:** an optional MIT-licensed pass-through COM proxy DLL (`exo-shaders-recorder.dll`) built solely from Microsoft's public D3D12/D3D11/DXGI interfaces, recording pipeline creation descriptors (`CreateGraphicsPipelineState`, `CreateComputePipelineState`, `CreatePipelineState`, `CreateStateObject`, D3D11 shader/state pairs) to `<dataDir>\games\<id>\` without modifying rendering output or injecting overlays.
- **Vulkan:** an optional MIT-licensed Vulkan implicit layer activated strictly per-executable via Khronos's documented `vk_loader_settings.json` (`HKCU\SOFTWARE\Khronos\Vulkan\LoaderSettings`), never modifying the game's binaries.
- **Content-addressed storage:** reference shader bytecodes already present in the game's static archives by content hash instead of duplicating gigabytes of bytecode under `<dataDir>`.
- **Tracked cleanup (`--offline-cleanup <gameId>`):** every file placed for a permitted clean session is recorded with its exact path and SHA-256 hash in `<dataDir>\recorder-manifest.json` before launch. On game exit — and automatically on next engine startup after a crash — verify each tracked file's hash and remove it cleanly.

## 6. Independently verified per-game observations

Only facts verified from public non-GPL documentation or direct read-only inspection on Windows are listed here. Broader per-game coverage (fork overrides, custom encryption handling, or per-title quirks) must be discovered empirically by observation and documented with a non-GPL source before inclusion.

| Subject / game | Observable fact | Source |
| --- | --- | --- |
| Unreal Engine 5 cooked titles (general pattern) | Archives live under `<Project>\Content\Paks\*.pak`, `*.utoc`, `*.ucas`; bundled PSO caches under `<Project>\Content\PipelineCaches\<Platform>\*.stable.upipelinecache`; user PSO caches under `%LOCALAPPDATA%\<Project>\Saved\*_PCD3D_SM6.upipelinecache`. | Unreal Engine public docs; observed read-only on disk (`HellIsUs`, `MortalShell2`, `ProjectPBZ` under `%LOCALAPPDATA%\<Project>\Saved\`) |
| Unreal Engine 4 titles with local driver bytecode cache | Local D3D12 shader precache blobs appear under `%LOCALAPPDATA%\<Project>\Saved\D3DDriverByteCodeBlob_*.ushaderprecache` and `%LOCALAPPDATA%\<Project>\Saved\CollectedPSOs\*.upipelinecache`. | Unreal Engine public PSO docs; observed read-only on disk under `%LOCALAPPDATA%` |
| Unity standalone Windows games | `UnityPlayer.dll` sits beside `<Name>_Data\globalgamemanagers` and `<Name>_Data\app.info`; last graphics API appears in `%USERPROFILE%\AppData\LocalLow\<Company>\<Product>\Player.log`. | Unity Manual (public) |
| Steam Vulkan / Fossilize titles | Pre-cached `.foz` archives sit in `<SteamLibrary>\steamapps\shadercache\<AppId>\fozpipelinesv6\*.foz` with 10-byte magic `0x81 "FOSSILIZE"`. | `ValveSoftware/Fossilize` (MIT); Steam client on-disk structure |
| Source 2 titles (for example Deadlock, Counter-Strike 2, Dota 2) | Assets live in `*.vpk` archives and compiled shaders in `.vcs` files; Valve multiplayer Source 2 titles carry VAC and must never receive an in-process recorder. | `ValveResourceFormat` (MIT); Exo `AntiCheatCheck.cs` (MIT) |
| Riot Games titles (VALORANT, League of Legends) | Installed under `\Riot Games\` with Vanguard (`vgk.sys`, `vgc.exe`); permanently excluded from recording and omitted by Exo Launcher's shader library sync. | Exo `AGENTS.md` and `AntiCheatCheck.cs` (MIT) |

## 7. What I am not telling you and why

Because the author of this specification previously inspected SCSKiller's GPL-3.0-or-later source code, the following technical details are **deliberately omitted** so the clean-room MIT implementation remains legally unencumbered. For each item, the implementer must derive the answer independently from public specifications, permissive libraries, or black-box experiments on real hardware:

1. **Undocumented GPU driver cache-keying and state-sensitivity matrices:** exact D3D12 fixed-function fields (blend, rasterizer, depth-stencil, render-target formats, MSAA, input layout, view instancing, root signature flags) that trigger recompiles vs cache hits on NVIDIA, AMD, and Intel drivers; exact AMD `DxcCache` filename hashing and `COMMIT_RESULTS` flush mechanics; exact NVIDIA 621+ `D3DSCache` SQLite flushing behaviour; exact Intel Arc per-executable cache size caps and hashing; exact NVIDIA Aftermath cache-key interaction flags; and exact AMD AGS driver registration key overrides.
   - *How to derive cleanly:* write a standalone MIT GPU probe executable (`exo-shaders-probe`) that creates pairs of minimal D3D12/D3D11/Vulkan PSOs varying one state field at a time across separate processes and measures cold vs warm creation latency and cache file deltas on real NVIDIA, AMD, and Intel GPUs.
2. **Exact Unreal Engine D3D12 root-signature layouts per minor version and game fork:** how each UE 4.x / 5.x version orders SRV/CBV/UAV/sampler descriptor tables, root CBVs, static samplers, quantizer table sizes, bindless heap flags, and fork-specific vendor extension slots (note that Epic's UE source code also carries a non-MIT EULA).
   - *How to derive cleanly:* inspect `PSV0` / `SHEX` resource bindings from DXBC/DXIL containers (public LLVM/DXC spec), inspect root signatures created by minimal clean Unreal sample projects compiled locally or recorded in clean consented test runs, and test synthesized root signatures against `ID3D12Device::CreateGraphicsPipelineState` / `CreateComputePipelineState` on real hardware.
3. **Proprietary third-party game engine archive and shader formats without public permissive parsers:** internal binary layouts for RE Engine, REDengine, Frostbite, Snowdrop, Northlight, Nixxes DSAR, Dagor, RAGE, Decima, Luminous, ForzaTech, FromSoftware, Santa Monica, Naughty Dog, BlackSpace, Tank, Swarm, and CryEngine, plus undocumented UE4 `.ushaderprecache` / `.upsoprecache` disk-cache struct offsets.
   - *How to derive cleanly:* start with engines backed by public docs or permissive OSS (Unreal via CUE4Parse Apache-2.0, Vulkan/Fossilize MIT, Unity MIT references, Source 2 via ValveResourceFormat MIT, Microsoft ASD public SDK). Support other engines initially via safe opt-in recording on clean games, adding static readers only when backed by public specs, permissive OSS, or independent clean-room observation.
4. **Curated per-game databases and heuristics:** per-game known-stutter tables, precompiles-at-boot lists, multi-game collection split tables, per-game maximum-mode hints, custom fork detection tables, middleware pack lists, and SCSKiller's own anti-cheat ID table.
   - *How to derive cleanly:* rely on Exo Launcher's own MIT `AntiCheatCheck.cs` for anti-cheat policy, and build any shader-specific per-game rules solely from independent testing and black-box observation.
5. **Custom recorder anti-tamper stamp formats, traversal-stutter hooks, and in-game frame-time overlays:** internal details of SCSKiller's `.cfg` HMAC stamp layout, AGS/Streamline preload chains, DX11 input-layout capture tricks, traversal stutter hooks, and present-hook overlay rendering.
   - *How to derive cleanly:* design Exo's optional MIT recorder (`exo-shaders-recorder`) independently from Microsoft's public D3D12/DXGI COM interfaces and Khronos's public Vulkan implicit layer / `vk_loader_settings.json` specification, keeping it minimal and strictly scoped to clean, consented Exo-launched sessions.
6. **SCSKiller internal architecture, file layout, and planner algorithms:** how SCSKiller structures its C# projects, internal interfaces, set-cover heuristics, or binary plan/database serialization formats.
   - *How to derive cleanly:* design native Rust data structures and on-disk formats (`exo-shaders`) from first principles around this specification and [CONTRACT.md](../../shaders/engine/CONTRACT.md).

## 8. Public and permissive references

| Topic | Reference | Licence |
| --- | --- | --- |
| Exo IPC contract | `apps\launcher\shaders\engine\CONTRACT.md` | Exo project contract (allowed reference) |
| Exo anti-cheat policy | `apps\launcher\ExoLauncher\Services\AntiCheatCheck.cs`, `apps\launcher\native-ui\crates\exo-rpc\src\anticheat.rs` | MIT (Exo Launcher) |
| Direct3D 12 APIs, PSOs, Pipeline Libraries, Root Signatures | Microsoft Learn Direct3D 12 docs (`learn.microsoft.com/en-us/windows/win32/direct3d12/`) and DirectX-Specs (`microsoft.github.io/DirectX-Specs/`) | Public documentation |
| DirectX 12 Agility SDK & Advanced Shader Delivery (SODB/PSDB) | Microsoft DirectX Developer Blog & Agility SDK docs (`devblogs.microsoft.com/directx/`) | Public documentation |
| DirectX Container (DXBC / DXIL, `ISGN`, `OSGN`, `PSV0`, `RDAT`, `SHEX`) | LLVM DirectX Container docs (`llvm.org/docs/DirectX/DXContainer.html`); `microsoft/DirectXShaderCompiler` (`DxilContainer.h`, `DXIL.rst`) | Apache-2.0 with LLVM exception / NCSA |
| Unreal Engine packaging, IoStore, Shared Material Shader Code, Bundled PSO Cache | Unreal Engine public documentation (`dev.epicgames.com/documentation/en-us/unreal-engine/`) — documentation only, not UE source | Public documentation |
| Unreal `.pak`, `.utoc`/`.ucas`, `FShaderCodeArchive`, `FIoStoreShaderCodeArchive` | `FabianFG/CUE4Parse` (`github.com/FabianFG/CUE4Parse`) — exclude any game decryption keys | Apache-2.0 |
| Unity Player structure, `Player.log`, CLI flags, AssetBundles / `UnityFS` | Unity Manual (`docs.unity3d.com/Manual/`); `K0lb3/UnityPy` | Public documentation / MIT |
| Vulkan pipeline caching & loader settings (`vk_loader_settings.json`) | Khronos Vulkan Specification (`registry.khronos.org/vulkan/`); `KhronosGroup/Vulkan-Loader` | Apache-2.0 |
| Fossilize `.foz` archive format & replayer | `ValveSoftware/Fossilize` (`github.com/ValveSoftware/Fossilize`) | MIT |
| Source 2 `.vpk` archives & `.vcs` compiled shaders | `ValveResourceFormat/ValveResourceFormat` (`github.com/ValveResourceFormat/ValveResourceFormat`) | MIT |
| NVIDIA NVAPI DRS (`PS_SHADERDISKCACHE_MAX_SIZE_ID`) | `NVIDIA/nvapi` public SDK headers (`NvApiDriverSettings.h`) | MIT / NVIDIA SDK |
| NVIDIA Nsight Aftermath | NVIDIA Nsight Aftermath public SDK documentation (`developer.nvidia.com/nsight-aftermath`) | Public documentation |
| AMD GPU Services (AGS) | `GPUOpen-LibrariesAndSDKs/AGS_SDK` (`github.com/GPUOpen-LibrariesAndSDKs/AGS_SDK`) | MIT |
| Windows Disk Cleanup `D3D Shader Cache` handler | Microsoft Learn (`learn.microsoft.com/en-us/windows/win32/shell/disk-cleanup` and `automating-disk-cleanup-tool`) | Public documentation |
