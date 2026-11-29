# Exo Shaders: the SCSKiller 1.4.9 update

This is the record of taking SCSKiller v1.4.9 (`05205ef1f6c3914b1f1245d133ebc710e2d30b52`, 2026-11-21) into `shaders/`, written on 2026-11-28. It covers:

- what the release brings Exo Shaders;
- which Exo divergences went back to upstream's code, and which stay and why;
- what Exo Launcher could change in how it drives the engine;
- what has to be checked with a real game.

There are no commits after v1.4.9 on upstream's `main`: `origin/main` was `05205ef1` on 2026-11-28.

## First: the engine Exo Launcher 4.0.0 ships is not this one

Since 4.0.0 (`dc328fb0`, "add clean-room MIT Rust exo-shaders engine replacing GPL SCSKiller"), `tools/Build-Release.ps1` calls `tools/Build-ShadersEngine.ps1`. That script builds `native-ui/crates/exo-shaders` (the `exo-shaders-service` binary) and ships it as `addons\shaders\engine\ExoShaders.Service.exe`.

The C# engine in `shaders/` runs only when a copy is installed under `%LOCALAPPDATA%\ExoLauncher\addons\shaders`: `ShadersAddon.Root` prefers that folder. So nothing in this update reaches players until a release ships the GPL engine again. Read from the code; nothing was run:

- **The Rust engine compiles nothing.**
  - `queue.start` and `game.compile` only set flags (`native-ui/crates/exo-shaders/src/protocol.rs:328-363`). The compile code (`scheduler.rs`, `pso_dx12.rs`) is used only by `bench_main.rs`.
  - After one Compile, `compiling` stays true. The engine then never exits when idle (`protocol.rs:87-95`).
  - `GpuDriverUpdate.cs:144` waits for "Exo Shaders to finish compiling", which never happens. `ShadersHostService.RebuildStartAsync` gets stuck the same way.
- **Several methods only answer ok.** `driver.setCacheLimit`, `driver.setCleanupGuard`, `cache.freeOldDriver` and `asd.refresh` do nothing (`protocol.rs:390-396`). `game.verify` says it started and does nothing (`:364-371`).
- **Only 21 methods.** The Rust engine has 21 (`protocol.rs:403-425`), against the C# service's full `shaders/engine/CONTRACT.md`. Its snapshot lacks the per-game `statusText`, `tone`, `queued`, `compiling`, `percent` and `estimate` the boards read.
- **The board can't see the state it leaves.** The engine keeps that state under `%LOCALAPPDATA%\ExoShaders` (`service_main.rs:21-24`). The host reads `exo-snapshot.json` from `%LOCALAPPDATA%\SCSKiller` (`ScsKillerStatus.cs:32`, `ShadersAddon.cs:447`) and passes no data folder.
- **Anti-cheat holds.** The Rust engine never installs a recorder (`recorder.set` on is refused, `protocol.rs:379-389`) and refuses methods it doesn't know. It reads the host's `antiCheatClass` (`protocol.rs:15-27`) and makes it stricter with a marker scan of its own (`policy.rs:81-109`).
- **Licence and docs disagree with the build.**
  - `cloud/updates/addon-source.mjs` publishes `shaders/` as the GPL source of a binary that is built from the MIT crate.
  - `Build-ShadersEngine.ps1` copies the MIT licence beside it.
  - These still describe the shipped engine as the GPL fork: `AGENTS.md`, `ARCHITECTURE.md`, `THIRD_PARTY_NOTICES.md`, `README.md`, `BUILDING.md`, `PRIVACY.md` (its `%LOCALAPPDATA%\SCSKiller` data folder), `docs/HELP.md`, `docs/SUPPORT_MATRIX.md` and `shaders/README.md`.
  - The claim in `shaders/UPSTREAM.md` and `AGENTS.md` that Build-Release checks `ExoBuild.Enabled` in the shipped Core no longer holds. Only `shaders/engine/build/publish-service.ps1` does.

This is the open decision. Either ship the GPL engine again (`Build-ShadersEngine.ps1` back to `publish-service.ps1`), or finish the Rust engine. Then make the docs and source publishing say which engine ships.

## What upstream changed since 1.4.8 that helps Exo Shaders

One commit, `05205ef1` "SCSKiller v1.4.9": 15 files, +642/-59. None of it is Linux-only except `proxy/admit_posix.h` and `proxy/selftest_linux.cpp`.

