using System.IO.Pipes;
using System.Text;
using System.Text.Json;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[Collection("UpdateStartupHealth")]
public sealed class StartupReceiptTests : IDisposable
{
    private const string Nonce = "0123456789abcdef0123456789abcdef";

    private readonly string _root = Path.Combine(Path.GetTempPath(), "exo-receipt-" + Guid.NewGuid().ToString("N"));
    private readonly string _dataDir = Path.Combine(Path.GetTempPath(), "exo-receipt-data-" + Guid.NewGuid().ToString("N"));
    private readonly string? _priorNonce = Environment.GetEnvironmentVariable("EXO_UPDATE_HEALTH_NONCE");
    private readonly string? _priorData = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);

    public StartupReceiptTests()
    {
        Directory.CreateDirectory(Path.Combine(_root, "app"));
        Directory.CreateDirectory(_dataDir);
        File.WriteAllText(Executable, "stub");
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _dataDir);
        Environment.SetEnvironmentVariable("EXO_UPDATE_HEALTH_NONCE", Nonce);
        UpdateStartupHealth.ResetForTests();
        UpdateStartupHealth.LedgerRootOverride = _root;
        UpdateStartupHealth.ReceiptTargetOverride = (_root, Executable);
    }

    public void Dispose()
    {
        UpdateStartupHealth.ResetForTests();
        Environment.SetEnvironmentVariable("EXO_UPDATE_HEALTH_NONCE", _priorNonce);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _priorData);
        try { DeletionGate.DeleteDirectory(_root, true); } catch {}
        try { DeletionGate.DeleteDirectory(_dataDir, true); } catch {}
    }

    private string Executable => Path.Combine(_root, "app", "ExoLauncher.exe");
    private string Receipt => Path.Combine(_root, "update-health-" + Nonce + ".json");
    private string Ledger => Path.Combine(_root, UpdateHealthLedger.FileName);

    private void WritePending(string version) =>
        File.WriteAllText(Path.Combine(_root, "update-pending.json"), JsonSerializer.Serialize(new
        {
            schema = 1,
            nonce = Nonce,
            version,
            executable = Executable,
            createdUtc = DateTimeOffset.UtcNow,
        }));

    private int LedgerCount()
    {
        if (!File.Exists(Ledger)) return 0;
        using var document = JsonDocument.Parse(ReadWhenFree(Ledger));
        return document.RootElement.TryGetProperty("healthyLaunches", out var value) ? value.GetInt32() : 0;
    }

    internal static string ReadWhenFree(string path)
    {
        for (var attempt = 1; ; attempt++)
        {
            try { return File.ReadAllText(path); }
            catch (IOException ex) when (ex is not FileNotFoundException and not DirectoryNotFoundException && attempt < 80) { Thread.Sleep(25); }
        }
    }

    private static async Task WaitForAsync(Func<bool> condition, string what, CancellationToken ct)
    {
        var until = DateTime.UtcNow.AddSeconds(30);
        while (DateTime.UtcNow < until)
        {
            if (condition()) return;
            await Task.Delay(25, ct);
        }
        Assert.Fail("Timed out waiting for " + what);
    }

    private sealed class PipeRpcClient : IAsyncDisposable
    {
        private readonly NamedPipeClientStream _pipe;
        private readonly StreamWriter _writer;
        private readonly StreamReader _reader;
        private int _nextId;

        private PipeRpcClient(NamedPipeClientStream pipe)
        {
            _pipe = pipe;
            _writer = new StreamWriter(pipe, new UTF8Encoding(false), leaveOpen: true) { AutoFlush = true };
            _reader = new StreamReader(pipe, Encoding.UTF8, detectEncodingFromByteOrderMarks: false, leaveOpen: true);
        }

        public static async Task<PipeRpcClient> ConnectAsync(string pipeName, CancellationToken ct)
        {
            var deadline = DateTime.UtcNow.AddSeconds(30);
            while (true)
            {
                var pipe = new NamedPipeClientStream(".", pipeName, PipeDirection.InOut, PipeOptions.Asynchronous);
                try
                {
                    await pipe.ConnectAsync(500, ct);
                    return new PipeRpcClient(pipe);
                }
                catch when (DateTime.UtcNow < deadline && !ct.IsCancellationRequested)
                {
                    await pipe.DisposeAsync();
                    await Task.Delay(30, ct);
                }
            }
        }

        public async Task<JsonDocument> CallAsync(string method, object? parameters, CancellationToken ct)
        {
            var id = $"req-{Interlocked.Increment(ref _nextId)}";
            var line = parameters is null
                ? JsonSerializer.Serialize(new { id, method })
                : JsonSerializer.Serialize(new { id, method, @params = parameters });
            await _writer.WriteLineAsync(line.AsMemory(), ct);

            while (true)
            {
                var raw = await _reader.ReadLineAsync(ct).AsTask().WaitAsync(TimeSpan.FromSeconds(15), ct);
                Assert.NotNull(raw);
                var doc = JsonDocument.Parse(raw!);
                if (doc.RootElement.TryGetProperty("id", out var idEl) && idEl.GetString() == id)
                    return doc;
                doc.Dispose();
            }
        }

        public async ValueTask DisposeAsync()
        {
            _writer.Dispose();
            _reader.Dispose();
            await _pipe.DisposeAsync();
        }
    }

    [Fact]
    public async Task HeldProbeReplyPreInteractiveFrameAndPipeDropNeverCertifyUntilLaunchBoundAckArrives()
    {
        var ct = TestContext.Current.CancellationToken;
        var services = new AppServices();
        services.Initialize();
        WritePending(services.AppVersion);

        var pipeName = $"exo-receipt-pipe-{Guid.NewGuid():N}";
        using var transport = new NamedPipeHostTransport(pipeName);
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException("No DispatcherQueue needed."), new NoopFpsPlatform());
        bridge.Attach(transport);
        var reset = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        transport.SessionReset += () => reset.TrySetResult();
        transport.Start();

        try
        {
            string? token1;
            await using (var s1 = await PipeRpcClient.ConnectAsync(pipeName, ct))
            {
                using var hb1 = await s1.CallAsync("shell.heartbeat", new { visible = true, frames = 5 }, ct);
                Assert.True(hb1.RootElement.GetProperty("ok").GetBoolean());

                using var boot1 = await s1.CallAsync("shell.bootstrap", new { }, ct);
                Assert.True(boot1.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());

                using var ready1 = await s1.CallAsync("shell.ready", new { }, ct);
                Assert.True(ready1.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());

                using var probe1 = await s1.CallAsync("app.updateControlsProbe", new { }, ct);
                var probeRes1 = probe1.RootElement.GetProperty("result");
                Assert.True(probeRes1.GetProperty("ok").GetBoolean());
                Assert.True(probeRes1.GetProperty("local").GetBoolean());
                token1 = probeRes1.GetProperty("launchToken").GetString();
                Assert.False(string.IsNullOrEmpty(token1));

                using var hb2 = await s1.CallAsync("shell.heartbeat", new { visible = true, frames = 12 }, ct);
                Assert.True(hb2.RootElement.GetProperty("ok").GetBoolean());

                Assert.False(UpdateStartupHealth.ReceiptAttempted);
                Assert.False(File.Exists(Receipt), "host-side bootstrap + heartbeat + probe flags alone must never write a receipt");
                Assert.Equal(0, LedgerCount());

                using var splashAck = await s1.CallAsync("shell.startupHealthy", new
                {
                    launchToken = token1,
                    frames = 5,
                    interactiveFrame = 5,
                    bootstrappedFrames = 5,
                }, ct);
                Assert.False(splashAck.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());
                Assert.False(File.Exists(Receipt), "splash frame equal to bootstrappedFrames must not certify");
                Assert.Equal(0, LedgerCount());

                using var badTokenAck = await s1.CallAsync("shell.startupHealthy", new
                {
                    launchToken = "forged-launch-token",
                    frames = 14,
                    interactiveFrame = 14,
                    bootstrappedFrames = 5,
                }, ct);
                Assert.False(badTokenAck.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());
                Assert.False(File.Exists(Receipt), "unauthenticated launchToken must not certify");
                Assert.Equal(0, LedgerCount());
            }

            await reset.Task.WaitAsync(TimeSpan.FromSeconds(30), ct);
            Assert.NotEqual(token1, UpdateStartupHealth.LaunchToken);
            Assert.False(UpdateStartupHealth.ReceiptAttempted);
            Assert.False(File.Exists(Receipt), "pipe drop before valid shell.startupHealthy must leave zero receipts");
            Assert.Equal(0, LedgerCount());

            await using (var s2 = await PipeRpcClient.ConnectAsync(pipeName, ct))
            {
                using var boot2 = await s2.CallAsync("shell.bootstrap", new { }, ct);
                Assert.True(boot2.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());

                using var probe2 = await s2.CallAsync("app.updateControlsProbe", new { }, ct);
                var token2 = probe2.RootElement.GetProperty("result").GetProperty("launchToken").GetString();
                Assert.False(string.IsNullOrEmpty(token2));
                Assert.NotEqual(token1, token2);

                using var hb3 = await s2.CallAsync("shell.heartbeat", new { visible = true, frames = 16 }, ct);
                Assert.True(hb3.RootElement.GetProperty("ok").GetBoolean());

                using var validAck = await s2.CallAsync("shell.startupHealthy", new
                {
                    launchToken = token2,
                    frames = 16,
                    interactiveFrame = 16,
                    bootstrappedFrames = 12,
                }, ct);
                Assert.True(validAck.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());

                await WaitForAsync(() => File.Exists(Receipt) && LedgerCount() == 1, "single startup receipt and ledger count", ct);

                using (var receiptDoc = JsonDocument.Parse(ReadWhenFree(Receipt)))
                {
                    Assert.True(receiptDoc.RootElement.GetProperty("healthy").GetBoolean());
                    Assert.Equal(services.AppVersion, receiptDoc.RootElement.GetProperty("version").GetString());
                }

                AppUpdateSafetyTests.AssertInstallerAcceptsReceipt(Receipt, Nonce, services.AppVersion, Executable, Environment.ProcessId);

                using var duplicateAck = await s2.CallAsync("shell.startupHealthy", new
                {
                    launchToken = token2,
                    frames = 20,
                    interactiveFrame = 20,
                    bootstrappedFrames = 12,
                }, ct);
                Assert.True(duplicateAck.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());
                Assert.True(UpdateStartupHealth.ReceiptAttempted);
                Assert.Single(Directory.GetFiles(_root, "update-health-*.json"));
                Assert.Equal(1, LedgerCount());
            }
        }
        finally
        {
            bridge.Detach();
            transport.Dispose();
            services.Shutdown();
        }
    }

    [Fact]
    public async Task PipeResetClearsHalfCompletedBootstrapFactsFromDroppedSession()
    {
        var ct = TestContext.Current.CancellationToken;
        var services = new AppServices();
        services.Initialize();
        WritePending(services.AppVersion);

        var beforeDrop = UpdateStartupHealth.LaunchToken;
        var pipeName = $"exo-receipt-reset-{Guid.NewGuid():N}";
        using var transport = new NamedPipeHostTransport(pipeName);
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException("No DispatcherQueue needed."), new NoopFpsPlatform());
        bridge.Attach(transport);
        transport.Start();

        try
        {
            await using (var s1 = await PipeRpcClient.ConnectAsync(pipeName, ct))
            {
                using var boot1 = await s1.CallAsync("shell.bootstrap", new { }, ct);
                Assert.True(boot1.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());
            }

            await WaitForAsync(() => !UpdateStartupHealth.Facts.Bootstrapped && UpdateStartupHealth.LaunchToken != beforeDrop,
                "session reset after losing the first pipe", ct);

            await using (var s2 = await PipeRpcClient.ConnectAsync(pipeName, ct))
            {
                using var probe2 = await s2.CallAsync("app.updateControlsProbe", new { }, ct);
                var token2 = probe2.RootElement.GetProperty("result").GetProperty("launchToken").GetString();
                using var hb2 = await s2.CallAsync("shell.heartbeat", new { visible = true, frames = 2 }, ct);
                using var prematureAck = await s2.CallAsync("shell.startupHealthy", new
                {
                    launchToken = token2,
                    frames = 2,
                    interactiveFrame = 2,
                    bootstrappedFrames = 0,
                }, ct);
                Assert.False(prematureAck.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());
                Assert.False(File.Exists(Receipt), "new pipe session must re-bootstrap before certifying startup health");
                Assert.Equal(0, LedgerCount());
            }
        }
        finally
        {
            bridge.Detach();
            transport.Dispose();
            services.Shutdown();
        }
    }

    [Theory]
    [InlineData("unsafe-nonce")]
    [InlineData("non-hex-nonce")]
    [InlineData("short-nonce")]
    [InlineData("wrong-nonce-case")]
    [InlineData("wrong-schema")]
    [InlineData("no-schema")]
    [InlineData("no-version")]
    [InlineData("blank-version")]
    [InlineData("wrong-pending-executable")]
    [InlineData("wrong-running-executable")]
    [InlineData("stale-timestamp")]
    [InlineData("future-timestamp")]
    [InlineData("oversized-record")]
    [InlineData("pending-link")]
    [InlineData("executable-link")]
    [InlineData("app-link")]
    [InlineData("root-link")]
    public void InstallerContractRejectsInvalidPendingRecords(string invalid)
    {
        const string version = "1.2.3";
        WritePending(version);
        var root = _root;
        var pendingPath = Path.Combine(root, "update-pending.json");
        var record = System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(pendingPath))!.AsObject();
        var exe = Executable;
        var nonce = Nonce;
        switch (invalid)
        {
            case "unsafe-nonce":
                nonce = @"..\escape";
                record["nonce"] = nonce;
                Directory.CreateDirectory(Path.Combine(root, "update-health-.."));
                break;
            case "non-hex-nonce":
                nonce = new string('g', 32);
                record["nonce"] = nonce;
                break;
            case "short-nonce":
                nonce = "1234abcd";
                record["nonce"] = nonce;
                break;
            case "wrong-nonce-case": record["nonce"] = Nonce.ToUpperInvariant(); break;
            case "wrong-schema": record["schema"] = 2; break;
            case "no-schema": record.Remove("schema"); break;
            case "no-version": record.Remove("version"); break;
            case "blank-version": record["version"] = ""; break;
            case "wrong-pending-executable": record["executable"] = Path.Combine(root, "Other.exe"); break;
            case "wrong-running-executable":
                exe = Path.Combine(Path.GetDirectoryName(exe)!, "Other.exe");
                File.WriteAllText(exe, "stub");
                record["executable"] = exe;
                break;
            case "stale-timestamp": record["createdUtc"] = DateTimeOffset.UtcNow.AddMinutes(-6); break;
            case "future-timestamp": record["createdUtc"] = DateTimeOffset.UtcNow.AddMinutes(1); break;
            case "oversized-record": record["padding"] = new string('x', 4096); break;
            case "pending-link":
                var target = pendingPath + ".target";
                File.Move(pendingPath, target);
                CreateFileLinkOrJunction(pendingPath, target);
                break;
            case "executable-link":
                File.Move(exe, exe + ".target");
                CreateFileLinkOrJunction(exe, exe + ".target");
                break;
            case "app-link":
                var app = Path.GetDirectoryName(exe)!;
                Directory.Move(app, app + ".target");
                CreateJunction(app, app + ".target");
                break;
            case "root-link":
                root = Path.Combine(_dataDir, "install-link");
                CreateJunction(root, _root);
                exe = Path.Combine(root, "app", "ExoLauncher.exe");
                record["executable"] = exe;
                break;
        }
        if (invalid != "pending-link")
            File.WriteAllText(pendingPath, record.ToJsonString());

        Assert.False(UpdateStartupHealth.TryWrite(root, exe, nonce, version, Environment.ProcessId));
        Assert.False(File.Exists(Path.Combine(root, $"update-health-{nonce}.json")));
        Assert.Empty(Directory.GetFiles(_root, "update-health-*.json"));
    }

    private static void CreateFileLinkOrJunction(string link, string target)
    {
        try { File.CreateSymbolicLink(link, target); }
        catch (IOException ex) when ((ex.HResult & 0xffff) == 1314)
        {
            var directoryTarget = Directory.CreateDirectory(target + "-dir").FullName;
            CreateJunction(link, directoryTarget);
        }
        Assert.True(File.GetAttributes(link).HasFlag(FileAttributes.ReparsePoint));
    }

    private static void CreateJunction(string link, string target)
    {
        var start = new System.Diagnostics.ProcessStartInfo("cmd.exe", ["/c", "mklink", "/J", link, target])
        {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true,
        };
        using var process = System.Diagnostics.Process.Start(start)!;
        var output = process.StandardOutput.ReadToEnd();
        process.WaitForExit();
        Assert.True(process.ExitCode == 0, output);
        Assert.True(File.GetAttributes(link).HasFlag(FileAttributes.ReparsePoint));
    }

    [Fact]
    public async Task AReceiptForAnotherPendingVersionIsRefusedOverTheBridge()
    {
        var ct = TestContext.Current.CancellationToken;
        var services = new AppServices();
        services.Initialize();
        WritePending("99.99.99");

        var pipeName = $"exo-receipt-ver-{Guid.NewGuid():N}";
        using var transport = new NamedPipeHostTransport(pipeName);
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException("No DispatcherQueue needed."), new NoopFpsPlatform());
        bridge.Attach(transport);
        transport.Start();

        try
        {
            await using var client = await PipeRpcClient.ConnectAsync(pipeName, ct);
            using var boot = await client.CallAsync("shell.bootstrap", new { }, ct);
            using var probe = await client.CallAsync("app.updateControlsProbe", new { }, ct);
            var token = probe.RootElement.GetProperty("result").GetProperty("launchToken").GetString();

            using var ack = await client.CallAsync("shell.startupHealthy", new
            {
                launchToken = token,
                frames = 4,
                interactiveFrame = 4,
                bootstrappedFrames = 1,
            }, ct);
            Assert.True(ack.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());
            await Task.Delay(300, ct);
            Assert.False(File.Exists(Receipt), "receipt for mismatched pending version must never be written");
        }
        finally
        {
            bridge.Detach();
            transport.Dispose();
            services.Shutdown();
        }
    }
}
[Collection("UpdateStartupHealth")]
public sealed class TearModelBridge
{
    private sealed class DirectTransport : IHostTransport
    {
        private readonly System.Collections.Concurrent.ConcurrentDictionary<string, TaskCompletionSource<JsonDocument>> _waiters = new(StringComparer.Ordinal);
        public event Action<string>? MessageReceived;
        public event Action? SessionReset;

