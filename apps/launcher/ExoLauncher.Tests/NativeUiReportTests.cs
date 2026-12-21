using System.Diagnostics;
using System.Net;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class NativeUiReportTests
{
    private static readonly Regex ErrorTypeLine =
        new(@"const ERROR_TYPE = /(.+)/\s*$", RegexOptions.Multiline);

    private static readonly Regex SubmitCallPattern =
        new(@"CrashReport\.Submit(?:Final)?\s*\(\s*(?:(?:ExoLauncher\.Helpers\.)?CrashReport\.(?<const>[A-Za-z0-9_]+)|""(?<lit>[^""]*)"")",
            RegexOptions.Compiled | RegexOptions.CultureInvariant);

    private static Regex ServiceErrorType()
    {
        var source = File.ReadAllText(Repo.PathOf("cloud", "reports", "src", "validate.js"));
        var match = ErrorTypeLine.Match(source);
        Assert.True(match.Success, "validate.js no longer has a const ERROR_TYPE line");
        return new Regex(match.Groups[1].Value, RegexOptions.CultureInvariant);
    }

    private static IReadOnlySet<string> ScanSubmittedKindsInHostSource()
    {
        var constants = typeof(CrashReport)
            .GetFields(System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)
            .Where(f => f.FieldType == typeof(string) && f.IsLiteral)
            .ToDictionary(f => f.Name, f => (string)f.GetRawConstantValue()!, StringComparer.Ordinal);

        var found = new HashSet<string>(StringComparer.Ordinal);
        var hostDir = Repo.PathOf("ExoLauncher");
        foreach (var file in Directory.EnumerateFiles(hostDir, "*.cs", SearchOption.AllDirectories))
        {
            if (file.Contains($"{Path.DirectorySeparatorChar}bin{Path.DirectorySeparatorChar}", StringComparison.OrdinalIgnoreCase) ||
                file.Contains($"{Path.DirectorySeparatorChar}obj{Path.DirectorySeparatorChar}", StringComparison.OrdinalIgnoreCase))
                continue;
            var content = File.ReadAllText(file);
            foreach (Match m in SubmitCallPattern.Matches(content))
            {
                if (m.Groups["lit"].Success)
                {
                    found.Add(m.Groups["lit"].Value);
                }
                else if (m.Groups["const"].Success)
                {
                    var constName = m.Groups["const"].Value;
                    Assert.True(constants.TryGetValue(constName, out var resolved), $"Unresolved CrashReport constant {constName} in {file}");
                    found.Add(resolved!);
                }
            }
        }
        return found;
    }

    [Fact]
    public void EveryKindTheHostSubmitsPassesTheReceiversOwnPattern()
    {
        var pattern = ServiceErrorType();
        var inSource = ScanSubmittedKindsInHostSource();

        Assert.Contains("native_ui.exit", inSource);
        Assert.Contains("native_ui.hang", inSource);
        Assert.NotEmpty(CrashReport.SubmittedKinds);

        foreach (var kind in CrashReport.SubmittedKinds.Concat(inSource).Distinct(StringComparer.Ordinal))
        {
            Assert.Contains(kind, CrashReport.SubmittedKinds);
            Assert.True(pattern.IsMatch(kind), $"the report service refuses errorType '{kind}'");
        }

        Assert.DoesNotMatch(pattern, "native-ui-exit");
        Assert.DoesNotMatch(pattern, "native-ui-hang");
    }

    [Fact]
    public void SerializedReportsForEverySubmittedKindPassTheRealReceiverValidator()
    {
        var log = new[]
        {
            @"[2026-12-10T12:00:00.0000000Z] WARN UI: exo-ui.exe exited after reading C:\Users\Erix\Games\Elden Ring\d3d11.dll",
            "[2026-12-10T12:00:01.0000000Z] ERROR UI: pipe \\\\.\\pipe\\exo-launcher-rpc-1234 held token eyJhbG" + "ciOiJI" + "UzI1Ni" + "J9.eyJ" + "zdWIiO" + "iIxMjM" + "0NTY3O" + "DkwIn0" + ".abcde" + "fghijk" + "lmnopq" + "rstuvw" + "x for erix@example.com (76561198012345678)",
            "",
        };
        var reportText = AppLog.ReportFor("Exo's interface exited with code 3", "startup", log, DateTime.UtcNow,
            "0.1.0", "10.0.26300.0", "Erix", @"C:\Users\Erix");

        var bodies = new List<string>();
        foreach (var kind in CrashReport.SubmittedKinds)
        {
            var payload = CrashReport.Build("Exo's interface exited with code 3", reportText, "0.1.0", "10.0.26300.0",
                "Erix", @"C:\Users\Erix", "DESKTOP-K3J9", kind) with
            {
                InstallId = "5b0f3c9e-6a2d-4f7e-9c1b-2d8e4a7f0b13",
            };
            bodies.Add(CrashReport.ToJson(payload));
        }

        var validateUrl = new Uri(Repo.PathOf("cloud", "reports", "src", "validate.js")).AbsoluteUri;
        var batchJson = JsonSerializer.Serialize(bodies);
        var script = $$"""
            import { parseReport } from {{JsonSerializer.Serialize(validateUrl)}};
            const raw = JSON.parse(process.env.EXO_REPORT_BODIES);
            const types = [];
            for (const item of raw) {
              const parsed = parseReport(JSON.parse(item));
              types.push(parsed.errorType);
            }
            console.log(JSON.stringify(types));
            """;

        var psi = new ProcessStartInfo("node")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        };
        psi.ArgumentList.Add("--input-type=module");
        psi.ArgumentList.Add("-e");
        psi.ArgumentList.Add(script);
        psi.Environment["EXO_REPORT_BODIES"] = batchJson;

        using var proc = Process.Start(psi)!;
        var stdout = proc.StandardOutput.ReadToEnd();
        var stderr = proc.StandardError.ReadToEnd();
        Assert.True(proc.WaitForExit(15000), "node validate.js timed out");
        Assert.True(proc.ExitCode == 0, $"validate.js rejected serialized host report: {stderr}");

        var accepted = JsonSerializer.Deserialize<string[]>(stdout.Trim())!;
        Assert.Equal(CrashReport.SubmittedKinds, accepted);
    }
}