- **Steam client beta: Steam games are no longer taken for anti-cheat games.**
  - The beta writes app info as 256 shards (`appcache/appinfo/appinfo_00..ff.vdf`) in place of `appinfo.vdf`. Core reads them (`Games/SteamSource.cs`: `Shards`, `Shard`, `AppInfoStamp`, `LegacyNewer`). So do `Vac.Apps`, `UnrealRhi.LaunchMenu` and `SteamSource.TypesOf`, and the recorder's own admission check (`proxy/admission.h` `shard_find`, `proxy/admit.h` `vac_of`).
  - Whichever source Steam wrote last decides. A damaged or incomplete set of shards yields to `appinfo.vdf`.
  - When Steam's app info exists but can't be read, a game named in it now counts as VAC (`Vac.cs`), as the proxy already did. That is stricter.
- **The right exe for more games.** Served game lists (`GameVerdicts.Served`, `GameExes.Served`) replace only the embedded entries of the ids they name. The embedded `game-exes.json` adds Red Dead Redemption 2 (`RDR2.exe`, not the Rockstar launcher) and FATAL FRAME II: Crimson Butterfly REMAKE and its demo. The served lists come from SCSKiller's servers, which `ExoBuild` blocks, so in Exo only the embedded part does anything.
- **NVIDIA: each game's own DXCache files.**
  - `NvidiaAppCache.HintKeys` derives the `.nvph` key from the exe file name: two MurmurHash3 variants of the lowercased name, measured on 621.14 and 621.24.
  - `ScsKiller.Cache.cs` (`NvidiaNameKeys`, `SharedNameNote`, `NameShared`) puts each game's files under the game in the cache inventory. `ScsKiller.DriverKeys` makes `game.clearCache` delete them.
  - A name another listed game also uses, or a generic one (`NvidiaAppCache.GenericName`: `game.exe`, `launcher.exe` and so on), is shown and never deleted.
- **Plainer message.** The damaged Steam manifest note no longer says to move the file (`ScsKiller.NotRecordedNote`).

Exo rebuilt the native files because `proxy/` changed (`shaders/engine/prebuilt/SOURCE.md`).

## Exo divergences: retired and kept

Diff of `shaders/` against pristine v1.4.9 after this PR, leaving out the folders Exo deliberately drops (`UPSTREAM.md`):

| | Files | Lines |
| --- | --- | --- |
| Upstream files Exo changes | 46 | +1,531 / -474 (`README.md` alone is +44/-203) |
| Of them, in `src/` and `proxy/` | 41, was 43 | +1,466 / -268, was +1,574 / -295 |
| Exo's own files | 219 | +74,628 (60,897 of it is `tests/`, which upstream doesn't publish; 9,341 is `engine/`) |

### Retired: upstream's code does the same

| Exo change | Upstream equivalent |
| --- | --- |
| `D3DSCache.ScanRows` (read a WAL 4 MB at a time) | `D3DSCache.ReadWal` in `App/GameCaches.cs`, 16 MB windows with 64 KB overlap since 1.4.2 |
| `CompileEstimate.Pool` | `ScsKiller.MeasuredRate`'s own body (the same sum) |
| Over-20 ms counters in the recorder log (`proxy.cpp` `note`) | Nothing reads that line; `GameDiagnostics` counts over-20 ms from `scskiller_creates.csv`, which upstream's proxy writes |
| Test-only WARP rule in `warm.cpp` `find_adapter` | Upstream's `named` check already picks the LUID's adapter |
| Second `SCSK_TEST_HOOKS` block in `proxy/CMakeLists.txt` | The same block upstream already has |
| `.gitignore`, root `THIRD-PARTY-NOTICES.md` | Upstream's files (plus Exo's `engine/out/` and prebuilt lines) |
| Comments and cosmetics: `NvidiaBackend` (2 comments), `ScsKiller` (unused using, `TraversalPrefix`, a moved line), `UnrealKeys`/`UnrealReader` doc comments, `[Out]` on `char[]` in three `CharSet.Unicode` imports, `Planner.cs`'s BOM | Upstream's text |

Also fixed, toward upstream:

