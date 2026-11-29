# Exo Shaders Clean-Room Provenance

This crate (`exo-shaders`) and its companion recorder (`exo-shaders-recorder`) are MIT-licensed, clean-room implementations authored for Exo Launcher. No source code from SCSKiller (GPL) or `apps/launcher/shaders/` (other than Exo's own `shaders/engine/CONTRACT.md` protocol specification) was read, referenced, or derived from.

## Module Provenance

| Module | License | Sources / Public References |
| --- | --- | --- |
| `src/types.rs` | MIT | Original Exo Launcher domain model designed for in-launcher typed Rust API and `shaders/engine/CONTRACT.md` concepts. |
| `src/engine.rs` | MIT | Original Exo Launcher typed `Engine` facade, event channel, capability matrix, and queue orchestrator. |
| `src/policy.rs` | MIT | Original Exo Launcher anti-cheat policy, aligned with Exo's own MIT `ExoLauncher/Services/AntiCheatCheck.cs` and `crates/exo-rpc/src/anticheat.rs`. |
| `src/discovery.rs` | MIT | Original clean-room store manifest readers written from public Steam VDF/ACF, Epic `.item`, Legendary `installed.json`, and Windows path rules. |
| `src/game_cache.rs` | MIT | Original clean-room engine detector and artifact inventory (reusing and improving Exo's MIT `native-ui/crates/exo-shaders/src/game_cache.rs`). |
| `src/driver_cache.rs` | MIT | Original DXGI primary adapter query and per-vendor cache scanner using Microsoft DXGI public documentation (`IDXGIFactory1`, `IDXGIAdapter1`) and standard Windows shader cache paths (`%LOCALAPPDATA%\NVIDIA\DXCache`, `%LOCALAPPDATA%\D3DSCache`, `%LOCALAPPDATA%\AMD\DxCache`, `%LOCALAPPDATA%\Intel\ShaderCache`). |
| `src/cache_guard.rs` | MIT | Original Exo Launcher backup-before-delete invalidation guard (`origin/feat/native-polish-2`). |
| `src/nvidia_drs.rs` | MIT | Original dynamic NVAPI DRS client using NVIDIA public NVAPI SDK setting IDs (`PS_SHADERDISKCACHE_MAX_SIZE_ID = 0x00AC8497`) and `nvapi_QueryInterface` ordinals (`origin/feat/native-polish-2`). |
| `src/asd.rs` | MIT | Original probe for Windows 11 Advanced Shader Delivery runtime components (`D3DSCache.dll`, `d3dconfig.exe`) and `.sodb`/`.psdb` files using Microsoft DirectX Agility SDK / ASD public documentation. |
| `src/scheduler.rs` | MIT | Original scheduler using Microsoft Win32 public APIs (`GetLastInputInfo`, `GetTickCount64`, `GetSystemPowerStatus`, `CreateToolhelp32Snapshot`, `QueryFullProcessImageNameW`) and NVIDIA public NVML `nvmlDeviceGetTemperature`. |
| `src/ue_archive.rs` | MIT | Clean-room Unreal Engine `.pak` (v3–v11), `.utoc`/`.ucas` IoStore, `.ushaderbytecode`, `.upipelinecache`, and bounded pure-Rust LZ4/zlib/zstd archive parser written from Unreal Engine public documentation and Apache-2.0 CUE4Parse container layout documentation. |
| `src/dxcontainer.rs` | MIT | Clean-room Microsoft DXBC/DXIL container parser (`SHEX`/`SHDR`/`DXIL`, `RTS0`, `RDEF`, `PSV0`, `ISGN`/`OSGN`) and D3D12 root-signature / graphics pipeline state synthesizer written from Microsoft DirectX / LLVM public `DXContainer` documentation. |
| `src/fossilize.rs` | MIT | Clean-room Fossilize `.foz` archive inspector and `fossilize-replay` runner written from Khronos/ValveSoftware Fossilize (MIT) public format documentation. |
| `src/pso_dx12.rs` | MIT | Original D3D12 PSO compilation and `ID3D12PipelineLibrary` serialization using Microsoft Direct3D 12 public documentation. |
| `src/worker.rs`, `src/worker_main.rs` | MIT | Original isolated D3D12 child-process worker using Win32 Job Objects (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`), `BELOW_NORMAL_PRIORITY_CLASS`, game-exe staging for driver cache partitioning, crash/hang culprit isolation, and cooperative pause/cancel binary IPC. |
| `src/verify.rs` | MIT | Original fresh-process driver-cache verification harness measuring cold vs. second-process warm PSO creation latency, hit rate, driver cache directory growth delta, and `.exoplib` warm load. |
| `src/pso_format.rs`, `src/pso_store.rs` | MIT | Original Exo Launcher `.exopso`/`.exoplib` binary storage format and manifest-guarded recorder staging (`origin/feat/native-polish-2`, tightened with triple consent gate). |
| `src/protocol.rs`, `src/service_main.rs` | MIT | Thin optional NDJSON stdio adapter implementing `shaders/engine/CONTRACT.md` for black-box gate comparison and `ExoLauncher.Tests/ShadersEngineTests.cs`. |
| `../exo-ui/src/shaders_engine.rs` | MIT | Original default-OFF (`--features native-shaders`) in-launcher UI bridge converting typed `Snapshot` without JSON and routing `EngineEvent::Progress` through Rune `Live`/`LiveText` + `tx.live_only()` for zero view commits. |
| `../exo-shaders-recorder/src/*.rs` | MIT | Original Exo Launcher clean-room D3D12 COM device proxy (`exo_d3d12_recorder.dll`) forwarding to `System32\d3d12.dll` and supporting opt-in `.exopso` recording and `.exoplib` warm loading behind Exo's triple safety gate (`origin/feat/native-polish-2`). |

## Hybrid-to-Native Transition Plan

Exo Launcher transitions from the GPL SCSKiller fork to this clean-room MIT native engine incrementally, shipping both engines as separate processes during the transition and migrating one capability at a time only after it passes its acceptance gate. The clean-room boundary is permanent because this native engine is designed to become the only shader engine (linked directly into `exo-ui` via `--features native-shaders`).

### Safe Side-by-Side Coexistence Contract

- **Isolated data directory:** Defaults to `%LOCALAPPDATA%\ExoShadersNative` (override via `EXO_SHADERS_NATIVE_DATA_DIR` or `--data-dir`; never reads or writes `%LOCALAPPDATA%\SCSKiller` or `SCSKILLER_DATA_DIR`).
- **Isolated single-instance mutex:** `Local\ExoShaders.Native.<16-hex-blake3-of-data-dir>`.
- **Zero shared state files:** Writes only `exo-native-snapshot.json`, `exo-shaders-native-driver.json`, and native-owned subdirectories (`stage/`, `backup/`, `pso/`, `lib/`).
- **Never compile concurrently with the fork:** Exposes a cheap `busy` RPC (and `Snapshot.busy`) plus a `yield` RPC (`{ active, stop, reason }`) that pauses or stops active compilation within `< 50 ms` and blocks new compiles or verifications until `yield { active: false }`. Slow RPCs (`scan`, `game.compile`, `queue.start`, `game.verify`, `cache.*`) run on background threads in `exo-shaders-service.exe` so `busy` and `yield` respond immediately.
- **Immediate fallback for unsupported work:** Unsupported games or jobs return `EngineError::NotSupported` (`"not supported yet (...)"`) immediately so the host router can fall back to the fork without delay.
- **Shared host game IDs:** `exo.library` preserves exact host-provided game IDs on merged entries so the board merges both engines' views of a game 1-to-1.

### Ordered Capability Takeover Sequence

1. **Driver shader cache inventory & old-driver cleanup** (`cache.inventory`, `cache.freeOldDriver`, `driver.setCacheLimit`) — **Native today**.
2. **Scheduling, pause/resume/stop, and peer yield coordination** (`queue.pause`/`resume`/`stop`, `busy`, `yield`, input/game/battery/thermal guards) — **Native today**.
3. **Driver cache verification** (`game.verify`, `game.verifyStop`: fresh-process timing, cache growth delta, and `.exoplib` warm-load verification) — **Native today** (for Unreal Engine, standalone DX, and recorded `.exopso`).
4. **Engine families, one at a time by installed-game coverage:**
   - **Unreal Engine (UE4/UE5)** (highest installed coverage: 6 of 11 installed Steam titles on the test machine) — **Native today** for unencrypted `.pak` (v3–v11), `.utoc`/`.ucas` IoStore, `.ushaderbytecode`, `.upipelinecache` (Zlib/Gzip/Zstd/LZ4); encrypted/Oodle archives honestly report unsupported.
   - **Standalone DXBC/DXIL (`dx`)** — **Native today**.
   - **Vulkan / Steam Fossilize (`vulkan`)** — **Native today when Steam `fossilize-replay` is installed** (`find` + `.foz` validation always native; `verify` falls back to fork).
   - **Unity (`unity`)**, **Source 2 (`source2`)**, **Frostbite (`frostbite`)**, **id Tech (`idtech`)**, **Godot (`godot`)**, **IW / CoD (`cod`)** — `find` native; `compile` and `verify` currently routed to the fork (`NotSupported` immediately).
5. **Windows Disk Cleanup guard (`driver.setCleanupGuard`) & ASD cloud download/undo** — currently routed to the fork (`asd.refresh` local runtime probe is native).
6. **D3D12 Recorder (`exo_d3d12_recorder.dll`)** — **Last in takeover order**: implemented, tested, and guarded behind triple consent + independent anti-cheat enforcement (`optInCleanOnly: true`, `auto: false`), routed last after engine-family migrations complete.

### Capabilities Native Today

| Capability / Family | Find / Detect | Compile | Verify | Clean / Control | Status Today |
| --- | --- | --- | --- | --- | --- |
| Driver cache inventory & old-driver cleanup | Native | — | — | Native (`cache.inventory`, `cache.freeOldDriver`, `driver.setCacheLimit`) | **Native today** |
| Windows Disk Cleanup guard (`driver.setCleanupGuard`) | — | — | — | Fork (`NotSupported`) | Routed to fork |
| Scheduling, pause/resume/stop, `busy` / `yield` | — | — | — | Native | **Native today** |
| Driver cache verification (`game.verify`) | — | — | Native (fresh-process + `.exoplib`) | Native (`game.verifyStop`) | **Native today** (UE / DX / recorded) |
| Unreal Engine (`unreal`: UE4 / UE5) | Native | Native (unencrypted pak/utoc/bytecode/pipelinecache) | Native | — | **Native today** |
| Standalone DXBC/DXIL (`dx`) | Native | Native | Native | — | **Native today** |
| Vulkan / Steam Fossilize (`vulkan`) | Native | Native (when Steam `fossilize-replay` present) | Fork (`NotSupported`) | — | Partial native |
| Unity (`unity`) | Native | Fork (`NotSupported`) | Fork (`NotSupported`) | — | Routed to fork |
| Source 2 (`source2`) | Native | Fork (`NotSupported`) | Fork (`NotSupported`) | — | Routed to fork |
| Frostbite / id Tech / Godot / CoD | Native | Fork (`NotSupported`) | Fork (`NotSupported`) | — | Routed to fork |
| Windows 11 ASD | Native (`asd.refresh` probe) | Fork (cloud download `NotSupported`) | — | Fork (`game.asdUndo` `NotSupported`) | Probe native; cloud/undo on fork |
| D3D12 Recorder (`recorder`) | — | Opt-in clean D3D12 only (`auto: false`) | — | Native session cleanup | Built & gated; takeover **last** |