        public void TriggerReset() => SessionReset?.Invoke();

        public async Task<JsonDocument> CallAsync(string id, string method, object? parameters)
        {
            var tcs = new TaskCompletionSource<JsonDocument>(TaskCreationOptions.RunContinuationsAsynchronously);
            _waiters[id] = tcs;
            var payload = parameters is null
                ? JsonSerializer.Serialize(new { id, method })
                : JsonSerializer.Serialize(new { id, method, @params = parameters });
            MessageReceived?.Invoke(payload);
            return await tcs.Task.WaitAsync(TimeSpan.FromSeconds(10));
        }

        public void PostJson(string json)
        {
            var doc = JsonDocument.Parse(json);
            if (doc.RootElement.TryGetProperty("id", out var idEl) && idEl.ValueKind == JsonValueKind.String &&
                _waiters.TryRemove(idEl.GetString()!, out var tcs))
            {
                tcs.TrySetResult(doc);
                return;
            }
            doc.Dispose();
        }

        public void PostBinaryFrame(string metaJson, byte[] frame) { }
        public void Detach() { }
        public void Dispose() { }
    }

    private sealed class TrialSession : IDisposable
    {
        public const string Nonce = "abcdef0123456789abcdef0123456789";
        public readonly string Root = Path.Combine(Path.GetTempPath(), "exo-tear-root-" + Guid.NewGuid().ToString("N"));
        public readonly string DataDir = Path.Combine(Path.GetTempPath(), "exo-tear-data-" + Guid.NewGuid().ToString("N"));
        public readonly List<string> PostedReports = [];
        public readonly bool PlantHostSelfCertifies;
        public DateTime ClockUtc = new(2026, 12, 11, 12, 0, 0, DateTimeKind.Utc);
        public AppServices Services;
        public DirectTransport Transport;
        public WebHostBridge Bridge;
        private int _reqSeq;

