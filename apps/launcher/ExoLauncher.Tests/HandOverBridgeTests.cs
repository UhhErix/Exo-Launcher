using System.Buffers.Binary;
using System.IO.Pipes;
using System.Reflection;
using System.Text;
using System.Text.Json;
using System.Threading.Channels;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[Collection("Telemetry")]
public sealed class HandOverBridgeTests
{
    private sealed class PipeClient : IDisposable
    {
        private readonly NamedPipeClientStream _client;
        private readonly StreamWriter _writer;
        private readonly StreamReader _reader;
        private readonly Channel<string> _lines = Channel.CreateUnbounded<string>();
        private Task<string>? _pendingRead;
        public string PipeName { get; }
        private PipeClient(string pipe, NamedPipeClientStream client)
        {
            PipeName = pipe;
            _client = client;
            _writer = new StreamWriter(client, new UTF8Encoding(false), leaveOpen: true) { AutoFlush = true };
            _reader = new StreamReader(client, Encoding.UTF8, detectEncodingFromByteOrderMarks: false, leaveOpen: true);
            _ = Task.Run(async () =>
            {
                try
                {
                    while (await _reader.ReadLineAsync() is { } line) _lines.Writer.TryWrite(line);
                }
                catch { }
                _lines.Writer.TryComplete();
            });
        }
        public static async Task<PipeClient> ConnectAsync(string pipe, CancellationToken ct)
        {
            var deadline = DateTime.UtcNow.AddSeconds(5);
            while (true)
            {
                var client = new NamedPipeClientStream(".", pipe, PipeDirection.InOut, PipeOptions.Asynchronous);
                try
                {
                    await client.ConnectAsync(300, ct);
                    return new PipeClient(pipe, client);
                }
                catch (Exception ex) when (ex is TimeoutException or IOException)
                {
                    client.Dispose();
                    if (DateTime.UtcNow > deadline) throw new TimeoutException("connect " + pipe);
                    await Task.Delay(20, ct);
                }
            }
        }
        public Task SendRawAsync(string line, CancellationToken ct) => _writer.WriteLineAsync(line.AsMemory(), ct);
        public async Task<string?> ReadLineAsync(TimeSpan timeout, CancellationToken ct)
        {
            try
            {
                _pendingRead ??= _lines.Reader.ReadAsync(ct).AsTask();
                var winner = await Task.WhenAny(_pendingRead, Task.Delay(timeout, ct));
                if (winner != _pendingRead) return null;
                var line = await _pendingRead;
                _pendingRead = null;
                return line;
            }
            catch (ChannelClosedException)
            {
                _pendingRead = null;
                return null;
            }
        }
        public async Task<string> RequestAsync(string id, string method, string paramsJson, CancellationToken ct)
        {
            await SendRawAsync($"{{\"version\":1,\"id\":\"{id}\",\"method\":\"{method}\",\"params\":{paramsJson}}}", ct);
            var deadline = DateTime.UtcNow.AddSeconds(5);
            while (DateTime.UtcNow < deadline)
            {
                var line = await ReadLineAsync(TimeSpan.FromSeconds(2), ct);
                if (line is null) break;
                using var doc = JsonDocument.Parse(line);
                if (doc.RootElement.TryGetProperty("id", out var idEl) && idEl.GetString() == id) return line;
            }
            throw new TimeoutException("reply to " + id);
        }
        public void Dispose()
        {
            _client.Dispose();
        }
    }

