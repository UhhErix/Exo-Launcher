using System.Collections.Concurrent;
using System.Diagnostics;
using System.Text.Json;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[CollectionDefinition(Name, DisableParallelization = true)]
public sealed class AppOpenQueueCollection
{
    public const string Name = "AppOpenQueue";
}

[Collection(AppOpenQueueCollection.Name)]
public sealed class ActivationQueueTests : IDisposable
{
    private readonly string _dataDir = Path.Combine(Path.GetTempPath(), "exo-activation-" + Guid.NewGuid().ToString("N"));
    private readonly string? _priorData = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);

    public ActivationQueueTests()
    {
        Directory.CreateDirectory(_dataDir);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _dataDir);
        WebHostBridge.ResetOpensForTests();
    }

    public void Dispose()
    {
        WebHostBridge.ResetOpensForTests();
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _priorData);
        try { DeletionGate.DeleteDirectory(_dataDir, true); } catch { }
    }

    private sealed class Wire : IHostTransport
    {
        private readonly ConcurrentDictionary<string, TaskCompletionSource<JsonElement>> _waiters = new(StringComparer.Ordinal);
        private readonly ConcurrentQueue<string> _events = new();

        public event Action<string>? MessageReceived;
        public event Action? SessionReset;

        public int Opens => _events.Count(e => e.Contains("\"app.open\"", StringComparison.Ordinal));

        public void EndSession() => SessionReset?.Invoke();

        public async Task<JsonElement> AskAsync(string method)
        {
            var id = Guid.NewGuid().ToString("N");
            var reply = new TaskCompletionSource<JsonElement>(TaskCreationOptions.RunContinuationsAsynchronously);
            _waiters[id] = reply;
            MessageReceived?.Invoke(JsonSerializer.Serialize(new { id, method }));
            return await reply.Task.WaitAsync(TimeSpan.FromSeconds(30), TestContext.Current.CancellationToken);
        }

        public void PostJson(string json)
        {
            using var doc = JsonDocument.Parse(json);
            if (doc.RootElement.TryGetProperty("id", out var id) && id.ValueKind == JsonValueKind.String &&
                _waiters.TryRemove(id.GetString()!, out var reply))
            {
                reply.TrySetResult(doc.RootElement.GetProperty("result").Clone());
                return;
            }
            _events.Enqueue(json);
        }

        public void Detach() { }

        public void Dispose() { }
    }

    private static async Task WithBridgeAsync(Func<WebHostBridge, Wire, Task> body)
    {
        var services = new AppServices();
        services.Initialize();
        using var wire = new Wire();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException("No dispatcher needed."), new NoopFpsPlatform());
        bridge.Attach(wire);
        try { await body(bridge, wire); }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Fact]
    public Task AShowBeforeTheInterfaceAsksIsAnsweredOnceWhenItAsks() => WithBridgeAsync(async (bridge, wire) =>
    {
        bridge.ShowWindow();
        Assert.Equal(0, wire.Opens);
        var first = await wire.AskAsync("app.pendingOpen");
        Assert.True(first.GetProperty("show").GetBoolean());
        var second = await wire.AskAsync("app.pendingOpen");
        Assert.False(second.GetProperty("show").GetBoolean());
        bridge.ShowWindow();
        Assert.Equal(1, wire.Opens);
    });

    [Fact]
    public Task AnEndedSessionHoldsShowsAndLinksForTheNextOne() => WithBridgeAsync(async (bridge, wire) =>
    {
        await wire.AskAsync("app.pendingOpen");
        wire.EndSession();
        bridge.ShowWindow();
        bridge.OpenLink(new ExoLinks.Place("library", null));
        Assert.Equal(0, wire.Opens);
        var next = await wire.AskAsync("app.pendingOpen");
        Assert.True(next.GetProperty("show").GetBoolean());
        Assert.Equal("library", next.GetProperty("room").GetString());
    });

    [Fact]
    public Task AForwardedSignInStartNeverShowsExo() => WithBridgeAsync(async (_, wire) =>
    {
        RuneHostSession.Activate(["--startup"]);
        Assert.False((await wire.AskAsync("app.pendingOpen")).GetProperty("show").GetBoolean());
    });

    [Fact]
    public Task AnActivationWithNoInterfaceRunningShowsItWhenItAsks() => WithBridgeAsync(async (_, wire) =>
    {
        RuneHostSession.Activate([]);
        Assert.True((await wire.AskAsync("app.pendingOpen")).GetProperty("show").GetBoolean());
    });

    [Theory]
    [InlineData(true, "Downloading", true, false)]
    [InlineData(true, "Failed", true, false)]
    [InlineData(false, "Idle", true, false)]
    [InlineData(true, "Applying", true, true)]
    [InlineData(false, "Restarting", true, true)]
    [InlineData(true, "Downloading", false, true)]
    [InlineData(true, "Failed", false, true)]
    [InlineData(false, "Downloading", false, true)]
    [InlineData(false, "Ready", false, false)]
    public void AQuitKeepsTheHostOnlyWhileTheInstallerReplacesExo(bool installing, string state, bool cleanQuit, bool keep) =>
        Assert.Equal(keep, RuneHostSession.KeepHostForUpdate(installing, Enum.Parse<UpdateFlow.State>(state), cleanQuit));

    [Fact]
    public void TheInstallerAsksEachExoToQuitThroughItsQuitSignal()
    {
        var id = Random.Shared.Next(1_000_000, 2_000_000);
        using var quit = new EventWaitHandle(false, EventResetMode.AutoReset, "Local\\ExoLauncher.Quit." + id);
        var script = Repo.PathOf("tools", "installer", "Close-ExoLauncher.ps1").Replace("'", "''", StringComparison.Ordinal);
        Pwsh($". '{script}' -DefinitionsOnly; if (-not (Send-ExoQuit {id})) {{ exit 3 }}; if (Send-ExoQuit {id + 1}) {{ exit 4 }}");
        Assert.True(quit.WaitOne(TimeSpan.FromSeconds(5)));
    }

    private static void Pwsh(string command)
    {
        var start = new ProcessStartInfo("pwsh", ["-NoProfile", "-NonInteractive", "-Command", command])
        {
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        using var process = Process.Start(start)!;
        var output = process.StandardOutput.ReadToEnd();
        var errors = process.StandardError.ReadToEnd();
        process.WaitForExit();
        Assert.True(process.ExitCode == 0, errors + output);
    }
}