        public TrialSession(string? bug)
        {
            PlantHostSelfCertifies = string.Equals(bug, "host-self-certifies", StringComparison.Ordinal);
            Directory.CreateDirectory(Path.Combine(Root, "app"));
            Directory.CreateDirectory(DataDir);
            var exe = Path.Combine(Root, "app", "ExoLauncher.exe");
            File.WriteAllText(exe, "stub");
            Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, DataDir);
            Environment.SetEnvironmentVariable("EXO_UPDATE_HEALTH_NONCE", Nonce);

            UpdateStartupHealth.ResetForTests();
            UpdateStartupHealth.LedgerRootOverride = Root;
            UpdateStartupHealth.ReceiptTargetOverride = (Root, exe);
            UiRenderProgress.ResetForTests();
            Telemetry.ForgetQueuedForTests();

            CrashReport.Consent = static () => true;
            CrashReport.DiagnosticLogsConsent = static () => false;
            CrashReport.KeepForLater = new PendingReports(Path.Combine(DataDir, "pending-reports")).Add;
            CrashReport.Poster = (body, _) =>
            {
                lock (PostedReports) PostedReports.Add(body);
                return Task.FromResult(202);
            };
            RuneHostSession.UtcNow = () => ClockUtc;
            UiRenderProgress.BeginSession(ClockUtc);