    private sealed class BridgeHarness : IDisposable
    {
        public AppServices Services { get; } = new();
        public WebHostBridge Bridge { get; }
        private readonly List<NamedPipeHostTransport> _transports = new();
        private readonly List<IDisposable> _clients = new();
        public BridgeHarness()
        {
            Bridge = new WebHostBridge(Services, () => throw new InvalidOperationException("No dispatcher needed."));
        }
        public async Task<PipeClient> AttachPrimaryAsync(CancellationToken ct)
        {
            var pipe = "exo-ho-p-" + Guid.NewGuid().ToString("N");
            var transport = new NamedPipeHostTransport(pipe);
            Bridge.Attach(transport);
            transport.Start();
            _transports.Add(transport);
            var client = await PipeClient.ConnectAsync(pipe, ct);
            _clients.Add(client);
            return client;
        }
        public async Task<PipeClient> AttachSecondaryAsync(CancellationToken ct)
        {
            var pipe = "exo-ho-c-" + Guid.NewGuid().ToString("N");
            var transport = new NamedPipeHostTransport(pipe);
            Bridge.AttachSecondary(transport);
            transport.Start();
            _transports.Add(transport);
            var client = await PipeClient.ConnectAsync(pipe, ct);
            _clients.Add(client);
            return client;
        }
        public void Dispose()
        {
            try { Bridge.Detach(); } catch { }
            foreach (var client in _clients) { try { client.Dispose(); } catch { } }
            foreach (var transport in _transports) { try { transport.Detach(); } catch { } }
        }
    }

    private static string Snapshot() => "{\"version\":1,\"room\":\"Library\"}";
    private static string HostHash => "0x" + ExoWireSchema.SchemaHash.ToString("x16", System.Globalization.CultureInfo.InvariantCulture);

