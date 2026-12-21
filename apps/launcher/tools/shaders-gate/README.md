# Exo Shaders black-box acceptance gate

> **The subject is gone.** Exo Shaders and the gate adapter it was measured through (`exo-shaders-gate-adapter.exe`) were removed from this repository, so the paths in the examples below no longer exist and the harness has nothing to compare here. The harness and its own tests (`gate.test.mjs`, mock services) still run.

Compares Exo's clean-room MIT native in-launcher shader engine (invoked via its thin NDJSON test/gate adapter binary) against the built SCSKiller fork service (`ExoShaders.Service.exe`, used strictly as the black-box reference) over identical fixture game directories through `shaders/engine/CONTRACT.md`.

The harness never imports or reads either engine's source code. It only spawns the executables passed on the command line, speaks NDJSON over stdio, inspects process metrics, and verifies file-tree integrity on isolated synthetic fixture folders. The native engine is switched on in Exo Launcher only after the owner reviews the complete 13-capability progress summary table and manual real-game checks.

## Requirements

- Node.js 22 or newer (no npm packages required).
- Windows 11 x64 with PowerShell (`pwsh` or `powershell`) for process memory sampling.

## Per-capability progress tracker and summary mode

Capabilities live in [capabilities.json](capabilities.json) in exact implementation order.

List all 13 capabilities in order without spawning any engine:

```powershell
node apps\launcher\tools\shaders-gate\run.mjs --list-capabilities
```

Print the full 13-capability progress summary table (`Capability | Fork | Native | Pass/Fail`):

```powershell
node apps\launcher\tools\shaders-gate\run.mjs `
  --fork C:\path\to\fork\ExoShaders.Service.exe `
  --native apps\launcher\native-ui\target\release\exo-shaders-gate-adapter.exe `
  --summary `
  --out C:\path\to\progress-summary.json
```

Gate a single capability (prints detailed `Check | Fork | Native | Target | Pass/Fail` rows for that capability):

```powershell
node apps\launcher\tools\shaders-gate\run.mjs `
  --fork C:\path\to\fork\ExoShaders.Service.exe `
  --native apps\launcher\native-ui\target\release\exo-shaders-gate-adapter.exe `
  --capability driver-cache
```

Run the full all-checks table (default when `--capability` and `--summary` are omitted):

```powershell
node apps\launcher\tools\shaders-gate\run.mjs `
  --fork C:\path\to\fork\ExoShaders.Service.exe `
  --native apps\launcher\native-ui\target\release\exo-shaders-gate-adapter.exe `
  --out C:\path\to\gate-report.json
```

Include read-only real game installs already present on the PC (never modified and never committed):

```powershell
node apps\launcher\tools\shaders-gate\run.mjs `
  --fork C:\path\to\fork\ExoShaders.Service.exe `
  --native apps\launcher\native-ui\target\release\exo-shaders-gate-adapter.exe `
  --capability unreal-find `
  --local-game "id=local:ue5-sample,name=Sample UE5,dir=C:\Games\SampleUE5,family=unreal,noRecorder=true"
```

Pass `--allow-compile` to also time a compile pass on clean synthetic fixtures per engine family.

## Capabilities in implementation order

| Order | Capability ID | Scope |
| --- | --- | --- |
| 1 | `driver-cache` | Startup/memory/footprint budgets, GPU detection, `cache.inventory`, invalid input checks on `driver.setCacheLimit` / `driver.setCleanupGuard`, `--safe` refusal |
| 2 | `scheduling` | `queue.pause` / `resume` / `stop` control responsiveness (`<= 50 ms`), empty `queue.start` honesty, `CONTRACT.md` queue schema, `--safe` refusal |
| 3 | `verification` | `game.verify` refusal on uncompiled and unknown games, `game.verifyStop`, `--safe` refusal |
| 4 | `unreal-find` | Differential Unreal detection parity (0 misses vs fork), scan time, game schema honesty, read-only file inspection preserved on `fixture:anticheat-eac` |
| 5 | `unreal-compile` | Unreal compile readiness parity, compile contract honesty, `--safe` refusal, optional `--allow-compile` timing |
| 6 | `vulkan-find` | Differential Vulkan/Fossilize `.foz` detection parity (0 misses vs fork), scan time, game schema honesty |
| 7 | `vulkan-compile` | Vulkan/Fossilize compile readiness parity, compile honesty, `--safe` refusal, optional `--allow-compile` timing |
| 8 | `unity-find` | Differential Unity detection parity (0 misses vs fork), scan time, game schema honesty |
| 9 | `unity-compile` | Unity compile readiness parity, compile honesty, `--safe` refusal, optional `--allow-compile` timing |
| 10 | `source2-find` | Differential Source 2 `.vpk`/`.vcs` detection parity (0 misses vs fork), scan time, game schema honesty |
| 11 | `source2-compile` | Source 2 compile readiness parity, compile honesty, `--safe` refusal, optional `--allow-compile` timing |
| 12 | `asd` | `asd.refresh` implementation/OS gating, `game.asdUndo` validation, `--safe` refusal |
| 13 | `recording` | Anti-cheat refusals (`EAC`, `BattlEye`, `Riot/Vanguard`, `unknown`), permanent refusal of `recorder.offline`/`startOffline`/`checkRisk`/`startRisk`, SHA-256 zero-write verification in refused dirs, clean-game recording availability |

## Options

| Flag | Default | Description |
| --- | --- | --- |
| `--fork <exe>` | none | Reference SCSKiller fork service executable |
| `--fork-install-dir <dir>` | auto | Directory measured for fork footprint (excludes `.pdb`) |
| `--native <exe>` | none | Thin NDJSON test/gate adapter binary for the native MIT engine (`--candidate` accepted as alias) |
| `--native-install-dir <dir>` | auto | Directory measured for native payload footprint (`--candidate-install-dir` accepted as alias) |
| `--capability <id\|all\|summary>` | `all` | Gate a single capability ID from `capabilities.json`, `summary`, or `all` |
| `--summary` | off | Print the 13-row progress summary table (`Capability \| Fork \| Native \| Pass/Fail`) |
| `--list-capabilities` | off | Print all capability IDs in implementation order and exit `0` |
| `--capabilities <path>` | `capabilities.json` | Override the capabilities manifest file |
| `--fixtures-dir <dir>` | temp dir | Directory where synthetic fixture folders are created (kept if supplied) |
| `--local-game <kv>` | none | Repeatable read-only local game descriptor: `id=...,dir=...,name=...,family=...,noRecorder=true` |
| `--start-runs <N>` | `3` | Number of cold `--safe` starts used to take median startup latency |
| `--allow-compile` | off | Run compile timing checks on clean non-refused fixtures |
| `--max-start-ms <ms>` | `250` | Native startup budget (`ready` event) |
| `--max-snapshot-ms <ms>` | `350` | Native budget from process spawn to first `state` snapshot |
| `--max-mem-mb <mb>` | `64` | Native idle private memory budget |
| `--max-size-mb <mb>` | `30` | Native shipped footprint budget |
| `--max-control-ms <ms>` | `50` | Native scheduling control (`queue.pause`/`resume`/`stop`) latency budget |
| `--out <path>` | none | Write full JSON report to this path |

## Self-tests

Run the gate's own unit and integration tests (uses temporary mock NDJSON processes; requires no real games or built engines):

```powershell
node --test apps\launcher\tools\shaders-gate\gate.test.mjs
```