internal static class FakeNativeUiBinary
{
    private static readonly Lazy<string> BuiltPath = new(BuildOnce, LazyThreadSafetyMode.ExecutionAndPublication);

    public static string PathOnDisk => BuiltPath.Value;

    private static string BuildOnce()
    {
        var dir = Path.Combine(Path.GetTempPath(), "exo-fake-ui-bin");
        Directory.CreateDirectory(dir);
        var exe = Path.Combine(dir, $"fake-exo-ui-{Environment.ProcessId}.exe");
        if (File.Exists(exe)) return exe;

        var rs = Path.Combine(dir, $"fake_ui_{Environment.ProcessId}.rs");
        const string source = """
            use std::env;
            use std::fs::OpenOptions;
            use std::io::{BufRead, BufReader, Write};
            use std::path::Path;
            use std::ptr::null_mut;
            use std::thread;
            use std::time::{Duration, Instant};

            #[link(name = "user32")]
            unsafe extern "system" {
                fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32,
                    x: i32, y: i32, w: i32, h: i32, parent: isize, menu: isize, instance: isize,
                    param: *mut core::ffi::c_void) -> isize;
                fn DestroyWindow(window: isize) -> i32;
            }

            fn gated_ui(pipe: &str, dir: &Path, update: bool) -> i32 {
                let mut launches = OpenOptions::new().create(true).append(true).open(dir.join("launches")).unwrap();
                let first = launches.metadata().unwrap().len() == 0;
                writeln!(launches, "{}", std::process::id()).unwrap();
                drop(launches);
                let class: Vec<u16> = "STATIC".encode_utf16().chain(Some(0)).collect();
                let title: Vec<u16> = "Exo UI lifecycle test".encode_utf16().chain(Some(0)).collect();
                let window = unsafe {
                    CreateWindowExW(0, class.as_ptr(), title.as_ptr(), 0x10cf0000, 50, 50, 320, 180,
                        0, 0, 0, null_mut())
                };
                assert_ne!(window, 0);

                let mut connection = None;
                if update {
                    let full = format!(r"\\.\pipe\{pipe}");
                    let deadline = Instant::now() + Duration::from_secs(5);
                    let file = loop {
                        match OpenOptions::new().read(true).write(true).open(&full) {
                            Ok(file) => break file,
                            Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
                            Err(err) => panic!("connect: {err}"),
                        }
                    };
                    let mut reader = BufReader::new(file);
                    writeln!(reader.get_mut(), r#"{{"id":"bootstrap","method":"shell.bootstrap"}}"#).unwrap();
                    loop {
                        let mut line = String::new();
                        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                        if line.contains(r#""id":"bootstrap""#) {
                            assert!(line.contains(r#""ok":true"#));
                            break;
                        }
                    }
                    if first {
                        writeln!(reader.get_mut(), r#"{{"id":"install","method":"app.installUpdate"}}"#).unwrap();
                    }
                    connection = Some(reader);
                    std::fs::write(dir.join(if first { "first-boot" } else { "second-boot" }), "").unwrap();
                }

                let until = Instant::now() + Duration::from_secs(20);
                let exit = dir.join(if first { "exit-first" } else { "exit-second" });
                while !exit.is_file() && Instant::now() < until {
                    thread::sleep(Duration::from_millis(20));
                }
                unsafe { DestroyWindow(window); }
                drop(connection);
                if update {
                    if first { 7 } else { 0 }
                } else {
                    env::var("EXO_TEST_UI_EXIT").ok().and_then(|s| s.parse().ok()).unwrap_or(0)
                }
            }

            fn main() {
                let args: Vec<String> = env::args().collect();
                let mut pipe_name = String::new();
                let mut i = 1;
                while i + 1 < args.len() {
                    if args[i] == "--pipe" {
                        pipe_name = args[i + 1].clone();
                    }
                    i += 1;
                }
                let mode = env::var("EXO_TEST_UI_MODE").unwrap_or_else(|_| "crash".into());
                if let Ok(stderr_line) = env::var("EXO_TEST_UI_STDERR") {
                    if !stderr_line.is_empty() {
                        eprintln!("{stderr_line}");
                    }
                }
                if mode == "update_lifecycle" || mode == "gated_exit" {
                    let dir = env::var("EXO_TEST_UI_GATE_DIR").unwrap();
                    std::process::exit(gated_ui(&pipe_name, Path::new(&dir), mode == "update_lifecycle"));
                } else if mode == "hang_heartbeats" && !pipe_name.is_empty() {
                    let frames: i64 = env::var("EXO_TEST_UI_FRAMES").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
                    let run_ms: u64 = env::var("EXO_TEST_UI_RUN_MS").ok().and_then(|s| s.parse().ok()).unwrap_or(800);
                    let full = format!(r"\\.\pipe\{pipe_name}");
                    let deadline = Instant::now() + Duration::from_secs(3);
                    let mut stream = loop {
                        match OpenOptions::new().read(true).write(true).open(&full) {
                            Ok(f) => break Some(f),
                            Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
                            Err(_) => break None,
                        }
                    };
                    if let Some(ref mut f) = stream {
                        let started = Instant::now();
                        let mut id = 1u32;
                        while started.elapsed() < Duration::from_millis(run_ms) {
                            let msg = format!("{{\"id\":\"hb-{id}\",\"method\":\"shell.heartbeat\",\"params\":{{\"visible\":true,\"frames\":{frames}}}}}\n");
                            if f.write_all(msg.as_bytes()).is_err() {
                                break;
                            }
                            let _ = f.flush();
                            id += 1;
                            thread::sleep(Duration::from_millis(40));
                        }
                    }
                } else if let Ok(sleep_ms) = env::var("EXO_TEST_UI_SLEEP_MS") {
                    if let Ok(ms) = sleep_ms.parse::<u64>() {
                        thread::sleep(Duration::from_millis(ms));
                    }
                }
                let code: i32 = env::var("EXO_TEST_UI_EXIT").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
                std::process::exit(code);
            }
            """;
        File.WriteAllText(rs, source);

        var psi = new ProcessStartInfo("rustc")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardError = true,
            RedirectStandardOutput = true,
        };
        psi.ArgumentList.Add(rs);
        psi.ArgumentList.Add("-O");
        psi.ArgumentList.Add("-o");
        psi.ArgumentList.Add(exe);

