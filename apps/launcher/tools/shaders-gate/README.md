# Exo Shaders black-box acceptance gate

Runs the shipped GPL fork service and the candidate clean-room MIT Rust service against the same fixture game directories through the public NDJSON stdin/stdout contract (`shaders/engine/CONTRACT.md`), and prints a pass/fail table — either for a single migration capability (`--capability <id>`), as the full migration summary table (`--summary`), or as the full replacement gate (`--capability all`).

The harness never imports or reads either engine's source code. It only spawns the executables you pass on the command line, speaks NDJSON over stdio, inspects process metrics, and verifies file-tree integrity on isolated synthetic fixture folders.

## Requirements

- Node.js 22 or newer (no npm packages required).
- Windows 11 x64 with PowerShell (`pwsh` or `powershell`) for process memory sampling.

## Per-capability and summary modes

Capabilities and their current router owner (`fork` vs `native`) live in [capabilities.json](capabilities.json) in exact migration order.

List all 13 capabilities in migration order without spawning any engine:

```powershell
node apps\launcher\tools\shaders-gate\run.mjs --list-capabilities
```

Gate a single capability (prints PASS/FAIL with Fork numbers beside Candidate numbers):

```powershell
node apps\launcher\tools\shaders-gate\run.mjs `
  --fork C:\path\to\fork\ExoShaders.Service.exe `
  --candidate apps\launcher\native-ui\target\release\exo-shaders-service.exe `
  --capability driver-cache
```

Print the full migration summary table (capability, who handles it today, Fork vs Candidate numbers, gate status across all 13 capabilities):

```powershell
node apps\launcher\tools\shaders-gate\run.mjs `
  --fork C:\path\to\fork\ExoShaders.Service.exe `
  --candidate apps\launcher\native-ui\target\release\exo-shaders-service.exe `
  --summary `
  --out C:\path\to\migration-summary.json
```

Run the full all-checks replacement table (default when `--capability` and `--summary` are omitted):

```powershell
node apps\launcher\tools\shaders-gate\run.mjs `
  --fork C:\path\to\fork\ExoShaders.Service.exe `
  --candidate apps\launcher\native-ui\target\release\exo-shaders-service.exe `
  --out C:\path\to\gate-report.json
```

Include read-only real game installs already present on the PC (never modified and never committed):

```powershell
node apps\launcher\tools\shaders-gate\run.mjs `
  --fork C:\path\to\fork\ExoShaders.Service.exe `
  --candidate apps\launcher\native-ui\target\release\exo-shaders-service.exe `
  --capability unreal-find `
  --local-game "id=local:ue5-sample,name=Sample UE5,dir=C:\Games\SampleUE5,family=unreal,noRecorder=true"
```

Pass `--allow-compile` to also time a compile pass on clean synthetic fixtures per engine family.

## Capabilities in migration order

| Order | Capability ID | Scope |
| --- | --- | --- |
| 1 | `driver-cache` | Startup/memory/install budgets, GPU detection, `cache.inventory`, invalid input checks on `driver.setCacheLimit` / `driver.setCleanupGuard`, `--safe` refusal |
| 2 | `scheduling` | `queue.pause` / `resume` / `stop` control responsiveness (`<= 50 ms`), empty `queue.start` honesty, `CONTRACT.md` queue schema, `--safe` refusal |
| 3 | `verification` | `game.verify` refusal on uncompiled and unknown games, `game.verifyStop`, `--safe` refusal |
| 4 | `unreal-find` | Differential Unreal detection parity (0 misses vs fork), scan time, read-only file inspection preserved on `fixture:anticheat-eac` |
| 5 | `unreal-compile` | Unreal compile readiness parity, compile contract honesty, `--safe` refusal, optional `--allow-compile` timing |
| 6 | `vulkan-find` | Differential Vulkan/Fossilize `.foz` detection parity (0 misses vs fork) and scan time |
| 7 | `vulkan-compile` | Vulkan/Fossilize compile readiness parity, compile honesty, `--safe` refusal, optional `--allow-compile` timing |
| 8 | `unity-find` | Differential Unity detection parity (0 misses vs fork) and scan time |
| 9 | `unity-compile` | Unity compile readiness parity, compile honesty, `--safe` refusal, optional `--allow-compile` timing |
| 10 | `source2-find` | Differential Source 2 `.vpk`/`.vcs` detection parity (0 misses vs fork) and scan time |
| 11 | `source2-compile` | Source 2 compile readiness parity, compile honesty, `--safe` refusal, optional `--allow-compile` timing |
| 12 | `asd` | `asd.refresh` implementation/OS gating, `game.asdUndo` validation, `--safe` refusal |
| 13 | `recording` | Anti-cheat refusals (`EAC`, `BattlEye`, `Riot/Vanguard`, `unknown`), permanent refusal of `recorder.offline`/`startOffline`/`checkRisk`/`startRisk`, SHA-256 zero-write verification in refused dirs, clean-game recording availability |

## Options

| Flag | Default | Description |
| --- | --- | --- |
| `--fork <exe>` | none | Reference service executable |
| `--fork-install-dir <dir>` | auto | Directory measured for fork install size (excludes `.pdb`) |
| `--candidate <exe>` | none | Candidate service executable to gate |
| `--candidate-install-dir <dir>` | auto | Directory measured for candidate install size (defaults to single binary when inside Cargo `target\release`) |
| `--capability <id\|all\|summary>` | `all` | Gate a single capability ID from `capabilities.json`, `summary`, or `all` |
| `--summary` | off | Print the 13-row migration table across all capabilities |
| `--list-capabilities` | off | Print all capability IDs and current `handledToday` owner, then exit `0` |
| `--capabilities <path>` | `capabilities.json` | Override the capabilities manifest file |
| `--fixtures-dir <dir>` | temp dir | Directory where synthetic fixture folders are created (kept if supplied) |
| `--local-game <kv>` | none | Repeatable read-only local game descriptor: `id=...,dir=...,name=...,family=...,noRecorder=true` |
| `--start-runs <N>` | `3` | Number of cold `--safe` starts used to take median startup latency |
| `--allow-compile` | off | Run compile timing checks on clean non-refused fixtures |
| `--max-start-ms <ms>` | `250` | Candidate startup budget (`ready` event) |
| `--max-snapshot-ms <ms>` | `350` | Candidate budget from process spawn to first `state` snapshot |
| `--max-mem-mb <mb>` | `64` | Candidate idle private memory budget |
| `--max-size-mb <mb>` | `30` | Candidate install size budget |
| `--max-control-ms <ms>` | `50` | Candidate scheduling control (`queue.pause`/`resume`/`stop`) latency budget |
| `--out <path>` | none | Write full JSON report to this path |

## Self-tests

Run the gate's own unit and integration tests (uses temporary mock NDJSON processes; requires no real games or built engines):

```powershell
node --test apps\launcher\tools\shaders-gate\gate.test.mjs
```
