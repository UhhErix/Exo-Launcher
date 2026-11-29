# .NET 11 in Exo

Exo moved from .NET 10 (SDK 10.0.404, runtime 10.0.15) to .NET 11 (SDK 11.0.100, runtime 11.0.0) on
November 29, 2026. This page says what the new runtime does for Exo, what Exo stopped carrying because .NET now
has it, what is left to try, and what to watch in the running app. The checklist for the next runtime is
`docs/RUNTIME_RELEASE_READINESS.md`.

Numbers here were measured on one PC (Ryzen 5 5600X, RTX 3070, Windows build 26300). Nothing here was measured in
the running app.

## What .NET 11 changes that helps Exo

- **Startup, JIT and ReadyToRun.** ReadyToRun code now targets x86-64-v3 (AVX2, BMI, FMA), so the precompiled
  code Exo starts with uses those instructions on most PCs. `Comparer<T>.Default` and `EqualityComparer<T>.Default`
  are specialized inside ReadyToRun images, so dictionary, set and sort code no longer falls back to the JIT at start.
  The JIT removes more bounds checks, devirtualizes generic virtual methods and folds constant string compares.
  [Runtime notes](https://learn.microsoft.com/dotnet/core/whats-new/dotnet-11/runtime).
- **The other side of ReadyToRun.** On a CPU without AVX2 (for example 8th to 10th generation Pentium Gold and
  Celeron, which Windows 11 supports) that precompiled code is rejected and those methods are compiled at start:
  Exo starts, more slowly. .NET 11 still needs x86-64-v2, which Windows 11 needs too.
  [Minimum hardware](https://learn.microsoft.com/dotnet/core/compatibility/jit/11/minimum-hardware-requirements).
- **Async.** The base libraries are compiled with runtime async, and a continuation with no `AsyncLocal` state no
  longer captures and restores the execution context. Exo's HTTP, stream and named-pipe awaits go through that code
  without any change in Exo.
- **Memory and GC.** Nothing changes for Exo's settings: workstation GC with `System.GC.ConserveMemory` 5 and
  `TieredPGO` off. DATAS applies to server GC only. The GC fix for PCs with several CPU groups comes for free.
- **Processes.** Redirected standard output and error use overlapped I/O on Windows (Exo reads exo-ui's stderr and
  the add-ons' NDJSON stdout). New: `ProcessStartInfo.KillOnParentExit` (Exo uses it, below), `StartSuspended`,
  `InheritedHandles`, `Process.TryGetProcessById`, `SafeProcessHandle` start, wait and open.
  [Process API](https://devblogs.microsoft.com/dotnet/process-api-improvements-in-dotnet-11/).
- **Compression.** Zstandard is in `System.IO.Compression` (`ZstandardEncoder`, `ZstandardDecoder`,
  `ZstandardStream`, dictionaries). [Libraries notes](https://learn.microsoft.com/dotnet/core/whats-new/dotnet-11/libraries).
- **Networking.** `DecompressionMethods.All` now includes `Zstandard`, so every Exo client built with `All` (about
  twenty handlers) also accepts zstd responses. Connection eviction and initial HTTP/2 concurrency can be set on
  `SocketsHttpHandler`; `DnsResolver` resolves typed DNS records.
- **JSON.** Unions, closed-hierarchy polymorphism, `[JsonInclude]` on non-public members, `JsonNamingPolicy.PascalCase`
  and `GetTypeInfo<T>()`. Exo's host still serializes by reflection (`JsonSerializerIsReflectionEnabledByDefault`);
  these make a move to source generation easier.
- **Timers.** `Environment.TickCount64` no longer counts time the PC slept, matching Windows' own waits.
  Exo reads it in about two hundred places, almost all short waits and timeouts.
  [Breaking change](https://learn.microsoft.com/dotnet/core/compatibility/core-libraries/11/environment-tickcount-windows-behavior).
- **C# 15.** Unions, `closed` hierarchies, collection expression arguments (`[with(StringComparer.Ordinal), ..]`),
  extension indexers, labeled `break` and `continue`. [C# 15](https://learn.microsoft.com/dotnet/csharp/whats-new/csharp-15).

## Retired in this change

- **ZstdSharp.Port.** `Services/AppFiles.cs` writes files.pack with `ZstandardEncoder` (level 19, as before) and
  verifies each file with `ZstandardDecoder`, stopping at the end of its one frame so bytes after it are still
  refused. The package left ExoLauncher, ExoLauncher.Host and tools/AppFiles, and `ZstdSharp.dll` (1,179,648 bytes)
  left the app folder. Same format: on `ExoLauncher.dll`, `exo-ui.exe` and `Microsoft.ui.xaml.dll` both libraries
  produce the same compressed sizes at level 19, and each decodes the other's output, so older Exo versions read
  new packs and the other way round.
- **exo-ui's kill-on-close job object.** `RuneHostSession` created a job object, set `KILL_ON_JOB_CLOSE` and assigned
  exo-ui to it after the process had started; that is `ProcessStartInfo.KillOnParentExit`, which assigns it at
  creation. The job object, three structs and four P/Invokes went.
- **The old SDK pin's leftovers.** `Run-ExoLauncher.ps1` looked for the same output folder three times and once in a
  `10.0.19041.0` folder no build makes.

Banned with the rest of the process rules (`BannedSymbols.txt`, Exo Capture's too): `SafeProcessHandle.Kill`,
`ProcessStartInfo.KillOnParentExit` (exo-ui is the one sanctioned use) and `Process.Run`, `RunAsync`,
`RunAndCaptureText` and `RunAndCaptureTextAsync`, which end the process on a timeout or a cancel.

## Kept, and why

- **`Process.Run` and `RunAndCaptureText`** would replace hand-written run-and-read code, but they end the process
  on a timeout, which Exo's rule forbids (only `ProcessTermination.Kill`, which refuses anti-cheat, may end one).
- **`Adapters/Cli/CliJobPriority.cs`** keeps its job object: it lowers Legendary's and gogdl's CPU and I/O priority,
  which no process API does.
- **`SYSLIB0057` in `AuthenticodeVerifier.cs` and `DlssSwapService.cs`**: `X509CertificateLoader` still has no way to
  read the signer from an Authenticode-signed file; `X509Certificate.CreateFromSignedFile` stays.
- **About forty `Process.GetProcessById` calls in a try** (`ProcessHelper`, `GameProcessRegistry` and others):
  `Process.TryGetProcessById` replaces the lookup, but each site also catches what reading the process throws. A
  follow-up, below.
- **CsWinRT1032 is off** (`Directory.Build.props`). CsWinRT 2.3.1, in the Windows SDK projection 10.0.26100.87 the
  .NET 11 SDK selects, warns on every collection expression typed as a read-only interface in a WinUI project:
  505 sites in 164 files of ExoLauncher and 1,446 in its tests. The warning is about passing such a collection
  across the WinRT ABI in an AOT or trimmed assembly; none of Exo's crosses it, and neither assembly is AOT or
  trimmed (`TrimMode` partial keeps ExoLauncher.dll whole). If Exo's own assembly is ever trimmed or compiled AOT,
  turn it back on and give those sites concrete types.
- **No manual Windows SDK targeting entries.** The old readiness note asked to review entries in
  `Directory.Build.props` for `10.0.28000.0`; there are none left (only `EnableWindowsTargeting`). The SDK chooses the
  projection itself, and `Microsoft.Windows.SDK.BuildTools` 10.0.28000.2957 stays for the build tools.
- **ExoLauncher.Host does not build**, on main as here: `HeadlessCaptureService.cs` and `RuneHostSession.cs` call
  `MainWindow` and `AchievementBanner` members the headless project leaves out (6 errors). It is not in
  `ExoLauncher.sln` or CI. It moved to `net11.0` with the rest; fixing or deleting it is its own change.

## Optimizations

Done here:

| | .NET 10 | .NET 11 |
| --- | --- | --- |
| Self-contained publish (AGENTS.md › Ship, clean) | 485 files, 199,575,349 bytes | 483 files, 205,300,837 bytes (+5,725,488) |
| `onnxruntime.dll` (1.31.1 to 1.32.0) | 17,253,728 | 20,602,168 (+3,348,440) |
| .NET runtime files in the app | | +3,303,168 (`System.Private.CoreLib` +1,126,400, `System.Text.Json` +634,880, `System.IO.Compression.Native` +451,624 with zstd, `clrjit` +321,496, `coreclr` +279,040) |
| `ZstdSharp.dll` | 1,179,648 | gone |
| `ExoLauncher.dll` (ReadyToRun) | 35,110,912 | 35,475,456 |
| Steam helper (Native AOT) | 3,026,944 bytes, 7.0 ms to print its usage | 3,164,160 bytes, 7.2 to 7.8 ms |
| Exo Capture (Native AOT) | 4,173,312 bytes | 4,219,392 bytes |
| `tools/AppFiles` start to usage (shared runtime, median of 27) | 27.4 ms | 26.8 ms |
| The same with `DOTNET_EnableAVX2=0` | 27.1 ms | 55.7 ms |
| ExoLauncher.Tests, 8,652 tests (Debug) | 3 min 8 s (another build was running) | 2 min 25 s |

`ExoLauncher.dll` and `Microsoft.WinUI.dll` both carry ReadyToRun code after the clean publish (the check E2E
`shell.precompiled` makes). The last row of AppFiles is the AVX2 cost in miniature: .NET 11's precompiled framework
code is rejected without AVX2 and the start doubles, where .NET 10's was unaffected. Exo starts far more code, so on
such a CPU expect a larger absolute cost; it has not been measured.

Follow-ups, each to be measured in the installed app:

- **Runtime async for Exo's own code**: `<Features>runtime-async=on</Features>` in the host. Fewer allocations per
  await and real frames in live stack traces (hang reports). Measure start, idle CPU and `tools\measure-memory.ps1`.
- **ReadyToRun instruction set and composite**: crossgen2 can target x86-64-v2 for Exo's own assemblies
  (`PublishReadyToRunCrossgen2ExtraArgs`), and a composite image (`PublishReadyToRunComposite`) recompiles the
  framework with them. Weigh the start on AVX2 PCs against the start on PCs without it, and the size.
- **`Process.TryGetProcessById`** at the forty lookups: no first-chance exception per vanished process in the
  polling loops.
- **`ProcessStartInfo.InheritedHandles`** for Exo Shaders and Exo Capture: each add-on gets its pipes and nothing
  else of Exo's.
- **Source-generated JSON for the host**, then trimming Exo's own assembly or Native AOT for the headless host
  (`RejectUnsupportedPublishAot` in `ExoLauncher.Host.csproj` waits on it).
- **Discord's gateway on `zstd-stream`** with `ZstandardDecoder` in place of `GatewayZlibInflater`.

## What players could get from it

- Discord connects with less data: the gateway's zstd stream is smaller than zlib's (small, about a day).
- Smaller updates: files.pack compressed against a dictionary trained on the previous release
  (`ZstandardDictionary`), so a changed file costs less to download (medium, a few days with the updater's checks).
- Lower idle CPU while a game runs: process lookups that no longer throw (small).
- A DNS check on the network page that compares this PC's resolver with public ones through `DnsResolver` (medium).
- Clearer hang and crash reports with runtime async's real call stacks (medium, needs the measurement above).

## Risks to check in the running app

- Start-up and the ReadyToRun check (`node tools\e2e\run.mjs`, `shell.precompiled`, `shell.log-clean`), and the memory
  measurement against 10.0's.
- Start-up on a CPU without AVX2 (or this PC with `DOTNET_EnableAVX2=0` in Exo's environment): slower, never failing.
- exo-ui closes with Exo on a normal quit, and goes when ExoLauncher.exe ends any other way. One difference: an exo-ui
  that hangs at quit used to be ended right after the 1.5-second wait; it now ends when the host process does.
- An in-app update end to end: files.pack read and verified by `ZstandardDecoder`.
- Voice noise suppression, Only My Voice and dictation load `onnxruntime.dll` 1.32.0 (`exo_voice_ml.dll` asks for ORT
  API 17, which 1.32 serves).
- HTTP clients now also accept zstd: store pages, Discord REST, covers, the update feed.
- Timers no longer count sleep: after the PC wakes, waits timed with `Environment.TickCount64` count only awake time.
- Stricter `Uri` parsing (IPv6 hosts, `UriBuilder.Host`) for links and store URLs; ZIP entries are checked against
  their CRC32 (`RiotDataExportImporter` reads a zip); float to small-integer casts saturate (Exo's sample conversions
  already clamp).
- The add-ons on .NET 11: Exo Shaders (scan, compile, the board), Exo Capture (record, replay, snip) and the Steam
  helper (install, update, uninstall).
- Windows 11 build 22000 is Exo's minimum, but .NET 11's support list starts at 24H2 for Windows 11 (it still lists
  Windows 10 1607 Enterprise, so the runtime runs there); only a run on 22000 shows it.
