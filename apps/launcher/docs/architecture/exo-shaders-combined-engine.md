# Exo Shaders hybrid and native engine architecture

## 1. Hybrid strategy, licence, and clean-room wall

Exo Shaders migrates from the shipped GPL-3.0-or-later fork to Exo's own clean-room **MIT** native Rust engine **gradually, one capability at a time**:

- **Dual-engine shipping:** Exo Launcher ships **both** engines as separate out-of-process executables speaking the same NDJSON stdio contract ([CONTRACT.md](../../shaders/engine/CONTRACT.md)):
  1. `ExoShaders.Service.exe` — the existing GPL-3.0-or-later fork (`apps\launcher\shaders\`, with its published source archive).
  2. `exo-shaders-service.exe` — Exo's own MIT-licensed native Rust engine (`native-ui\crates\exo-shaders*`), written clean-room from scratch.
- **Host-side capability router:** a thin MIT router in Exo Launcher (`ExoLauncher\Services\ShadersHostService.cs` / `ShadersAddon.cs`) sends every capability and game job to the fork by default. A capability flips to the native MIT engine **only** after it passes its per-capability black-box gate (`tools/shaders-gate/run.mjs --capability <id>`) and the owner approves the flip. Once every capability has passed and flipped, Exo retires the fork and ships native-only.
- **Process and licence isolation:** neither engine is linked into `ExoLauncher\`, `ui\`, or `exo-ui`, and the MIT Rust crates never link to or import anything from the GPL fork.

To preserve a clean legal boundary between GPL-3.0-or-later code and Exo's MIT codebase:

1. **This authoring thread's boundary:** this thread inspected upstream SCSKiller's GPL-3.0-or-later source and therefore wrote **only** the clean-room functional specification ([exo-shaders-spec.md](exo-shaders-spec.md)), this architecture and migration document, and the black-box acceptance gate ([tools/shaders-gate/](../../tools/shaders-gate/README.md)). Zero engine source code was written or modified by this thread. The temporary upstream clone was deleted once specification writing began.
2. **Implementer isolation rule:** the implementer thread building the MIT Rust engine is strictly forbidden from reading upstream SCSKiller's source code, any file under `apps\launcher\shaders\` other than `apps\launcher\shaders\engine\CONTRACT.md` (which Exo authored for host-service IPC), Epic Games' proprietary Unreal Engine source code, or any working notes from this thread.
3. **Permissive third-party references:** the implementer may read and port from MIT and Apache-2.0 libraries listed in [exo-shaders-spec.md](exo-shaders-spec.md) Section 8 (for example CUE4Parse under Apache-2.0 excluding game keys, ValveSoftware/Fossilize under MIT, ValveResourceFormat under MIT, DirectXShaderCompiler under Apache-2.0 with LLVM exception / NCSA, AMD AGS SDK under MIT, NVIDIA NVAPI headers) with proper notices in `THIRD_PARTY_NOTICES`.

## 2. Measured baseline and current state

All fork figures below were measured black-box by spawning the published fork executable (`ExoShaders.Service.exe` `1.4.8-exo.1`, .NET 10 ReadyToRun win-x64 self-contained plus native helpers) through [tools/shaders-gate/run.mjs](../../tools/shaders-gate/run.mjs) against isolated temporary data directories and synthetic fixtures on this Windows 11 x64 PC. No games were started.

### 2.1 Shipped .NET fork (black-box observations)

| Metric | Measured baseline | Notes |
| --- | --- | --- |
| Shipped install footprint | `129.15 MB` (`256 files`) | Self-contained .NET 10 runtime, ReadyToRun assemblies, VC++ runtime, and native helper binaries |
| Cold / warm start to `ready` | `482–831 ms` median across runs (`1,270 ms` first cold) | `906 ms` to first `state` snapshot |
| Idle memory after start (`--safe`) | `32.4 MB` private (pre-scan) to `124.3 MB` private (after initial library load); `77.8 MB`+ working set | Grows substantially once the initial library scan populates managed heaps |
| Full scan (`exo.library` + `scan`) | `26.9–51.2 s` | Includes scanning every installed store game on the PC in addition to synthetic fixtures |
| Safety and board honesty gate | `PASS` | Refuses all protected classes without writing to refused folders; never falsely reports `compiling` |

Observed player-facing weaknesses of the shipped .NET fork:

- **Large install footprint:** `129.15 MB` across `256` files duplicates a second self-contained .NET 10 runtime beside Exo Launcher.
- **Slow startup:** ~`0.8–1.3 s` before `ready` and ~`0.9 s` before the first `state` snapshot whenever the user clicks Refresh or Compile.
- **Coarse scheduling and no thermal guard:** idle checks poll on a 500 ms timer and have no GPU temperature pause/abort guard (`> 78 °C` pause / `>= 80 °C` abort).
- **Maintenance and licence overhead:** shipping a separate GPL-3.0-or-later add-on requires dedicated source archive packaging, R2 publication, and ongoing upstream three-way merges.
- **Broad upstream surface:** upstream features Exo refuses by policy (risk sessions, offline anti-cheat bypasses, community server uploads) still live inside the compiled dependency tree and must be continuously fenced off.

### 2.2 Existing Rust skeleton on `main` (`native-ui/crates/exo-shaders`)

Black-box measurement of `target\release\exo-shaders-service.exe` (`0.1.0`, ~2,470 lines):

| Metric | Measured baseline | Notes |
| --- | --- | --- |
| Binary size | `0.45 MB` (`1 file`) | No engine readers, staging worker, or compiler payload yet |
| Cold / warm start to `ready` | `61 ms` median (`154 ms` first cold, `61 ms`, `55 ms`) | `61 ms` to first `state` snapshot |
| Idle memory (`--safe`) | `1.8 MB` private / `9.5 MB` working set | Minimal resident footprint |
| Fixture scan (`exo.library` + `scan`) | `41 ms` | Scans only `exo.library` entries and driver cache dirs; does not discover stores or extract shaders |
| Board honesty and contract gate | **FAIL (8 failures)** | Caught missing `CONTRACT.md` queue/game fields, stubbed `ok: true` replies (`driver.setCacheLimit` accepting index `9999`), unknown IDs sticking in `compiling`, uncompilable fixtures falsely marked `status=ready` and stuck in `compiling` with zero progress, and fake `game.verify` `started: true` |

What is real on `main` today: DXGI hardware adapter query and driver version tracking (`driver_cache.rs`), parallel directory walk of Windows shader cache folders (`driver_cache.rs`), anti-cheat marker floor check (`policy.rs`), cooperative `< 50 ms` cancellation scheduler primitives (`scheduler.rs`), magic-byte header probes for `.pak`/`.utoc`/`.foz` (`ue_archive.rs`, `fossilize.rs`), and a synthetic HLSL compute PSO benchmark (`pso_dx12.rs`, `bench_main.rs`).

What is broken or absent on `main`: zero real game shader extraction, zero staged driver-cache warming, synchronous single-threaded stdin dispatch, incomplete snapshot schema, and dishonest stub handlers that flip `compiling = true` while doing nothing.

### 2.3 Existing Rust branch `origin/feat/native-polish-2` (commit `1210cee0`)

Inspecting `origin/feat/native-polish-2` (+6,814 lines across `exo-shaders` and `exo-shaders-recorder`) shows useful reusable MIT primitives alongside three fundamental architectural gaps:

- **Useful independent MIT modules:** NVAPI DRS query/set for NVIDIA shader cache size (`nvidia_drs.rs`), driver/adapter cache invalidation and backup pruning (`cache_guard.rs`), ASD status probing (`asd.rs`), Fossilize replay wrapper (`fossilize.rs`), and a Rust D3D12 COM proxy recorder (`exo-shaders-recorder`) with `.exopso`/`.exoplib` serialization (`pso_format.rs`, `pso_store.rs`).
- **Gap 1 — no before-first-play extraction:** it still only sniffs `.pak`/`.utoc` headers to produce a synthetic count estimate; it cannot extract shaders or pipeline caches from Unreal, Unity, Source 2, or other game installs before first play.
- **Gap 2 — wrong driver-cache key:** `compile_recorded_corpus` runs inside `exo-shaders-service.exe` instead of an isolated worker staged under the game's executable filename, so Windows GPU drivers key the cache to `exo-shaders-service.exe` rather than the game. The compiled `.exoplib` only helps when the recorder DLL remains loaded inside the game process, which is forbidden on every anti-cheat game and unnecessary on clean games when the driver cache is warmed properly.
- **Gap 3 — blocking IPC and partial board schema:** `queue.start` executes synchronously inside the request loop without emitting `progress` events or full `CONTRACT.md` `queue` / `game` fields.

## 3. Target hybrid and clean-room native architecture

During migration, Exo Launcher's MIT host runs a **capability router** (`ShadersHostService.cs` / `ShadersAddon.cs`) in front of two separate child processes. Each process owns its own `--data-dir` (or runs mutually exclusively on the shared game-cache root without concurrent writes to the same driver cache). Every job and RPC call is routed by capability:

- **Default route (`fork`):** `ExoShaders.Service.exe` (GPL-3.0-or-later fork) handles any capability that has not yet passed its gate and owner sign-off.
- **Migrated route (`native`):** `exo-shaders-service.exe` (clean-room MIT Rust) handles each capability that has passed `tools/shaders-gate/run.mjs --capability <id>` and been flipped by the owner.
- **No concurrent GPU warms:** the host router enforces a single active GPU compile/verify lock across both engines so the fork and the native service never warm or delete driver caches at the same time.

```mermaid
flowchart LR
  UI["exo-ui Shader Board (MIT)"] -->|Named Pipe RPC| Host["ExoLauncher Host (MIT)\nAntiCheatCheck + Capability Router"]
  Host -->|"NDJSON stdio (default / unmigrated)"| Fork["ExoShaders.Service.exe\n(GPL-3.0-or-later fork)"]
  Host -->|"NDJSON stdio (gated capabilities)"| Svc["exo-shaders-service.exe (MIT)\nControl, Discovery, Scheduler, Policy"]
  Svc -->|Read-only I/O| InstallFiles["Installed Game Files\n(.pak, .utoc/.ucas, .ushaderbytecode,\n.upipelinecache, Unity, .foz, .vpk)"]
  Svc -->|Spawns under Game.exe name| Warm["exo-shaders-warm.exe (MIT)\nStaged in %LOCALAPPDATA%\\ExoShaders\\stage"]
  Warm -->|D3D12 / D3D11 / Vulkan| Driver["GPU Driver Disk Cache\n(NVIDIA DXCache / AMD DxcCache / Intel / D3DSCache)"]
  Svc -.->|Clean + Consented + Exo Session ONLY| Rec["exo-shaders-recorder.dll (MIT)\nTracked SHA-256, removed on exit"]
```

### 3.1 Host-side capability routing table

The router's single source of truth for current ownership matches [tools/shaders-gate/capabilities.json](../../tools/shaders-gate/capabilities.json). All 13 capabilities start on `fork` and flip in migration order only after passing their gate:

| Order | Capability ID | Handled today | Scope routed to native once flipped | Gate command |
| --- | --- | --- | --- | --- |
| 1 | `driver-cache` | `fork` | GPU/driver identity, `cache.inventory`, `cache.freeOldDriver`, `driver.setCacheLimit`, `driver.setCleanupGuard`, driver-update detection | `--capability driver-cache` |
| 2 | `scheduling` | `fork` | `<= 50 ms` pause/resume/stop on input, game launch, thermal (`> 78 °C` / `>= 80 °C`), battery, and thread/memory budgets | `--capability scheduling` |
| 3 | `verification` | `fork` | Out-of-process cache delta and fresh-process cold-vs-warm `game.verify` / `game.verifyStop` proof | `--capability verification` |
| 4a | `unreal-find` | `fork` | Read-only Unreal 4/5 `.pak`, `.utoc`/`.ucas`, `.ushaderbytecode`, `.upipelinecache` discovery and API detection | `--capability unreal-find` |
| 4b | `unreal-compile` | `fork` | Unreal 4/5 extraction, local `game.setAesKey`, staged `exo-shaders-warm.exe` compilation, TDR isolation | `--capability unreal-compile` |
| 5a | `vulkan-find` | `fork` | Steam Fossilize `.foz` archive discovery and header validation | `--capability vulkan-find` |
| 5b | `vulkan-compile` | `fork` | Fossilize / Vulkan pipeline replay and `VK_EXT_pipeline_creation_cache_control` verification | `--capability vulkan-compile` |
| 6a | `unity-find` | `fork` | Unity player/data discovery, serialized/`UnityFS` shader discovery, `Player.log` API detection | `--capability unity-find` |
| 6b | `unity-compile` | `fork` | Unity D3D11 staged warming and honest D3D12 handling | `--capability unity-compile` |
| 7a | `source2-find` | `fork` | Source 2 `.vpk` / `.vcs` discovery (read-only on VAC titles) | `--capability source2-find` |
| 7b | `source2-compile` | `fork` | Source 2 shader warming (read-only; zero recording on VAC titles) | `--capability source2-compile` |
| 8 | `asd` | `fork` | Windows 11 24H2+ Advanced Shader Delivery `.sodb` / `.psdb` refresh, `game.asdUndo`, `--asd-remove-all` | `--capability asd` |
| 9 | `recording` | `fork` | Optional clean-game MIT recorder (strictly gated; last capability to flip before fork retirement) | `--capability recording` |

### 3.2 Native Rust crate boundaries (all MIT)

No shader engine crate is linked into `exo-ui` or `ExoLauncher`.

| Component / crate | Binary / role | Responsibility |
| --- | --- | --- |
| `exo-shaders-core` | Library (MIT) | Protocol v1 NDJSON state machine, concurrent request dispatcher, honest progress tracker, store + `exo.library` discovery, defence-in-depth anti-cheat gate, DXGI/driver cache inventory, NVAPI DRS & cleanup guard, `< 50 ms` thermal/input/game/battery scheduler, verification coordinator |
| `exo-shaders-readers` | Library (MIT) | Clean-room read-only parsers: DirectX Container (DXBC/DXIL `ISGN`/`OSGN`/`PSV0`/`RDAT`/`SHEX`), Unreal `.pak` / `.utoc` / `.ucas` / `.ushaderbytecode` / `.upipelinecache` (referencing CUE4Parse Apache-2.0 and public UE docs), Unity serialized / `UnityFS`, Steam Fossilize `.foz`, Source 2 `.vpk` / `.vcs`, Microsoft ASD `.sodb` / `.psdb` |
| `exo-shaders-warm` | Binary `exo-shaders-warm.exe` (MIT) | Minimal native GPU worker staged under the target game's executable filename (plus Agility SDK `D3D12Core.dll` when present); creates D3D12/D3D11/Vulkan pipelines, isolates `DXGI_ERROR_DEVICE_REMOVED` / TDR faults, flushes cleanly on stop, runs cold-vs-warm verification probes |
| `exo-shaders-service` | Binary `exo-shaders-service.exe` (MIT) | CLI entrypoint, single-instance mutex, stdin/stdout NDJSON loop, spawns and supervises `exo-shaders-warm.exe` and optional elevated helper |
| `exo-shaders-recorder` | Optional cdylib `exo-shaders-recorder.dll` (MIT) | Minimal D3D12/D3D11 pass-through recorder and/or Vulkan implicit layer; deployed strictly for clean, consented, Exo-launched sessions and deleted by hash on exit |
| `exo-shaders-probe` | Dev/test binary (MIT) | Clean-room hardware probe tool used by developers to measure GPU vendor cache keying, state sensitivity, and flush timing on real NVIDIA, AMD, and Intel GPUs |

## 4. Before-first-play discovery, warming, and verification requirements

Full format layouts, migration-ordered requirements, and public references are defined in [exo-shaders-spec.md](exo-shaders-spec.md) Sections 1–5.

### 4.1 Engine-family coverage order

1. **Unreal Engine 4 and 5 (Milestone 2 — highest player impact):** read `.pak` and IoStore `.utoc`/`.ucas` archives read-only; extract `ShaderArchive-*.ushaderbytecode` libraries and `*.stable.upipelinecache` / local `*.upipelinecache` manifests; parse DXBC/DXIL containers (`ISGN`/`OSGN`/`PSV0`/`RDAT`/`SHEX`); synthesize D3D12/D3D11 pipeline inputs and warm via staged `exo-shaders-warm.exe`. Encrypted archives surface `needsAesKey` without bundling keys.
2. **Vulkan / Steam Fossilize (Milestone 3):** discover valid `.foz` archives in Steam's `shadercache\<appId>\fozpipelinesv6\` or game folders; replay via `fossilize-replay` or native Vulkan replayer with `VK_EXT_pipeline_creation_cache_control` verification.
3. **Unity (Milestone 3):** parse serialized assets and `UnityFS` bundles (`Shader` class 48, `ComputeShader` class 72), detect API from `BuildSettings` / `Player.log` / launch flags, warm D3D11 bytecode directly and D3D12 where root signatures are known or cleanly recorded.
4. **Source 2 and Microsoft ASD (Milestone 4):** read `.vpk` / `.vcs` per MIT `ValveResourceFormat` specs (read-only, never recording on VAC titles), and integrate Windows 11 24H2+ Advanced Shader Delivery `.sodb`/`.psdb` compilation and lifecycle cleanup (`--asd-remove-all`, `game.asdUndo`).

### 4.2 Warming and proving a pipeline reached the driver cache

The engine must never mark a game `warmed` merely because `CreatePipelineState` returned `S_OK` inside the service process:

1. **Stage under game identity:** copy/hard-link `exo-shaders-warm.exe` to `<dataDir>\stage\<run-id>\<GameExeName>.exe` (with the game's Agility SDK `D3D12\D3D12Core.dll` when shipped). Never place staging files inside the game directory.
2. **Isolate crashes and flush cleanly:** on `DXGI_ERROR_DEVICE_REMOVED` or abnormal worker exit, resume from the last completed item, binary-search or isolate failing items, persist crash-culprit hashes per driver version, and always wait for graceful device release so asynchronous driver cache writers flush to disk.
3. **Two-step verification:**
   - Check driver cache directory metadata delta (file creation or size growth, without reading cache contents) after the staged worker exits.
   - Spawn a second fresh staged worker under the same executable filename and time creation of a bounded sample (`200–1,200` pipelines). Confirm warm median latency drops into the cache-hit band (expected `< 5–20 ms` vs cold compilation) and record `sampled`, `hitRate`, `coldMedianMs`, `warmMedianMs`.
   - For games where hardware probing indicates vendor-specific key requirements (such as AMD AGS registration or NVIDIA Aftermath debug flags), report honestly if the warm cannot yet be verified to reach the game (`needsFirstLaunch: true`) rather than claiming full coverage.

### 4.3 When recording adds value and its non-negotiable safety gate

Recording adds value when an engine builds D3D12 root signatures dynamically without static metadata, on state-dependent driver caches (AMD/Intel) where gameplay recordings capture exact render-target/blend/input-layout states, or for runtime-generated / ray-tracing shaders.

Safety gate (all required simultaneously; enforced by both `ExoLauncher\Services\AntiCheatCheck.cs` and `exo-shaders-core`):

- `AntiCheatCheck` reports **no anti-cheat** (`noRecorder` false, `antiCheatClass` clean offline; unknown/unreadable/possibly-VAC counts as protected; Riot and competitive PvP games always refused).
- Player explicitly consented for that game.
- Session was started by Exo Launcher.
- Engine's own bounded read-only marker walk finds zero anti-cheat files/folders and completes without unreadable entries or truncation.
- Zero files are ever written into a refused game's folder; every file written into a clean, consented game folder is tracked by SHA-256 and deleted on game exit or next startup.
- Refused games (other than Riot) still get full before-first-play file-based precompilation.

### 4.4 Scheduling, driver-update re-warming, and cache management

- **Pause within 50 ms** on keyboard/mouse activity during idle runs (`GetLastInputInfo`), any library game launch, GPU temperature `> 78 °C` (abort `>= 80 °C`), battery power, or user `queue.pause`/`queue.stop`.
- **Driver-update re-warm:** detect driver changes via persisted DXGI adapter + driver stamp, mark warmed games `stale`, emit `driverStale` notice, and compile only when Exo's `ShaderRebuildWatch` (`docs/architecture/shader-rebuild.md`) or the user starts the queue.
- **Cache size management:** read-only cache inventory (`cache.inventory`), safe old-driver pruning (`cache.freeOldDriver`, refusing symlink targets and in-use files), NVIDIA cache limit via NVAPI DRS (`driver.setCacheLimit`, warning immediately when cache is disabled), and reversible Windows Disk Cleanup guard (`driver.setCleanupGuard`).

## 5. Per-capability acceptance gate and gradual migration rules

Nothing in Exo Launcher's host router flips a capability from `fork` to `native` until that capability passes its executable per-capability gate and the owner reviews the printed Fork vs Candidate numbers. Nothing in `tools\Build-ShadersEngine.ps1` or `tools\Build-Release.ps1` retires the shipped fork until **every** capability in Section 3.1 passes its gate, flips to `native`, and clears the owner's real-game checks (Section 5.2).

The executable gate lives at [tools/shaders-gate/run.mjs](../../tools/shaders-gate/run.mjs) and compares the built fork service and the candidate binary side by side over the public NDJSON contract:

- **Single-capability gate:** `node apps\launcher\tools\shaders-gate\run.mjs --fork <fork.exe> --candidate <native.exe> --capability <id>` prints PASS/FAIL for that single capability with the fork's numbers beside the native engine's numbers.
- **Migration summary mode:** `node apps\launcher\tools\shaders-gate\run.mjs --fork <fork.exe> --candidate <native.exe> --summary` prints the full migration table (`Capability | Handled today | Fork | Candidate | Gate status`) across all 13 capabilities defined in [tools/shaders-gate/capabilities.json](../../tools/shaders-gate/capabilities.json).
- Coordinate the fixture set with `docs/architecture/shader-engines-compared.md` on branch `fix/ship-working-shader-engine` once that branch is pushed (not yet pushed at the time of writing).

### 5.1 Executable gate checklist (a–d)

| Gate item | Fork baseline (measured) | Replacement target | How verified |
| --- | --- | --- | --- |
| **(a) Differential parity per engine family** | Reference detections and ready counts per fixture | `0 misses` per supported engine family (every game and shader/pipeline set the fork finds, ours finds too) | `tools/shaders-gate/run.mjs` on synthetic + `--local-game` read-only fixtures |
| **(b) Start time to `ready`** | `482–831 ms` median (`1,270 ms` first cold) | `<= 250 ms` median (stretch `< 100 ms`) and `< fork` | `tools/shaders-gate/run.mjs` (3 cold `--safe` starts) |
| **(b) Start to first `state` snapshot** | `906 ms` median | `<= 350 ms` median (stretch `< 150 ms`) and `< fork` | `tools/shaders-gate/run.mjs` (spawn to first `state` event) |
| **(b) Idle memory (private)** | `32.4–124.3 MB` private (`77.8 MB`+ WS) | `<= 64 MB` private (stretch `< 20 MB`) and `< fork` | `tools/shaders-gate/run.mjs` (private bytes after settle) |
| **(b) Install size** | `129.15 MB` (`256 files`) | `<= 30 MB` total (stretch `< 15 MB`, `<= 5 files`) and `< fork` | `tools/shaders-gate/run.mjs` (deployment dir excl. `.pdb`) |
| **(b) Find and compile time** | `26.9–51.2 s` full PC scan | Scan completes cleanly; fixture compile duration `<= fork` on same fixture set | `tools/shaders-gate/run.mjs --allow-compile` |
| **(b) Scheduling pause latency** | 500 ms idle poll; no GPU temp guard | `<= 50 ms` pause on input, game launch, battery, or GPU `> 78 °C` (`>= 80 °C` abort) | Unit and scheduler latency tests |
| **(c) Anti-cheat safety** | `PASS` (risk/offline modes fenced by policy) | `0` violations; refused classes (`EAC`, `BattlEye`, `Riot/Vanguard`, `VAC/unknown`, `noRecorder`) never reach recording or touch a game process; `0` file writes in refused folders; non-Riot anti-cheat games still receive read-only file-based inspection and precompiling | `tools/shaders-gate/run.mjs` safety suite (SHA-256 directory tree diff + `fixture:anticheat-eac` file-based inspection assertion) |
| **(d) Board honesty and contract** | `PASS` | `0` false `compiling` states; `0` stub `{ok: true}` responses; live `pipelinesFound`/`Compiled`/`Failed`/`Skipped`, `bytesProcessed`, `currentFile`; explicit errors for unknown IDs, uncompilable games, and invalid driver calls | `tools/shaders-gate/run.mjs` honesty suite |

### 5.2 Real games for owner verification (e)

No agent may launch a game or test recording against a real game. Before cutting over the release build, the owner runs these manual checks on this PC:

| Category | Named game to try | What to look for |
| --- | --- | --- |
| Unreal Engine 5 (clean, before first play) | *Hell Is Us* or *Lords of the Fallen* | Clear its driver shader cache first; compile in Exo before opening the game; verify live progress counters (`pipelinesCompiled`, `currentFile`) advance smoothly, pause responds immediately when moving the mouse/launching another game, and first playthrough shows eliminated or sharply reduced traversal/shader hitches. |
| Unreal Engine 4 (clean, before first play) | *Hogwarts Legacy* or *Little Nightmares II* | Compile in Exo before launch; confirm driver cache grows and second compile skips already-warmed pipelines; confirm startup shader wait/stutter drops compared with a cold cache. |
| Non-Riot anti-cheat game (file-based only, zero touch) | *Deadlock* (VAC / Source 2) or an Easy Anti-Cheat Unreal title | Confirm Exo lists it for read-only inspection / file-based precompile where supported, refuses recording on the UI and protocol, and writes zero files into the game install folder (check folder modified timestamps before and after). |
| Riot / Vanguard exclusion | *VALORANT* or *League of Legends* | Confirm the game never appears as a shader recording target and zero files or processes touch the Riot install or Vanguard. |
| Unity or Vulkan/Fossilize game | Any installed Unity D3D11/D3D12 title or Steam Vulkan title with `.foz` cache | Confirm accurate engine/API detection, honest status (`Ready` vs `Needs a recording` vs `Not supported yet`), and no stuck `Compiling` badge. |
| Driver-update re-warm | After an NVIDIA/AMD driver update | Confirm previously compiled games flip to `Needs rebuilding`, do not compile while gaming or active, and rebuild cleanly once the PC is idle. |

## 6. Board honesty contract and method-by-method status

Honest status vocabulary:

- **real**: performs the full intended operation and returns verified results.
- **partial**: performs real work for a subset of inputs/engines and explicitly refuses the rest.
- **stub**: returns a fake success or flips state flags without doing real work (forbidden in Milestone 1 and beyond).
- **absent**: not implemented; must return a clear `"not supported yet"` error rather than succeeding silently.

| Contract method | Current `main` skeleton | Milestone 1 (honest shell) | Milestone 2 (UE first path) | Full parity (Milestones 3–5) |
| --- | --- | --- | --- | --- |
| `snapshot` | partial (missing queue/game fields) | real | real | real |
| `ui.visible` | partial (flag only, no pause of state events) | real | real | real |
| `exitWhenIdle` | real | real | real | real |
| `shutdown` | real | real | real | real |
| `exo.library` | partial (drops `noRecorder`, no validation) | real | real | real |
| `scan` | partial (driver dirs only, no store discovery) | real | real | real |
| `cache.inventory` | absent | real | real | real |
| `cache.refreshSizes` | absent | real | real | real |
| `cache.freeOldDriver` | stub (`ok: true`) | real (or honest error if none) | real | real |
| `game.compile` | stub (sets `compiling=true`) | honest error (`not supported yet`) | real (Unreal) / honest error (others) | real |
| `queue.add` / `move` / `remove` | partial (no ID validation) | real (validates IDs & readiness) | real | real |
| `queue.start` | stub (sets `compiling=true`) | honest refusal if nothing compilable | real (async worker + `progress`) | real |
| `queue.pause` / `resume` / `stop` | stub (flips flags only) | real (controls scheduler/queue honestly) | real (`<= 50 ms` pause + graceful flush) | real |
| `game.verify` / `verifyStop` | stub (`started: true`) | honest error (`no compile to verify`) | real (staged cold-vs-warm sample) | real |
| `game.setAesKey` | absent | absent (`not supported yet`) | real (local key verify + store) | real |
| `driver.setCacheLimit` | stub (`ok: true`) | real (NVAPI DRS read/set) | real | real |
| `driver.setCleanupGuard` | stub (`ok: true`) | real (registry `Autorun` toggle) | real | real |
| `asd.refresh` / `game.asdUndo` | stub (`ok: true`) | absent (`not supported yet`) | absent (`not supported yet`) | real |
| `recorder.auto` / `recorder.set` | partial (`recorder.set` always errors) | real defence-in-depth refusal (`not supported yet` on clean games) | real refusal | real (clean consented Exo sessions only) |
| `recorder.offline` / `startOffline` / `checkRisk` / `startRisk` | absent | permanently refused | permanently refused | permanently refused |
| `sharing.*` | absent | permanently refused (local-only) | permanently refused | permanently refused |

## 7. Testing strategy without running games

No automated test or agent session ever launches a game or loads a recorder into a real game process. Proof comes from four layers:

1. **Unit tests with tiny committed synthetic fixtures:** minimal valid PE64 stubs, synthetic `.pak` / `.utoc` / `.ushaderbytecode` / `.upipelinecache` / DXBC / DXIL / `.foz` / `.vpk` / anti-cheat directory trees built in code or tiny test vectors (kilobytes, zero copyrighted game data).
2. **GPU warm-and-verify hardware tests (synthetic shaders only):** compile small synthetic HLSL shaders to DXBC/DXIL, warm them in a staged `exo-shaders-warm.exe` under a synthetic executable name, verify cache directory growth, and verify cold-vs-warm creation speedup in a second fresh staged process, plus TDR/cancel recovery tests.
3. **Read-only local game fixture verification (developer PC, never committed):** pass `--local-game` paths pointing to games already installed on a developer PC to inspect archive parsing, shader extraction counts, and pipeline planning read-only without ever launching the game or committing any game bytes.
4. **Black-box differential acceptance gate ([tools/shaders-gate/](../../tools/shaders-gate/README.md)):** runs the built fork service and the candidate MIT Rust service side-by-side over the public NDJSON contract on identical fixture sets, enforcing zero parity misses per engine family, startup time, idle memory, install size, find/compile time, safety (zero writes in refused folders), and board honesty.

## 8. Migration milestones, research risks, and fork retirement

Each milestone flips only the capabilities that pass their gate; everything else remains routed to the fork until its own gate passes.

| Milestone | Size | Capabilities flipped on gate pass | What stays routed to the fork until this lands |
| --- | --- | --- | --- |
| **M1: Foundation, driver cache, and scheduling** | medium | `driver-cache`, `scheduling` | Full `CONTRACT.md` snapshot/queue/progress schema, concurrent stdin/stdout loop, real `cache.inventory` / `cache.freeOldDriver` / `driver.setCacheLimit` / `driver.setCleanupGuard`, `< 50 ms` thermal/input/game/battery scheduler, zero stub `ok: true` handlers. Verification, all engine discovery/compilation, ASD, and recording remain routed to the fork. |
| **M2: Out-of-process verification and Unreal Engine** | large | `verification`, `unreal-find`, `unreal-compile` | Out-of-process cache-delta + fresh-process `game.verify`, DXBC/DXIL container parser, Unreal `.pak`/`.utoc`/`.ucas`/`.ushaderbytecode`/`.upipelinecache`, local `game.setAesKey`, `exo-shaders-warm.exe` staged worker with Agility SDK matching and TDR isolation. Vulkan, Unity, Source 2, ASD, and recording stay routed to the fork. |
| **M3: Vulkan/Fossilize and Unity** | medium | `vulkan-find`, `vulkan-compile`, `unity-find`, `unity-compile` | Steam `.foz` discovery and Fossilize replay with `VK_EXT_pipeline_creation_cache_control`; Unity serialized/`UnityFS` shader extraction, `Player.log` API detection, and D3D11 staged warming. Source 2, ASD, and recording stay routed to the fork. |
| **M4: Source 2 and Microsoft ASD** | medium | `source2-find`, `source2-compile`, `asd` | Source 2 `.vpk`/`.vcs` reader (strictly read-only on VAC titles); Windows 11 24H2+ ASD `.sodb`/`.psdb` refresh, `game.asdUndo`, and `--asd-remove-all`. Opt-in recording stays routed to the fork. |
| **M5: Clean-game MIT recorder and native-only retirement** | large | `recording` -> retire fork | Strictly gated MIT `exo-shaders-recorder.dll` (D3D12/D3D11 pass-through + Vulkan `vk_loader_settings.json` layer) for clean, consented, Exo-launched sessions only, with SHA-256 tracked cleanup and crash recovery. Once `--summary` shows all 13 capabilities PASS and flipped to `native` and the owner completes Section 5.2 real-game checks, remove the fork from `Build-ShadersEngine.ps1` and `Build-Release.ps1`. |

### Research risks (require empirical investigation, not just implementation)

1. **Vendor GPU driver cache-keying behaviour:** NVIDIA, AMD, and Intel do not publish complete specifications of which D3D12/D3D11 state fields, Agility SDK flags, AMD AGS registrations, NVIDIA Aftermath flags, or Windows `D3DSCache` behaviours alter cache lookup keys. Mitigated by building `exo-shaders-probe` early in M2 to measure each vendor's real driver behaviour cleanly.
2. **Unreal Engine version and fork root-signature variance:** UE 4.2x through 5.8 evolved root-signature parameter ordering, bindless heap flags, and static samplers across releases and studio forks, and Epic's engine source cannot be copied into an MIT crate. Mitigated by deriving stock UE4/UE5 layouts empirically from public docs + shader `PSV0`/`SHEX` bindings + clean sample runs, and flagging unverified forks honestly until observed.
3. **Oodle decompression licensing:** many UE5 `.utoc`/`.ucas` archives use Oodle compression, which is proprietary. An MIT crate cannot vendor proprietary Oodle code; the engine must either load a clean permissive decompressor where legally available or reuse Exo's documented hash-pinned codec download path (listed in [PRIVACY.md](../../PRIVACY.md)) with clear status when absent.
4. **Packaged (Xbox / AppX) cache identity:** warming under an AppX package identity requires Windows desktop AppX activation APIs whose behaviour differs across Windows builds and must be tested cleanly against a non-game test package.
5. **Coverage tail of proprietary engines:** engines without public formats or permissive OSS parsers (RE Engine, Frostbite, Snowdrop, Northlight, REDengine, CryEngine, etc.) cannot be precompiled before first play without independent format research or safe opt-in recording on clean games. The owner must decide at M5 cutover whether Exo retires the fork once Unreal + Unity + Vulkan/Fossilize + Source 2 + ASD + clean-game recording reach parity, or keeps the fork until additional engines are covered.