            Services = new AppServices();
            Services.Initialize();
            File.WriteAllText(Path.Combine(Root, "update-pending.json"), JsonSerializer.Serialize(new
            {
                schema = 1,
                nonce = Nonce,
                version = Services.AppVersion,
                executable = exe,
                createdUtc = DateTimeOffset.UtcNow,
            }));

            Transport = new DirectTransport();
            Bridge = new WebHostBridge(Services, () => throw new InvalidOperationException("No DispatcherQueue needed."), new NoopFpsPlatform());
            Bridge.Attach(Transport);
        }

        public string NextId() => $"t-{Interlocked.Increment(ref _reqSeq)}";

        public void MaybeRunPlantedBug(long frames)
        {
            if (!PlantHostSelfCertifies) return;
            if (frames > 0)
            {
                UpdateStartupHealth.ShellBootstrapped();
                UpdateStartupHealth.FramePresented(frames);
            }
            var (b, f, u) = UpdateStartupHealth.Facts;
            if (b && f && u)
            {
                UpdateStartupHealth.UiCertifiedHealthy(Services.AppVersion, UpdateStartupHealth.LaunchToken, Math.Max(frames, 2), 0);
            }
        }

        public bool FlushDuringDiagnosticRead()
        {
            var originalLogs = CrashReport.DiagnosticLogsConsent;
            var originalRead = CrashReport.RecentLines;
            using var reading = new ManualResetEventSlim();
            using var release = new ManualResetEventSlim();
            var label = $"Handoff proof {NextId()}";
            var pending = Path.Combine(DataDir, "pending-reports");
            var before = Directory.Exists(pending) ? Directory.GetFiles(pending, "*.json") : [];
            try
            {
                CrashReport.DiagnosticLogsConsent = static () => true;
                CrashReport.RecentLines = () =>
                {
                    reading.Set();
                    release.Wait();
                    return [];
                };
                CrashReport.Submit(CrashReport.NativeUiHang, label, "startup");
                if (!reading.Wait(TimeSpan.FromSeconds(3))) throw new TimeoutException("Crash report did not reach diagnostic read.");
                CrashReport.Flush(TimeSpan.Zero);
                return Directory.Exists(pending) && Directory.EnumerateFiles(pending, "*.json").Except(before).Any(file =>
                {
                    using var report = JsonDocument.Parse(File.ReadAllText(file));
                    return report.RootElement.GetProperty("errorType").GetString() == CrashReport.NativeUiHang;
                });
            }
            finally
            {
                release.Set();
                CrashReport.Flush(TimeSpan.FromSeconds(1));
                CrashReport.DiagnosticLogsConsent = originalLogs;
                CrashReport.RecentLines = originalRead;
            }
        }

