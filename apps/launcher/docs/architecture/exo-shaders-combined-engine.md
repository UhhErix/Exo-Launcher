# Exo Shaders native in-launcher engine architecture and requirements

## 1. Native-only strategy, licence, and clean-room wall

Exo Shaders is a **native-only, in-launcher, MIT-licensed** Rust engine. There is no hybrid two-engine runtime and no host-side capability router:

- **In-launcher execution:** the native shader engine (`exo-shaders-core` and `exo-shaders-readers`) links directly into `exo-ui` inside Exo Launcher under the MIT licence. Discovery, driver-cache inventory and cleanup, cooperative scheduling, anti-cheat gating, and UI progress updates run in-process on background worker threads with zero IPC serialization overhead in normal launcher use.
- **Short-lived GPU worker:** only the GPU pipeline compilation and cold-vs-warm verification steps spawn a short-lived worker process of Exo's own MIT code (`exo-shaders-warm.exe`) staged under the target game's executable filename in `%LOCALAPPDATA%\ExoShaders\stage\<run-id>\`. This is required both because Windows GPU drivers partition disk shader caches by executable filename and because GPU driver crashes/TDRs must never terminate `exo-ui`.
- **Thin NDJSON adapter (tests and gate only):** the native Rust library also exposes a thin NDJSON stdio adapter binary speaking [CONTRACT.md](../../shaders/engine/CONTRACT.md) solely so automated tests and [tools/shaders-gate/](../../tools/shaders-gate/README.md) can run black-box differential comparisons against the built SCSKiller fork as a reference benchmark.
- **Activation gate:** the native engine is switched on in Exo Launcher only after the owner reviews the complete 13-capability gate table (`Capability | Fork | Native | Pass/Fail`) and completes the manual real-game verification checks (Section 5.2).

Because the native engine links directly into `exo-ui` under MIT, the clean-room boundary is absolute:

1. **This authoring thread's boundary:** this thread inspected upstream SCSKiller's GPL-3.0-or-later source and therefore wrote **only** the clean-room functional specification ([exo-shaders-spec.md](exo-shaders-spec.md)), this requirements document, and the black-box acceptance gate ([tools/shaders-gate/](../../tools/shaders-gate/README.md)). Zero engine source code was written or modified by this thread. The temporary upstream clone was deleted once specification writing began.
2. **Implementer isolation rule:** the implementer building the MIT Rust engine must never read upstream SCSKiller's source code, any file under `apps\launcher\shaders\` other than `apps\launcher\shaders\engine\CONTRACT.md` (which Exo authored for the state model and test adapter protocol), Epic Games' proprietary Unreal Engine source code, or any working notes from this thread.
3. **Permissive third-party references:** the implementer may read and port from MIT and Apache-2.0 libraries listed in [exo-shaders-spec.md](exo-shaders-spec.md) Section 8 (for example CUE4Parse under Apache-2.0 excluding game keys, ValveSoftware/Fossilize under MIT, ValveResourceFormat under MIT, DirectXShaderCompiler under Apache-2.0 with LLVM exception / NCSA, AMD AGS SDK under MIT, NVIDIA NVAPI headers) with proper notices in `THIRD_PARTY_NOTICES`.

## 2. Measured reference baseline and starting state

All reference fork figures below were measured black-box by spawning the built fork executable (`ExoShaders.Service.exe` `1.4.8-exo.1`, .NET 10 ReadyToRun win-x64 self-contained plus native helpers) through [tools/shaders-gate/run.mjs](../../tools/shaders-gate/run.mjs) against isolated temporary data directories and synthetic fixtures on this Windows 11 x64 PC. No games were started.

### 2.1 Reference .NET fork (black-box observations)

| Metric | Measured baseline | Notes |
| --- | --- | --- |
| Shipped install footprint | `129.15 MB` (`256 files`) | Self-contained .NET 10 runtime, ReadyToRun assemblies, VC++ runtime, and native helper binaries |
| Cold / warm start to `ready` | `482–831 ms` median across runs (`1,270 ms` first cold) | `906 ms` to first `state` snapshot |
| Idle memory after start (`--safe`) | `32.4 MB` private (pre-scan) to `124.3 MB` private (after initial library load); `77.8 MB`+ working set | Grows substantially once the initial library scan populates managed heaps |
| Full scan (`exo.library` + `scan`) | `26.9–51.2 s` | Includes scanning every installed store game on the PC in addition to synthetic fixtures |
| Safety and board honesty gate | `PASS` | Refuses all protected classes without writing to refused folders; never falsely reports `compiling` |

Reference limitations that the native in-launcher engine must beat:

- **Large footprint:** `129.15 MB` across `256` files duplicates a self-contained .NET 10 runtime beside Exo Launcher.
- **Process startup overhead:** ~`0.8–1.3 s` before `ready` and ~`0.9 s` before the first `state` snapshot.
- **Coarse scheduling and no thermal guard:** idle checks poll on a 500 ms timer and have no GPU temperature pause/abort guard (`> 78 °C` pause / `>= 80 °C` abort).
- **GPL maintenance and upstream surface:** shipping a separate GPL-3.0-or-later add-on requires separate source-archive publication and fencing off upstream features Exo refuses by policy (risk sessions, offline anti-cheat bypasses, community uploads).

### 2.2 Existing Rust skeleton on `main` (`native-ui/crates/exo-shaders`)

Black-box measurement of `target\release\exo-shaders-service.exe` (`0.1.0`, ~2,470 lines):

| Metric | Measured baseline | Notes |
| --- | --- | --- |
| Binary size | `0.45 MB` (`1 file`) | No engine readers, staging worker, or compiler payload yet |
| Cold / warm start to `ready` | `61 ms` median (`154 ms` first cold, `61 ms`, `55 ms`) | `61 ms` to first `state` snapshot |
| Idle memory (`--safe`) | `1.8 MB` private / `9.5 MB` working set | Minimal resident footprint |
| Fixture scan (`exo.library` + `scan`) | `41 ms` | Scans only `exo.library` entries and driver cache dirs; does not discover stores or extract shaders |
| Per-capability summary gate (`--summary`) | **0/13 PASS** | Missing `cache.inventory`, stubbed `driver.setCacheLimit`/`driver.setCleanupGuard`, missing `CONTRACT.md` queue/game fields, dishonest `game.compile`/`game.verify` stubs, unimplemented `game.asdUndo`, missed Vulkan fixture, disabled clean recording |

### 2.3 Existing Rust branch `origin/feat/native-polish-2` (commit `1210cee0`)

Inspecting `origin/feat/native-polish-2` (+6,814 lines across `exo-shaders` and `exo-shaders-recorder`) shows reusable MIT primitives alongside three gaps that must be closed:

- **Reusable MIT modules:** NVAPI DRS query/set for NVIDIA shader cache size (`nvidia_drs.rs`), driver/adapter cache invalidation and backup pruning (`cache_guard.rs`), ASD status probing (`asd.rs`), Fossilize replay wrapper (`fossilize.rs`), and a Rust D3D12 COM proxy recorder (`exo-shaders-recorder`) with `.exopso`/`.exoplib` serialization (`pso_format.rs`, `pso_store.rs`).
- **Gap 1 — no before-first-play extraction:** only sniffs `.pak`/`.utoc` headers for count estimates; cannot extract shaders or pipeline caches from Unreal, Unity, Source 2, or other game installs before first play.
- **Gap 2 — wrong driver-cache key:** compiles inside the main process instead of a short-lived worker staged under the target game's executable filename, so Windows GPU drivers key the cache to the wrong executable.
- **Gap 3 — blocking dispatch and partial board schema:** executes synchronously without coalesced `progress` events or complete `CONTRACT.md` `queue` / `game` fields.

## 3. Target in-launcher architecture requirements (all MIT)

The native engine runs inside `exo-ui` for all control, discovery, scheduling, cache management, and anti-cheat checks, and delegates only GPU compilation and verification to a short-lived staged worker executable (`exo-shaders-warm.exe`).

```mermaid
flowchart LR
  UI["Exo Launcher / exo-ui (MIT)\nShader Board + AntiCheatCheck"] -->|In-process Rust API| Core["exo-shaders-core + exo-shaders-readers (MIT)\nLinked into exo-ui: Discovery, Cache, Scheduler, Policy"]
  Core -->|Read-only I/O| InstallFiles["Installed Game Files\n(.pak, .utoc/.ucas, .ushaderbytecode,\n.upipelinecache, Unity, .foz, .vpk)"]
  Core -->|Spawns short-lived worker under Game.exe name| Warm["exo-shaders-warm.exe (MIT)\nStaged in %LOCALAPPDATA%\\ExoShaders\\stage"]
  Warm -->|D3D12 / D3D11 / Vulkan| Driver["GPU Driver Disk Cache\n(NVIDIA DXCache / AMD DxcCache / Intel / D3DSCache)"]
  Core -.->|Clean + Consented + Exo Session ONLY| Rec["exo-shaders-recorder.dll (MIT)\nTracked SHA-256, removed on exit"]
  Adapter["exo-shaders-gate-adapter.exe (MIT)\nThin NDJSON CLI — tests & gate only"] -.->|In-process Rust API| Core