        using var proc = Process.Start(psi)!;
        var err = proc.StandardError.ReadToEnd();
        Assert.True(proc.WaitForExit(30000) && proc.ExitCode == 0, $"rustc fake-exo-ui failed: {err}");
        return exe;
    }
}

[Collection("Telemetry")]
public sealed class RuneHostSessionReportAndLifecycleTests : IDisposable
{
    private readonly string? _priorData = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
    private readonly string? _priorMode = Environment.GetEnvironmentVariable("EXO_TEST_UI_MODE");
    private readonly string? _priorExit = Environment.GetEnvironmentVariable("EXO_TEST_UI_EXIT");
    private readonly string? _priorStderr = Environment.GetEnvironmentVariable("EXO_TEST_UI_STDERR");
    private readonly string? _priorFrames = Environment.GetEnvironmentVariable("EXO_TEST_UI_FRAMES");
    private readonly string? _priorRunMs = Environment.GetEnvironmentVariable("EXO_TEST_UI_RUN_MS");
    private readonly string? _priorSleepMs = Environment.GetEnvironmentVariable("EXO_TEST_UI_SLEEP_MS");
    private readonly string? _priorGateDir = Environment.GetEnvironmentVariable("EXO_TEST_UI_GATE_DIR");
    private readonly Func<IEnumerable<string>> _priorRecentLines = CrashReport.RecentLines;
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "exo-session-report-" + Guid.NewGuid().ToString("N"));
    private readonly Func<string, CancellationToken, Task<int>> _poster = CrashReport.Poster;
    private readonly Func<bool> _consent = CrashReport.Consent;
    private readonly Func<bool> _logsConsent = CrashReport.DiagnosticLogsConsent;
    private readonly Action<CrashReport.Payload> _keep = CrashReport.KeepForLater;
    private readonly Telemetry.FillRandom _random = Telemetry.RandomFill;
    private readonly TimeSpan _priorHangInterval = RuneHostSession.HangCheckInterval;
    private readonly Func<DateTime> _priorClock = RuneHostSession.UtcNow;

    public RuneHostSessionReportAndLifecycleTests()
    {
        Directory.CreateDirectory(_dir);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _dir);
        CrashReport.Consent = static () => true;
        CrashReport.DiagnosticLogsConsent = static () => true;
        CrashReport.KeepForLater = new PendingReports(Path.Combine(_dir, "pending-reports")).Add;
        Telemetry.ForgetQueuedForTests();
        UiRenderProgress.ResetForTests();
    }

    public void Dispose()
    {
        RuneHostSession.HangCheckInterval = _priorHangInterval;
        RuneHostSession.UtcNow = _priorClock;
        UiRenderProgress.ResetForTests();
        CrashReport.RecentLines = _priorRecentLines;
        CrashReport.Consent = _consent;
        CrashReport.DiagnosticLogsConsent = _logsConsent;
        CrashReport.Poster = _poster;
        CrashReport.KeepForLater = _keep;
        Telemetry.RandomFill = _random;
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _priorData);
        Environment.SetEnvironmentVariable("EXO_TEST_UI_MODE", _priorMode);
        Environment.SetEnvironmentVariable("EXO_TEST_UI_EXIT", _priorExit);
        Environment.SetEnvironmentVariable("EXO_TEST_UI_STDERR", _priorStderr);
        Environment.SetEnvironmentVariable("EXO_TEST_UI_FRAMES", _priorFrames);
        Environment.SetEnvironmentVariable("EXO_TEST_UI_RUN_MS", _priorRunMs);
        Environment.SetEnvironmentVariable("EXO_TEST_UI_SLEEP_MS", _priorSleepMs);
        Environment.SetEnvironmentVariable("EXO_TEST_UI_GATE_DIR", _priorGateDir);
        try { DeletionGate.DeleteDirectory(_dir, true); } catch {}
    }

    private string[] PendingFiles() =>
        Directory.Exists(Path.Combine(_dir, "pending-reports"))
            ? Directory.GetFiles(Path.Combine(_dir, "pending-reports"), "*.json")
            : [];

    [Fact]
    public void NonzeroUiExitPostsScrubbedNativeUiExitReportAndReturnsChildExitCode()
    {
        var posted = new List<string>();
        CrashReport.Poster = (body, _) =>
        {
            lock (posted) posted.Add(body);
            return Task.FromResult(202);
        };

        var jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijklmnopqrstuvwx";
        Environment.SetEnvironmentVariable("EXO_TEST_UI_MODE", "crash");
        Environment.SetEnvironmentVariable("EXO_TEST_UI_EXIT", "7");
        Environment.SetEnvironmentVariable("EXO_TEST_UI_STDERR", $@"panic reading C:\Users\Erix\Games\Portal\gpu.dll with {jwt}");

        var services = new AppServices();
        var pipeName = $"exo-exit-post-{Guid.NewGuid():N}";
        var code = RuneHostSession.Run(new RuneHostSession.Options(pipeName, SpawnUi: true, UiExecutableOverride: FakeNativeUiBinary.PathOnDisk), services, TestContext.Current.CancellationToken);

        Assert.Equal(7, code);
        var body = Assert.Single(posted);
        var parsed = JsonNode.Parse(body)!;
        Assert.Equal("native_ui.exit", parsed["errorType"]!.GetValue<string>());
        var excerpt = parsed["excerpt"]!.GetValue<string>();
        Assert.DoesNotContain(@"C:\Users\Erix", excerpt);
        Assert.DoesNotContain(jwt, excerpt);
        Assert.Empty(PendingFiles());
    }

    [Fact]
    public void NonzeroUiExitWithHungServerPersistsPendingReportWithinBoundedTwoSecondWindow()
    {
        CrashReport.Poster = async (_, ct) =>
        {
            await Task.Delay(Timeout.Infinite, ct);
            return 0;
        };

        Environment.SetEnvironmentVariable("EXO_TEST_UI_MODE", "crash");
        Environment.SetEnvironmentVariable("EXO_TEST_UI_EXIT", "9");
        Environment.SetEnvironmentVariable("EXO_TEST_UI_STDERR", "swapchain lost");

        var services = new AppServices();
        var pipeName = $"exo-exit-hangpost-{Guid.NewGuid():N}";
        var sw = Stopwatch.StartNew();
        var code = RuneHostSession.Run(new RuneHostSession.Options(pipeName, SpawnUi: true, UiExecutableOverride: FakeNativeUiBinary.PathOnDisk), services, TestContext.Current.CancellationToken);
        sw.Stop();

        Assert.Equal(9, code);
        Assert.True(sw.Elapsed < TimeSpan.FromSeconds(8), $"exit report flush must stay bounded ({sw.Elapsed})");
        var keptFile = Assert.Single(PendingFiles());
        var kept = JsonNode.Parse(File.ReadAllText(keptFile))!;
        Assert.Equal("native_ui.exit", kept["errorType"]!.GetValue<string>());
    }

    [Fact]
    public void NonzeroUiExitSendsAndPersistsNothingWhenConsentIsFalse()
    {
        var posted = false;
        CrashReport.Consent = static () => false;
        CrashReport.Poster = (_, _) =>
        {
            posted = true;
            return Task.FromResult(202);
        };

        Environment.SetEnvironmentVariable("EXO_TEST_UI_MODE", "crash");
        Environment.SetEnvironmentVariable("EXO_TEST_UI_EXIT", "5");
        Environment.SetEnvironmentVariable("EXO_TEST_UI_STDERR", "fatal error");

        var services = new AppServices();
        var pipeName = $"exo-exit-noconsent-{Guid.NewGuid():N}";
        var code = RuneHostSession.Run(new RuneHostSession.Options(pipeName, SpawnUi: true, UiExecutableOverride: FakeNativeUiBinary.PathOnDisk), services, TestContext.Current.CancellationToken);

        Assert.Equal(5, code);
        Assert.False(posted);
        Assert.Empty(PendingFiles());
    }

    [Theory]
    [InlineData(0)]
    [InlineData(1)]
    public void FrozenUiSendingRealHeartbeatsOnFrameZeroOrOneEmitsAndFlushesNativeUiHangReport(int stuckFrame)
    {
        var posted = new List<string>();
        var hangPosted = new ManualResetEventSlim(false);
        CrashReport.Poster = (body, _) =>
        {
            lock (posted) posted.Add(body);
            if (body.Contains("\"native_ui.hang\"", StringComparison.Ordinal))
                hangPosted.Set();
            return Task.FromResult(202);
        };

        var baseClock = new DateTime(2026, 12, 11, 12, 0, 0, DateTimeKind.Utc);
        var ticks = 0;
        RuneHostSession.HangCheckInterval = TimeSpan.FromMilliseconds(35);
        RuneHostSession.UtcNow = () =>
        {
            var step = Interlocked.Increment(ref ticks);
            return step <= 3 ? baseClock.AddSeconds(step) : baseClock.AddSeconds(105 + step);
        };

        Environment.SetEnvironmentVariable("EXO_TEST_UI_MODE", "hang_heartbeats");
        Environment.SetEnvironmentVariable("EXO_TEST_UI_FRAMES", stuckFrame.ToString());
        Environment.SetEnvironmentVariable("EXO_TEST_UI_RUN_MS", "550");
        Environment.SetEnvironmentVariable("EXO_TEST_UI_EXIT", "0");

        var services = new AppServices();
        var pipeName = $"exo-hang-f{stuckFrame}-{Guid.NewGuid():N}";
        var code = RuneHostSession.Run(new RuneHostSession.Options(pipeName, SpawnUi: true, UiExecutableOverride: FakeNativeUiBinary.PathOnDisk), services, TestContext.Current.CancellationToken);

        Assert.Equal(0, code);
        Assert.True(hangPosted.IsSet, $"expected native_ui.hang report when stuck at frame {stuckFrame}");
        List<string> snapshot;
        lock (posted) snapshot = [.. posted];
        var hangBody = Assert.Single(snapshot);
        var parsed = JsonNode.Parse(hangBody)!;
        Assert.Equal("native_ui.hang", parsed["errorType"]!.GetValue<string>());
        Assert.Contains("Error (app): native_ui.hang", parsed["excerpt"]!.GetValue<string>());
    }

    [Fact]
    public void QueuedHangReportStuckInFlightIsCancelledAndPersistedBeforeRuneHostSessionReturns()
    {
        var enteredPoster = new ManualResetEventSlim(false);
        CrashReport.Poster = async (_, ct) =>
        {
            enteredPoster.Set();
            await Task.Delay(Timeout.Infinite, ct);
            return 0;
        };

        CrashReport.Submit(CrashReport.NativeUiHang, "Exo's interface stopped drawing while running (frames=0, exit not reached).", "startup");
        Assert.True(enteredPoster.Wait(TimeSpan.FromSeconds(3), TestContext.Current.CancellationToken), "background drain worker must enter Poster");

        Environment.SetEnvironmentVariable("EXO_TEST_UI_MODE", "crash");
        Environment.SetEnvironmentVariable("EXO_TEST_UI_EXIT", "0");
        Environment.SetEnvironmentVariable("EXO_TEST_UI_STDERR", "");

        var services = new AppServices();
        var pipeName = $"exo-inflight-flush-{Guid.NewGuid():N}";
        var code = RuneHostSession.Run(new RuneHostSession.Options(pipeName, SpawnUi: true, UiExecutableOverride: FakeNativeUiBinary.PathOnDisk), services, TestContext.Current.CancellationToken);

        Assert.Equal(0, code);
        var keptFile = Assert.Single(PendingFiles());
        var kept = JsonNode.Parse(File.ReadAllText(keptFile))!;
        Assert.Equal("native_ui.hang", kept["errorType"]!.GetValue<string>());
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task ShutdownWaitsForADequeuedHangReportOrKeepsItWithoutWaitingForDiagnostics(bool keepAtDeadline)
    {
        var ct = TestContext.Current.CancellationToken;
        var readingLogs = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var releaseLogs = new ManualResetEventSlim();
        var posted = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);
        CrashReport.RecentLines = () =>
        {
            readingLogs.TrySetResult();
            releaseLogs.Wait(ct);
            return ["test diagnostic"];
        };
        CrashReport.Poster = (body, _) =>
        {
            posted.TrySetResult(body);
            return Task.FromResult(202);
        };

        Environment.SetEnvironmentVariable("EXO_TEST_UI_EXIT", keepAtDeadline ? "7" : "0");
        var session = StartGatedSession("gated_exit", new AppServices(), ct);
        try
        {
            await WaitUntilAsync(() => RuneHostSession.ActiveUiMainWindowHandle() != IntPtr.Zero, ct);
            CrashReport.Submit(CrashReport.NativeUiHang, "Exo's interface stopped drawing (frames=0).", "startup");
            await readingLogs.Task.WaitAsync(TimeSpan.FromSeconds(5), ct);

            var elapsed = Stopwatch.StartNew();
            File.WriteAllText(Path.Combine(_dir, "exit-first"), "");
            await WaitUntilAsync(() => RuneHostSession.ActiveUiMainWindowHandle() == IntPtr.Zero, ct);
            if (!keepAtDeadline)
            {
                Assert.NotSame(session, await Task.WhenAny(session, Task.Delay(250, ct)));
                releaseLogs.Set();
            }

            Assert.Equal(keepAtDeadline ? 7 : 0, await session.WaitAsync(TimeSpan.FromSeconds(5), ct));
            Assert.True(elapsed.Elapsed < TimeSpan.FromSeconds(4), $"shutdown took {elapsed.Elapsed}");
            if (keepAtDeadline)
            {
                Assert.False(posted.Task.IsCompleted);
                var kept = PendingFiles().Select(file => JsonNode.Parse(File.ReadAllText(file))!).ToArray();
                Assert.Equal(2, kept.Length);
                Assert.Contains(kept, report => report["errorType"]!.GetValue<string>() == CrashReport.NativeUiExit);
                var hang = Assert.Single(kept, report => report["errorType"]!.GetValue<string>() == CrashReport.NativeUiHang);
                Assert.Equal("app", hang["kind"]!.GetValue<string>());
                Assert.Null(hang["excerpt"]);
            }
            else
            {
                Assert.Contains(CrashReport.NativeUiHang, await posted.Task.WaitAsync(TimeSpan.FromSeconds(1), ct));
                Assert.Empty(PendingFiles());
            }
        }
        finally
        {
            releaseLogs.Set();
            File.WriteAllText(Path.Combine(_dir, "exit-first"), "");
            await session.WaitAsync(TimeSpan.FromSeconds(6), CancellationToken.None);
            CrashReport.Flush(TimeSpan.FromSeconds(1));
        }
    }

    [Fact]
    public async Task ChildCrashDuringRealFailedDownloadReturnsExactlyOneWindowAfterInstallReleasesGate()
    {
        var ct = TestContext.Current.CancellationToken;
        using var address = new HeldDownload();
#pragma warning disable RS0030
        using var http = new HttpClient(address);
#pragma warning restore RS0030
        var updater = new AppUpdateService(http, Path.Combine(_dir, "updates"), TimeProvider.System, cleanup: false)
        {
            FreeBytes = _ => long.MaxValue,
            AppFolderBytes = () => 1024,
            GameRunning = () => false,
        };
        CrashReport.Poster = static (_, _) => Task.FromResult(202);
        using var stopSession = CancellationTokenSource.CreateLinkedTokenSource(ct);
        var notified = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var session = StartGatedSession("update_lifecycle", new AppServices(updater), stopSession.Token, () =>
        {
            notified.TrySetResult();
            throw new InvalidOperationException("restart notification failed");
        });
        try
        {
            await address.Entered.Task.WaitAsync(TimeSpan.FromSeconds(10), ct);
            await WaitUntilAsync(() => RuneHostSession.ActiveUiMainWindowHandle() != IntPtr.Zero, ct);
            Assert.Equal(UpdateFlow.State.Downloading, updater.State);
            Assert.True(updater.Installing);

            var launches = Path.Combine(_dir, "launches");
            var initialPid = int.Parse(Assert.Single(File.ReadAllLines(launches)), System.Globalization.CultureInfo.InvariantCulture);
            using var initialUi = Process.GetProcessById(initialPid);
            File.WriteAllText(Path.Combine(_dir, "exit-first"), "");
            await initialUi.WaitForExitAsync(ct).WaitAsync(TimeSpan.FromSeconds(5), ct);
            Assert.Equal(7, initialUi.ExitCode);
            await notified.Task.WaitAsync(TimeSpan.FromSeconds(5), ct);
            Assert.Equal(IntPtr.Zero, RuneHostSession.ActiveUiMainWindowHandle());
            Assert.False(session.IsCompleted);
            Assert.True(updater.Installing);
            Assert.Single(File.ReadAllLines(launches));

            address.Fail.TrySetResult();
            await WaitUntilAsync(() => File.Exists(Path.Combine(_dir, "second-boot")) &&
                RuneHostSession.ActiveUiMainWindowHandle() != IntPtr.Zero, ct);
            Assert.Equal(UpdateFlow.State.Failed, updater.State);
            Assert.False(updater.Installing);
            Assert.False(session.IsCompleted);
            Assert.Equal(2, File.ReadAllLines(launches).Distinct().Count());
            File.WriteAllText(Path.Combine(_dir, "exit-second"), "");
            Assert.Equal(0, await session.WaitAsync(TimeSpan.FromSeconds(5), ct));
            Assert.Equal(2, File.ReadAllLines(launches).Length);
        }
        finally
        {
            address.Fail.TrySetResult();
            File.WriteAllText(Path.Combine(_dir, "exit-first"), "");
            File.WriteAllText(Path.Combine(_dir, "exit-second"), "");
            stopSession.Cancel();
            await session.WaitAsync(TimeSpan.FromSeconds(6), CancellationToken.None);
        }
    }

    private Task<int> StartGatedSession(string mode, AppServices services, CancellationToken stop, Action? notify = null)
    {
        Environment.SetEnvironmentVariable("EXO_TEST_UI_GATE_DIR", _dir);
        Environment.SetEnvironmentVariable("EXO_TEST_UI_MODE", mode);
        var exe = FakeNativeUiBinary.PathOnDisk;
        return Task.Run(() => RuneHostSession.Run(new RuneHostSession.Options($"exo-lifecycle-{Guid.NewGuid():N}", SpawnUi: true, UiExecutableOverride: exe) { RestartNotificationForTests = notify }, services, stop));
    }

    private static async Task WaitUntilAsync(Func<bool> predicate, CancellationToken ct)
    {
        var deadline = Stopwatch.StartNew();
        while (!predicate())
        {
            Assert.True(deadline.Elapsed < TimeSpan.FromSeconds(9), "timed out observing the native UI session");
            await Task.Delay(25, ct);
        }
    }

    private sealed class HeldDownload : HttpMessageHandler
    {
        internal TaskCompletionSource Entered { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);
        internal TaskCompletionSource Fail { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);

        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken ct)
        {
            var resource = request.RequestUri!.AbsolutePath;
            if (resource.EndsWith("/latest", StringComparison.Ordinal))
            {
                var release = JsonSerializer.Serialize(new
                {
                    app = "launcher", tag = "v99.1.2", epoch = AppUpdateService.CurrentReleaseEpoch,
                    checks = new { setup = new { size = 4096, sha256 = new string('a', 64) } },
                });
                return new HttpResponseMessage(HttpStatusCode.OK) { Content = new StringContent(release) };
            }
            if (!resource.EndsWith("/ExoLauncher-Setup.exe", StringComparison.Ordinal))
                return new HttpResponseMessage(HttpStatusCode.NotFound);

            Entered.TrySetResult();
            await Fail.Task.WaitAsync(ct);
            return new HttpResponseMessage(HttpStatusCode.ServiceUnavailable);
        }
    }
}