- **Battle.net and Ubisoft Connect.** Exo's HKLM/HKCU reads had moved the catch around a whole registry view, so one bad entry dropped every later game with no log line. Upstream's per-entry `GameFiles.Skip` is back.
- **`StablePipelineCache.Describe`** no longer steals `Read`'s summary.
- **HardWatch** (Exo's own, in `proxy/warm_watch.h`) no longer ends a warm that has started replaying.
  - It counted finished items in the journal, which holds only D3D12 items. A D3D11 warm longer than 20 minutes would be ended, resumed and then failed.
  - Upstream's C# `StalledAfter` (600 s) already covers a stall after the start. The 30-minute limit before the start stays.

### Kept: what Exo has to build on

- **Must survive** (`shaders/UPSTREAM.md`):
  - `App/ExoBuild.cs` and `EXO_BUILD`, `RouteFailover.LocalOnly`.
  - `PolicyOwned` and `HostSkips`, `ExoConsent`/`RecordOnlyWithConsent`.
  - Exo's library sources (`ExoLibrarySource`, `AmazonSource`, and the Epic/Legendary, GOG, Battle.net, Ubisoft, EA and Xbox `ModifiableWindowsApps` additions). Upstream reads Legendary, Nile and Heroic only on Linux.
  - `PcIdle` (upstream only checks input for 2 min), local Advanced Shader Delivery (`Sodb`, `AsdTools`, `AsdInstaller`, `ScsKiller.LocalAsd`: nothing upstream builds a database), compile estimates (`CompileEstimate`, `RateFor`, `NextCompile`).
  - `game.verify` and `game.diagnostics`, and the pipeline-cache hit rates. Upstream's `HitCheck` is NVIDIA 621+ only and feeds server reports `ExoBuild` blocks.
- **Game support upstream lacks:**
  - Glacier 2 / RPKG (007 First Light).
  - Spider-Man's DSAR asset archives (`NixxesReader`), Sekiro (`FromSoftReader`), Unity zstd shader blobs.
  - Wuthering Waves' public Unreal key list (`PublicKeys`). Upstream's pinned downloads can't follow a list that changes.
  - A stored key that stopped opening the files falls through to a new scan (`UnrealKeys.Get`), and `PastMaxPath` handles paths past MAX_PATH.
- **Warming upstream doesn't do:**
  - The start watchdog with journal resume (`warm_watch.h`, `warm.cpp`, `warm_items.h`), and the start limit sized from the last db step (`MemoryRestarts.StartLimit`).
  - The memory-restart trigger by free RAM (`warm_memory.h`, `proxy.cpp` `warm_main`). Upstream's restarts with 2-5 GB free on a 16 GB PC.
  - The memory guard and the working-set trim while paused (`ProcessTree.Windows`), a clock that stops while paused, `RecentRate.Steady`, planner memoization.
- **D3DSCache handling upstream lacks:**
  - Earlier-driver databases deleted instead of folded (`EarlierDriver`, `WrittenSince`). Upstream's `OtherCompiler` covers only the waiting folder, after a warm.
  - Another program's folder whose db needs its WAL is never a doubt.
- **Riot never read.** Riot games are never read, planned, compiled or recorded. That is stricter than upstream, which treats them as `AntiCheat.Other` but still reads them.
- **Package bumps.** Microsoft.Bcl.Memory 11.0.0, ValvePak 7.2, Velopack 1.2.161 and Tmds stay: latest dependencies is the owner's rule. `engine/THIRD-PARTY-NOTICES.md` now names the shipped versions.
- **Anti-cheat guard kept on purpose.** `ReconcileLayerBeside`'s `!s.AnyAntiCheat` is redundant with `RecorderSkip`, but it stays: anti-cheat guards are never removed for diff size.

### Candidates not retired here (they change behaviour or the protocol)

| Change | Why it waits |
| --- | --- |
| `ShaderDelivery.Covers` makes a store-ASD game Unsupported | Upstream now compiles the rest of a delivered game (`warm.cpp` registers the delivery for the staged exe). Retiring it changes the service's Precompiled state and makes those games compile again. Measure first. |
| `D3DSCacheGone` and `D3DSCacheEmptiedAt` | Upstream's `D3DSCacheTrimmed` marks an emptied folder Stale too. Exo's only extras are All instead of Part after a refill, and no exemption when over the cache limit. Retiring changes three tests' expectations. |
| `AsdIdentity` (ETW ASDInit) | Logged only; nothing reads `rec.AsdIdentity`. Its removal touches the ETW session code. |
| `RecentRate.SteadyPerSecond` | Upstream's `WholePerSecond` does the same job. It reacts more slowly; `engine/.../Fmt.cs` would switch. |
| `TraversalFix.Applies` anti-cheat check | Could be upstream's file plus `!AnyAntiCheat` at Exo's two call sites (`GameView.cs`, `Methods.cs`). It moves `AlphaFourOneTests` checks. |
| CLI `ShaderCleanup` rewrite, `WriteEarlyResult` | Upstream's command serves `driver.setCleanupGuard`, but this is an elevated path: needs checking in the app. |
| Memory-restart backoff (`MemoryRestarts`) | Upstream has its own backoff. Re-measure on a 16 GB PC with upstream's backoff plus Exo's trigger first. |
| Exo's `sharing.*` code (`ExoSharing.cs`, `DismissCommunity`, `engine/.../Sharing.cs`) | The Exo build refuses every `sharing.*` call, so it can't be reached. Delete it in its own change. |

## Optimizations in how Exo Launcher drives the engine

None are done in this PR: the launcher drives the Rust engine today, so launcher changes for the C# engine can't be tested end to end. Follow-ups:

- **`SteamAppInfoNames.Files` (`Adapters/SteamAppInfoNames.cs:56-70`)** reads the shards whenever any exist. Upstream 1.4.9 reads `appinfo.vdf` when it was written in a later second than every shard (`SteamSource.LegacyNewer`; the proxy does the same).
  - After a player leaves the beta (Exo's own Steam Beta switch included), Exo would read stale shards. A game that has added VAC since would read "none" and disagree with the engine.
  - Taking upstream's rule (a tie goes to the shards) only makes Exo stricter. It changes the anti-cheat answer, so it goes in its own PR with a test of an `appinfo.vdf` 2 s newer. S.
- **`ShadersAddon.AtRest()` (`:443-453`)** parses `exo-snapshot.json` (up to 8 MB) on every status call from `ShadersHostService.cs:90` and `:142`. Cache it until the file changes. S.
- **`ShadersPageMethodsTests` (`:42-60`)** checks only the classic page's calls against `PageMethods`. Add the native board (`native-ui/crates/exo-ui/src/*.rs`). S, test only.
- **`NvidiaNameKeys()` (`shaders/src/SCSKiller.Core/App/ScsKiller.Cache.cs`)** loads every game's record. It runs twice per inventory read, per delete and per game in `DriverKeys`. Compute it once per read and offer it upstream. S.
- **Rust engine:** see the first section. Its data folder and the never-ending `compiling` block driver updates today.
- **`exo.library`'s `antiCheatClass`** is read by the Rust engine, not by the C# one. Keep sending it. Add it to `CONTRACT.md`'s `exo.library` fields, or say there that only the Rust engine reads it.

## New features the engine makes possible on the Exo AI shader board

`CONTRACT.md` already has `cache.inventory`, `cache.delete`, `game.caches` and `game.clearCache`. Neither board uses them: both call only `cache.freeOldDriver` (`pc_ai.rs:3379-3390`, `ShadersBoard.tsx:335`), and none of them is in `ShadersAddon.PageMethods`. Each item below needs the C# engine; the Rust one has none of these methods.

- **Cache size on each game (S).** The player sees how much shader cache a game holds, for example "1.2 GB". Files: `pc_actions.rs`, `pc_ai.rs` (`shader_poster_subtitle`, `shader_tile_view`), `ShadersBoard.tsx`. The per-game number counts only keys the engine learned; counting 1.4.9's name-matched NVIDIA files there too is an engine follow-up.
- **Clear one game's shader cache (M).** One action clears a game's driver cache, with the engine's own confirmation text (`game.caches`, then `game.clearCache`). On NVIDIA it now also takes that game's DXCache files, never ones a shared exe name uses.
  - Refuse `includeGameCache` host-side for games the anti-cheat answer doesn't allow, as `RecorderRefusal` does.
  - Add `game.clearCache` to `StartMethods`.
- **Free uninstalled games' caches (M).** One row, "Free 4.1 GB from uninstalled games" (`cache.inventory` when pressed, then `cache.delete {group: "uninstalled"}`). Never `all: true`. Re-read the inventory when the engine says the list changed.
- **Cache inventory sheet (L).** Every group (installed, uninstalled, old driver, old build, other GPU, unattributed) with delete per item. On NVIDIA, games' files sit under the game instead of "Other apps", and shared-name files are marked as kept.

## What must be checked in the running app with a real game

None of this was run: no installed app and no game in this PR. With the C# engine installed under `%LOCALAPPDATA%\ExoLauncher\addons\shaders`, and never with VALORANT, League or another anti-cheat game driven by an agent:

1. **Steam client beta on.**
   - A Steam game without anti-cheat lists as compilable, and the recorder's admission doesn't refuse it as VAC (the recorder log).
   - A VAC game still reads as VAC.
   - Then leave the beta. A game's answer should follow `appinfo.vdf` once Steam rewrites it.
2. **Red Dead Redemption 2** (Steam or Epic) compiles for `RDR2.exe`, not `PlayRDR2.exe`.
3. **NVIDIA cache inventory.** A compiled game's `.nvph` files list under that game, and Clear cache deletes them. A game named `game.exe` or similar keeps its files, with the shared-name note.
4. **A long DirectX 11 compile** (over 20 minutes, for example Counter-Strike 2 on AMD) runs to the end instead of failing with "no item finished for 20 min".
5. **Battle.net and Ubisoft Connect games** are all listed, also with an odd uninstall entry beside them.
6. **Local Advanced Shader Delivery.** Upstream's `D3DSCache.Lookup` skips only `SCSKiller-Warm-*` registrations, so it may take Exo's own local database registration (HKCU `...\ShaderCache\Exo`) for a store delivery. Watch for an ASD chip, `--asd-*` on the warm, or "the game's Advanced Shader Delivery changed" after it is undone.
7. **The shipped Rust engine.** After one Compile on the board, the engine stays "compiling" and a GPU driver update in Exo waits for it. This confirms the first section.