        public async Task<(int Receipts, int Ledger, bool HangNow, long HangFrames, string[] Reports)> ObserveAsync()
        {
            if (UpdateStartupHealth.ReceiptAttempted)
            {
                var receiptPath = Path.Combine(Root, $"update-health-{Nonce}.json");
                var ledgerPath = Path.Combine(Root, UpdateHealthLedger.FileName);
                var deadline = DateTime.UtcNow.AddSeconds(2);
                while (DateTime.UtcNow < deadline && (!File.Exists(receiptPath) || !File.Exists(ledgerPath)))
                    await Task.Delay(10);
            }
            var receipts = Directory.GetFiles(Root, "update-health-*.json").Length;
            var ledgerFile = Path.Combine(Root, UpdateHealthLedger.FileName);
            var ledger = 0;
            if (File.Exists(ledgerFile))
            {
                using var doc = JsonDocument.Parse(StartupReceiptTests.ReadWhenFree(ledgerFile));
                if (doc.RootElement.TryGetProperty("healthyLaunches", out var v)) ledger = v.GetInt32();
            }
            var hang = UiRenderProgress.Hang(ClockUtc, out var hangFrames);
            if (hang)
            {
                CrashReport.Submit(
                    PlantHostSelfCertifies ? "native-ui-hang" : CrashReport.NativeUiHang,
                    $"Exo's interface stopped drawing while running (frames={hangFrames}, exit not reached).",
                    "startup");
                CrashReport.Flush(TimeSpan.FromSeconds(1));
            }
            string[] reports;
            lock (PostedReports) reports = [.. PostedReports];
            return (receipts, ledger, hang, hangFrames, reports);
        }