```

### 3.1 Required component boundaries (all MIT)

| Component / crate | Delivery form | Requirement |
| --- | --- | --- |
| `exo-shaders-core` | Rust library linked into `exo-ui` (MIT) | Non-blocking background worker coordinator, honest snapshot and coalesced `<= 4 Hz` progress state machine, store + launcher library discovery, defence-in-depth anti-cheat gate, DXGI/driver cache inventory and safe cleanup, NVAPI DRS & Windows cleanup guard, `<= 50 ms` thermal/input/game/battery scheduler, verification coordinator |
| `exo-shaders-readers` | Rust library linked into `exo-ui` (MIT) | Clean-room read-only parsers: DirectX Container (DXBC/DXIL `ISGN`/`OSGN`/`PSV0`/`RDAT`/`SHEX`), Unreal `.pak` / `.utoc` / `.ucas` / `.ushaderbytecode` / `.upipelinecache` (referencing CUE4Parse Apache-2.0 and public UE docs), Vulkan/Fossilize `.foz`, Unity serialized / `UnityFS`, Source 2 `.vpk` / `.vcs`, Microsoft ASD `.sodb` / `.psdb` |
| `exo-shaders-warm` | Short-lived binary `exo-shaders-warm.exe` (MIT) | Minimal native GPU worker staged under the target game's executable filename (plus Agility SDK `D3D12Core.dll` when present); creates D3D12/D3D11/Vulkan pipelines, isolates `DXGI_ERROR_DEVICE_REMOVED` / TDR faults so `exo-ui` never crashes, flushes cleanly on stop, and runs cold-vs-warm verification probes |
| `exo-shaders-gate-adapter` | Thin CLI binary (MIT, tests and gate only) | Minimal stdin/stdout NDJSON wrapper implementing [CONTRACT.md](../../shaders/engine/CONTRACT.md) directly over `exo-shaders-core` so automated tests and [tools/shaders-gate/](../../tools/shaders-gate/README.md) can run black-box comparisons against the reference fork |
| `exo-shaders-recorder` | Optional cdylib `exo-shaders-recorder.dll` (MIT) | Minimal D3D12/D3D11 pass-through recorder and/or Vulkan implicit layer; deployed strictly for clean, consented, Exo-launched sessions and removed by SHA-256 hash on exit |
| `exo-shaders-probe` | Dev/test binary (MIT) | Clean-room hardware probe tool used by developers to measure GPU vendor cache keying, state sensitivity, and flush timing on real NVIDIA, AMD, and Intel GPUs |

### 3.2 In-launcher runtime requirements

1. **Zero UI thread blocking:** `exo-ui` must never wait on disk walks, archive parsing, shader decompression, or worker spawn on the UI thread. Every operation runs on background worker threads and publishes immutable snapshots and coalesced `<= 4 Hz` progress updates to the board.
2. **Launcher crash isolation:** GPU device creation, pipeline compilation, and driver verification must never execute inside the `exo-ui` process. Every D3D12/D3D11/Vulkan compile or verify step runs inside `exo-shaders-warm.exe` so a driver hang, TDR, or access violation inside a GPU driver can be caught, isolated by culprit hash, and recovered cleanly without affecting Exo Launcher.
3. **Graceful launcher exit:** when Exo Launcher closes while a compile worker is active, signal the cooperative stop flag and wait for `exo-shaders-warm.exe` to release its GPU device and flush the driver disk cache (bounded timeout) before terminating, never calling `TerminateProcess` during normal shutdown.
4. **No elevation inside `exo-ui`:** UAC-requiring actions (`driver.setCacheLimit` when restricted, `driver.setCleanupGuard`) spawn a short-lived elevated helper process so Exo Launcher itself remains unelevated.
5. **Single data directory mutex:** hold `Local\ExoShaders.Service.<16-hex-digest-of-canonical-lowercased-data-dir>` so neither a second launcher instance nor a test adapter run mutates the same data directory concurrently.

## 4. Functional requirements summary

Complete byte layouts, edge cases, limits, timings, and public/permissive references are specified in [exo-shaders-spec.md](exo-shaders-spec.md) in exact implementation order:

1. **Driver cache layout and safe cleanup (`driver-cache`):** DXGI hardware adapter and driver version detection, driver-update stale marking, read-only metadata inventory of NVIDIA/AMD/Intel/Microsoft cache roots (never reading cache file contents or traversing nested symlinks), safe old-driver deletion, NVAPI DRS cache limit (`PS_SHADERDISKCACHE_MAX_SIZE_ID = 0x00AC8497`), and reversible Windows Disk Cleanup `VolumeCaches\D3D Shader Cache` guard.
2. **Cooperative scheduling and thermal guard (`scheduling`):** `<= 50 ms` pause on GPU `> 78 °C` (`>= 80 °C` abort), user pause/stop, library game launch, battery power, and user input during idle jobs; bounded worker thread and private-memory budgets; clean integration with Exo's `ShaderRebuildWatch`.
3. **Out-of-process driver-cache verification (`verification`):** pre/post cache directory metadata delta plus a second fresh staged `exo-shaders-warm.exe` cold-vs-warm timing probe (`<= 1,200` pipelines) with honest `helped`/`partly`/`missed`/`noData` and `needsFirstLaunch` reporting.
4. **Engine families by player coverage (`unreal-*`, `vulkan-*`, `unity-*`, `source2-*`, `asd`):**
   - **Unreal 4 and 5:** `.pak` and IoStore `.utoc`/`.ucas` (patch precedence `*_P`), `ShaderArchive-*.ushaderbytecode`, `*.stable.upipelinecache` and local `*.upipelinecache`, DXBC/DXIL inspection (`ISGN`/`OSGN`/`PSV0`/`RDAT`/`SHEX`), local user-supplied `game.setAesKey` (no bundled keys), staged `exo-shaders-warm.exe` with matching Agility SDK and TDR culprit isolation.
   - **Vulkan / Steam Fossilize:** `.foz` discovery and validation; Fossilize replay with `VK_EXT_pipeline_creation_cache_control` hit verification.
   - **Unity:** `UnityPlayer.dll` + `<Name>_Data`, serialized assets and `UnityFS` (`Shader` class 48, `ComputeShader` class 72), `Player.log` API detection, D3D11 staged warming and honest D3D12 handling.
   - **Source 2:** `.vpk` and `.vcs` read-only extraction per MIT `ValveResourceFormat`; never recording on VAC titles.
   - **Microsoft ASD:** Windows 11 24H2+ / Agility SDK 1.619+ `.sodb`/`.psdb` inspection, refresh, `game.asdUndo`, and `--asd-remove-all`.
5. **Opt-in clean-game recording (`recording`, built last):** strictly gated on zero anti-cheat (`AntiCheatCheck` clean offline + explicit per-game consent + Exo-launched session + engine's own bounded read-only marker walk); zero writes inside refused folders; SHA-256 tracked cleanup on exit; `recorder.offline`, `recorder.startOffline`, `recorder.checkRisk`, and `recorder.startRisk` permanently refused; non-Riot anti-cheat games still receive read-only file-based discovery and out-of-process precompiling.

## 5. Acceptance gate and progress tracker

The native engine is **not** switched on in Exo Launcher until the owner has reviewed the complete 13-capability summary table and completed the manual real-game checks below.

The black-box gate at [tools/shaders-gate/run.mjs](../../tools/shaders-gate/run.mjs) compares the native engine (invoked through its thin NDJSON test/gate adapter binary) against the built SCSKiller fork service (`ExoShaders.Service.exe`, used strictly as the black-box reference):

- **Full progress tracker (`--summary`):** `node apps\launcher\tools\shaders-gate\run.mjs --fork <fork.exe> --native <adapter.exe> --summary` prints the 13-row table with columns `Capability | Fork | Native | Pass/Fail` across every capability in [tools/shaders-gate/capabilities.json](../../tools/shaders-gate/capabilities.json).
- **Single-capability check (`--capability <id>`):** `node apps\launcher\tools\shaders-gate\run.mjs --fork <fork.exe> --native <adapter.exe> --capability driver-cache` prints detailed Fork vs Native rows for one capability while developing it.
- Coordinate the fixture set with `docs/architecture/shader-engines-compared.md` on branch `fix/ship-working-shader-engine` once that branch is pushed (not yet pushed at the time of writing).

### 5.1 Executable gate targets (a–d)

| Gate item | Fork reference (measured) | Native target | How verified |
| --- | --- | --- | --- |
| **(a) Differential parity per engine family** | Reference detections and ready counts per fixture | `0 misses` per supported engine family (every game and shader/pipeline set the fork finds, ours finds too) | `tools/shaders-gate/run.mjs` on synthetic + `--local-game` read-only fixtures |
| **(b) Start time to `ready`** | `482–831 ms` median (`1,270 ms` first cold) | `<= 250 ms` median (stretch `< 100 ms`) and `< fork` | `tools/shaders-gate/run.mjs` (3 cold `--safe` adapter starts) |
| **(b) Start to first `state` snapshot** | `906 ms` median | `<= 350 ms` median (stretch `< 150 ms`) and `< fork` | `tools/shaders-gate/run.mjs` (spawn to first `state` event) |
| **(b) Idle memory (private)** | `32.4–124.3 MB` private (`77.8 MB`+ WS) | `<= 64 MB` private (stretch `< 20 MB`) and `< fork` | `tools/shaders-gate/run.mjs` (private bytes after settle) |
| **(b) Shipped footprint** | `129.15 MB` (`256 files`) | `<= 30 MB` total (stretch `< 15 MB`, `<= 5 files`) and `< fork` | `tools/shaders-gate/run.mjs` (worker + native payload excl. `.pdb`) |
| **(b) Find and compile time** | `26.9–51.2 s` full PC scan | Scan completes cleanly; fixture compile duration `<= fork` on same fixture set | `tools/shaders-gate/run.mjs --allow-compile` |
| **(b) Scheduling pause latency** | 500 ms idle poll; no GPU temp guard | `<= 50 ms` pause on input, game launch, battery, or GPU `> 78 °C` (`>= 80 °C` abort) | Gate control latency check + unit scheduler tests |
| **(c) Anti-cheat safety** | `PASS` (risk/offline modes fenced by policy) | `0` violations; refused classes (`EAC`, `BattlEye`, `Riot/Vanguard`, `VAC/unknown`, `noRecorder`) never reach recording or touch a game process; `0` file writes in refused folders; non-Riot anti-cheat games still receive read-only file-based inspection and precompiling | `tools/shaders-gate/run.mjs` safety suite (SHA-256 directory tree diff + `fixture:anticheat-eac` assertion) |
| **(d) Board honesty and contract** | `PASS` | `0` false `compiling` states; `0` stub `{ok: true}` responses; live `pipelinesFound`/`Compiled`/`Failed`/`Skipped`, `bytesProcessed`, `currentFile`; explicit errors for unknown IDs, uncompilable games, and invalid driver calls | `tools/shaders-gate/run.mjs` honesty suite |

### 5.2 Real games for owner verification (e)

No agent may launch a game or test recording against a real game. Before switching the native engine on in Exo Launcher, the owner runs these manual checks on this PC:

| Category | Named game to try | What to look for |
| --- | --- | --- |
| Unreal Engine 5 (clean, before first play) | *Hell Is Us* or *Lords of the Fallen* | Clear its driver shader cache first; compile in Exo before opening the game; verify live progress counters (`pipelinesCompiled`, `currentFile`) advance smoothly, pause responds immediately when moving the mouse/launching another game, and first playthrough shows eliminated or sharply reduced traversal/shader hitches. |
| Unreal Engine 4 (clean, before first play) | *Hogwarts Legacy* or *Little Nightmares II* | Compile in Exo before launch; confirm driver cache grows and second compile skips already-warmed pipelines; confirm startup shader wait/stutter drops compared with a cold cache. |
| Non-Riot anti-cheat game (file-based only, zero touch) | *Deadlock* (VAC / Source 2) or an Easy Anti-Cheat Unreal title | Confirm Exo lists it for read-only inspection / file-based precompile where supported, refuses recording in the UI and engine, and writes zero files into the game install folder (check folder modified timestamps before and after). |
| Riot / Vanguard exclusion | *VALORANT* or *League of Legends* | Confirm the game never appears as a shader recording target and zero files or processes touch the Riot install or Vanguard. |
| Unity or Vulkan/Fossilize game | Any installed Unity D3D11/D3D12 title or Steam Vulkan title with `.foz` cache | Confirm accurate engine/API detection, honest status (`Ready` vs `Needs a recording` vs `Not supported yet`), and no stuck `Compiling` badge. |
| Driver-update re-warm | After an NVIDIA/AMD driver update | Confirm previously compiled games flip to `Needs rebuilding`, do not compile while gaming or active, and rebuild cleanly once the PC is idle. |

## 6. Board honesty contract and method-by-method requirements

Honest status vocabulary:

- **real**: performs the full intended operation and returns verified results.
- **partial**: performs real work for a subset of inputs/engines and explicitly refuses the rest.
- **stub**: returns a fake success or flips state flags without doing real work (forbidden in M1 and beyond).
- **absent**: not implemented; must return a clear `"not supported yet"` error rather than succeeding silently.

| Operation (in-launcher API & test adapter) | Current `main` skeleton | M1 (`driver-cache` + `scheduling`) | M2 (`verification` + Unreal) | Full M3–M5 |
| --- | --- | --- | --- | --- |
| `snapshot` | partial (missing queue/game fields) | real | real | real |
| `ui.visible` | partial (flag only) | real | real | real |
| `exitWhenIdle` / `shutdown` | real | real | real | real |
| `exo.library` | partial (drops `noRecorder`, no validation) | real | real | real |
| `scan` | partial (driver dirs only, no store discovery) | real | real | real |
| `cache.inventory` / `cache.refreshSizes` | absent | real | real | real |
| `cache.freeOldDriver` | stub (`ok: true`) | real (or honest error if none) | real | real |
| `game.compile` | stub (sets `compiling=true`) | honest error (`not supported yet`) | real (Unreal) / honest error (others) | real |
| `queue.add` / `move` / `remove` | partial (no ID validation) | real (validates IDs & readiness) | real | real |
| `queue.start` | stub (sets `compiling=true`) | honest refusal if nothing compilable | real (async worker + `progress`) | real |
| `queue.pause` / `resume` / `stop` | stub (flips flags only) | real (`<= 50 ms` pause/stop control) | real (+ graceful worker flush) | real |
| `game.verify` / `verifyStop` | stub (`started: true`) | honest error (`not supported yet`) | real (staged cold-vs-warm sample) | real |
| `game.setAesKey` | absent | absent (`not supported yet`) | real (local key verify + store) | real |
| `driver.setCacheLimit` | stub (`ok: true`) | real (NVAPI DRS read/set) | real | real |
| `driver.setCleanupGuard` | stub (`ok: true`) | real (registry `Autorun` toggle) | real | real |
| `asd.refresh` / `game.asdUndo` | stub (`ok: true`) | absent (`not supported yet`) | absent (`not supported yet`) | real |
| `recorder.auto` / `recorder.set` | partial | defence-in-depth refusal (`not supported yet` on clean games) | real refusal | real (clean consented Exo sessions only) |
| `recorder.offline` / `startOffline` / `checkRisk` / `startRisk` | absent | permanently refused | permanently refused | permanently refused |
| `sharing.*` | absent | permanently refused (local-only) | permanently refused | permanently refused |

## 7. Testing strategy without running games

No automated test or agent session ever launches a game or loads a recorder into a real game process. Proof comes from four layers:

1. **Unit tests with tiny committed synthetic fixtures:** minimal valid PE64 stubs, synthetic `.pak` / `.utoc` / `.ushaderbytecode` / `.upipelinecache` / DXBC / DXIL / `.foz` / `.vpk` / anti-cheat directory trees built in code or tiny test vectors (kilobytes, zero copyrighted game data).
2. **GPU warm-and-verify hardware tests (synthetic shaders only):** compile small synthetic HLSL shaders to DXBC/DXIL, warm them in a staged `exo-shaders-warm.exe` under a synthetic executable name, verify cache directory growth, and verify cold-vs-warm creation speedup in a second fresh staged process, plus TDR/cancel recovery tests.
3. **Read-only local game fixture verification (developer PC, never committed):** pass `--local-game` paths pointing to games already installed on a developer PC to inspect archive parsing, shader extraction counts, and pipeline planning read-only without ever launching the game or committing any game bytes.
4. **Black-box differential acceptance gate ([tools/shaders-gate/](../../tools/shaders-gate/README.md)):** runs the built SCSKiller fork service as the reference alongside the native engine's thin NDJSON adapter over identical fixture sets, tracking per-capability progress in the 13-row `Capability | Fork | Native | Pass/Fail` table.

## 8. Build milestones and research risks

| Milestone | Size | Capabilities passing gate | Requirements delivered |
| --- | --- | --- | --- |
| **M1: Honest in-launcher core, driver cache, and scheduling** | medium | `driver-cache`, `scheduling` | `exo-shaders-core` linked cleanly into `exo-ui` (behind feature flag until full gate sign-off), thin NDJSON test/gate adapter, full `CONTRACT.md` snapshot/queue/progress schema, `cache.inventory` / `cache.freeOldDriver` / `driver.setCacheLimit` / `driver.setCleanupGuard`, `<= 50 ms` thermal/input/game/battery scheduler, defence-in-depth anti-cheat refusal, zero stub `ok: true` handlers. |
| **M2: Verification and Unreal Engine before-first-play path** | large | `verification`, `unreal-find`, `unreal-compile` | Out-of-process cache-delta + fresh-process `game.verify`, DXBC/DXIL container parser, Unreal `.pak`/`.utoc`/`.ucas`/`.ushaderbytecode`/`.upipelinecache`, local `game.setAesKey`, short-lived staged `exo-shaders-warm.exe` with Agility SDK matching and TDR isolation. |
| **M3: Vulkan/Fossilize and Unity** | medium | `vulkan-find`, `vulkan-compile`, `unity-find`, `unity-compile` | Steam `.foz` discovery and Fossilize replay with `VK_EXT_pipeline_creation_cache_control`; Unity serialized/`UnityFS` shader extraction, `Player.log` API detection, and D3D11 staged warming. |
| **M4: Source 2 and Microsoft ASD** | medium | `source2-find`, `source2-compile`, `asd` | Source 2 `.vpk`/`.vcs` reader (strictly read-only on VAC titles); Windows 11 24H2+ ASD `.sodb`/`.psdb` refresh, `game.asdUndo`, and `--asd-remove-all`. |
| **M5: Optional clean-game MIT recorder and launcher enablement** | large | `recording` -> owner sign-off | Strictly gated MIT `exo-shaders-recorder.dll` (D3D12/D3D11 pass-through + Vulkan `vk_loader_settings.json` layer) for clean, consented, Exo-launched sessions only, with SHA-256 tracked cleanup and crash recovery. Once `--summary` shows all 13 capabilities `PASS` and the owner completes Section 5.2 real-game checks, switch the native in-launcher engine on in `exo-ui`. |

### Research risks (require empirical investigation, not just implementation)

1. **Vendor GPU driver cache-keying behaviour:** NVIDIA, AMD, and Intel do not publish complete specifications of which D3D12/D3D11 state fields, Agility SDK flags, AMD AGS registrations, NVIDIA Aftermath flags, or Windows `D3DSCache` behaviours alter cache lookup keys. Mitigated by building `exo-shaders-probe` early in M2 to measure each vendor's real driver behaviour cleanly.
2. **Unreal Engine version and fork root-signature variance:** UE 4.2x through 5.8 evolved root-signature parameter ordering, bindless heap flags, and static samplers across releases and studio forks, and Epic's engine source cannot be copied into an MIT crate. Mitigated by deriving stock UE4/UE5 layouts empirically from public docs + shader `PSV0`/`SHEX` bindings + clean sample runs, and flagging unverified forks honestly until observed.
3. **Oodle decompression licensing:** many UE5 `.utoc`/`.ucas` archives use Oodle compression, which is proprietary. An MIT crate cannot vendor proprietary Oodle code; the engine must either load a clean permissive decompressor where legally available or reuse Exo's documented hash-pinned codec download path (listed in [PRIVACY.md](../../PRIVACY.md)) with clear status when absent.
4. **Packaged (Xbox / AppX) cache identity:** warming under an AppX package identity requires Windows desktop AppX activation APIs whose behaviour differs across Windows builds and must be tested cleanly against a non-game test package.
5. **Coverage tail of proprietary engines:** engines without public formats or permissive OSS parsers (RE Engine, Frostbite, Snowdrop, Northlight, REDengine, CryEngine, etc.) cannot be precompiled before first play without independent format research or safe opt-in recording on clean games.