    private static byte[] BuildHelloFrame(ulong schemaHash, ushort flags)
    {
        var buf = new byte[ExoWireCodec.HeaderLen + ExoWireCodec.HelloPayloadLen];
        var hdr = new ExoWireFrameHeader(ExoWireCodec.WireVersion, ExoWireFrameKind.Hello, 0, 0, ExoWireCodec.HelloPayloadLen);
        hdr.WriteTo(buf);
        buf[ExoWireCodec.HeaderLen] = ExoWireCodec.WireVersion;
        buf[ExoWireCodec.HeaderLen + 1] = ExoWireCodec.WireVersion;
        BinaryPrimitives.WriteUInt16LittleEndian(buf.AsSpan(ExoWireCodec.HeaderLen + 2), flags);
        BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(ExoWireCodec.HeaderLen + 4), ExoWireCodec.MaxFrameBytes);
        BinaryPrimitives.WriteUInt64LittleEndian(buf.AsSpan(ExoWireCodec.HeaderLen + 8), schemaHash);
        return buf;
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void AnUnavailablePipeCannotAcceptTheInitialReplay(bool detached)
    {
        using var harness = new BridgeHarness();
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        using var candidate = new NamedPipeHostTransport("exo-ho-absent-" + Guid.NewGuid().ToString("N"));
        harness.Bridge.Attach(primary);
        harness.Bridge.BeginHandover();
        harness.Bridge.AttachSecondary(candidate);
        if (detached) candidate.Detach();
        Assert.False(harness.Bridge.MarkHandoverCandidateReady());
        Assert.Null(harness.Bridge.PromoteHandoverCandidate());
        Assert.True(harness.Bridge.IsPrimaryTransport(primary));
        Assert.Same(candidate, harness.Bridge.AbortHandoverCandidate());
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task ADisconnectedCandidateCannotBePromotedOrPassReadinessToAnotherConnection(bool reconnect)
    {
        var ct = TestContext.Current.CancellationToken;
        using var harness = new BridgeHarness();
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        harness.Bridge.Attach(primary);
        harness.Bridge.BeginHandover();
        var name = "exo-ho-restart-" + Guid.NewGuid().ToString("N");
        using var transport = new NamedPipeHostTransport(name);
        harness.Bridge.AttachSecondary(transport);
        var reset = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        transport.SessionReset += () => reset.TrySetResult();
        transport.Start();
        using (var first = await PipeClient.ConnectAsync(name, ct))
        {
            harness.Bridge.OnUiHandoverReady = (_, _, _, _) => true;
            harness.Bridge.OnUiHandoverAck = (_, pid, step) => pid == Environment.ProcessId && step == "show";
            await first.RequestAsync("ready", "ui.handoverReady",
                $"{{\"pipe\":\"{first.PipeName}\",\"wireVersion\":{(uint)ExoWireSchema.WireSchemaVersion},\"schemaHash\":\"{HostHash}\"}}", ct);
            Assert.True(harness.Bridge.MarkHandoverCandidateReady());
            using var ack = JsonDocument.Parse(await first.RequestAsync("ack", "ui.handoverAck", """{"step":"show"}""", ct));
            Assert.True(ack.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());
        }
        await reset.Task.WaitAsync(TimeSpan.FromSeconds(5), ct);
        if (reconnect)
        {
            using var replacement = await PipeClient.ConnectAsync(name, ct);
            var connected = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            transport.MessageReceived += _ => connected.TrySetResult();
            await replacement.SendRawAsync("""{"id":"two","method":"shell.heartbeat"}""", ct);
            await connected.Task.WaitAsync(TimeSpan.FromSeconds(5), ct);
            Assert.False(harness.Bridge.MarkHandoverCandidateReady());
            Assert.Null(harness.Bridge.PromoteHandoverCandidate());
            Assert.True(harness.Bridge.IsPrimaryTransport(primary));
        }
        Assert.Null(harness.Bridge.PromoteHandoverCandidate());
        Assert.True(harness.Bridge.IsPrimaryTransport(primary));
        Assert.Same(transport, harness.Bridge.AbortHandoverCandidate());
    }

    [Fact]
    public async Task AHandshakeRetryReceivesRepliesBeforeReadinessIsAccepted()
    {
        var ct = TestContext.Current.CancellationToken;
        using var harness = new BridgeHarness();
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        harness.Bridge.Attach(primary);
        harness.Bridge.BeginHandover();
        using var transport = new NamedPipeHostTransport("exo-bootstrap-retry-" + Guid.NewGuid().ToString("N"));
        harness.Bridge.AttachSecondary(transport);
        var reset = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        transport.SessionReset += () => reset.TrySetResult();
        transport.Start();
        using (var first = await PipeClient.ConnectAsync(transport.PipeName, ct))
            await first.RequestAsync("one", "shell.heartbeat", "{}", ct);
        await reset.Task.WaitAsync(TimeSpan.FromSeconds(5), ct);
        using var retry = await PipeClient.ConnectAsync(transport.PipeName, ct);
        var answer = await retry.RequestAsync("retry", "shell.heartbeat", "{}", ct);
        Assert.Contains("\"id\":\"retry\"", answer);
        harness.Bridge.OnUiHandoverReady = (name, pid, _, _) =>
            name == transport.PipeName && pid == Environment.ProcessId;
        using var reply = JsonDocument.Parse(await retry.RequestAsync("ready", "ui.handoverReady",
            $"{{\"pipe\":\"{retry.PipeName}\",\"wireVersion\":{(uint)ExoWireSchema.WireSchemaVersion},\"schemaHash\":\"{HostHash}\"}}", ct));
        Assert.True(reply.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());
        Assert.True(harness.Bridge.MarkHandoverCandidateReady(transport.PipeName, Environment.ProcessId));
        Assert.Same(primary, harness.Bridge.PromoteHandoverCandidate(transport, Environment.ProcessId));
    }

    [Fact]
    public async Task ARequestDequeuedBeforeReconnectCannotRunOnTheNextPipeClient()
    {
        var ct = TestContext.Current.CancellationToken;
        using var harness = new BridgeHarness();
        var name = "exo-ho-reset-" + Guid.NewGuid().ToString("N");
        using var transport = new NamedPipeHostTransport(name);
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var reset = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var completed = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var release = new ManualResetEventSlim();
        transport.MessageReceived += raw =>
        {
            if (!raw.Contains("retired", StringComparison.Ordinal)) return;
            entered.TrySetResult();
            release.Wait(TimeSpan.FromSeconds(10), ct);
        };
        harness.Bridge.Attach(transport);
        var snapshots = 0;
        harness.Bridge.OnStoreUiSnapshot = _ => { Interlocked.Increment(ref snapshots); return true; };
        transport.MessageReceived += raw =>
        {
            if (raw.Contains("retired", StringComparison.Ordinal)) completed.TrySetResult();
        };
        transport.SessionReset += () => reset.TrySetResult();
        transport.Start();
        try
        {
            using (var old = await PipeClient.ConnectAsync(name, ct))
            {
                await old.SendRawAsync("""{"version":1,"id":"retired","method":"ui.snapshot","params":{"snapshot":"{}"}}""", ct);
                await entered.Task.WaitAsync(TimeSpan.FromSeconds(5), ct);
            }
            await reset.Task.WaitAsync(TimeSpan.FromSeconds(5), ct);
            using var current = await PipeClient.ConnectAsync(name, ct);
            await current.RequestAsync("new", "shell.heartbeat", "{}", ct);
            release.Set();
            await completed.Task.WaitAsync(TimeSpan.FromSeconds(5), ct);
            Assert.Null(await current.ReadLineAsync(TimeSpan.FromMilliseconds(300), ct));
            Assert.Equal(0, Volatile.Read(ref snapshots));
            await current.RequestAsync("live", "ui.snapshot", """{"snapshot":"{}"}""", ct);
            Assert.Equal(1, Volatile.Read(ref snapshots));
        }
        finally { release.Set(); }
    }

    [Fact]
    public async Task EventsBeforeConnectDuringHelloAfterReadyAndAtPromotionReachNewInterfaceExactlyOnce()
    {
        var ct = TestContext.Current.CancellationToken;
        using var harness = new BridgeHarness();
        var oldClient = await harness.AttachPrimaryAsync(ct);
        var hb = await oldClient.RequestAsync("hb", "shell.heartbeat", "{\"visible\":true,\"frames\":1}", ct);
        Assert.Contains("\"ok\":true", hb);
        harness.Bridge.BeginHandover();
        harness.Bridge.PostCaptureEvent("library.updated", new { marker = "m-lib-before-connect" });
        string? readyPipe = null;
        int readyPid = 0;
        harness.Bridge.OnUiHandoverReady = (pipe, pid, _, _) => { readyPipe = pipe; readyPid = pid; return true; };
        var newClient = await harness.AttachSecondaryAsync(ct);
        harness.Bridge.PostCaptureEvent("discord.host.notification", new { marker = "m-note-during-hello" });
        var readyReply = await newClient.RequestAsync("ready", "ui.handoverReady",
            $"{{\"pipe\":\"{newClient.PipeName}\",\"wireVersion\":{(uint)ExoWireSchema.WireSchemaVersion},\"schemaHash\":\"{HostHash}\"}}", ct);
        Assert.Contains("\"ok\":true", readyReply);
        Assert.Equal(newClient.PipeName, readyPipe);
        Assert.True(readyPid > 0);
        Assert.True(harness.Bridge.MarkHandoverCandidateReady());
        harness.Bridge.PostCaptureEvent("install.progress", new { marker = "m-download-between-ready-swap" });
        var oldTransport = harness.Bridge.PromoteHandoverCandidate();
        Assert.NotNull(oldTransport);
        harness.Bridge.PostCaptureEvent("music.playback", new { marker = "m-music-at-promotion" });
        var lines = new List<string>();
        var deadline = DateTime.UtcNow.AddSeconds(4);
        while (DateTime.UtcNow < deadline)
        {
            var line = await newClient.ReadLineAsync(TimeSpan.FromMilliseconds(200), ct);
            if (line is null) break;
            lines.Add(line);
            if (lines.Any(l => l.Contains("m-lib-before-connect")) && lines.Any(l => l.Contains("m-note-during-hello")) &&
                lines.Any(l => l.Contains("m-download-between-ready-swap")) && lines.Any(l => l.Contains("m-music-at-promotion")))
                break;
        }
        foreach (var marker in new[] { "m-lib-before-connect", "m-note-during-hello", "m-download-between-ready-swap", "m-music-at-promotion" })
            Assert.Equal(1, lines.Count(l => l.Contains(marker, StringComparison.Ordinal)));
        while (await oldClient.ReadLineAsync(TimeSpan.FromMilliseconds(100), ct) is not null) { }
        int stores = 0;
        harness.Bridge.OnStoreUiSnapshot = _ => { stores++; return true; };
        await oldClient.SendRawAsync("{\"version\":1,\"id\":\"old-after\",\"method\":\"ui.snapshot\",\"params\":{\"snapshot\":\"{}\"}}", ct);
        Assert.Null(await oldClient.ReadLineAsync(TimeSpan.FromMilliseconds(250), ct));
        Assert.Equal(0, stores);
        var newSnap = await newClient.RequestAsync("new-snap", "ui.snapshot", "{\"snapshot\":\"{}\"}", ct);
        Assert.Contains("\"ok\":true", newSnap);
        Assert.Equal(1, stores);
        harness.Bridge.DetachTransport(oldTransport);
        Assert.Null(await oldClient.ReadLineAsync(TimeSpan.FromSeconds(1), ct));
    }

    [Fact]
    public async Task BinaryWireCandidateReceivesBinaryFramesNeverNdjson()
    {
        var ct = TestContext.Current.CancellationToken;
        using var harness = new BridgeHarness();
        var pipe = "exo-ho-bin-" + Guid.NewGuid().ToString("N");
        var transport = new NamedPipeHostTransport(pipe);
        harness.Bridge.AttachSecondary(transport);
        transport.Start();
        using var client = new NamedPipeClientStream(".", pipe, PipeDirection.InOut, PipeOptions.Asynchronous);
        await client.ConnectAsync(5000, ct);
        var hello = BuildHelloFrame(ExoWireSchema.SchemaHash, ExoWireCodec.FlagUseSchemaIds | ExoWireCodec.FlagBinaryHotCodecs);
        await client.WriteAsync(hello, ct);
        var ack = new byte[ExoWireCodec.HeaderLen + ExoWireCodec.HelloPayloadLen];
        await client.ReadExactlyAsync(ack, ct);
        Assert.True(SpinWait.SpinUntil(() => transport.IsConnected(transport.SessionGeneration), TimeSpan.FromSeconds(3)));
        Assert.True(transport.IsBinaryWireActive);
        Assert.False(harness.Bridge.MarkHandoverCandidateReady(pipe, -1));
        Assert.False(harness.Bridge.MarkHandoverCandidateReady(pipe + "-other", Environment.ProcessId));
        Assert.False(transport.TryPostJsonUtf8("stale"u8.ToArray(), generation: transport.SessionGeneration));
        Assert.True(harness.Bridge.MarkHandoverCandidateReady(pipe, Environment.ProcessId));
        harness.Bridge.PostCaptureEvent("discord.host.notification", new { id = "n1" });
        var first = new byte[1];
        await client.ReadExactlyAsync(first, ct).AsTask().WaitAsync(TimeSpan.FromSeconds(3), ct);
        Assert.NotEqual((byte)'{', first[0]);
        harness.Bridge.Detach();
        transport.Detach();
    }

    [Fact]
    public async Task WireHandOverTakesNoPathAndCallsHostEntryOnce()
    {
        var ct = TestContext.Current.CancellationToken;
        using var harness = new BridgeHarness();
        var primary = await harness.AttachPrimaryAsync(ct);
        int calls = 0;
        harness.Bridge.HandOverUi = () => { calls++; return Task.FromResult(UiHandoverResult.Completed()); };
        var reply = await primary.RequestAsync("h1", "ui.handOver", "{\"exePath\":\"C:\\\\evil\\\\notepad.exe\"}", ct);
        Assert.Contains("\"ok\":true", reply);
        Assert.Equal(1, calls);
        var error = await RuneHostSession.HandOverUi(Path.Combine(Path.GetTempPath(), "not-an-exo-ui.exe"), ct);
        Assert.False(error.Ok);
        Assert.Equal("invalid-exe", error.Outcome);
        var dir = Path.Combine(Path.GetTempPath(), "exo-exe-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            var good = Path.Combine(dir, "exo-ui.exe");
            var bad = Path.Combine(dir, "other.exe");
            File.WriteAllText(good, "");
            File.WriteAllText(bad, "");
            Assert.True(RuneHostSession.IsAllowedHandoverExecutable(good));
            Assert.False(RuneHostSession.IsAllowedHandoverExecutable(bad));
            Assert.False(RuneHostSession.IsAllowedHandoverExecutable(Path.Combine(dir, "missing", "exo-ui.exe")));
        }
        finally
        {
            ExoLauncher.Helpers.DeletionGate.DeleteDirectory(dir, true);
        }
    }

    [Fact]
    public async Task ReadyAckAndVerdictAreRefusedFromWrongSourcesAndHandoverMethodsNeedPrimary()
    {
        var ct = TestContext.Current.CancellationToken;
        using var harness = new BridgeHarness();
        var primary = await harness.AttachPrimaryAsync(ct);
        await primary.RequestAsync("hb", "shell.heartbeat", "{\"visible\":true,\"frames\":1}", ct);
        harness.Bridge.BeginHandover();
        int readyCalls = 0;
        string? seenPipe = null;
        int seenPid = 0;
        harness.Bridge.OnUiHandoverReady = (pipe, pid, _, _) => { readyCalls++; seenPipe = pipe; seenPid = pid; return true; };
        int verdictCalls = 0;
        harness.Bridge.OnUiHandoverVerdict = (_, _, _) => { verdictCalls++; return true; };
        int ackCalls = 0;
        harness.Bridge.OnUiHandoverAck = (_, _, _) => { ackCalls++; return true; };
        var candidate = await harness.AttachSecondaryAsync(ct);
        var fromPrimaryReady = await primary.RequestAsync("r0", "ui.handoverReady",
            $"{{\"pipe\":\"{primary.PipeName}\",\"wireVersion\":{(uint)ExoWireSchema.WireSchemaVersion},\"schemaHash\":\"{HostHash}\"}}", ct);
        Assert.Contains("\"ok\":false", fromPrimaryReady);
        Assert.Equal(0, readyCalls);
        var wrongPipe = await candidate.RequestAsync("r1", "ui.handoverReady",
            $"{{\"pipe\":\"wrong\",\"wireVersion\":{(uint)ExoWireSchema.WireSchemaVersion},\"schemaHash\":\"{HostHash}\"}}", ct);
        Assert.Contains("\"ok\":false", wrongPipe);
        var emptyHash = await candidate.RequestAsync("r2", "ui.handoverReady",
            $"{{\"pipe\":\"{candidate.PipeName}\",\"wireVersion\":{(uint)ExoWireSchema.WireSchemaVersion},\"schemaHash\":\"\"}}", ct);
        Assert.Contains("\"ok\":false", emptyHash);
        Assert.Equal(0, readyCalls);
        var good = await candidate.RequestAsync("r3", "ui.handoverReady",
            $"{{\"pipe\":\"{candidate.PipeName}\",\"wireVersion\":{(uint)ExoWireSchema.WireSchemaVersion},\"schemaHash\":\"{HostHash}\"}}", ct);
        Assert.Contains("\"ok\":true", good);
        Assert.Equal(1, readyCalls);
        Assert.Equal(candidate.PipeName, seenPipe);
        Assert.True(seenPid > 0);
        var candidateVerdict = await candidate.RequestAsync("v1", "ui.handoverVerdict", "{\"ok\":false,\"reason\":\"x\"}", ct);
        Assert.Contains("\"ok\":false", candidateVerdict);
        Assert.Equal(0, verdictCalls);
        var primaryVerdict = await primary.RequestAsync("v2", "ui.handoverVerdict", "{\"ok\":false,\"reason\":\"x\"}", ct);
        Assert.Contains("\"ok\":true", primaryVerdict);
        Assert.Equal(1, verdictCalls);
        var yieldFromCandidate = await candidate.RequestAsync("a0", "ui.handoverAck", "{\"step\":\"yield\"}", ct);
        Assert.Contains("\"ok\":false", yieldFromCandidate);
        var showFromPrimary = await primary.RequestAsync("a1", "ui.handoverAck", "{\"step\":\"show\"}", ct);
        Assert.Contains("\"ok\":false", showFromPrimary);
        var yieldFromPrimary = await primary.RequestAsync("a2", "ui.handoverAck", "{\"step\":\"yield\"}", ct);
        Assert.Contains("\"ok\":true", yieldFromPrimary);
        var showFromCandidate = await candidate.RequestAsync("a3", "ui.handoverAck", "{\"step\":\"show\"}", ct);
        Assert.Contains("\"ok\":true", showFromCandidate);
        Assert.Equal(2, ackCalls);
    }

    [Fact]
    public async Task SharedStateMessagesComeOnlyFromPrimaryTransport()
    {
        var ct = TestContext.Current.CancellationToken;
        using var harness = new BridgeHarness();
        HostWindow.ClearNativeState();
        UiRenderProgress.ResetForTests();
        var primary = await harness.AttachPrimaryAsync(ct);
        await primary.RequestAsync("hb0", "shell.heartbeat", "{\"visible\":true,\"frames\":1}", ct);
        harness.Bridge.BeginHandover();
        var candidate = await harness.AttachSecondaryAsync(ct);
        harness.Bridge.OnUiHandoverReady = (_, _, _, _) => true;
        await candidate.RequestAsync("r", "ui.handoverReady",
            $"{{\"pipe\":\"{candidate.PipeName}\",\"wireVersion\":{(uint)ExoWireSchema.WireSchemaVersion},\"schemaHash\":\"{HostHash}\"}}", ct);
        Assert.True(harness.Bridge.MarkHandoverCandidateReady());
        int stores = 0;
        harness.Bridge.OnStoreUiSnapshot = _ => { stores++; return true; };
        await primary.RequestAsync("p1", "shell.windowFocus", "{\"hwnd\":111,\"active\":true}", ct);
        Assert.Equal((nint)111, HostWindow.OwnerHwnd);
        var candFocus = await candidate.RequestAsync("c1", "shell.windowFocus", "{\"hwnd\":222,\"active\":true}", ct);
        Assert.Contains("\"ok\":false", candFocus);
        Assert.Equal((nint)111, HostWindow.OwnerHwnd);
        var candSnap = await candidate.RequestAsync("c2", "ui.snapshot", "{\"snapshot\":\"{}\"}", ct);
        Assert.Contains("\"ok\":false", candSnap);
        Assert.Equal(0, stores);
        var oldHb = await primary.RequestAsync("p2", "shell.heartbeat", "{\"visible\":true,\"frames\":5}", ct);
        Assert.Contains("\"ok\":true", oldHb);
        var candHb = await candidate.RequestAsync("c3", "shell.heartbeat", "{\"visible\":true,\"frames\":999}", ct);
        Assert.Contains("\"ok\":false", candHb);
        var framesField = typeof(UiRenderProgress).GetField("_frames", BindingFlags.NonPublic | BindingFlags.Static)!;
        Assert.Equal(5L, (long)framesField.GetValue(null)!);
        var oldTransport = harness.Bridge.PromoteHandoverCandidate();
        Assert.NotNull(oldTransport);
        HostWindow.ClearNativeState();
        await candidate.RequestAsync("c4", "shell.windowFocus", "{\"hwnd\":222,\"active\":true}", ct);
        Assert.Equal((nint)222, HostWindow.OwnerHwnd);
        await primary.SendRawAsync("{\"version\":1,\"id\":\"p3\",\"method\":\"shell.windowFocus\",\"params\":{\"hwnd\":333,\"active\":true}}", ct);
        Assert.Null(await primary.ReadLineAsync(TimeSpan.FromMilliseconds(250), ct));
        Assert.Equal((nint)222, HostWindow.OwnerHwnd);
        harness.Bridge.DetachTransport(oldTransport);
        HostWindow.ClearNativeState();
        UiRenderProgress.ResetForTests();
    }
}
