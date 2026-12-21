using System.Collections.Concurrent;
using System.IO.Pipes;
using System.Text;
using System.Text.Json;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class DeferredStartupOrderingTests : IDisposable
{
    private readonly string _tempDir = Path.Combine(Path.GetTempPath(), "exo-deferred-startup-" + Guid.NewGuid().ToString("N"));
    private readonly string? _priorDataDir = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
    private readonly Func<GameEntry, bool> _priorAntiCheatChoice = AntiCheatCheck.ChoseWithoutAntiCheat;

    public DeferredStartupOrderingTests()
    {
        Directory.CreateDirectory(_tempDir);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _tempDir);
    }

    public void Dispose()
    {
        AntiCheatCheck.ChoseWithoutAntiCheat = _priorAntiCheatChoice;
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _priorDataDir);
        try { DeletionGate.DeleteDirectory(_tempDir, recursive: true); } catch { }
    }

    internal sealed class RecordingTransport : IHostTransport
    {
        private readonly ConcurrentDictionary<string, TaskCompletionSource<JsonDocument>> _waiters = new(StringComparer.Ordinal);
        private readonly ConcurrentQueue<JsonDocument> _events = new();

        public event Action<string>? MessageReceived;
        public event Action? SessionReset;

        public TaskCompletionSource<JsonElement> LibraryUpdated { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);
        public TaskCompletionSource<JsonElement> AwardsUpdated { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);
        public TaskCompletionSource<JsonElement> DetailsUpdated { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);
        public TaskCompletionSource<JsonElement> StoresUpdated { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);
        public TaskCompletionSource<JsonElement> QueueUpdated { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);
        public ConcurrentQueue<int> LibrarySizes { get; } = new();
        public bool RefuseNextLibrary { get; set; }

        public Action? BeforeQueue { get; set; }
        private readonly System.Threading.Channels.Channel<long> _covers = System.Threading.Channels.Channel.CreateUnbounded<long>();

        public async Task WaitForCoverAsync(long revision, CancellationToken ct)
        {
            using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
            timeout.CancelAfter(TimeSpan.FromSeconds(5));
            while (await _covers.Reader.ReadAsync(timeout.Token) < revision) { }
        }

        public void TriggerReset() => SessionReset?.Invoke();
        public void Cancel(string id) => MessageReceived?.Invoke(JsonSerializer.Serialize(new
        {
            id = $"cancel:{id}", method = "rpc.cancel", @params = new { requestId = id },
        }));

        public async Task<JsonDocument> RequestAsync(string id, string method, object? parameters = null, CancellationToken ct = default)
        {
            var tcs = new TaskCompletionSource<JsonDocument>(TaskCreationOptions.RunContinuationsAsynchronously);
            _waiters[id] = tcs;
            var payload = parameters is null
                ? JsonSerializer.Serialize(new { id, method })
                : JsonSerializer.Serialize(new { id, method, @params = parameters });
            MessageReceived?.Invoke(payload);
            return await tcs.Task.WaitAsync(TimeSpan.FromSeconds(30), ct);
        }

        public void PostJson(string json)
        {
            var doc = JsonDocument.Parse(json);
            if (doc.RootElement.TryGetProperty("id", out var idEl) && idEl.ValueKind == JsonValueKind.String)
            {
                var id = idEl.GetString()!;
                if (_waiters.TryRemove(id, out var tcs))
                {
                    tcs.TrySetResult(doc);
                    return;
                }
            }
            if (doc.RootElement.TryGetProperty("event", out var name) && name.GetString() == "library.updated")
            {
                if (RefuseNextLibrary)
                {
                    RefuseNextLibrary = false;
                    doc.Dispose();
                    throw new IOException("Disconnected before delivery");
                }
                var data = doc.RootElement.GetProperty("data");
                LibrarySizes.Enqueue(data.GetProperty("count").GetInt32());
                if (data.TryGetProperty("games", out var games) && games.GetArrayLength() > 0 &&
                    games[0].TryGetProperty("artRevision", out var revision))
                    _covers.Writer.TryWrite(revision.GetInt64());
                if (data.TryGetProperty("stores", out var stores) && stores.GetArrayLength() > 0)
                    StoresUpdated.TrySetResult(stores.Clone());
                LibraryUpdated.TrySetResult(data.Clone());
            }
            else if (name.ValueKind == JsonValueKind.String && name.GetString() == "install.queue")
            {
                BeforeQueue?.Invoke();
                QueueUpdated.TrySetResult(doc.RootElement.GetProperty("data").Clone());
            }
            else if (name.ValueKind == JsonValueKind.String && name.GetString() == "game.detailsUpdated")
                DetailsUpdated.TrySetResult(doc.RootElement.GetProperty("data").Clone());
            else if (name.ValueKind == JsonValueKind.String && name.GetString() == "game.achievements")
                AwardsUpdated.TrySetResult(doc.RootElement.GetProperty("data").Clone());
            _events.Enqueue(doc);
        }

        public void Detach() { }

        public void Dispose()
        {
            while (_events.TryDequeue(out var doc)) doc.Dispose();
        }
    }

    private (AppServices Services, WebHostBridge Bridge, RecordingTransport Transport) CreateUninitializedBridge()
    {
        var services = new AppServices();
        services.Initialize();
        var transport = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException("DispatcherQueue should not be required for first-second RPCs."), new NoopFpsPlatform());
        bridge.Attach(transport);
        return (services, bridge, transport);
    }

    [Fact]
    public async Task AStoreAccountReloadCannotJoinAReadFromBeforeAnAccountChange()
    {
        var ct = TestContext.Current.CancellationToken;
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var release = new ManualResetEventSlim();
        var reads = 0;
        object Accounts(CancellationToken _)
        {
            var read = Interlocked.Increment(ref reads);
            if (read == 1)
            {
                entered.SetResult();
                release.Wait(ct);
            }
            return new { ok = true, steam = new { current = read == 1 ? "Previous" : "Current" } };
        }
        var services = new AppServices();
        using var transport = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException("No dispatcher needed."),
            new NoopFpsPlatform(), accounts: Accounts);
        bridge.Attach(transport);
        var first = transport.RequestAsync("1", "accounts.list", ct: ct);
        var limit = TimeSpan.FromSeconds(5);
        try
        {
            await entered.Task.WaitAsync(limit, ct);
            using var latest = await transport.RequestAsync("2", "accounts.list", ct: ct).WaitAsync(limit, ct);
            Assert.Equal("Current", latest.RootElement.GetProperty("result").GetProperty("steam").GetProperty("current").GetString());
            Assert.Equal(2, reads);
        }
        finally
        {
            release.Set();
            try { using var previous = await first.WaitAsync(limit, ct); }
            finally
            {
                bridge.Detach();
                services.DiscordHost.Dispose();
            }
        }
    }

    [Fact]
    public async Task SteamChallengesAreBoundToThePrimaryPipeGenerationAndItsRequestOrder()
    {
        var ct = TestContext.Current.CancellationToken;
        var signIn = SteamSignInServiceTests.ForBridge();
        var services = new AppServices();
        using var primary = new RecordingTransport();
        using var candidate = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException("No dispatcher needed."),
            new NoopFpsPlatform(), steamSignIn: signIn);
        bridge.Attach(primary);
        bridge.AttachSecondary(candidate);
        async Task<string?> Step(RecordingTransport channel, string id, string method)
        {
            using var reply = await channel.RequestAsync(id, method, ct: ct);
            return reply.RootElement.GetProperty("result").GetProperty("state").GetString();
        }
        try
        {
            Assert.Equal("failed", await Step(primary, "bad-order", "steam.signInQr"));
            Assert.Equal("failed", await Step(primary, "0", "steam.signInQr"));
            Assert.Equal("waiting", await Step(primary, "7", "steam.signInQr"));
            Assert.Equal("failed", await Step(candidate, "1", "steam.signInPoll"));
            Assert.Equal("failed", await Step(candidate, "2", "steam.signInQr"));
            using var stale = await primary.RequestAsync("5", "steam.signInCancel", ct: ct);
            Assert.False(stale.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());
            Assert.Equal("done", await Step(primary, "8", "steam.signInPoll"));
            Assert.True(signIn.State().SignedIn);
            using var rejected = await candidate.RequestAsync("3", "steam.signOut", ct: ct);
            Assert.False(rejected.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());
            Assert.True(signIn.State().SignedIn);
            Assert.Equal("waiting", await Step(primary, "9", "steam.signInQr"));
            primary.TriggerReset();
            Assert.Equal("failed", await Step(primary, "1", "steam.signInPoll"));
            Assert.Equal("waiting", await Step(primary, "2", "steam.signInQr"));
            using var cancel = await primary.RequestAsync("4", "steam.signInCancel", ct: ct);
            Assert.True(cancel.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());
            Assert.Equal("failed", await Step(primary, "3", "steam.signInQr"));
            Assert.Equal("failed", await Step(primary, "5", "steam.signInPoll"));
        }
        finally
        {
            bridge.Detach();
            services.DiscordHost.Dispose();
        }
    }

    [Fact]
    public async Task SettingsGetAndTheAtomicSaveDropOnlyRetiredDiscordPreferences()
    {
        File.WriteAllText(PathHelper.SettingsPath, """
            {
              "discordHostEnabled": false,
              "discordHostMode": "child",
              "discordHostAppPath": "C:\\fixture\\Discord.exe",
              "uiPrefs": {
                "discord": {}, "discordTextSize": "large", "discordCamera": "camera-b",
                "discordPerformance": true, "goLiveQuality": "high", "goLivePreview": true,
                "voiceChat": true, "discordPinnedDms": ["dm-1"], "favoriteGames": ["steam:440"],
                "discordUnrelatedFixture": 42
              }
            }
            """);
        var services = new AppServices();
        services.Settings.Load();
        using var transport = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException("Unexpected dispatcher."), new NoopFpsPlatform());
        bridge.Attach(transport);
        try
        {
            using var reply = await transport.RequestAsync("settings-1", "settings.get", ct: TestContext.Current.CancellationToken);
            var root = reply.RootElement;
            Assert.True(root.GetProperty("ok").GetBoolean());
            var prefs = root.GetProperty("result").GetProperty("uiPrefs");
            Assert.Equal("steam:440", prefs.GetProperty("favoriteGames")[0].GetString());
            Assert.Equal(42, prefs.GetProperty("discordUnrelatedFixture").GetInt32());
            Assert.All(RetiredUiPrefs, key => Assert.False(prefs.TryGetProperty(key, out _), key));

            AssertSanitizedSettingsOnDisk();
            services.Settings.UpdateProfile(s => s.ShowLibraryTools = true);
            AssertSanitizedSettingsOnDisk();
            var reloaded = new SettingsService();
            reloaded.Load();
            Assert.True(reloaded.Current.ShowLibraryTools);
            Assert.Equal(2, reloaded.Current.UiPrefs.Count);
        }
        finally
        {
            bridge.Detach();
            services.DiscordHost.Dispose();
        }
    }

    private static readonly string[] RetiredUiPrefs =
        ["discord", "discordTextSize", "discordCamera", "discordPerformance", "goLiveQuality", "goLivePreview", "voiceChat", "discordPinnedDms"];

    private static void AssertSanitizedSettingsOnDisk()
    {
        using var saved = JsonDocument.Parse(File.ReadAllText(PathHelper.SettingsPath));
        var settings = saved.RootElement;
        Assert.False(settings.GetProperty("discordHostEnabled").GetBoolean());
        Assert.Equal("child", settings.GetProperty("discordHostMode").GetString());
        Assert.Equal(@"C:\fixture\Discord.exe", settings.GetProperty("discordHostAppPath").GetString());
        var prefs = settings.GetProperty("uiPrefs");
        Assert.Equal("steam:440", prefs.GetProperty("favoriteGames")[0].GetString());
        Assert.Equal(42, prefs.GetProperty("discordUnrelatedFixture").GetInt32());
        Assert.All(RetiredUiPrefs, key => Assert.False(prefs.TryGetProperty(key, out _), key));
    }

    private sealed class OfflineCatalog : Services.Achievements.IAchievementProvider
    {
        public string Id => "fixture";
        public StoreKind Store => StoreKind.Local;
        public AchievementProviderCapabilities Capabilities => AchievementProviderCapabilities.Snapshot | AchievementProviderCapabilities.CompleteCatalog;
        public bool Supports(GameEntry game) => game.Store == Store;
        internal string Account { get; set; } = "fixture";
        internal bool Partial { get; init; }
        internal int Total { get; set; } = 15;
        internal int Unlocked { get; set; } = 6;
        internal int FirstUnlocked { get; set; }
        internal bool CountOnly { get; set; }
        internal int[]? Shown { get; set; }
        internal Action? AfterCoverageRead { get; set; }
        public string GetCurrentCoverageKey(GameEntry game)
        {
            var key = Services.Achievements.AchievementCoverageKeys.FromAccount(Id, Account);
            AfterCoverageRead?.Invoke();
            return key;
        }
        public Task<AchievementSnapshot> GetSnapshotAsync(GameEntry game, CancellationToken cancellationToken = default)
        {
            var now = DateTimeOffset.UtcNow;
            return Task.FromResult(new AchievementSnapshot
            {
                ProviderId = Id, SourceGameId = game.Id, GameId = game.Id, CoverageKey = GetCurrentCoverageKey(game),
                ObservedAtUtc = now, Coverage = Partial || CountOnly || Shown is not null ? AchievementCoverageStatus.Partial : AchievementCoverageStatus.Complete, Capabilities = Capabilities,
                ReportedTotal = Total, ReportedUnlocked = Unlocked,
                Entries = (Shown ?? Enumerable.Range(0, CountOnly ? 0 : Partial ? 2 : Total)).Select(i => new AchievementEntry
                {
                    Definition = new() { ProviderId = Id, SourceGameId = game.Id, ExternalId = $"a{i}", Name = $"Award {i}", Hidden = i == 14 },
                    State = new() { ExternalId = $"a{i}", ObservedAtUtc = Partial && i == 0 ? now.AddDays(-1) : now,
                        Unlocked = i >= FirstUnlocked && i < FirstUnlocked + Unlocked },
                }).ToArray(),
            });
        }
    }

    [Fact]
    public async Task CancelledPropertiesStopsWaitingButTheOtherLibraryReaderFinishes()
    {
        var ct = TestContext.Current.CancellationToken;
        var entered = new TaskCompletionSource<CancellationToken>(TaskCreationOptions.RunContinuationsAsynchronously);
        var resume = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var reads = 0;
        var game = new GameEntry { Id = "local:shared", Title = "Shared Adventure", Store = StoreKind.Local, Installed = true, Owned = true };
        var store = new LibraryScanCancellationTests.ScriptedAdapter("local", "Local", StoreKind.Local, async token =>
        {
            Interlocked.Increment(ref reads);
            entered.TrySetResult(token);
            await resume.Task.WaitAsync(token);
            return [game];
        });
        var services = new AppServices(new AppUpdateService(), adapters: [store]);
        using var transport = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        bridge.Attach(transport);
        try
        {
            var retiring = transport.RequestAsync("retiring", "game.properties", new { id = game.Id }, ct);
            var scanToken = await entered.Task.WaitAsync(TimeSpan.FromSeconds(5), ct);
            var other = services.Library.GetLibraryAsync(ct: ct);
            transport.Cancel("retiring");
            using var response = await retiring.WaitAsync(TimeSpan.FromSeconds(5), ct);
            Assert.False(response.RootElement.GetProperty("ok").GetBoolean());
            Assert.Contains("cancel", response.RootElement.GetProperty("error").GetString(), StringComparison.OrdinalIgnoreCase);
            Assert.False(scanToken.IsCancellationRequested);
            Assert.False(other.IsCompleted);
            resume.TrySetResult();
            var rows = await other.WaitAsync(TimeSpan.FromSeconds(5), ct);
            Assert.Equal(game.Id, Assert.Single(rows).Id);
            Assert.Equal(1, Volatile.Read(ref reads));
        }
        finally
        {
            resume.TrySetResult();
            bridge.Detach();
            services.Shutdown();
            LibraryDiskCache.FlushPending(TimeSpan.FromSeconds(5));
        }
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task FinishedPageMetadataSurvivesHandoverAndChangingAwardCoverage(bool handover)
    {
        var ct = TestContext.Current.CancellationToken;
        var game = new GameEntry { Id = "local:delayed", Title = "Delayed", Store = StoreKind.Local, Installed = true, Owned = true };
        LibraryDiskCache.Save([game], new Dictionary<string, string?>());
        var catalog = new OfflineCatalog();
        var achievements = new AchievementService([catalog], Path.Combine(_tempDir, "achievements.json"));
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var finished = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var limit = TimeSpan.FromSeconds(6);
        var metadata = new GameDetailsService(Path.Combine(_tempDir, "details"), async (url, token) =>
        {
            await release.Task.WaitAsync(token);
            return url.Contains("freetogame") ? """[{"title":"Delayed","short_description":"New description"}]""" : null;
        });
        var services = new AppServices(new AppUpdateService(), achievements, [], metadata);
        using var primary = new RecordingTransport();
        using var next = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            await achievements.RefreshAsync(game, ct);
            await services.Library.WarmFromDiskAsync();
            bridge.Attach(primary);
            if (handover)
            {
                bridge.BeginHandover();
                bridge.AttachSecondary(next);
            }
            var reader = handover ? next : primary;
            if (handover)
            {
                using var extras = await reader.RequestAsync("initial-extras", "game.extras", new { id = game.Id }, ct);
                Assert.Equal(15, extras.RootElement.GetProperty("result").GetProperty("achievements").GetArrayLength());
            }
            using var reply = await reader.RequestAsync("pending", "game.details", new { id = game.Id }, ct);
            var pending = reply.RootElement.GetProperty("result");
            Assert.True(pending.GetProperty("pending").GetBoolean());
            Assert.Equal(6, pending.GetProperty("achievementsUnlocked").GetInt32());
            metadata.Refreshed += _ => finished.TrySetResult();
            if (!handover)
                catalog.AfterCoverageRead = () =>
                {
                    catalog.AfterCoverageRead = null;
                    catalog.Account = "other-player";
                };
            release.TrySetResult();
            await finished.Task.WaitAsync(limit, ct);
            if (handover)
            {
                Assert.True(primary.DetailsUpdated.Task.IsCompletedSuccessfully);
                Assert.False(next.DetailsUpdated.Task.IsCompleted);
                catalog.Account = "other-player";
                Assert.True(bridge.MarkHandoverCandidateReady());
                var cleared = await reader.AwardsUpdated.Task.WaitAsync(limit, ct);
                Assert.Equal(game.Id, cleared.GetProperty("id").GetString());
                Assert.Equal(0, cleared.GetProperty("total").GetInt32());
                Assert.Equal(0, cleared.GetProperty("unlocked").GetInt32());
                Assert.Equal(pending.GetProperty("accountRevision").GetInt64(), cleared.GetProperty("accountRevision").GetInt64());
            }
            var updated = await reader.DetailsUpdated.Task.WaitAsync(limit, ct);
            var facts = updated.GetProperty("details");
            Assert.Equal(game.Id, facts.GetProperty("id").GetString());
            Assert.Equal("New description", facts.GetProperty("description").GetString());
            Assert.False(facts.GetProperty("pending").GetBoolean());
            Assert.DoesNotContain("Award ", facts.GetRawText());
            Assert.Empty(facts.GetProperty("recentAchievements").EnumerateArray());
            Assert.Equal(pending.GetProperty("accountRevision").GetInt64(), facts.GetProperty("accountRevision").GetInt64());
        }
        finally
        {
            release.TrySetResult();
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Theory]
    [InlineData("game.details")]
    [InlineData("game.extras")]
    public async Task PageNavigationFollowsPipeArrivalEvenWhenTheSecondCallbackRunsFirst(string method)
    {
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(TestContext.Current.CancellationToken);
        deadline.CancelAfter(TimeSpan.FromSeconds(12));
        var ct = deadline.Token;
        var first = new GameEntry { Id = "local:old", Title = "Old page", Store = StoreKind.Local, Installed = true, Owned = true };
        var second = new GameEntry { Id = "local:new", Title = "New page", Store = StoreKind.Local, Installed = true, Owned = true };
        LibraryDiskCache.Save([first, second], new Dictionary<string, string?>());
        var metadata = new GameDetailsService(Path.Combine(_tempDir, "details"), networkAllowed: () => false);
        var services = new AppServices(new AppUpdateService(), null, [], metadata);
        var pipe = $"exo-page-order-{Guid.NewGuid():N}";
        using var transport = new NamedPipeHostTransport(pipe);
        var paused = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var resume = new ManualResetEventSlim();
        transport.MessageReceived += raw =>
        {
            if (!raw.Contains("local:old", StringComparison.Ordinal)) return;
            paused.TrySetResult();
            resume.Wait(ct);
        };
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            await services.Library.WarmFromDiskAsync();
            bridge.Attach(transport);
            transport.Start();
            using var client = new NamedPipeClientStream(".", pipe, PipeDirection.InOut, PipeOptions.Asynchronous);
            await client.ConnectAsync(ct);
            using var writer = new StreamWriter(client, new UTF8Encoding(false), leaveOpen: true) { AutoFlush = true };
            using var reader = new StreamReader(client, Encoding.UTF8, false, leaveOpen: true);
            async Task<bool> ReadOk(string id)
            {
                while (true)
                {
                    using var reply = JsonDocument.Parse((await reader.ReadLineAsync(ct))!);
                    if (reply.RootElement.TryGetProperty("id", out var call) && call.GetString() == id)
                        return reply.RootElement.GetProperty("result").GetProperty("ok").GetBoolean();
                }
            }
            await writer.WriteLineAsync(JsonSerializer.Serialize(new { id = "old", method, @params = new { id = first.Id } }).AsMemory(), ct);
            await paused.Task.WaitAsync(ct);
            await writer.WriteLineAsync(JsonSerializer.Serialize(new { id = "new", method, @params = new { id = second.Id } }).AsMemory(), ct);
            Assert.True(await ReadOk("new"));
            resume.Set();
            Assert.False(await ReadOk("old"));
        }
        finally
        {
            resume.Set();
            bridge.Detach();
            services.Shutdown();
        }
    }

    private sealed class PageStore(IReadOnlyList<GameEntry> rows) :
        LibraryScanCancellationTests.ScriptedAdapter("local", "Local", StoreKind.Local,
            _ => Task.FromResult(rows)), Adapters.IStoreAccountScope
    {
        public Action? OnProbe;
        public string GetActiveAccountScope()
        {
            OnProbe?.Invoke();
            return "fixture";
        }
    }

    [Theory]
    [InlineData("game.details", false)]
    [InlineData("game.extras", false)]
    [InlineData("game.details", true)]
    [InlineData("game.extras", true)]
    public async Task ADelayedPageProbeCannotDisplaceNewerNavigationOrLoseASameAccountScan(string method, bool republish)
    {
        var ct = TestContext.Current.CancellationToken;
        var first = new GameEntry { Id = "local:first", Title = "First", Store = StoreKind.Local, Installed = true, Owned = true };
        var second = new GameEntry { Id = "local:second", Title = "Second", Store = StoreKind.Local, Installed = true, Owned = true };
        LibraryDiskCache.Save([first, second], new Dictionary<string, string?> { ["local"] = "fixture" });
        var refreshed = new GameEntry { Id = first.Id, Title = first.Title, Store = StoreKind.Local, Installed = true,
            Owned = true, Path = _tempDir, SizeBytes = 12345678 };
        var store = new PageStore([refreshed, second]);
        var limit = TimeSpan.FromSeconds(8);
        var paused = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var resume = new ManualResetEventSlim();
        var fetch = new TaskCompletionSource<CancellationToken>(TaskCreationOptions.RunContinuationsAsynchronously);
        var finish = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var metadata = new GameDetailsService(Path.Combine(_tempDir, "details"), async (_, token) =>
        {
            fetch.TrySetResult(token);
            await finish.Task.WaitAsync(token);
            return null;
        });
        var achievements = new AchievementService([new OfflineCatalog()], Path.Combine(_tempDir, "achievements.json"));
        var services = new AppServices(new AppUpdateService(), achievements, [store], metadata);
        using var primary = new RecordingTransport();
        using var candidate = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            await services.Library.WarmFromDiskAsync();
            bridge.Attach(primary);
            bridge.BeginHandover();
            bridge.AttachSecondary(candidate);
            var calls = 0;
            store.OnProbe = () =>
            {
                if (Interlocked.Increment(ref calls) != (republish ? 2 : 1)) return;
                store.OnProbe = null;
                paused.TrySetResult();
                resume.Wait(ct);
            };
            var original = candidate.RequestAsync("first", method, new { id = first.Id }, ct);
            await paused.Task.WaitAsync(limit, ct);
            if (republish)
            {
                var before = services.Library.CurrentVersion;
                Assert.Equal(2, (await services.Library.RefreshStoreAsync(StoreKind.Local, ct)).Count);
                await achievements.RefreshAsync(refreshed, ct);
                Assert.Equal(before.AccountRevision, services.Library.CurrentVersion.AccountRevision);
                Assert.False(services.Library.IsCurrentLibrary(before, allowNewCovers: true));
                resume.Set();
                using var completed = await original.WaitAsync(limit, ct);
                var result = completed.RootElement.GetProperty("result");
                Assert.True(result.GetProperty("ok").GetBoolean());
                Assert.Equal(before.AccountRevision, result.GetProperty("accountRevision").GetInt64());
                Assert.Equal(6, result.GetProperty("achievementsUnlocked").GetInt32());
                Assert.Equal(15, result.GetProperty("achievementsTotal").GetInt32());
                if (method == "game.details")
                {
                    Assert.Equal(_tempDir, result.GetProperty("installFolder").GetString());
                    Assert.Equal(12345678L, result.GetProperty("installSizeBytes").GetInt64());
                }
                return;
            }
            using var latest = await candidate.RequestAsync("second", method, new { id = second.Id }, ct).WaitAsync(limit, ct);
            Assert.True(latest.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());
            if (method == "game.details") await fetch.Task.WaitAsync(limit, ct);
            resume.Set();
            using var previous = await original.WaitAsync(limit, ct);
            if (method == "game.details") Assert.False((await fetch.Task).IsCancellationRequested);
            Assert.True(bridge.MarkHandoverCandidateReady());
            var awards = await candidate.AwardsUpdated.Task.WaitAsync(limit, ct);
            Assert.Equal(second.Id, awards.GetProperty("id").GetString());
        }
        finally
        {
            resume.Set();
            bridge.Detach();
            finish.TrySetResult();
            services.Shutdown();
        }
    }

    [Theory]
    [InlineData("game.details")]
    [InlineData("game.extras")]
    public async Task AnEquivalentAwardRefreshCannotLoseTheFirstPageReply(string method)
    {
        var ct = TestContext.Current.CancellationToken;
        var game = new GameEntry { Id = "local:initial", Title = "Initial", Store = StoreKind.Local, Installed = true, Owned = true };
        LibraryDiskCache.Save([game], new Dictionary<string, string?>());
        var catalog = new OfflineCatalog();
        var achievements = new AchievementService([catalog], Path.Combine(_tempDir, "achievements.json"));
        var metadata = new GameDetailsService(Path.Combine(_tempDir, "details"), networkAllowed: () => false);
        var services = new AppServices(new AppUpdateService(), achievements, [], metadata);
        using var reader = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            await services.Library.WarmFromDiskAsync();
            await achievements.RefreshAsync(game, ct);
            bridge.Attach(reader);
            var observations = 0;
            Task<AchievementSnapshot>? racing = null;
            catalog.AfterCoverageRead = () =>
            {
                if (++observations != 2) return;
                catalog.AfterCoverageRead = null;
                racing = achievements.RefreshAsync(game, ct);
            };
            using var reply = await reader.RequestAsync("initial", method, new { id = game.Id }, ct);
            Assert.NotNull(racing);
            Assert.True(racing.IsCompletedSuccessfully);
            Assert.False(reader.AwardsUpdated.Task.IsCompleted);
            var body = reply.RootElement.GetProperty("result");
            Assert.True(body.GetProperty("ok").GetBoolean());
            Assert.Equal(6, body.GetProperty("achievementsUnlocked").GetInt32());
            Assert.Equal(15, body.GetProperty("achievementsTotal").GetInt32());
            Assert.Contains("Award ", body.GetRawText());
        }
        finally { bridge.Detach(); services.Shutdown(); }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task APageRefreshBelongsToEveryLiveReaderAndStopsWithTheLastOne(bool shared)
    {
        var ct = TestContext.Current.CancellationToken;
        var game = new GameEntry { Id = "local:shared", Title = "Shared page", Store = StoreKind.Local, Installed = true, Owned = true };
        var other = new GameEntry { Id = "local:other", Title = "Different page", Store = StoreKind.Local, Installed = true, Owned = true };
        LibraryDiskCache.Save([game, other], new Dictionary<string, string?>());
        var entered = new TaskCompletionSource<CancellationToken>(TaskCreationOptions.RunContinuationsAsynchronously);
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var limit = TimeSpan.FromSeconds(5);
        var metadata = new GameDetailsService(Path.Combine(_tempDir, "details"), async (_, token) =>
        {
            entered.TrySetResult(token);
            await release.Task.WaitAsync(token);
            return null;
        });
        var services = new AppServices(new AppUpdateService(), null, [], metadata);
        using var primary = new RecordingTransport();
        using var next = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            await services.Library.WarmFromDiskAsync();
            bridge.Attach(primary);
            bridge.BeginHandover();
            bridge.AttachSecondary(next);
            using var read = await next.RequestAsync("candidate", "game.details", new { id = game.Id }, ct);
            Assert.True(read.RootElement.GetProperty("result").GetProperty("pending").GetBoolean());
            var work = await entered.Task.WaitAsync(limit, ct);
            using var open = await primary.RequestAsync("primary", "game.details", new { id = shared ? game.Id : other.Id }, ct);
            Assert.True(open.RootElement.GetProperty("result").GetProperty("pending").GetBoolean());
            Assert.False(work.IsCancellationRequested);
            Assert.Same(next, bridge.AbortHandoverCandidate());
            Assert.Equal(!shared, work.IsCancellationRequested);
            if (shared)
            {
                using var moved = await primary.RequestAsync("moved", "game.details", new { id = other.Id }, ct);
                Assert.True(work.IsCancellationRequested);
            }
        }
        finally { bridge.Detach(); release.TrySetResult(); services.Shutdown(); }
    }

    [Theory]
    [InlineData(0)]
    [InlineData(1)]
    public async Task IdenticalHighlightsSurviveRepeatedCountOnlyRefreshes(int additional)
    {
        var ct = TestContext.Current.CancellationToken;
        var game = new GameEntry { Id = "local:continuity", Title = "Awards", Store = StoreKind.Local, Installed = true, Owned = true };
        var catalog = new OfflineCatalog { Unlocked = 3 };
        using var achievements = new AchievementService([catalog], Path.Combine(_tempDir, "awards.json"));
        await achievements.RefreshAsync(game, ct);
        var before = achievements.ReadPage(game.Id);
        Assert.Contains(before.Entries, row => row.Definition.ExternalId == "a0" && row.State.Unlocked);
        catalog.CountOnly = true;
        catalog.Unlocked += additional;
        for (var attempt = 0; attempt < 2; attempt++)
        {
            await achievements.RefreshAsync(game, ct);
            var partial = achievements.ReadPage(game.Id);
            Assert.Equal(before.CoverageRevision, partial.CoverageRevision);
            Assert.Equal(3 + additional, partial.Summary!.Unlocked);
            Assert.Empty(partial.Entries);
        }
        catalog.CountOnly = false;
        await achievements.RefreshAsync(game, ct);
        var recovered = achievements.ReadPage(game.Id);
        Assert.Contains(recovered.Entries, row => row.Definition.ExternalId == "a0" && row.State.Unlocked);
        Assert.Equal(before.CoverageRevision, recovered.CoverageRevision);
        Assert.False(achievements.IsCurrentRevision(before));
    }

    [Theory]
    [InlineData("locked-only")]
    [InlineData("rotating")]
    public async Task PartialHighlightsAfterACountOnlyGapKeepEarlierUnlocks(string vector)
    {
        var ct = TestContext.Current.CancellationToken;
        var game = new GameEntry { Id = "local:highlights", Title = "Awards", Store = StoreKind.Local, Installed = true, Owned = true };
        var catalog = new OfflineCatalog { Unlocked = 3 };
        using var achievements = new AchievementService([catalog], Path.Combine(_tempDir, "awards.json"));
        await achievements.RefreshAsync(game, ct);
        var before = achievements.ReadPage(game.Id);
        catalog.CountOnly = true;
        await achievements.RefreshAsync(game, ct);
        catalog.CountOnly = false;
        int[][] vectors = vector == "locked-only" ? [[9], [9, 10]] : [[1], [2, 9], [0, 11]];
        foreach (var shown in vectors)
        {
            catalog.Shown = shown;
            await achievements.RefreshAsync(game, ct);
            var page = achievements.ReadPage(game.Id);
            Assert.Equal(before.CoverageRevision, page.CoverageRevision);
            Assert.Equal(3, page.Summary!.Unlocked);
            Assert.Equal(shown.Length, page.Entries.Count);
        }
        catalog.Shown = null;
        await achievements.RefreshAsync(game, ct);
        var recovered = achievements.ReadPage(game.Id);
        Assert.Equal(before.CoverageRevision, recovered.CoverageRevision);
        Assert.Contains(recovered.Entries, row => row.Definition.ExternalId == "a0" && row.State.Unlocked);
    }

    [Theory]
    [InlineData("named-locked")]
    [InlineData("count-filled")]
    [InlineData("too-many")]
    public async Task APartialVectorRetiresAnUnlockOnlyWithEvidence(string evidence)
    {
        var ct = TestContext.Current.CancellationToken;
        var game = new GameEntry { Id = "local:evidence", Title = "Awards", Store = StoreKind.Local, Installed = true, Owned = true };
        var catalog = new OfflineCatalog { Unlocked = 3 };
        using var achievements = new AchievementService([catalog], Path.Combine(_tempDir, "awards.json"));
        await achievements.RefreshAsync(game, ct);
        var before = achievements.ReadPage(game.Id);
        catalog.CountOnly = true;
        await achievements.RefreshAsync(game, ct);
        catalog.CountOnly = false;
        catalog.FirstUnlocked = 1;
        catalog.Shown = evidence switch
        {
            "named-locked" => [0],
            "count-filled" => [1, 2, 3],
            _ => [3],
        };
        await achievements.RefreshAsync(game, ct);
        var corrected = achievements.ReadPage(game.Id);
        Assert.True(corrected.CoverageRevision > before.CoverageRevision);
        Assert.DoesNotContain(corrected.Entries, row => row.Definition.ExternalId == "a0" && row.State.Unlocked);
    }

    [Theory]
    [InlineData("lower")]
    [InlineData("replace")]
    [InlineData("catalog")]
    [InlineData("hidden-change")]
    public async Task ARetractedAwardCannotReturnWhenADifferentUnlockRestoresTheSameCount(string correction)
    {
        var ct = TestContext.Current.CancellationToken;
        var game = new GameEntry { Id = "local:correction", Title = "Awards", Store = StoreKind.Local, Installed = true, Owned = true };
        var catalog = new OfflineCatalog { Unlocked = 3 };
        using var achievements = new AchievementService([catalog], Path.Combine(_tempDir, "awards.json"));
        await achievements.RefreshAsync(game, ct);
        var before = achievements.ReadPage(game.Id);
        Assert.Contains(before.Entries, entry => entry.Definition.ExternalId == "a0" && entry.State.Unlocked);
        await achievements.RefreshAsync(game, ct);
        Assert.Equal(before.CoverageRevision, achievements.ReadPage(game.Id).CoverageRevision);

        if (correction == "hidden-change")
        {
            catalog.CountOnly = true;
            await achievements.RefreshAsync(game, ct);
            Assert.Equal(before.CoverageRevision, achievements.ReadPage(game.Id).CoverageRevision);
            catalog.CountOnly = false;
        }
        catalog.FirstUnlocked = 1;
        if (correction == "lower") catalog.Unlocked = 2;
        if (correction == "catalog") catalog.Total = 16;
        await achievements.RefreshAsync(game, ct);
        var corrected = achievements.ReadPage(game.Id);
        Assert.True(corrected.CoverageRevision > before.CoverageRevision);
        Assert.False(achievements.IsCurrentRevision(before));
        Assert.DoesNotContain(corrected.Entries, row => row.Definition.ExternalId == "a0" && row.State.Unlocked);
        catalog.Total = 15;
        catalog.Unlocked = 3;
        await achievements.RefreshAsync(game, ct);
        var after = achievements.ReadPage(game.Id);
        Assert.Equal(before.Summary!.Unlocked, after.Summary!.Unlocked);
        Assert.Equal(before.Summary.Total, after.Summary.Total);
        Assert.Contains(after.Entries, entry => entry.Definition.ExternalId == "a3" && entry.State.Unlocked);
        Assert.True(after.CoverageRevision > before.CoverageRevision);
        var stable = after.CoverageRevision;
        catalog.Unlocked++;
        await achievements.RefreshAsync(game, ct);
        Assert.Equal(stable, achievements.ReadPage(game.Id).CoverageRevision);
    }

    [Fact]
    public async Task PageAwardsUseOnlyCurrentHighlightsAndKeepTheProvidersTotals()
    {
        var ct = TestContext.Current.CancellationToken;
        var game = new GameEntry { Id = "local:partial", Title = "Awards", Store = StoreKind.Local, Installed = true, Owned = true };
        LibraryDiskCache.Save([game], new Dictionary<string, string?>());
        var catalog = new OfflineCatalog { Partial = true };
        var achievements = new AchievementService([catalog], Path.Combine(_tempDir, "achievements.json"));
        var services = new AppServices(new AppUpdateService(), achievements, []);
        using var transport = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            var hour = DateTime.Now.Hour;
            services.Settings.ApplyDownloadPatch(null, (hour + 4) % 24, (hour + 6) % 24, false, null);
            bridge.Attach(transport);
            await services.Library.WarmFromDiskAsync();
            var snapshot = await achievements.RefreshAsync(game, ct);
            Assert.Equal(AchievementCoverageStatus.Partial, snapshot.Coverage);
            Assert.Equal("a1", Assert.Single(achievements.GetEntries(game.Id)).Definition.ExternalId);
            using var extras = await transport.RequestAsync("extras", "game.extras", new { id = game.Id }, ct);
            var items = extras.RootElement.GetProperty("result");
            Assert.Equal("a1", Assert.Single(items.GetProperty("achievements").EnumerateArray()).GetProperty("id").GetString());
            Assert.Equal(15, items.GetProperty("achievementsTotal").GetInt32());
            Assert.Equal(6, items.GetProperty("achievementsUnlocked").GetInt32());
            using var details = await transport.RequestAsync("details", "game.details", new { id = game.Id }, ct);
            var facts = details.RootElement.GetProperty("result");
            Assert.Equal(15, facts.GetProperty("achievementsTotal").GetInt32());
            Assert.Equal(6, facts.GetProperty("achievementsUnlocked").GetInt32());
            Assert.Equal("Award 1", Assert.Single(facts.GetProperty("recentAchievements").EnumerateArray()).GetProperty("name").GetString());
            Assert.Equal(items.GetProperty("accountRevision").GetInt64(), facts.GetProperty("accountRevision").GetInt64());
            var ownership = items.GetProperty("coverageRevision").GetInt64();
            Assert.True(ownership > 0);
            Assert.Equal(ownership, facts.GetProperty("coverageRevision").GetInt64());
            Assert.DoesNotContain("coverageKey", items.GetRawText(), StringComparison.OrdinalIgnoreCase);
            catalog.Account = "next-player";
            using var switched = await transport.RequestAsync("empty", "game.extras", new { id = game.Id }, ct);
            Assert.DoesNotContain("Award 1", switched.RootElement.GetRawText());
            Assert.Empty(achievements.GetEntries(game.Id));
            var empty = switched.RootElement.GetProperty("result").GetProperty("coverageRevision").GetInt64();
            Assert.True(empty > ownership);
            await achievements.RefreshAsync(game, ct);
            using var next = await transport.RequestAsync("next", "game.extras", new { id = game.Id }, ct);
            var visible = next.RootElement.GetProperty("result");
            Assert.True(visible.GetProperty("coverageRevision").GetInt64() > empty);
            Assert.Equal(items.GetProperty("achievementsTotal").GetInt32(), visible.GetProperty("achievementsTotal").GetInt32());
            Assert.Equal(items.GetProperty("accountRevision").GetInt64(), visible.GetProperty("accountRevision").GetInt64());
            Assert.DoesNotContain(catalog.Account, visible.GetRawText());
        }
        finally { bridge.Detach(); services.Shutdown(); }
    }

    [Fact]
    public async Task GameExtrasIncludesEveryLockedAndUnlockedAward()
    {
        var ct = TestContext.Current.CancellationToken;
        var game = new GameEntry { Id = "local:fixture", Title = "Fixture", Store = StoreKind.Local, Installed = true, Owned = true };
        LibraryDiskCache.Save([game], new Dictionary<string, string?>());
        var achievements = new AchievementService([new OfflineCatalog()], Path.Combine(_tempDir, "achievements.json"));
        var services = new AppServices(new AppUpdateService(), achievements, []);
        using var transport = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        bridge.Attach(transport);
        try
        {
            await services.Library.WarmFromDiskAsync();
            await achievements.RefreshAsync(game, ct);
            Assert.Equal(15, achievements.GetEntries(game.Id).Count);
            using var reply = await transport.RequestAsync("extras", "game.extras", new { id = game.Id }, ct);
            var rows = reply.RootElement.GetProperty("result").GetProperty("achievements").EnumerateArray().ToArray();
            Assert.Equal(15, rows.Length);
            Assert.Equal(6, rows.Count(row => row.GetProperty("unlocked").GetBoolean()));
            var hidden = rows.Single(row => row.GetProperty("id").GetString() == "a14");
            Assert.Equal("Hidden achievement", hidden.GetProperty("name").GetString());
            Assert.Equal("", hidden.GetProperty("description").GetString());
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Fact]
    public async Task LibrarySortSetIsReturnedInTheNextShellBootstrap()
    {
        var ct = TestContext.Current.CancellationToken;
        foreach (var save in new[] { true, false })
        {
            var (services, bridge, transport) = CreateUninitializedBridge();
            try
            {
                if (save)
                {
                    using var reply = await transport.RequestAsync("save", "settings.set", new { sortMode = "played" }, ct);
                    Assert.Equal("played", reply.RootElement.GetProperty("result").GetProperty("sortMode").GetString());
                }
                else
                {
                    using var boot = await transport.RequestAsync("restart", "shell.bootstrap", ct: ct);
                    var result = boot.RootElement.GetProperty("result");
                    Assert.Equal("played", result.GetProperty("settings").GetProperty("sortMode").GetString());
                    Assert.Equal("played", result.GetProperty("library").GetProperty("sortMode").GetString());
                }
            }
            finally
            {
                bridge.Detach();
                transport.Dispose();
                services.Shutdown();
            }
        }
    }

    [Fact]
    public async Task PopUpSoundPreviewsAtTheSavedVolumeAndZeroIsSilent()
    {
        var ct = TestContext.Current.CancellationToken;
        var plays = System.Threading.Channels.Channel.CreateUnbounded<(string Path, double Volume)>();
        SoundPlayer.TestOutput.Value = (path, volume) => plays.Writer.TryWrite((path, volume));
        var (services, bridge, transport) = CreateUninitializedBridge();
        try
        {
            using var set = await transport.RequestAsync("level", "settings.set", new { achievementVolume = 35 }, ct);
            var preview = await plays.Reader.ReadAsync(ct).AsTask().WaitAsync(TimeSpan.FromSeconds(10), ct);
            Assert.Equal(0.35, preview.Volume);
            Assert.Equal("common.wav", Path.GetFileName(preview.Path));
            foreach (var tier in new[] { "common", "rare", "epic", "legendary", "completion" })
            {
                var wave = new FileInfo(Path.Combine(Path.GetDirectoryName(preview.Path)!, tier + ".wav"));
                Assert.True(wave.Exists && wave.Length > 44, wave.FullName);
            }
            using var off = await transport.RequestAsync("mute", "settings.set", new { achievementVolume = 0 }, ct);
            Assert.Equal(0, services.Settings.Current.AchievementVolume);
            Assert.False(plays.Reader.TryRead(out _));
        }
        finally
        {
            SoundPlayer.TestOutput.Value = null;
            bridge.Detach();
            transport.Dispose();
            services.Shutdown();
        }
    }

    [Fact]
    public async Task TwoUnlocksReachTheOverlayWithNamesAndBundledIcons()
    {
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(TestContext.Current.CancellationToken);
        limit.CancelAfter(TimeSpan.FromSeconds(60));
        var ct = limit.Token;
        var services = new AppServices();
        services.Initialize();
        var plays = System.Threading.Channels.Channel.CreateUnbounded<(string Path, double Volume)>();
        SoundPlayer.TestOutput.Value = (path, volume) => plays.Writer.TryWrite((path, volume));
        services.Settings.UpdateProfile(s => s.AchievementVolume = 35);
        var pipe = $"exo-achievements-{Guid.NewGuid():N}";
        using var transport = new NamedPipeHostTransport(pipe);
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        bridge.Attach(transport);
        try
        {
            transport.Start();
            using var client = new NamedPipeClientStream(".", pipe, PipeDirection.InOut, PipeOptions.Asynchronous);
            await client.ConnectAsync(ct);
            using var writer = new StreamWriter(client, new UTF8Encoding(false), leaveOpen: true) { AutoFlush = true };
            using var reader = new StreamReader(client, Encoding.UTF8, false, leaveOpen: true);
            await writer.WriteLineAsync("""{"version":1,"id":"ready","method":"shell.heartbeat","params":{"frames":1}}""".AsMemory(), ct);
            while (true)
            {
                using var reply = JsonDocument.Parse((await reader.ReadLineAsync(ct))!);
                if (reply.RootElement.TryGetProperty("id", out var id) && id.GetString() == "ready") break;
            }
            var probePath = Environment.GetEnvironmentVariable("EXO_OVERLAY_PROBE_EXE");
            var desktop = Environment.GetEnvironmentVariable("EXO_OVERLAY_GAME_TEST") == "1";
            if (desktop) Assert.False(string.IsNullOrEmpty(probePath));
            using var game = desktop ? MockExo.At(100, 100, 480, 320, activatable: true) : null;
            if (game is not null)
            {
                DiscordHostTests.ClickAt(new Services.DiscordHost.GuestWindow.Point { X = 200, Y = 200 }, game.Hwnd);
                Assert.True(StandIn.WaitFor(() => Services.DiscordHost.GuestWindow.GetForegroundWindow() == game.Hwnd, 5000),
                    "The game fixture must be in front for the unlocks.");
            }
            Assert.Equal(35, services.Settings.Current.AchievementVolume);
            foreach (var tier in new[] { "common", "epic" })
                Services.Achievements.AchievementWatch.Preview(tier);
            var unlocks = new List<JsonElement>();
            while (unlocks.Count < 2)
            {
                using var msg = JsonDocument.Parse((await reader.ReadLineAsync(ct))!);
                if (msg.RootElement.TryGetProperty("event", out var name) && name.GetString() == "achievement.unlocked")
                    unlocks.Add(msg.RootElement.GetProperty("data").Clone());
            }
            Assert.Equal(["First Light", "Unbroken"], unlocks.Select(u => u.GetProperty("name").GetString()).Order());
            Assert.All(unlocks, u => {
                Assert.StartsWith("data:image/", u.GetProperty("icon").GetString());
                Assert.False(u.GetProperty("held").GetBoolean());
            });
            var sounds = new[] { await plays.Reader.ReadAsync(ct), await plays.Reader.ReadAsync(ct) };
            Assert.Equal(["common.wav", "epic.wav"], sounds.Select(sound => Path.GetFileName(sound.Path)).Order());
            Assert.All(sounds, sound => Assert.Equal(0.35, sound.Volume));
            services.Settings.UpdateProfile(s => s.AchievementVolume = 0);
            Services.Achievements.AchievementWatch.Preview("rare");
            while (true)
            {
                using var msg = JsonDocument.Parse((await reader.ReadLineAsync(ct))!);
                if (msg.RootElement.TryGetProperty("event", out var name) && name.GetString() == "achievement.unlocked") break;
            }
            Assert.False(plays.Reader.TryRead(out _));
            if (probePath is { Length: > 0 } exe)
            {
                var fixture = Path.Combine(_tempDir, "unlocks.json");
                var report = Path.Combine(_tempDir, "overlay.json");
                await File.WriteAllTextAsync(fixture, JsonSerializer.Serialize(unlocks), ct);
                using var probe = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(exe)
                {
                    UseShellExecute = false,
                    ArgumentList = { "--overlay-probe", report },
                    Environment = { ["EXO_OVERLAY_UNLOCKS"] = fixture },
                })!;
                await probe.WaitForExitAsync(ct);
                Assert.Equal(0, probe.ExitCode);
                if (game is not null)
                    Assert.Equal(game.Hwnd, Services.DiscordHost.GuestWindow.GetForegroundWindow());
                using var doc = JsonDocument.Parse(await File.ReadAllTextAsync(report, ct));
                var state = doc.RootElement;
                Assert.True(state.GetProperty("shown").GetProperty("visible").GetBoolean());
                var cards = state.GetProperty("cards").EnumerateArray().ToArray();
                Assert.Equal(["First Light", "Unbroken"], cards.Select(c => c.GetProperty("title").GetString()).Order());
                Assert.All(cards, c =>
                {
                    Assert.True(c.GetProperty("icon").GetBoolean());
                    Assert.Equal(state.GetProperty("hold").GetDouble(), c.GetProperty("hold").GetDouble());
                });
                Assert.True(state.GetProperty("elapsed").GetDouble() >= state.GetProperty("hold").GetDouble());
                Assert.True(state.GetProperty("hidden").GetBoolean());
            }
        }
        finally
        {
            SoundPlayer.TestOutput.Value = null;
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Fact]
    public async Task ShellBootstrapAnswersCompletelyBeforeDeferredServicesRun()
    {
        var ct = TestContext.Current.CancellationToken;
        var (services, bridge, transport) = CreateUninitializedBridge();
        try
        {
            using var reply = await transport.RequestAsync("boot-1", "shell.bootstrap", ct: ct);
            var root = reply.RootElement;
            Assert.True(root.GetProperty("ok").GetBoolean());
            var result = root.GetProperty("result");
            Assert.True(result.GetProperty("ok").GetBoolean());
            Assert.True(result.GetProperty("artBase").TryGetProperty("covers", out var covers));
            Assert.False(string.IsNullOrWhiteSpace(covers.GetString()));
            Assert.False(string.IsNullOrWhiteSpace(result.GetProperty("settings").GetProperty("appVersion").GetString()));
            Assert.Equal(JsonValueKind.Array, result.GetProperty("library").GetProperty("games").ValueKind);
            Assert.True(result.GetProperty("musicPlayback").GetProperty("ok").GetBoolean());
            Assert.False(result.TryGetProperty("discordStatus", out _));
            Assert.False(result.TryGetProperty("binaryMediaPipe", out _));
        }
        finally
        {
            bridge.Detach();
            transport.Dispose();
            services.Shutdown();
        }
    }

    [Fact]
    public void ARefusedLibraryReplayDoesNotActivateTheCandidate()
    {
        var services = new AppServices(new AppUpdateService(), adapters: []);
        using var primary = new RecordingTransport();
        using var next = new RecordingTransport { RefuseNextLibrary = true };
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            bridge.Attach(primary);
            bridge.BeginHandover();
            bridge.AttachSecondary(next);
            Assert.False(bridge.MarkHandoverCandidateReady());
            bridge.BroadcastEvent("library.updated", new LibraryResponseDto { Count = 1 });
            Assert.Equal([1], primary.LibrarySizes);
            Assert.Empty(next.LibrarySizes);
            Assert.Same(next, bridge.AbortHandoverCandidate());
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }
    }


    [Theory]
    [InlineData(false, false)]
    [InlineData(false, true)]
    [InlineData(true, false)]
    [InlineData(true, true)]
    public void OnlySuccessfulLibraryDeliveriesSuppressRepeatsAcrossHandover(bool resetNext, bool promote)
    {
        var services = new AppServices(new AppUpdateService(), adapters: []);
        using var primary = new RecordingTransport();
        using var next = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        void Publish(int size) => bridge.BroadcastEvent("library.updated", new LibraryResponseDto
        {
            Count = size,
            Games = Enumerable.Range(0, size).Select(i => new GamePageDto { Id = $"local:{i}" }).ToList(),
        });
        try
        {
            bridge.Attach(primary);
            bridge.BeginHandover();
            bridge.AttachSecondary(next);
            Publish(1);
            Publish(1);
            Assert.Empty(next.LibrarySizes);
            Assert.True(bridge.MarkHandoverCandidateReady());
            var (reset, other) = resetNext ? (next, primary) : (primary, next);
            reset.TriggerReset();
            Publish(1);
            other.RefuseNextLibrary = true;
            Publish(2);
            Publish(2);
            Assert.Equal([1, 1, 2], reset.LibrarySizes.ToArray());
            Assert.Equal([1, 2], other.LibrarySizes.ToArray());

            var (active, retired) = promote ? (next, primary) : (primary, next);
            Assert.Same(retired, promote ? bridge.PromoteHandoverCandidate() : bridge.AbortHandoverCandidate());
            var prior = retired.LibrarySizes.ToArray();
            var expected = active.LibrarySizes.ToList();
            for (var mask = 0; mask < 32; mask++)
            for (var bit = 0; bit < 5; bit++)
            {
                var count = (mask >> bit) & 1;
                Publish(count);
                if (expected[^1] != count) expected.Add(count);
            }
            Assert.Equal(expected, active.LibrarySizes);
            Assert.Equal(prior, retired.LibrarySizes.ToArray());
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Theory]
    [InlineData("library.get")]
    [InlineData("shell.bootstrap")]
    public async Task FetchingTheLibraryOnAReplacementPipeCannotSilenceTheCurrentWindow(string method)
    {
        var ct = TestContext.Current.CancellationToken;
        var services = new AppServices(new AppUpdateService(), adapters: []);
        using var primary = new RecordingTransport();
        using var next = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            await services.Library.GetLibraryAsync(ct: ct);
            bridge.Attach(primary);
            bridge.AttachSecondary(next);
            using var reply = await next.RequestAsync("next-library", method, ct: ct);
            Assert.True(reply.RootElement.GetProperty("ok").GetBoolean());
            Assert.False(primary.LibraryUpdated.Task.IsCompleted);
            bridge.OnLibraryUpdated();
            var update = await primary.LibraryUpdated.Task.WaitAsync(TimeSpan.FromSeconds(5), ct);
            var result = reply.RootElement.GetProperty("result");
            var library = method == "library.get" ? result : result.GetProperty("library");
            Assert.Equal(library.GetProperty("count").GetInt32(), update.GetProperty("count").GetInt32());
            Assert.False(next.LibraryUpdated.Task.IsCompleted);
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Fact]
    public async Task AReplyCannotCrossAResetEvenWhenTheTransportAndRequestIdAreReused()
    {
        using var stop = CancellationTokenSource.CreateLinkedTokenSource(TestContext.Current.CancellationToken);
        var services = new AppServices(new AppUpdateService(), adapters: []);
        using var transport = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            bridge.Attach(transport);
            var calls = 0;
            bridge.HandOverUi = () =>
            {
                if (++calls == 1) transport.TriggerReset();
                return Task.FromResult(UiHandoverResult.Completed());
            };
            var dropped = transport.RequestAsync("1", "ui.handOver", ct: stop.Token);
            Assert.Equal(1, calls);
            await stop.CancelAsync();
            await Assert.ThrowsAnyAsync<OperationCanceledException>(async () => { using var reply = await dropped; });
            using var fresh = await transport.RequestAsync("1", "ui.handOver", ct: TestContext.Current.CancellationToken);
            Assert.True(fresh.RootElement.GetProperty("ok").GetBoolean());
            Assert.Equal(2, calls);
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Theory]
    [InlineData(false, false)]
    [InlineData(false, true)]
    [InlineData(true, false)]
    [InlineData(true, true)]
    public async Task AWindowCanOnlyCancelItsOwnRequests(bool cancelOnNext, bool reset)
    {
        var ct = TestContext.Current.CancellationToken;
        var services = new AppServices(new AppUpdateService(), adapters: []);
        using var primary = new RecordingTransport();
        using var next = new RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            await services.Library.GetLibraryAsync(ct: ct);
            bridge.Attach(primary);
            bridge.AttachSecondary(next);
            var (sender, other) = cancelOnNext ? (next, primary) : (primary, next);
            sender.Cancel("1");
            other.Cancel("2");
            if (reset) sender.TriggerReset();
            using var otherFirst = await other.RequestAsync("1", "library.get", ct: ct);
            using var senderFirst = await sender.RequestAsync("1", "library.get", ct: ct);
            using var senderSecond = await sender.RequestAsync("2", "library.get", ct: ct);
            using var otherSecond = await other.RequestAsync("2", "library.get", ct: ct);
            Assert.True(otherFirst.RootElement.GetProperty("ok").GetBoolean());
            Assert.Equal(reset, senderFirst.RootElement.GetProperty("ok").GetBoolean());
            Assert.True(senderSecond.RootElement.GetProperty("ok").GetBoolean());
            Assert.False(otherSecond.RootElement.GetProperty("ok").GetBoolean());
            Assert.Contains("cancel", otherSecond.RootElement.GetProperty("error").GetString(), StringComparison.OrdinalIgnoreCase);
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Fact]
    public async Task LibraryGetAnswersBeforeDeferredServicesAndHonorsAntiCheatChoice()
    {
        var ct = TestContext.Current.CancellationToken;
        var (services, bridge, transport) = CreateUninitializedBridge();
        try
        {
            services.Settings.SetSteamWithoutAntiCheat("steam:440", true);
            var probe = new GameEntry { Id = "steam:440", Title = "Team Fortress 2", Store = StoreKind.Steam };
            Assert.True(AntiCheatCheck.ChoseWithoutAntiCheat(probe));

            using var reply = await transport.RequestAsync("lib-1", "library.get", ct: ct);
            var root = reply.RootElement;
            Assert.True(root.GetProperty("ok").GetBoolean());
            var result = root.GetProperty("result");
            Assert.Equal(JsonValueKind.Array, result.GetProperty("games").ValueKind);
            Assert.Equal(JsonValueKind.Array, result.GetProperty("stores").ValueKind);
            Assert.False(string.IsNullOrWhiteSpace(result.GetProperty("sortMode").GetString()));
        }
        finally
        {
            bridge.Detach();
            transport.Dispose();
            services.Shutdown();
        }
    }

    [Fact]
    public async Task MusicPlaybackWiresHeadlessMusicBeforeDeferredStartup()
    {
        var ct = TestContext.Current.CancellationToken;
        var (services, bridge, transport) = CreateUninitializedBridge();
        try
        {
            Assert.False(services.IsHeadlessMusicCreated);
            using var reply = await transport.RequestAsync("music-1", "music.playback", ct: ct);
            var root = reply.RootElement;
            Assert.True(root.GetProperty("ok").GetBoolean());
            Assert.True(root.GetProperty("result").GetProperty("ok").GetBoolean());
            Assert.True(services.IsHeadlessMusicCreated);
        }
        finally
        {
            bridge.Detach();
            transport.Dispose();
            services.Shutdown();
        }
    }

    [Fact]
    public async Task HeadlessMusicBootstrapReturnsLivePlaybackWhenReadyWithinBudget()
    {
        var fp = new HeadlessMusicService.PlaybackFingerprint(
            "spotify", "playing", "Midnight City", "M83", "Hurry Up", 12_000, 240_000, true, true, true, true, true);
        var dto = HeadlessMusicService.BuildPlaybackDto(
            fp.Provider, fp.Status, fp.Title, fp.Artist, fp.Album, fp.PositionMs, fp.DurationMs,
            fp.CanPlay, fp.CanPause, fp.CanPrev, fp.CanNext, fp.CanSeek);

        using var svc = new HeadlessMusicService(
            managerReadyOverride: () => Task.FromResult(true),
            snapshotOverride: _ => Task.FromResult<(object?, HeadlessMusicService.PlaybackFingerprint?)>((dto, fp)));
        svc.Attach((_, _) => { }, () => false);

        var response = await svc.PlaybackBootstrapAsync(TimeSpan.FromMilliseconds(200));
        var json = JsonSerializer.SerializeToElement(response);
        Assert.True(json.GetProperty("ok").GetBoolean());
        Assert.Equal("Midnight City", json.GetProperty("playback").GetProperty("title").GetString());
    }

    [Fact]
    public async Task HeadlessMusicBootstrapPushesFollowUpEventWhenSnapshotExceedsBudget()
    {
        var ct = TestContext.Current.CancellationToken;
        var gate = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var fp = new HeadlessMusicService.PlaybackFingerprint(
            "spotify", "playing", "Resonance", "HOME", "Odyssey", 5_000, 212_000, true, true, true, true, true);
        var dto = HeadlessMusicService.BuildPlaybackDto(
            fp.Provider, fp.Status, fp.Title, fp.Artist, fp.Album, fp.PositionMs, fp.DurationMs,
            fp.CanPlay, fp.CanPause, fp.CanPrev, fp.CanNext, fp.CanSeek);
        var pushed = new TaskCompletionSource<JsonElement>(TaskCreationOptions.RunContinuationsAsynchronously);
        var calls = 0;

        using var svc = new HeadlessMusicService(
            managerReadyOverride: async () =>
            {
                await gate.Task;
                return true;
            },
            snapshotOverride: async _ =>
            {
                if (Interlocked.Increment(ref calls) == 1)
                    await gate.Task;
                return (dto, fp);
            });
        svc.Attach((name, data) =>
        {
            if (name == "music.playback" && data is not null)
                pushed.TrySetResult(JsonSerializer.SerializeToElement(data));
        }, () => false);

        var response = await svc.PlaybackBootstrapAsync(TimeSpan.FromMilliseconds(20));
        var json = JsonSerializer.SerializeToElement(response);
        Assert.True(json.GetProperty("ok").GetBoolean());
        Assert.Equal(JsonValueKind.Null, json.GetProperty("playback").ValueKind);

        gate.TrySetResult();
        var ev = await pushed.Task.WaitAsync(TimeSpan.FromSeconds(5), ct);
        Assert.Equal("Resonance", ev.GetProperty("title").GetString());
    }



    [Fact]
    public async Task DownloadsListStartsDownloadPolicyAndAppliesHoldBeforeDeferredServicesRun()
    {
        var ct = TestContext.Current.CancellationToken;
        var (services, bridge, transport) = CreateUninitializedBridge();
        try
        {
            var startHour = (DateTime.Now.Hour + 2) % 24;
            var endHour = (DateTime.Now.Hour + 4) % 24;
            services.Settings.ApplyDownloadPatch(
                pauseWhilePlaying: null,
                hoursStart: startHour,
                hoursEnd: endHour,
                anyTime: false,
                autoUpdate: null,
                keepAwake: null);

            using var reply = await transport.RequestAsync("dl-1", "downloads.list", ct: ct);
            var root = reply.RootElement;
            Assert.True(root.GetProperty("ok").GetBoolean());
            var result = root.GetProperty("result");
            Assert.True(result.GetProperty("ok").GetBoolean());
            Assert.Equal(JsonValueKind.Array, result.GetProperty("lines").ValueKind);
            var held = result.GetProperty("held").GetString();
            Assert.False(string.IsNullOrWhiteSpace(held));
            Assert.Contains("download hours", held, StringComparison.OrdinalIgnoreCase);

            services.Downloads.Start();
            using var replyAfterSecondStart = await transport.RequestAsync("dl-2", "downloads.list", ct: ct);
            Assert.True(replyAfterSecondStart.RootElement.GetProperty("ok").GetBoolean());
            Assert.Equal(held, replyAfterSecondStart.RootElement.GetProperty("result").GetProperty("held").GetString());
        }
        finally
        {
            bridge.Detach();
            transport.Dispose();
            services.Shutdown();
        }
    }

    [Fact]
    public async Task SettingsGetAndSetWorkBeforeDeferredServicesStart()
    {
        var ct = TestContext.Current.CancellationToken;
        var (services, bridge, transport) = CreateUninitializedBridge();
        try
        {
            using var getReply = await transport.RequestAsync("set-1", "settings.get", ct: ct);
            var getRoot = getReply.RootElement;
            Assert.True(getRoot.GetProperty("ok").GetBoolean());
            var settings = getRoot.GetProperty("result");
            Assert.False(string.IsNullOrWhiteSpace(settings.GetProperty("appVersion").GetString()));
            Assert.False(string.IsNullOrWhiteSpace(settings.GetProperty("sortMode").GetString()));
            Assert.False(string.IsNullOrWhiteSpace(settings.GetProperty("musicService").GetString()));

            var startHour = (DateTime.Now.Hour + 3) % 24;
            var endHour = (DateTime.Now.Hour + 5) % 24;
            using var setReply = await transport.RequestAsync("set-2", "settings.set", new
            {
                downloadHoursStart = startHour,
                downloadHoursEnd = endHour,
                autoUpdateGames = false,
            }, ct: ct);
            Assert.True(setReply.RootElement.GetProperty("ok").GetBoolean());
            Assert.Equal(startHour, setReply.RootElement.GetProperty("result").GetProperty("downloadHoursStart").GetInt32());

            using var dlReply = await transport.RequestAsync("dl-3", "downloads.list", ct: ct);
            Assert.Contains("download hours", dlReply.RootElement.GetProperty("result").GetProperty("held").GetString() ?? "", StringComparison.OrdinalIgnoreCase);
        }
        finally
        {
            bridge.Detach();
            transport.Dispose();
            services.Shutdown();
        }
    }
}