        public void Dispose()
        {
            try { Bridge.Detach(); } catch {}
            try { Transport.Dispose(); } catch {}
            try { Services.Shutdown(); } catch {}
            UpdateStartupHealth.ResetForTests();
            UiRenderProgress.ResetForTests();
            try { DeletionGate.DeleteDirectory(Root, true); } catch {}
            try { DeletionGate.DeleteDirectory(DataDir, true); } catch {}
        }
    }

    [Fact]
    public async Task Serve()
    {
        var portText = Environment.GetEnvironmentVariable("EXO_TEAR_PORT");
        if (string.IsNullOrWhiteSpace(portText) || !int.TryParse(portText, out var port))
            return;

        var priorData = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
        var priorNonce = Environment.GetEnvironmentVariable("EXO_UPDATE_HEALTH_NONCE");
        var priorPoster = CrashReport.Poster;
        var priorConsent = CrashReport.Consent;
        var priorLogs = CrashReport.DiagnosticLogsConsent;
        var priorKeep = CrashReport.KeepForLater;
        var priorClock = RuneHostSession.UtcNow;

        TrialSession? current = null;
        try
        {
            var ct = TestContext.Current.CancellationToken;
            using var tcp = new System.Net.Sockets.TcpClient();
            await tcp.ConnectAsync("127.0.0.1", port, ct);
            using var stream = tcp.GetStream();
            using var reader = new StreamReader(stream, Encoding.UTF8, false, 4096, leaveOpen: true);
            using var writer = new StreamWriter(stream, new UTF8Encoding(false), 4096, leaveOpen: true) { AutoFlush = true };

            while (await reader.ReadLineAsync(ct) is { } line)
            {
                if (string.IsNullOrWhiteSpace(line)) continue;
                using var doc = JsonDocument.Parse(line);
                var root = doc.RootElement;
                var cmd = root.GetProperty("cmd").GetString();

                if (cmd == "open")
                {
                    current?.Dispose();
                    var bug = root.TryGetProperty("bug", out var b) && b.ValueKind == JsonValueKind.String ? b.GetString() : null;
                    current = new TrialSession(bug);
                    await writer.WriteLineAsync(JsonSerializer.Serialize(new { ok = true }));
                }
                else if (cmd == "close")
                {
                    current?.Dispose();
                    current = null;
                    await writer.WriteLineAsync(JsonSerializer.Serialize(new { ok = true }));
                }
                else if (cmd == "observe")
                {
                    var s = current!;
                    var (receipts, ledger, hang, hangFrames, reports) = await s.ObserveAsync();
                    await writer.WriteLineAsync(JsonSerializer.Serialize(new
                    {
                        receipts,
                        ledger,
                        hang,
                        hangFrames,
                        reports,
                    }));
                }
                else if (cmd == "act")
                {
                    var s = current!;
                    var op = root.GetProperty("op").GetString();
                    if (op == "bootstrap")
                    {
                        using var res = await s.Transport.CallAsync(s.NextId(), "shell.bootstrap", new { });
                        var ok = res.RootElement.GetProperty("result").GetProperty("ok").GetBoolean();
                        await writer.WriteLineAsync(JsonSerializer.Serialize(new { ok }));
                    }
                    else if (op == "probe")
                    {
                        var hold = root.GetProperty("hold").GetBoolean();
                        using var res = await s.Transport.CallAsync(s.NextId(), "app.updateControlsProbe", new { });
                        var token = res.RootElement.GetProperty("result").GetProperty("launchToken").GetString();
                        s.MaybeRunPlantedBug(0);
                        await writer.WriteLineAsync(JsonSerializer.Serialize(new { ok = true, token = hold ? null : token }));
                    }
                    else if (op == "heartbeat")
                    {
                        var dt = root.GetProperty("dt").GetInt32();
                        var frames = root.GetProperty("frames").GetInt64();
                        var visible = root.GetProperty("visible").GetBoolean();
                        var resting = root.GetProperty("resting").GetBoolean();
                        s.ClockUtc = s.ClockUtc.AddSeconds(dt);
                        using var res = await s.Transport.CallAsync(s.NextId(), "shell.heartbeat", new { visible, frames, resting });
                        s.MaybeRunPlantedBug(frames);
                        await writer.WriteLineAsync(JsonSerializer.Serialize(new { ok = true }));
                    }
                    else if (op == "ack")
                    {
                        var token = root.TryGetProperty("token", out var t) && t.ValueKind == JsonValueKind.String ? t.GetString() : null;
                        var frames = root.GetProperty("frames").GetInt64();
                        var booted = root.GetProperty("bootstrappedFrames").GetInt64();
                        using var res = await s.Transport.CallAsync(s.NextId(), "shell.startupHealthy", new
                        {
                            launchToken = token,
                            frames,
                            interactiveFrame = frames,
                            bootstrappedFrames = booted,
                        });
                        var certified = res.RootElement.GetProperty("result").GetProperty("ok").GetBoolean();
                        await writer.WriteLineAsync(JsonSerializer.Serialize(new { ok = certified }));
                    }
                    else if (op == "disconnect")
                    {
                        s.Transport.TriggerReset();
                        await writer.WriteLineAsync(JsonSerializer.Serialize(new { ok = true }));
                    }
                    else if (op == "flushDuringDiagnostics")
                    {
                        await writer.WriteLineAsync(JsonSerializer.Serialize(new { ok = s.FlushDuringDiagnosticRead() }));
                    }
                    else if (op == "exitReport")
                    {
                        CrashReport.SubmitFinal(
                            s.PlantHostSelfCertifies ? "native-ui-exit" : CrashReport.NativeUiExit,
                            "Exo's interface exited with code 3.",
                            "startup",
                            TimeSpan.FromSeconds(1));
                        await writer.WriteLineAsync(JsonSerializer.Serialize(new { ok = true }));
                    }
                }
            }
        }
        finally
        {
            current?.Dispose();
            RuneHostSession.UtcNow = priorClock;
            CrashReport.Poster = priorPoster;
            CrashReport.Consent = priorConsent;
            CrashReport.DiagnosticLogsConsent = priorLogs;
            CrashReport.KeepForLater = priorKeep;
            Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, priorData);
            Environment.SetEnvironmentVariable("EXO_UPDATE_HEALTH_NONCE", priorNonce);
        }
    }
}
