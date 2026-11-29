# Exo Shaders clean-room functional specification

## 1. Purpose and clean-room boundary

This document specifies the required inputs, outputs, file formats, safety invariants, performance targets, and observable behaviour of Exo Launcher's native MIT-licensed shader precompilation service (`exo-shaders-service.exe`).

It is written for an implementer who works strictly clean-room under the MIT licence:

- **Allowed sources for the implementer:** this specification, [exo-shaders-combined-engine.md](exo-shaders-combined-engine.md), Exo Launcher's protocol contract in [CONTRACT.md](../../shaders/engine/CONTRACT.md), Exo Launcher's MIT host and UI code (`ExoLauncher\`, `native-ui\`), the black-box acceptance gate in [tools/shaders-gate/](../../tools/shaders-gate/README.md), and the public documentation and permissive (MIT / Apache-2.0) repositories cited in Section 12.
- **Forbidden sources for the implementer:** any copy of SCSKiller's source code, any file under `apps\launcher\shaders\` other than `apps\launcher\shaders\engine\CONTRACT.md`, Epic Games' proprietary Unreal Engine source code (which carries its own EULA), and any notes or reverse-engineering artifacts derived from GPL code.
- **Permissive porting rule:** where an Apache-2.0 or MIT reference (such as CUE4Parse, ValveSoftware/Fossilize, ValveResourceFormat, or AMD AGS SDK) is consulted or ported, retain required copyright and licence notices in `THIRD_PARTY_NOTICES` and exclude any game-specific decryption keys.

## 2. Process model, lifecycle, and IPC contract

The shader engine runs as a standalone child process spawned by Exo Launcher (`ExoLauncher\Services\ShadersAddon.cs`), never linked into the host or into `exo-ui`.

### 2.1 Transport and framing

- Transport is UTF-8 newline-delimited JSON (`\n` terminated, no BOM) over standard input and standard output, implementing protocol version 1 of [CONTRACT.md](../../shaders/engine/CONTRACT.md).
- Standard output carries protocol lines exclusively. Diagnostic logs go to `<dataDir>\app.log` (rotated at 1 MB with one archive file) and optionally to standard error when `--log-stderr` is passed.
- JSON keys and enum values are camelCase. Absent or null optional fields are omitted.
- Invalid JSON lines receive `{"id": null, "error": "<reason>"}`.
- Requests are handled concurrently: long operations (`scan`, `cache.inventory`, `game.compile`, `game.setAesKey`, `game.verify`) must never block fast reads or control calls (`snapshot`, `queue.pause`, `queue.stop`, `ui.visible`, `shutdown`).

### 2.2 Command-line interface and exit codes

| Invocation | Required behaviour |
| --- | --- |
| `--data-dir <dir>` | Store all engine state, logs, caches, and `exo-snapshot.json` under `<dir>` instead of the default `%LOCALAPPDATA%\ExoShaders` (or env `SCSKILLER_DATA_DIR` when compatibility with an existing data folder is requested). |
| `--safe` | Inspection-only mode. Never write to any game folder, never register or modify driver settings, never modify the data directory, and refuse every mutating method with `"not available in safe mode"`. |
| `--log-stderr` | Mirror diagnostic log lines to standard error in addition to `<dataDir>\app.log`. |
| `--offline-cleanup <gameId>` | One-shot cleanup helper: remove any tracked temporary session artifacts for `<gameId>` verified by hash and exit `0`. |
| `--asd-remove-all` | One-shot uninstall helper: remove every local Advanced Shader Delivery database registration created by Exo and exit `0`. |

Exit codes:

- `0`: clean shutdown (`shutdown` request, closed stdin, termination signal, or `exitWhenIdle` expiry).
- `1`: unrecoverable fatal error (write scrubbed diagnostics to `<dataDir>\crash.log` and stderr).
- `2`: invalid command-line arguments (write one-line error to stderr).
- `3`: single-instance conflict (another shader engine instance holds the data directory mutex `Local\ExoShaders.Service.<16-hex-digest-of-canonical-lowercased-data-dir>`, or a conflicting standalone shader tool is active on the same data directory).

### 2.3 Startup, idle exit, and clean shutdown

1. Acquire the per-data-directory named mutex before mutating state.
2. Emit the `ready` event as the first stdout line: `{"event":"ready","data":{"protocol":1,"service":"exo-shaders","engine":"<semver>","dataDir":"<path>","pid":<u32>,"safe":<bool>}}`.
3. Emit an initial `state` snapshot event promptly after `ready`.
4. Honour `ui.visible {visible: false}` by suspending `state` and `progress` event emission until `ui.visible {visible: true}`, which immediately emits a fresh `state` snapshot. Always deliver `ready`, `notice`, `log` (when subscribed), and `exiting`.
5. Honour `exitWhenIdle {seconds}` (range `5..3600`, `0` disables): exit cleanly with `exiting` reason `"idle"` once no request, scan, active compile, verification, or driver update operation has been active for `seconds`.
6. On `shutdown`, stdin EOF, or Ctrl+C/Ctrl+Break: stop any running compile gracefully so the GPU driver flushes its shader cache to disk (waiting up to `waitSeconds`, default `120`), write `<dataDir>\exo-snapshot.json` with `rev: 0`, `app.status: "idle"`, `app.scanning: false`, `queue.running: false`, `queue.compiling: false`, emit `{"event":"exiting","data":{"reason":"<reason>"}}`, flush stdout and logs, and exit `0`.

### 2.4 Network policy

- The service makes **zero** network requests by default and **zero** requests to any SCSKiller server, community upload endpoint, or Patreon endpoint.
- All `sharing.*` methods return an explicit refusal (`"sharing is off in Exo Shaders: it stays on this PC"`).
- Any future optional download (for example, a pinned third-party decompression codec listed in [PRIVACY.md](../../PRIVACY.md)) must be hash-verified against a compiled-in SHA-256 digest, disabled in `--safe`, and never transmit game lists, file paths, keys, or hardware identifiers.

## 3. Safety and anti-cheat refusal policy (non-negotiable)

Safety separates two fundamentally different actions:

1. **Read-only inspection of installed game files** (finding archives, reading shader bytecode and pipeline caches, and compiling shaders in an isolated out-of-process worker): always permitted on non-Riot games. Files are opened read-only with shared read/write/delete flags so running store clients are never blocked. Game files are never edited, renamed, or deleted.
2. **In-process recording** (placing a proxy DLL beside a game executable or registering a Vulkan implicit layer targeting that executable): permitted **only when every condition below holds simultaneously**:
   - Exo Launcher's `AntiCheatCheck` classifies the game as having **no anti-cheat** (`noRecorder` is absent or `false`, and `antiCheatClass` is `"offline"` / `"noAntiCheat"`). Unknown, unreadable, truncated-walk, and "possibly Valve Anti-Cheat" games count as **having anti-cheat** and are refused. Riot Games titles (store `"Riot Client"`, paths containing `\Riot Games\`, or Riot executables) and all competitive PvP titles are unconditionally refused.
   - The player has explicitly consented to recording for that game (never turned on silently by default or by installation).
   - The recording session was initiated by Exo Launcher (`session: true` or explicit user opt-in recorded in Exo's consent store).
   - The engine's own independent read-only install-directory check finds zero anti-cheat markers and completes without unreadable folders, out-of-budget truncation, or symlink escapes.

### 3.1 Defence-in-depth invariants

- **Host + engine double check:** if either the host (`noRecorder: true` or `antiCheatClass` other than clean offline) OR the engine's own directory scan flags a game, recording is refused. Neither side can override a refusal from the other.
- **Zero-touch guarantee for refused games:** for any refused game, the engine must never create, modify, rename, or delete any file inside the game's install directory, must never open a handle to the game process, and must never register a Vulkan implicit layer or loader-settings entry targeting that game's executable.
- **Refused games still precompile from files:** refusing recording never blocks read-only shader archive discovery or out-of-process driver-cache warming (except Riot titles, which Exo Launcher omits from the shader library altogether).
- **Tracked cleanup for permitted sessions:** whenever a file is placed in a clean, consented game folder for a session, the engine records the exact file path and SHA-256 digest before launch and removes only files still matching that digest when the game exits (or on next service startup after a crash).
- **No risky bypasses:** the engine never offers "offline anti-cheat bypass" or "at your own risk" recording modes for anti-cheat games. `recorder.offline`, `recorder.startOffline`, `recorder.checkRisk`, and `recorder.startRisk` are permanently refused.

### 3.2 Anti-cheat markers to check locally

In addition to honouring Exo's `noRecorder` and `antiCheatClass` fields from `exo.library`, the engine performs a read-only filename/directory-name walk (bounded depth and entry count, without following reparse points/symlinks; hitting the bound or an unreadable folder marks the game `unknown`, which refuses recording) checking case-insensitive markers matching Exo Launcher's MIT `AntiCheatCheck` rules (`ExoLauncher\Services\AntiCheatCheck.cs` and `exo-rpc/src/anticheat.rs`):

- Easy Anti-Cheat (`EasyAntiCheat`, `EasyAntiCheat_EOS`, `start_protected_game.exe`, `*_EAC.exe`, `easyanticheat*`, `eac_launcher*`).
- BattlEye (`BattlEye`, `BEService*.exe`, `BELauncher.exe`, `BEClient*.dll`, `bedaisy*`, `*_BE.exe`).
- Riot Vanguard (`vgk.sys`, `vgc.exe`, `\Riot Games\` path segment, Riot client and game executables).
- EA Javelin (`EAAntiCheat*`), Ricochet (`randgrid*`, `cod.exe`, `ModernWarfare.exe`), Tencent ACE / TenProtect (`AntiCheatExpert`, `SGuard*`, `ACE-Base*`, `TenProtect`, `TesSafe.sys`), nProtect GameGuard (`GameGuard`, `nProtect`, `gameguard.des`), XIGNCODE3 (`XIGNCODE`, `*.xem`), HoYoverse (`HoYoKProtect.sys`, `mhyprot*`, `mhypbase*`), FACEIT, PunkBuster, NetEase (`NeacClient*`, `NeacSafe*`, `NEP2.dll`), NCGuard, Hyperion, Warden, and Valve Anti-Cheat (via host `noRecorder` / Steam appinfo).

## 4. Board honesty and progress reporting contract

The Exo UI shader board (`native-ui/crates/exo-ui/src/pc_ai.rs` and `pc_wp9_actions.rs`) relies directly on the engine's `state` and `progress` events to decide whether to show "Compiling", progress bars, queue order, or errors.

### 4.1 Hard honesty invariants

1. **No fake compiling state:** `app.status == "compiling"`, `queue.compiling == true`, and `game.compiling == true` may be emitted **only** while a real worker is actively executing a pipeline discovery, planning, materialization, or GPU driver compilation step for `queue.current.id`.
2. **Advancing progress requirement:** while `compiling` is true, the engine must emit `progress` or `state` events at most 4 times per second (coalesced at 250 ms) carrying real observed counters. If a compile finishes, fails, is stopped, or finds zero compilable pipelines, it must transition out of `compiling` immediately.
3. **No fake `ok` replies:** every method in [CONTRACT.md](../../shaders/engine/CONTRACT.md) must either execute the real operation or return a descriptive JSON error (such as `"not supported yet"` or `"no supported shaders found for <game>"`). No method may return `{"ok": true}` as a no-op stub.
4. **Strict validation:** `game.compile`, `queue.add`, `game.verify`, and `recorder.set` must fail with `"no game <id>"` when `<id>` is not in the library. `queue.start` on an empty queue must leave `queue.running: false`, `queue.compiling: false`, and `app.status: "idle"`. `game.verify` on a game with no completed compile must return an error, never `{"started": true}`.

### 4.2 Required progress and snapshot fields

Every `state` snapshot must populate the `CONTRACT.md` top-level structure (`rev`, `app`, `games`, `hidden`, `queue`, `settings`, `recorder`, `sharing`, `policy`, `manualFolders`).

While a job is active, `queue.current` (in both `state` and `progress` events) must include:

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | `string` | Library ID of the game currently being worked on |
| `name` | `string` | Display name of the game |
| `number` | `number` | `1` for the active item |
| `stage` | `string` | One of `"indexing"`, `"planning"`, `"materializing"`, `"warming"`, `"paused"`, `"done"`, `"failed"`, `"stopped"` |
| `stageText` | `string` | Plain-language label (for example `"Reading shaders"`, `"Compiling"`, `"Paused: game running"`) |
| `pipelinesFound` | `number` | Total candidate pipelines/shaders discovered in the current stage (also mirrored to `total` for existing board compatibility) |
| `pipelinesCompiled` | `number` | Pipelines successfully compiled into the driver cache so far (mirrored to `done`) |
| `pipelinesFailed` | `number` | Pipelines rejected or faulted by the driver (mirrored to `failed`) |
| `pipelinesSkipped` | `number` | Pipelines skipped (already cached, missing bytecode, or previously identified crash culprit; mirrored to `skipped`) |
| `bytesProcessed` | `number` | Cumulative archive or shader bytes read/processed in this run |
| `currentFile` | `string?` | Relative filename of the archive, shader library, or pipeline cache currently being read (basename or relative path only; never leak unrelated host paths) |
| `percent` | `number?` | `0.0..100.0` when `pipelinesFound > 0` and stage is deterministic; omitted when indeterminate |
| `perSecond` | `number?` | Rolling measured compile throughput (`pipelinesCompiled / elapsedSeconds`) |
| `timeLeftSeconds` | `number?` | Estimated remaining seconds once throughput is measured |

Each entry in `games` must include `id`, `name`, `store`, `installDir`, `exe`, `engine`, `engineFamily`, `api`, `status` (`"warmed" | "ready" | "needsRecording" | "stale" | "unsupported"`), `statusText`, `tone` (`"accent" | "primary" | "muted" | "warn"`), `queued`, `compiling`, `compilingSoon`, `percent` (only while `compiling == true`), `inAddAllReady`, `pipelines`, `cacheText`, `antiCheat`, `recorder` (including `canSet`, `on`, `refusal`), and `actions` (including `compile`, `compileText`).

## 5. Game discovery, engine-family detection, and API detection

### 5.1 Library sources

- **Primary source:** `exo.library` pushed by Exo Launcher (`{games: [{id, title, store, installDir, exe?, noRecorder?, antiCheatClass?}]}`). The service persists the latest list to `<dataDir>\exo-library.json` so it is available immediately on restart before the host re-syncs.
- **Standalone / safety-net store discovery (read-only):** when `scan` runs, the service may also discover games from standard local store metadata without modifying store files:
  - Steam: `HKCU\Software\Valve\Steam\SteamPath`, `steamapps\libraryfolders.vdf`, `steamapps\appmanifest_*.acf`.
  - Epic Games: `ProgramData\Epic\EpicGamesLauncher\Data\Manifests\*.item`, Epic v2 `installations.jsonl`, and Legendary `installed.json`.
  - GOG: `HKLM`/`HKCU` `SOFTWARE\GOG.com\Games\*` and `gogdl` `installed-games.json`.
  - Xbox / Microsoft Store: `.GamingRoot` library roots (`XboxGames`).
- **Deduplication:** one entry per canonical install directory. Host `exo.library` safety flags (`noRecorder`, `antiCheatClass`) always merge conservatively (stricter flag wins) onto any game sharing the same install directory.
- **Invalid folders:** reject root drives (`C:\`), system directories, and store library parents (`Program Files`, `steamapps\common`) in `exo.library` refusal output (`refused: [{id, title, problem}]`).

### 5.2 Executable selection

When `exo.library` omits `exe`, select the primary 64-bit PE game executable inside `installDir` by:

1. Ignoring crash handlers, uninstallers, installers, redistributables, and anti-cheat launchers (`unins*`, `CrashReport*`, `UE4Prereq*`, `VC_redist*`, `start_protected_game.exe`, `BEService*`, `*_EAC.exe`, `*_BE.exe`).
2. Preferring `<Project>\Binaries\Win64\*-Win64-Shipping.exe` for Unreal installs.
3. Preferring executables matching the install folder name or largest non-helper PE64 executable.

### 5.3 Engine-family classification

| Engine family | On-disk identification signals | Public reference |
| --- | --- | --- |
| Unreal 5 (`unreal`) | `<Project>\Content\Paks\*.utoc` + `*.ucas`, or `.pak` version `>= 11`, or `*-Win64-Shipping.exe` with UE5 version info | Unreal Engine Packaging / IoStore docs; CUE4Parse (Apache-2.0) |
| Unreal 4 (`unreal`) | `<Project>\Content\Paks\*.pak` (versions `<= 10`) or `Engine\Binaries\Win64\` UE4 layout | Unreal Engine Packaging docs; CUE4Parse (Apache-2.0) |
| Unity (`unity`) | `UnityPlayer.dll` beside `<Game>_Data\globalgamemanagers` or `<Game>_Data\data.unity3d` | Unity Manual: Standalone player file structure |
| Vulkan / Fossilize (`vulkan`) | `.foz` archives with magic `0x81 "FOSSILIZE"` in Steam `steamapps\shadercache\<appId>\fozpipelinesv6\` or game directory | ValveSoftware/Fossilize (MIT) |
| Source 2 (`source2`) | `*.vpk` archives (`0x55AA1234`) alongside `shaders_pc\` or `.vcs` shader packages | ValveResourceFormat / ValvePak (MIT) |
| DirectX generic (`generic`) | Loose `.cso`, `.dxil`, `.sodb`, `.psdb`, or D3D12/D3D11 imports without a recognized higher-level engine | Microsoft D3D12 / DXC docs |
| Unknown (`unknown`) | None of the above detected | — |

## 6. Before-first-play shader formats by engine family

All archive and shader readers open files strictly read-only (`FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`), validate every count and offset against file length before allocating memory (preventing OOM on corrupt or hostile headers), and bound total resident memory.

### 6.1 DirectX shader containers (DXBC and DXIL)

Every Windows DirectX 11 and DirectX 12 shader passed to the driver is wrapped in a DirectX Container (`DXBC` magic).

- **Header layout (32 bytes + offset table):**
  - `0x00..0x04`: FourCC `"DXBC"` (`0x43425844` little-endian).
  - `0x04..0x14`: 16-byte container digest.
  - `0x14..0x18`: container version (`u16 major = 1`, `u16 minor = 0`).
  - `0x18..0x1C`: `u32` total container size in bytes (must be `>= 32` and `<=` enclosing buffer).
  - `0x1C..0x20`: `u32` part count `N`.
  - `0x20..`: `N` little-endian `u32` offsets from the start of the container to each part.
- **Part header (8 bytes):** FourCC (`4 bytes`) + `u32` payload size, followed by payload bytes.
- **Parts needed for pipeline planning:**
  - `DXIL`: SM 6.x program header (word 0 encodes `(shaderKind << 16) | (major << 4) | minor`: `0=PS, 1=VS, 2=GS, 3=HS, 4=DS, 5=CS, 6=Lib, 13=MS, 14=AS`) followed by LLVM 3.7 bitcode.
  - `SHEX` / `SHDR`: SM 4.x / 5.x tokenized bytecode (word 0 encodes shader kind and version; declaration opcodes list CBV/SRV/UAV/sampler register bindings).
  - `ISGN` / `ISG1` and `OSGN` / `OSG1` / `OSG5` / `PSG1`: input, output, and mesh primitive signature elements (semantic name, semantic index, register, component mask, system-value type).
  - `PSV0`: Pipeline State Validation metadata for SM 6.x (runtime info, resource binding ranges by class/space/lower/upper, input interpolation modes, mesh/amplification payload sizes).
  - `RDAT`: Runtime Data for SM 6.x DXIL libraries (exported ray-tracing shader kinds, unmangled names, payload/attribute sizes, and resource bindings).
- **Content identity:** compute a deterministic digest (SHA-1 for cross-tool parity with D3D/UE hashes, plus optional BLAKE3 internally) over the exact `[0..ContainerSizeInBytes]` slice passed to Direct3D.
- **Public references:** LLVM DirectX Container Specification (`llvm/docs/DirectX/DXContainer.rst`, Apache-2.0 with LLVM exception); Microsoft `DirectXShaderCompiler` (`include/dxc/DxilContainer/DxilContainer.h`, `docs/DXIL.rst`, Apache-2.0 with LLVM exception / NCSA).

### 6.2 Unreal Engine 4 and 5 (highest-priority before-first-play target)

Unreal Engine games package compiled shaders before first launch in two standard container formats and up to three shader storage structures:

1. **Container layer — `.pak` and IoStore `.utoc`/`.ucas`:**
   - **`.pak` archives:** footer located at the end of the file (footer size varies by version 1–11), identified by `u32` magic `0x5A6F12E1`, followed by version, `u64 indexOffset`, `u64 indexSize`, 20-byte index SHA-1, encryption flag, and compression method names. Index entries map virtual paths to file offsets, compressed/uncompressed sizes, compression blocks (None, Zlib, Gzip, Oodle, Zstd, LZ4), and per-entry encryption flags.
   - **IoStore (`.utoc` + `.ucas`):** `.utoc` begins with 16-byte magic `"-==--==--==--==-"`, version `u32`, header size, entry count, compressed block count, compression method table, container flags (compressed/encrypted/indexed), chunk IDs (`FIoChunkId`), offset-and-length tables, compression block table, and optional directory index. Chunk bytes live in the companion `.ucas` (and `_sN.ucas` partition) files.
   - **Mount precedence:** patch archives (`*_P.pak` / `*_P.utoc`) override base archives for identical virtual paths.
   - **Encryption:** never ship or embed game AES keys. If archives are encrypted and unreadable without a key, report `needsAesKey: true` and accept user-supplied local 256-bit hex keys via `game.setAesKey`, verifying the key locally before storing it in `<dataDir>`.
   - **Public references:** Unreal Engine public Packaging & IoStore documentation (`dev.epicgames.com/documentation/en-us/unreal-engine/`); CUE4Parse (`github.com/FabianFG/CUE4Parse`, Apache-2.0 — Pak and IoStore readers may be ported with Apache-2.0 attribution).

2. **Shader bytecode libraries (`ShaderArchive-<Library>-<Platform>.ushaderbytecode`):**
   - Produced whenever a game cooks with `bShareMaterialShaderCode=True` (standard for modern UE4.25+ and UE5 titles).
   - Stored inside `.pak` or `.utoc`/`.ucas` (or as IoStore `ShaderCodeLibrary` chunks) under `<Project>/Content/`.
   - **Pak-era format (version 2):** header contains shader map hash table, shader hash table, shader map entries (`(shaderIndicesOffset, numShaders)`), shader code entries (`(offset, compressedSize, uncompressedSize, frequency)`), preload entries, and flat shader index array, followed immediately by compressed shader payloads.
   - **IoStore format (UE5):** header `.ushaderbytecode` (or `ShaderCodeLibrary` chunk) contains shader map hashes, shader hashes, shader-group chunk IO hashes, map entries, shader entries (`uncompressedOffsetInGroup`), group entries (`(shaderIndicesOffset, numShaders, compressedSize, uncompressedSize)`), and shader indices; each group's compressed bytes live in the referenced `.ucas` chunk.
   - **Decompressed payload:** each decompressed shader entry wraps a DirectX Container (`DXBC` header at a small prefix offset) plus an optional Unreal metadata trailer; locating the validated `DXBC` slice yields the exact bytecode passed to D3D12/D3D11.
   - **Inline fallback:** older UE4 games cooked with `bShareMaterialShaderCode=False` embed compressed shader code directly inside Material / Niagara / GlobalShaderCache packages; supporting `.ushaderbytecode` libraries covers the majority of modern UE titles first, with inline package extraction as a later milestone.
   - **Public references:** Unreal Engine public Shared Material Shader Code documentation; CUE4Parse `FShaderCodeArchive` / `FIoStoreShaderCodeArchive` (Apache-2.0).

3. **Bundled and local pipeline caches (`*.stable.upipelinecache`, `*.upipelinecache`):**
   - Shipped under `<Project>/Content/PipelineCaches/<Platform>/` (for example `Windows/<Project>_PCD3D_SM6.stable.upipelinecache`) and also written locally by Unreal under `%LOCALAPPDATA%\<Project>\Saved\*.upipelinecache`.
   - Identifies exact shader combinations (graphics VS/PS/GS/HS/DS/MS/AS, compute CS, ray tracing) by shader library hash plus graphics vertex declaration / state metadata, eliminating guesswork about which shaders pair together.
   - Header begins with little-endian `u64` magic `0x5049504543414348` (ASCII bytes `"HCACEPIP"` on disk), file format version `u32` (observed up to version `31` on disk), game version `u32`, platform byte, GUID, and `u64` TOC offset pointing to the TOC marker, ending with little-endian `u64` `0x454F462D4D41524B` (ASCII bytes `"KRAM-FOE"` on disk).
   - **Public references:** Unreal Engine public Bundled PSO Cache and PSO Precaching documentation; direct read-only inspection of local `.upipelinecache` files.

4. **Graphics API and platform selection:**
   - Determine whether the game targets `PCD3D_SM6` (D3D12), `PCD3D_SM5` (D3D11/D3D12), or Vulkan by inspecting shipped shader library platforms, public Unreal INI files (`DefaultEngine.ini`, `WindowsEngine.ini`, user `GameUserSettings.ini` under `%LOCALAPPDATA%\<Project>\Saved\Config\Windows\`), and Steam launch options (`-dx11`, `-dx12`, `-vulkan`).

### 6.3 Unity

- **Discovery:** `UnityPlayer.dll` alongside `<Name>_Data\globalgamemanagers` (or `data.unity3d`).
- **Shader storage:** serialized Unity asset files (`globalgamemanagers.assets`, `resources.assets`, `sharedassets*`, `level*`, `Resources/unity_builtin_extra`) and `UnityFS` AssetBundles (header magic `"UnityFS"`, LZ4 or LZMA compressed block streams) containing `Shader` (class ID 48) and `ComputeShader` (class ID 72) objects with embedded D3D11/DXBC subprogram blobs.
- **API detection:** read `BuildSettings` graphics API list, check user `Player.log` at `%USERPROFILE%\AppData\LocalLow\<Company>\<Product>\Player.log` (company/product from `<Name>_Data\app.info`), and honour `-force-d3d11`, `-force-d3d12`, `-force-vulkan` launch flags.
- **Warming note:** Unity D3D11 shader bytecode warms directly per stage through D3D11; Unity D3D12 builds root signatures dynamically at runtime, so D3D12 Unity titles require either root-signature discovery or safe opt-in recording (never on anti-cheat titles).
- **Public references:** Unity Manual (`Player.log`, Standalone command-line arguments, AssetBundles, Graphics APIs); MIT-licensed Unity asset format specifications (such as `UnityPy`).

### 6.4 Vulkan and Steam Fossilize

- **Discovery:** `.foz` archives starting with 10-byte magic `0x81 "FOSSILIZE"` and format version byte at offset 15, located under `<SteamLibrary>\steamapps\shadercache\<AppId>\fozpipelinesv6\*.foz` or inside a game's cache folder.
- **Warming:** replay valid `.foz` archives using `fossilize-replay` (MIT, `ValveSoftware/Fossilize`) or an in-process Rust Fossilize reader invoking `vkCreateGraphicsPipelines` / `vkCreateComputePipelines` on a real Vulkan device staged with the target application's cache identity / environment variables (`VK_EXT_pipeline_creation_cache_control` for cache-hit verification).
- **Public references:** `ValveSoftware/Fossilize` (MIT); Khronos Vulkan Specification (`VkPipelineCache`, `VK_EXT_pipeline_creation_cache_control`).

### 6.5 Source 2

- **Discovery:** `.vpk` directory archives (magic `0x55AA1234`, version 1 or 2) and compiled `.vcs` shader packages in `shaders_pc\` or inside VPKs.
- **Warming:** extract shader stages (DXBC/DXIL for D3D11/D3D12 or SPIR-V for Vulkan) per the MIT `ValveResourceFormat` specification; note that Valve's multiplayer Source 2 titles (Counter-Strike 2, Dota 2, Deadlock) carry VAC and therefore **never** allow in-process recording — only read-only file extraction and out-of-process driver cache warming (or Fossilize replay).
- **Public references:** `ValveResourceFormat/ValveResourceFormat` (MIT).

### 6.6 Microsoft Advanced Shader Delivery (ASD) and generic D3D12/D3D11

- **ASD (Windows 11 24H2+ / Agility SDK 1.619+):** detect existing `.sodb` / `.psdb` databases registered for installed games, and support compiling locally captured or synthesized State Object Databases into Precompiled Shader Databases via the documented Agility SDK / `D3D12StateObjectCompiler` / `ID3D12StateObjectDatabase1` and `ID3D12ShaderCacheSession1` APIs. Remove all Exo-created registrations cleanly on `--asd-remove-all` or `game.asdUndo`.
- **Public references:** Microsoft DirectX 12 Agility SDK & Advanced Shader Delivery documentation (`devblogs.microsoft.com/directx/`, `learn.microsoft.com/en-us/windows/win32/direct3d12/`).

## 7. Driver cache warming, staging, and verification

### 7.1 Why an isolated staged worker is mandatory

Windows GPU drivers partition their persistent disk shader caches by application identity (primarily the executable filename on NVIDIA/AMD/Intel, plus MSIX/AppX package identity for Xbox/Microsoft Store titles). Compiling PSOs inside `exo-shaders-service.exe` populates the cache bucket for `exo-shaders-service.exe` and produces **zero cache hits** when the game launches.

Therefore, every GPU warm run must:

1. Create a fresh temporary staging directory under `<dataDir>\stage\<run-id>\` (never inside the game's install folder).
2. Stage a small dedicated warm worker binary (`exo-shaders-warm.exe`) copied or hard-linked under the target game's exact executable filename (for example `<Game>-Win64-Shipping.exe`).
3. If the game ships a DirectX 12 Agility SDK (`D3D12\D3D12Core.dll` beside the game executable), stage a read-only copy beside the staged worker and export `D3D12SDKVersion` and `D3D12SDKPath` matching the game's runtime so SM 6.x features and pipeline stream subobjects match.
4. For packaged (Xbox / AppX) titles, launch the staged worker with the target package identity (AUMID) when supported, or explicitly report if package-identity warming is unavailable.
5. Never run a warm worker while its target game is running (drivers isolate concurrent processes of the same executable name into separate cache files).

### 7.2 Pipeline creation, isolation, and flushing

- Create pipelines across a bounded pool of worker threads (`below-normal` or `idle` priority) using `ID3D12Device2::CreatePipelineState` / `CreateGraphicsPipelineState` / `CreateComputePipelineState` / `CreateStateObject` (D3D12), `Create*Shader` + draw/dispatch (D3D11), or `vkCreate*Pipelines` (Vulkan).
- **Driver crash / TDR isolation:** if `Create*PipelineState` returns `DXGI_ERROR_DEVICE_REMOVED` or the staged worker exits abnormally, the parent service records the in-flight item range, restarts a fresh staged worker from the last committed index, isolates culprits one by one, skips confirmed crash culprits (recording them per driver version so retries skip them), and continues compiling the rest of the plan.
- **Graceful flush:** never call `TerminateProcess` during normal pause/stop. Signal a cooperative stop event so worker threads stop submitting new PSOs, release the D3D12/D3D11/Vulkan device cleanly, and allow background driver threads to flush serialized cache files to disk before exit.

### 7.3 Verifying that pipelines landed in the driver cache

"CreatePSO returned `S_OK`" is necessary but **not sufficient** proof that the game will get cache hits. Verification must establish two levels of evidence:

1. **Driver-cache persistence proof (out-of-process, no game launch required):**
   - Before and after a staged warm, inspect metadata (filenames, byte lengths, timestamps — never reading file contents) of the active vendor's shader cache directory. Confirm cache files were created or grew.
   - In a **second, fresh** staged worker process under the same executable filename (so no in-memory driver cache carries over), replay a bounded sample (for example 200–1,200 pipelines) and time each creation call. Compare median warm creation latency against cold creation latency (a cached pipeline typically returns in `< 5 ms`, versus `10–200+ ms` cold).
   - Report verified counts (`sampled`, `hitRate`, `coldMedianMs`, `warmMedianMs`) honestly.
2. **Game-key compatibility proof (`game.verify` and optional clean-game session diagnostics):**
   - Note that a staged warm always reads back what a staged warm wrote; if a game uses a different root signature, Agility SDK, Aftermath flag, or AMD AGS registration name, the game may still miss.
   - Surface honest verification verdicts (`helped`, `partly`, `missed`, `noData`) and mark `needsFirstLaunch: true` if verified diagnostics prove the warm did not reach the game on the current driver.

## 8. Optional opt-in recording (clean games only)

Before-first-play file extraction covers engines whose shader binaries and pipeline/root-signature layouts can be determined statically (starting with Unreal Engine, Fossilize/Vulkan, and D3D11). Recording adds value on top when:

- An engine builds D3D12 root signatures dynamically at runtime in ways not statically derivable.
- A GPU vendor caches pipelines keyed on full fixed-function state (rasterizer/blend/render-target/input-layout), where real gameplay recordings provide exact pipeline descriptors.
- A game uses runtime-generated shaders or linked ray-tracing state objects.

Recording rules:

- Strictly gated by Section 3 (zero anti-cheat + explicit player consent + Exo-started session + defence-in-depth engine verification).
- Implemented as an optional MIT-licensed D3D12/D3D11 pass-through COM proxy DLL (`exo-shaders-recorder.dll`) and/or a Vulkan implicit layer configured per-executable via Khronos `vk_loader_settings.json` (`HKCU\SOFTWARE\Khronos\Vulkan\LoaderSettings`).
- Stores recorded pipeline descriptors in `<dataDir>\games\<id>\` using content hashes for shaders already present in the install (avoiding gigabytes of duplicated shader bytes).
- On session exit (or next startup after crash), verifies and deletes every file placed in the game folder.

## 9. Scheduling, resource governance, driver updates, and cache management

### 9.1 Cooperative pause latency (`<= 50 ms`)

Every worker loop checks an atomic cancellation/pause flag before each pipeline submission and inside archive decompression loops. A dedicated monitor polls at `<= 10 ms` intervals (or listens to Win32 events) and trips the flag immediately when any trigger fires:

| Trigger | Condition | Required action |
| --- | --- | --- |
| User input (idle-mode compiles) | `GetLastInputInfo` idle time `< minIdleSecs` | Pause within `50 ms` |
| Game launch | Any installed library game process starts | Pause within `50 ms` (resume only after all library games exit, unless user explicitly pressed Resume) |
| GPU temperature | `> 78 °C` pause; `>= 80 °C` abort | Pause / abort within `50 ms` |
| Battery power | `GetSystemPowerStatus().ACLineStatus == 0` | Pause within `50 ms` |
| User control | `queue.pause` or `queue.stop` received on stdin | Pause / begin graceful stop within `50 ms` |

### 9.2 Thread and memory budgets

- Default compile threads: `max(1, logicalCores - max(1, logicalCores / 4))` at `BELOW_NORMAL_PRIORITY_CLASS`.
- Idle-boost threads (`queue.start {idle: true}`): `max(1, logicalCores - 1)`.
- Memory budget: `clamp(totalRamGB / 4, 4 GB, 16 GB)` default; `clamp(totalRamGB / 3, 6 GB, 24 GB)` idle-boost. Bound in-flight decompressed archive buffers and drop idle worker threads if private working set approaches the budget.

### 9.3 Driver cache inventory and management

- Enumerate standard Windows shader cache locations using directory metadata only (never opening/reading cache file contents, which perturbs LRU eviction timestamps; never traversing symlinks/junctions inside cache directories):
  - `%LOCALAPPDATA%\NVIDIA\DXCache`
  - `%LOCALAPPDATA%\NVIDIA\GLCache`
  - `%PROGRAMDATA%\NVIDIA Corporation\NV_Cache`
  - `%LOCALAPPDATA%\AMD\DxCache`
  - `%LOCALAPPDATA%\AMD\DxcCache`
  - `%LOCALAPPDATA%\AMD\VkCache`
  - `%USERPROFILE%\AppData\LocalLow\Intel\ShaderCache`
  - `%LOCALAPPDATA%\D3DSCache`
- Support `cache.inventory` (grouped by installed game, old driver, other vendor, unattributed) and `cache.freeOldDriver` (deletes only verified stale old-driver files while no compile or matching game runs, refusing symlink targets).
- Support `driver.setCacheLimit` on NVIDIA via NVAPI DRS (`PS_SHADERDISKCACHE_MAX_SIZE_ID = 0x00AC8497`) using an elevated helper only when requested by the user, and surface `app.cache.off` immediately if Shader Cache Size is set to `0` (Disabled).
- Support `driver.setCleanupGuard` by toggling `Autorun` (`0` vs prior saved value) under `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VolumeCaches\D3D Shader Cache` via an elevated helper, fully reversible.

### 9.4 Driver-update detection and re-warming

- Enumerate hardware DXGI adapters (`CreateDXGIFactory1`, ignoring `DXGI_ADAPTER_FLAG_SOFTWARE`), selecting the highest dedicated VRAM adapter (matching `exo-shaders` primary GPU selection).
- Persist `(adapterVendorId, adapterDeviceId, driverVersion, driverRaw)` in `<dataDir>\driver-state.json`.
- When the driver version changes, mark previously warmed games `stale` (`"Needs rebuilding"`), populate `app.driverStale`, and emit a `driverStale` notice. Never start compiling automatically on startup; wait for Exo Launcher's `ShaderRebuildWatch` (`docs/architecture/shader-rebuild.md`) or a user action to call `queue.add` / `queue.start`.

## 10. Independently verified per-game observations

Only facts verified from public non-GPL documentation or direct read-only inspection on Windows are listed here. Broader per-game coverage (fork overrides, custom encryption handling, or per-title quirks) must be discovered empirically by observation and documented with a non-GPL source before inclusion.

| Subject / game | Observable fact | Source |
| --- | --- | --- |
| Unreal Engine 5 cooked titles (general pattern) | Archives live under `<Project>\Content\Paks\*.pak`, `*.utoc`, `*.ucas`; bundled PSO caches under `<Project>\Content\PipelineCaches\<Platform>\*.stable.upipelinecache`; user PSO caches under `%LOCALAPPDATA%\<Project>\Saved\*_PCD3D_SM6.upipelinecache`. | Unreal Engine public docs; observed read-only on disk (`HellIsUs`, `MortalShell2`, `ProjectPBZ` under `%LOCALAPPDATA%\<Project>\Saved\`) |
| Unreal Engine 4 titles with local driver bytecode cache | Local D3D12 shader precache blobs appear under `%LOCALAPPDATA%\<Project>\Saved\D3DDriverByteCodeBlob_*.ushaderprecache` and `%LOCALAPPDATA%\<Project>\Saved\CollectedPSOs\*.upipelinecache`. | Unreal Engine public PSO docs; observed read-only on disk under `%LOCALAPPDATA%` |
| Unity standalone Windows games | `UnityPlayer.dll` sits beside `<Name>_Data\globalgamemanagers` and `<Name>_Data\app.info`; last graphics API appears in `%USERPROFILE%\AppData\LocalLow\<Company>\<Product>\Player.log`. | Unity Manual (public) |
| Steam Vulkan / Fossilize titles | Pre-cached `.foz` archives sit in `<SteamLibrary>\steamapps\shadercache\<AppId>\fozpipelinesv6\*.foz` with 10-byte magic `0x81 "FOSSILIZE"`. | `ValveSoftware/Fossilize` (MIT); Steam client on-disk structure |
| Source 2 titles (for example Deadlock, Counter-Strike 2, Dota 2) | Assets live in `*.vpk` archives and compiled shaders in `.vcs` files; Valve multiplayer Source 2 titles carry VAC and must never receive an in-process recorder. | `ValveResourceFormat` (MIT); Exo `AntiCheatCheck.cs` (MIT) |
| Riot Games titles (VALORANT, League of Legends) | Installed under `\Riot Games\` with Vanguard (`vgk.sys`, `vgc.exe`); permanently excluded from recording and omitted by Exo Launcher's shader library sync. | Exo `AGENTS.md` and `AntiCheatCheck.cs` (MIT) |

## 11. What I am not telling you and why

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

## 12. Public and permissive references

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
