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
