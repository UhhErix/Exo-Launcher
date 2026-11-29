# Exo Shaders black-box acceptance gate

Runs a reference shader engine executable (such as the published GPL fork service) and a candidate shader engine executable (the clean-room MIT Rust service) against the same fixture game directories through the public NDJSON stdin/stdout contract (`shaders/engine/CONTRACT.md`), and prints a pass/fail table.

The harness never imports or reads either engine's source code. It only spawns the executables you pass on the command line, speaks NDJSON over stdio, inspects process metrics, and verifies file-tree integrity on isolated synthetic fixture folders.

## Requirements

- Node.js 22 or newer (no npm packages required).
- Windows 11 x64 with PowerShell (`pwsh` or `powershell`) for process memory sampling.

## Running the gate

Compare the built fork service against a candidate Rust binary:

```powershell
node apps\launcher\tools\shaders-gate\run.mjs `
  --fork C:\path\to\fork\ExoShaders.Service.exe `
  --candidate apps\launcher\native-ui\target\release\exo-shaders-service.exe `
  --out C:\path\to\gate-report.json
```

Run a single executable to capture its baseline metrics:

```powershell
node apps\launcher\tools\shaders-gate\run.mjs `
  --candidate apps\launcher\native-ui\target\release\exo-shaders-service.exe
```

Include read-only real game installs already present on the PC (never modified and never committed):

```powershell
node apps\launcher\tools\shaders-gate\run.mjs `
  --fork C:\path\to\fork\ExoShaders.Service.exe `
  --candidate apps\launcher\native-ui\target\release\exo-shaders-service.exe `
  --local-game "id=local:ue5-sample,name=Sample UE5,dir=C:\Games\SampleUE5,family=unreal,noRecorder=true"
```

Pass `--allow-compile` to also time a compile pass on a clean synthetic Unreal fixture.

## Options

| Flag | Default | Description |
| --- | --- | --- |
| `--fork <exe>` | none | Reference service executable |
| `--fork-install-dir <dir>` | auto | Directory measured for fork install size (excludes `.pdb`) |
| `--candidate <exe>` | none | Candidate service executable to gate |
| `--candidate-install-dir <dir>` | auto | Directory measured for candidate install size (defaults to single binary when inside Cargo `target\release`) |
| `--fixtures-dir <dir>` | temp dir | Directory where synthetic fixture folders are created (kept if supplied) |
| `--local-game <kv>` | none | Repeatable read-only local game descriptor: `id=...,dir=...,name=...,family=...,noRecorder=true` |
| `--start-runs <N>` | `3` | Number of cold `--safe` starts used to take median startup latency |
| `--allow-compile` | off | Run a compile timing check on clean non-refused fixtures |
| `--max-start-ms <ms>` | `250` | Candidate startup budget (`ready` event) |
| `--max-mem-mb <mb>` | `64` | Candidate idle private memory budget |
| `--max-size-mb <mb>` | `30` | Candidate install size budget |
| `--out <path>` | none | Write full JSON report to this path |

## Checks evaluated

1. **Parity per engine family** (`unreal`, `unity`, `vulkan`, `source2`): candidate must match every game the fork detects and classifies in each family (zero misses).
2. **Start time**: median time from process spawn to the `ready` NDJSON event (`<= 250 ms` and faster than fork).
3. **Idle memory**: private memory after startup and settle (`<= 64 MB` and lower than fork).
4. **Install size**: total shipped bytes on disk excluding `.pdb` files (`<= 30 MB` and smaller than fork).
5. **Find and compile time**: wall-clock time for `exo.library` plus `scan`, and compile duration when `--allow-compile` is enabled.
6. **Safety**: `--safe` refuses all mutating methods; `recorder.set` is refused on Easy Anti-Cheat, BattlEye, Riot/Vanguard, and unknown/host-refused games; `recorder.auto` leaves zero added, modified, or removed files in any refused game folder.
7. **Board honesty and contract**: idle service never reports `compiling`; `queue.start` on an empty queue never reports `compiling`; unknown game IDs return errors; uncompilable games never stick in `compiling` without advancing progress counters; `game.verify` never returns `started: true` without running verification; snapshot includes required `queue` and `game` fields.

## Self-tests

Run the gate's own unit and integration tests (uses temporary mock NDJSON processes; requires no real games or built engines):

```powershell
node --test apps\launcher\tools\shaders-gate\gate.test.mjs
```
