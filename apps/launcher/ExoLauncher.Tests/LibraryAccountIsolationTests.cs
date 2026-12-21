using System.Text.Json;
using ExoLauncher.Adapters;
using ExoLauncher.Helpers;
using ExoLauncher.Models;
using ExoLauncher.Services;
using ExoLauncher.Services.SteamSignIn;

namespace ExoLauncher.Tests;

public sealed class LibraryAccountIsolationTests : IAsyncDisposable
{
    private const string InstalledId = "steam:499999937";
    private const string CloudId = "steam:499999939";
    private const string First = "Account-A";
    private const string Second = "Account-B";
    private readonly string _dir = Directory.CreateTempSubdirectory("exo-lib-scope-").FullName;
    private readonly string? _oldDir = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
    private readonly List<LibraryService> _services = [];
    private readonly TaskCompletionSource _releaseArtwork = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private readonly Task _artwork;
    private string? _install;
    private static CancellationToken Ct => TestContext.Current.CancellationToken;

    public LibraryAccountIsolationTests()
    {
        Flush();
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _dir);
        var games = new[] { InstalledId, CloudId, "steam:400", "steam:620", "epic:other" };
        _artwork = Task.WhenAll(games.Select(id => CoverArtService.RunSerializedArtworkOperationAsync(
            id, () => _releaseArtwork.Task, CancellationToken.None)));
    }

    public async ValueTask DisposeAsync()
    {
        try
        {
            foreach (var service in _services) service.DisposeWatchers();
            Flush();
        }
        finally
        {
            _releaseArtwork.TrySetResult();
            Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _oldDir);
            await _artwork.WaitAsync(TimeSpan.FromSeconds(10), CancellationToken.None);
            DeletionGate.DeleteDirectory(_dir, recursive: true);
        }
    }

    private static void Flush() => LibraryDiskCache.FlushPending(TimeSpan.FromSeconds(5));

    private sealed class Scoped(Func<CancellationToken, Task<IReadOnlyList<GameEntry>>> scan)
        : LibraryScanCancellationTests.ScriptedAdapter("steam", "Steam", StoreKind.Steam, scan),
            IObservedStoreAccount, IOwnedPlaytimeSource
    {
        private StoreAccountObservation? _account;
        public StoreAccountObservation Account => LazyInitializer.EnsureInitialized(ref _account, () => new(() => Scope));
        public string? Scope = First;
        public Action? AfterReadingScope;
        public Action? OnStoreProbe;

        public override bool IsAgentPresent()
        {
            OnStoreProbe?.Invoke();
            return base.IsAgentPresent();
        }

        public IReadOnlyDictionary<string, int>? Minutes;
        public IReadOnlyDictionary<string, int>? LastOwnedPlaytimeMinutes => Minutes;
        public string? GetActiveAccountScope()
        {
            var observed = Account.Read();
            AfterReadingScope?.Invoke();
            return observed;
        }
    }

    private LibraryService Library(params IStoreAdapter[] adapters)
    {
        var service = new LibraryService(adapters, new SettingsService(),
            new SteamOwnershipCatalog(Path.Combine(_dir, "verified.json")), includeMicrosoftStore: false);
        _services.Add(service);
        return service;
    }

    private GameEntry Row(bool installed, string lender = "Private lender") => new()
    {
        Id = installed ? InstalledId : CloudId,
        Store = StoreKind.Steam,
        Title = installed ? "Installed Adventure" : "Remote Adventure",
        LaunchTarget = installed ? "499999937" : "499999939",
        SteamAppType = "game",
        Path = installed ? _install ?? _dir : null,
        Installed = installed,
        Owned = true,
        FamilyShared = true,
        SharedBy = lender,
        EntitlementState = EntitlementState.Owned,
        CanInstall = !installed,
        LaunchNote = "Shared by Private lender.",
        Status = "Ready",
        Includes = [new IncludedGame("400", "Private game")],
        SizeBytes = 111,
        LastPlayedUtc = DateTimeOffset.UtcNow.AddDays(-1),
    };

    private static Dictionary<string, string?> Tags(string? scope) => new() { ["steam"] = scope };

    private static void OnlyTheMachineInstall(IReadOnlyList<GameEntry> rows)
    {
        var local = Assert.Single(rows);
        Assert.Equal(InstalledId, local.Id);
        Assert.True(local.Installed);
        Assert.False(local.Owned);
        Assert.False(local.FamilyShared);
        Assert.Null(local.SharedBy);
        Assert.Null(local.Includes);
        Assert.DoesNotContain("Private lender", local.LaunchNote);
        Assert.Equal(EntitlementState.Unverified, local.EntitlementState);
        Assert.False(local.CanInstall);
        Assert.Null(local.LastPlayedUtc);
        Assert.NotEqual(777, local.PlaytimeMinutes);
    }

    [Theory]
    [InlineData(Second, false, false)]
    [InlineData("account-a", false, false)]
    [InlineData(null, false, false)]
    [InlineData(Second, true, false)]
    [InlineData(Second, false, true)]
    public async Task CancellationCannotRetagThePreviousAccountsGames(string? next, bool switchDuringRead, bool cloudOnly)
    {
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var pause = false;
        var adapter = new Scoped(async token =>
        {
            if (!pause) return cloudOnly ? [Row(false)] : [Row(true), Row(false)];
            entered.TrySetResult();
            await Task.Delay(Timeout.InfiniteTimeSpan, token);
            return [];
        }) { Minutes = new Dictionary<string, int> { ["499999937"] = 777 } };
        var service = Library(adapter);
        var before = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        Assert.Contains(before, game => game.Id == CloudId && game.Owned);
        if (!cloudOnly) Assert.Equal(777, before.Single(game => game.Installed).PlaytimeMinutes);
        pause = true;
        if (!switchDuringRead) adapter.Scope = next;
        using var cancel = CancellationTokenSource.CreateLinkedTokenSource(Ct);
        var pending = service.GetLibraryAsync(force: true, fullScan: true, ct: cancel.Token);
        await entered.Task.WaitAsync(TimeSpan.FromSeconds(5), Ct);
        adapter.Scope = next;
        cancel.Cancel();
        var after = await pending.WaitAsync(TimeSpan.FromSeconds(5), Ct);
        if (cloudOnly) Assert.Empty(after);
        else OnlyTheMachineInstall(after);
        if (cloudOnly) Assert.Empty(service.PeekCachedLibrary());
        else OnlyTheMachineInstall(service.PeekCachedLibrary());
        Assert.Null(service.Find(CloudId));
        Flush();
        if (LibraryDiskCache.TryLoad(Tags(next)) is { } saved)
            OnlyTheMachineInstall(saved);
    }

    [Fact]
    public async Task AFailedReadAfterInvalidationKeepsOnlyInstalledFilesUntilItsAccountReturns()
    {
        var fail = false;
        var steam = new Scoped(_ => fail ? throw new IOException("Offline.") :
            Task.FromResult<IReadOnlyList<GameEntry>>([Row(true), Row(false)]));
        var service = Library(steam);
        _ = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        fail = true;
        steam.Scope = Second;
        service.Invalidate();
        OnlyTheMachineInstall(await service.GetLibraryAsync(ct: Ct));
        steam.Scope = First;
        var original = await service.GetLibraryAsync(ct: Ct);
        Assert.Contains(original, game => game.Id == CloudId && game.FamilyShared && game.Owned);
    }

    [Fact]
    public async Task AStoreCheckWhileTheScanIsValidatingCannotCacheTheOldLibrary()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var service = Library(steam);
        var beforePublish = 0;
        steam.AfterReadingScope = () =>
        {
            if (service.PeekCachedLibrary().Count != 0) return;
            var check = Assert.Single(service.StoreMatrix());
            Assert.False(check.cachePresent);
            beforePublish++;
        };
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        steam.AfterReadingScope = null;
        Assert.True(beforePublish > 0);
        Assert.True(Assert.Single(service.StoreMatrix()).cachePresent);
        steam.Scope = Second;
        Assert.Empty(service.LibraryForBroadcast());
        Assert.False(Assert.Single(service.StoreMatrix()).cachePresent);
    }

    [Fact]
    public async Task RefreshAllCanFinishWhileSettingsStillNeedsTheSlowStoreCheck()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([]));
        var services = new AppServices(new AppUpdateService(), adapters: [steam]);
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var release = new ManualResetEventSlim();
        var probes = 0;
        steam.OnStoreProbe = () =>
        {
            Interlocked.Increment(ref probes);
            started.TrySetResult();
            release.Wait(Ct);
        };
        Task<JsonDocument>? refresh = null;
        Task<JsonDocument>? settings = null;
        try
        {
            bridge.Attach(primary);
            var limit = TimeSpan.FromSeconds(8);
            refresh = Task.Run(() => primary.RequestAsync("refresh", "library.refreshAll", ct: Ct), Ct);
            await started.Task.WaitAsync(limit, Ct);
            settings = primary.RequestAsync("settings", "stores.matrix", ct: Ct);
            await refresh.WaitAsync(limit, Ct);
            var envelope = (await refresh).RootElement;
            Assert.True(envelope.GetProperty("ok").GetBoolean(), envelope.GetRawText());
            var result = envelope.GetProperty("result");
            Assert.Equal(0, result.GetProperty("stores").GetArrayLength());
            Assert.Equal(0, result.GetProperty("covers").GetInt32());
            Assert.False(settings.IsCompleted);
            release.Set();
            var reply = (await settings.WaitAsync(limit, Ct)).RootElement;
            Assert.True(reply.GetProperty("ok").GetBoolean(), reply.GetRawText());
            var current = Assert.Single(reply.GetProperty("result").EnumerateArray(), row => row.GetProperty("store").GetString() == "steam");
            Assert.Equal(1, probes);
            var after = result.GetProperty("storeChecksAfter").GetInt64();
            Assert.True(after > 0);
            var updated = await primary.StoresUpdated.Task.WaitAsync(limit, Ct);
            var observed = Assert.Single(updated.EnumerateArray(), row => row.GetProperty("store").GetString() == "steam");
            Assert.True(observed.GetProperty("checkSequence").GetInt64() > after);
            Assert.Equal(current.GetProperty("checkSequence").GetInt64(), observed.GetProperty("checkSequence").GetInt64());
        }
        finally
        {
            release.Set();
            try
            {
                if (refresh is not null) (await refresh.WaitAsync(TimeSpan.FromSeconds(5), Ct)).Dispose();
                if (settings is not null) (await settings.WaitAsync(TimeSpan.FromSeconds(5), Ct)).Dispose();
            }
            finally
            {
                bridge.Detach();
                services.Shutdown();
            }
        }
    }

    [Fact]
    public async Task RepeatedStoreInvalidationsDoNotAbortTheRestOfRefreshAll()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([]));
        var services = new AppServices(new AppUpdateService(), adapters: [steam]);
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        var probes = 0;
        steam.OnStoreProbe = () =>
        {
            Interlocked.Increment(ref probes);
            services.Library.InvalidateStoreMatrix();
        };
        try
        {
            bridge.Attach(primary);
            using var reply = await primary.RequestAsync("again", "library.refreshAll", ct: Ct)
                .WaitAsync(TimeSpan.FromSeconds(10), Ct);
            var envelope = reply.RootElement;
            Assert.True(envelope.GetProperty("ok").GetBoolean(), envelope.GetRawText());
            var result = envelope.GetProperty("result");
            Assert.True(result.GetProperty("ok").GetBoolean());
            Assert.Equal(0, result.GetProperty("achievements").GetInt32());
            Assert.Equal(0, result.GetProperty("covers").GetInt32());
            Assert.Equal(0, result.GetProperty("stores").GetArrayLength());
            Assert.True(probes > 1);
            Assert.Null(services.Library.PeekStoreMatrix());
            steam.OnStoreProbe = null;
            Assert.Contains(services.Library.StoreMatrix(), row => row.store == "steam");
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Fact]
    public async Task ACompletedAdaptersResultIsRecheckedBeforeItCanBePublished()
    {
        Scoped? steam = null;
        steam = new Scoped(_ =>
        {
            steam!.AfterReadingScope = () =>
            {
                steam.Scope = Second;
                steam.AfterReadingScope = null;
            };
            return Task.FromResult<IReadOnlyList<GameEntry>>([Row(true), Row(false)]);
        });
        var service = Library(steam);
        var current = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        Assert.Equal(Second, steam.Scope);
        Assert.DoesNotContain(current, game => game.Owned || game.FamilyShared || !game.Installed);
        Assert.Null(service.Find(CloudId));
    }

    [Fact]
    public async Task TheScopeAtPublicationTravelsWithTheRowsToDisk()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var service = Library(steam);
        service.LibraryUpdated += () => steam.Scope = Second;
        _ = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        Flush();
        Assert.Null(LibraryDiskCache.TryLoad(Tags(Second)));
        Assert.Equal(CloudId, Assert.Single(LibraryDiskCache.TryLoad(Tags(First))!).Id);
    }

    [Fact]
    public async Task HydratedRowsCannotBeReusedAfterAnAccountSwitchBeforeTheFirstScan()
    {
        LibraryDiskCache.Save([Row(false)], Tags(First));
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([]));
        var service = Library(steam);
        await service.WarmFromDiskAsync();
        Assert.NotNull(service.Find(CloudId));
        steam.Scope = Second;
        Assert.Empty(await service.GetLibraryAsync(ct: Ct));
        Assert.Null(service.Find(CloudId));
    }

    [Fact]
    public async Task TheOtherStoresRefreshCannotPublishThePreviousAccountsClaimsOrMinutes()
    {
        var offline = false;
        var steam = new Scoped(_ => offline ? throw new IOException("Offline.") :
            Task.FromResult<IReadOnlyList<GameEntry>>([Row(true), Row(false)]))
        {
            Minutes = new Dictionary<string, int> { ["499999937"] = 777 },
        };
        var epic = new LibraryScanCancellationTests.ScriptedAdapter("epic", "Epic", StoreKind.Epic,
            _ => Task.FromResult<IReadOnlyList<GameEntry>>([]));
        var service = Library(steam, epic);
        _ = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        steam.Scope = Second;
        offline = true;
        OnlyTheMachineInstall(await service.RefreshStoreAsync(StoreKind.Epic, Ct));
        OnlyTheMachineInstall(await service.RefreshDerivedStateAsync(Ct));
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task AccountChangesHideTheOldLibraryWhileTheStoreIsStillReading(bool targeted)
    {
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var resume = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var wait = false;
        var steam = new Scoped(async token =>
        {
            if (!wait) return [Row(true), Row(false)];
            entered.TrySetResult();
            await resume.Task.WaitAsync(token);
            throw new IOException("Offline.");
        });
        var service = Library(steam);
        _ = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        wait = true;
        steam.Scope = Second;
        var pending = targeted ? service.RefreshStoreAsync(StoreKind.Steam, Ct) : service.GetLibraryAsync(ct: Ct);
        try
        {
            await entered.Task.WaitAsync(TimeSpan.FromSeconds(5), Ct);
            OnlyTheMachineInstall(service.PeekCachedLibrary());
            Assert.Null(service.Find(CloudId));
        }
        finally { resume.TrySetResult(); }
        OnlyTheMachineInstall(await pending.WaitAsync(TimeSpan.FromSeconds(5), Ct));
        OnlyTheMachineInstall(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
    }

    [Fact]
    public async Task ADeletedInstallIsNotAResourceForTheNextAccount()
    {
        var offline = false;
        var steam = new Scoped(_ => offline ? throw new IOException("Offline.") :
            Task.FromResult<IReadOnlyList<GameEntry>>([Row(true), Row(false)]));
        var service = Library(steam);
        var install = Path.Combine(_dir, "Game");
        Directory.CreateDirectory(install);
        _install = install;
        _ = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        DeletionGate.DeleteDirectory(install, recursive: true);
        steam.Scope = Second;
        offline = true;
        Assert.Empty(await service.GetLibraryAsync(ct: Ct));
        Assert.Empty(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
    }

    [Fact]
    public async Task HydrationAbortsIfTheAccountChangedWhileReadingDisk()
    {
        LibraryDiskCache.Save([Row(false)], Tags(First));
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([]));
        steam.AfterReadingScope = () => steam.Scope = Second;
        var service = Library(steam);
        await service.WarmFromDiskAsync();
        Assert.Empty(service.PeekCachedLibrary());
        Assert.Empty(await service.GetLibraryAsync(ct: Ct));
    }

    [Fact]
    public async Task UnidentifiedAccountTagsCannotAuthorizeStoredClaims()
    {
        LibraryDiskCache.Save([Row(true), Row(false)], Tags(null));
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([])) { Scope = null };
        var service = Library(steam);
        await service.WarmFromDiskAsync();
        OnlyTheMachineInstall(service.PeekCachedLibrary());
    }

    [Fact]
    public async Task CancellingADifferentStoreCannotUndoAnEmptySuccessfulResult()
    {
        var completed = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var blocked = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var changed = false;
        Scoped? steam = null;
        steam = new Scoped(_ =>
        {
            if (!changed) return Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]);
            steam!.AfterReadingScope = () => completed.TrySetResult();
            return Task.FromResult<IReadOnlyList<GameEntry>>([]);
        });
        var epic = new LibraryScanCancellationTests.ScriptedAdapter("epic", "Epic", StoreKind.Epic, async token =>
        {
            if (!changed) return [];
            blocked.TrySetResult();
            await Task.Delay(Timeout.InfiniteTimeSpan, token);
            return [];
        });
        var service = Library(steam, epic);
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        changed = true;
        using var cancel = CancellationTokenSource.CreateLinkedTokenSource(Ct);
        var read = service.GetLibraryAsync(force: true, fullScan: true, ct: cancel.Token);
        await Task.WhenAll(completed.Task, blocked.Task).WaitAsync(TimeSpan.FromSeconds(5), Ct);
        cancel.Cancel();
        Assert.Empty(await read.WaitAsync(TimeSpan.FromSeconds(5), Ct));
        Assert.Empty(service.PeekCachedLibrary());
        Assert.Null(service.Find(CloudId));
    }

    [Fact]
    public async Task AnInterruptedSwitchIsRetriedOnTheNextOrdinaryRead()
    {
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var ready = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var phase = 0;
        var steam = new Scoped(async token =>
        {
            if (phase == 0) return [Row(false)];
            if (phase == 1)
            {
                entered.TrySetResult();
                await Task.Delay(Timeout.InfiniteTimeSpan, token);
            }
            return [Row(true)];
        });
        var service = Library(steam);
        _ = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        steam.Scope = Second;
        phase = 1;
        using var cancel = CancellationTokenSource.CreateLinkedTokenSource(Ct);
        var pending = service.GetLibraryAsync(force: true, fullScan: true, ct: cancel.Token);
        await entered.Task.WaitAsync(TimeSpan.FromSeconds(5), Ct);
        cancel.Cancel();
        Assert.Empty(await pending.WaitAsync(TimeSpan.FromSeconds(5), Ct));
        phase = 2;
        service.LibraryUpdated += () =>
        {
            if (service.Find(InstalledId) is { Owned: true }) ready.TrySetResult();
        };
        _ = await service.GetLibraryAsync(ct: Ct);
        await ready.Task.WaitAsync(TimeSpan.FromSeconds(5), Ct);
        Assert.Null(service.Find(CloudId));
        Assert.Equal(InstalledId, Assert.Single(service.PeekCachedLibrary()).Id);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task StartingHoursReplyBelongsToTheExactCopyEvenWhenItNamesTheCard(bool localFirst)
    {
        const string id = "local:other";
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]))
        {
            Minutes = new Dictionary<string, int> { ["499999939"] = 91 },
        };
        var local = new LibraryScanCancellationTests.ScriptedAdapter("local", "Local", StoreKind.Local,
            _ => Task.FromResult<IReadOnlyList<GameEntry>>([new GameEntry
            {
                Id = id, Title = Row(false).Title, Store = StoreKind.Local, Installed = localFirst,
                Owned = true, Path = localFirst ? _dir : null,
            }]));
        PlaytimeService.ForgetLoaded();
        var services = new AppServices(new AppUpdateService(), adapters: [steam, local]);
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            bridge.Attach(primary);
            var card = Assert.Single(await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
            Assert.Equal(localFirst ? id : CloudId, card.Id);
            Assert.Equal(2, card.Variants.Count);
            foreach (var minutes in new[] { 125, 0 })
            {
                using var reply = await primary.RequestAsync($"seed-{minutes}", "playtime.setSeed",
                    new { gameId = id, minutes }, Ct);
                var result = reply.RootElement.GetProperty("result");
                Assert.True(result.GetProperty("ok").GetBoolean(), result.GetRawText());
                Assert.Equal(minutes, result.GetProperty("playtimeMinutes").GetInt32());
                Assert.Equal(minutes > 0 ? "estimated" : "exact", result.GetProperty("playtimeKind").GetString());
                if (minutes > 0) Assert.Equal(minutes, result.GetProperty("seedMinutes").GetInt32());
                else Assert.True(!result.TryGetProperty("seedMinutes", out var seed) || seed.ValueKind == JsonValueKind.Null);
                var updated = Assert.Single(services.Library.PeekCachedLibrary());
                Assert.Equal(91 + minutes, updated.PlaytimeMinutes);
                Assert.Null(Assert.Single(updated.Variants, copy => copy.Store == StoreKind.Steam).PlaytimeSeedMinutes);
            }
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
            PlaytimeService.ForgetLoaded();
        }
    }

    [Fact]
    public async Task IdenticalInstalledRowsStillRetirePersonalGameDataWhenThePlayerChanges()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([new GameEntry
        {
            Id = InstalledId, Store = StoreKind.Steam, LaunchTarget = "499999937", Title = "Same game",
            Installed = true, Path = _dir, Owned = true, SteamAppType = "game",
        }]));
        var services = new AppServices(new AppUpdateService(), adapters: [steam]);
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        var id = 0;
        async Task<long> Revision(string method)
        {
            using var reply = await primary.RequestAsync($"rev{++id}", method, new { id = InstalledId }, Ct);
            var value = reply.RootElement.GetProperty("result");
            Assert.DoesNotContain(First, value.GetRawText());
            Assert.DoesNotContain(Second, value.GetRawText());
            if (method != "library.get") Assert.True(value.GetProperty("ok").GetBoolean(), value.GetRawText());
            return value.GetProperty("accountRevision").GetInt64();
        }
        try
        {
            bridge.Attach(primary);
            var hour = DateTime.Now.Hour;
            services.Settings.ApplyDownloadPatch(null, (hour + 4) % 24, (hour + 6) % 24, false, null);
            Assert.Single(await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
            var initial = await Revision("library.get");
            Assert.True(initial > 0);
            Assert.Equal(initial, await Revision("game.get"));
            Assert.Equal(initial, await Revision("game.details"));
            await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
            Assert.Equal(initial, await Revision("library.get"));
            steam.Scope = Second;
            await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
            var switched = await Revision("library.get");
            Assert.True(switched > initial);
            Assert.Equal(switched, await Revision("game.get"));
            Assert.Equal(switched, await Revision("game.details"));
            steam.Scope = First;
            await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
            Assert.True(await Revision("library.get") > switched);
        }
        finally { bridge.Detach(); services.Shutdown(); }
    }

    [Fact]
    public async Task PageLookupsRevalidateTheStoreBeforeReturningAnOldCloudGame()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var services = new AppServices(new AppUpdateService(), adapters: [steam]);
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            bridge.Attach(primary);
            var game = Assert.Single(await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
            Assert.Equal(CloudId, game.Id);
            using var before = await primary.RequestAsync("owned", "game.get", new { id = CloudId }, Ct);
            Assert.True(before.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());
            steam.Scope = Second;
            using var after = await primary.RequestAsync("switched", "game.get", new { id = CloudId }, Ct);
            Assert.False(after.RootElement.GetProperty("result").GetProperty("ok").GetBoolean());
            Assert.DoesNotContain("Private lender", after.RootElement.GetRawText());
            Assert.Null(services.Library.Find(CloudId));
        }
        finally { bridge.Detach(); services.Shutdown(); }
    }

    [Fact]
    public async Task GamePageReadsUseTheExactPrimaryEvenWhenAnotherCopyWasPlayedMoreRecently()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]))
        {
            Minutes = new Dictionary<string, int> { ["499999939"] = 91 },
        };
        var local = new LibraryScanCancellationTests.ScriptedAdapter("local", "Local", StoreKind.Local, _ =>
            Task.FromResult<IReadOnlyList<GameEntry>>([new GameEntry
            {
                Id = "local:other", Title = Row(false).Title, Store = StoreKind.Local, Installed = true,
                Owned = true, Path = _dir, SizeBytes = 123,
            }]));
        var services = new AppServices(new AppUpdateService(), adapters: [steam, local]);
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            bridge.Attach(primary);
            var hour = DateTime.Now.Hour;
            services.Settings.UpdateProfile(s => { s.DownloadHoursStart = (hour + 4) % 24; s.DownloadHoursEnd = (hour + 6) % 24; });
            var card = Assert.Single(await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
            Assert.Equal("local:other", card.Id);
            Assert.NotNull(card.LastPlayedUtc);
            Assert.True(card.PlaytimeMinutes >= 91);
            using var get = await primary.RequestAsync("current", "game.get", new { id = card.Id }, Ct);
            var result = get.RootElement.GetProperty("result").GetProperty("game");
            Assert.Equal(card.Id, result.GetProperty("id").GetString());
            Assert.True(!result.TryGetProperty("playtimeMinutes", out var minutes) || minutes.ValueKind == JsonValueKind.Null || minutes.GetInt32() == 0);
            using var details = await primary.RequestAsync("details", "game.details", new { id = card.Id }, Ct);
            var facts = details.RootElement.GetProperty("result");
            Assert.Equal(card.Id, facts.GetProperty("id").GetString());
            Assert.Equal(_dir, facts.GetProperty("installFolder").GetString());
            Assert.True(!facts.TryGetProperty("lastPlayedUtc", out var played) || played.ValueKind == JsonValueKind.Null);
            Assert.Equal(2, result.GetProperty("variants").GetArrayLength());
            Assert.Contains(result.GetProperty("stores").EnumerateArray(), store => store.GetString() == "steam");
            using var alternate = await primary.RequestAsync("other", "game.get", new { id = CloudId }, Ct);
            var other = alternate.RootElement.GetProperty("result").GetProperty("game");
            Assert.Equal(CloudId, other.GetProperty("id").GetString());
            Assert.Equal(91, other.GetProperty("playtimeMinutes").GetInt32());
            Assert.Equal(2, other.GetProperty("variants").GetArrayLength());
            steam.Scope = Second;
            using var switched = await primary.RequestAsync("switched", "game.get", new { id = card.Id }, Ct);
            var survivor = switched.RootElement.GetProperty("result").GetProperty("game");
            Assert.Equal(card.Id, survivor.GetProperty("id").GetString());
            Assert.DoesNotContain(CloudId, survivor.GetRawText());
            Assert.DoesNotContain("Private lender", survivor.GetRawText());
        }
        finally { bridge.Detach(); services.Shutdown(); }
    }

    [Fact]
    public async Task OtherCopiesNeverInheritTheSelectedAccountsLenderOrGameContents()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(true)]));
        var epic = new LibraryScanCancellationTests.ScriptedAdapter("epic", "Epic", StoreKind.Epic, _ =>
            Task.FromResult<IReadOnlyList<GameEntry>>([new GameEntry
            {
                Id = "epic:other", Title = Row(true).Title, Store = StoreKind.Epic,
                Status = "Not installed", CanInstall = true, Owned = true,
                LaunchNote = "Installs through Epic.", SizeBytes = 222,
            }]));
        var service = Library(steam, epic);
        var first = Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        Assert.Equal(InstalledId, first.Id);
        Assert.Equal(2, first.Variants.Count);
        void CheckEpic(LibraryService library)
        {
            var copy = library.Find("epic:other");
            Assert.NotNull(copy);
            Assert.Equal("Installs through Epic.", copy.LaunchNote);
            Assert.Equal(222L, copy.SizeBytes);
            Assert.Null(copy.Includes);
            Assert.Null(copy.SharedBy);
            Assert.True(copy.Owned);
        }
        CheckEpic(service);
        Flush();
        var restored = Library(steam, epic);
        await restored.WarmFromDiskAsync();
        CheckEpic(restored);
        steam.Scope = Second;
        _ = await restored.RefreshDerivedStateAsync(Ct);
        CheckEpic(restored);
    }

    private static GameEntry VerifiedRow(string id, string title) => new()
    {
        Id = "steam:" + id, Store = StoreKind.Steam, Title = title,
        Owned = true, LaunchTarget = id, SteamAppType = "game",
    };

    [Fact]
    public void CatalogIdsWithoutAppInfoStillReachSteamForVerification()
    {
        var ids = SteamAdapter.CollectOwnershipCandidates(_dir, null, new Dictionary<string, SteamAppInfoNames.Entry>(),
            ["400", "400", "620", "invalid", "0"]);
        Assert.Equal(["400", "620"], ids);
    }

    [Fact]
    public void CatalogKeysAreOpaqueEvenWhenTwoAccountTagsDifferOnlyByCase()
    {
        var path = Path.Combine(_dir, "ownership.json");
        var catalog = new SteamOwnershipCatalog(path);
        var one = new HashSet<string> { "400" };
        catalog.RememberVerifiedInstalled(First, [VerifiedRow("400", "First title")], one);
        catalog.RememberVerifiedInstalled("account-a", [VerifiedRow("400", "Second title")], one);
        var reload = new SteamOwnershipCatalog(path);
        Assert.Equal("First title", Assert.Single(reload.RestoreMissing(First, [], null)).Title);
        Assert.Equal("Second title", Assert.Single(reload.RestoreMissing("account-a", [], null)).Title);
    }

    [Fact]
    public void OfflineAndPartialAnswersUseOnlyThatAccountsPreviouslyVerifiedTitles()
    {
        var path = Path.Combine(_dir, "known-games.json");
        var catalog = new SteamOwnershipCatalog(path);
        catalog.RememberVerifiedInstalled(First, [VerifiedRow("400", "Portal")], new HashSet<string> { "400" });
        catalog.RememberVerifiedInstalled(Second, [VerifiedRow("620", "Portal 2")], new HashSet<string> { "620" });
        var reload = new SteamOwnershipCatalog(path);
        var account = reload.ReadAccount(First);
        Assert.Equal(["400"], account.Candidates);
        Assert.Equal(["400"], account.Verified);
        Assert.Equal(["620"], reload.ReadAccount(Second).Verified);
        Assert.Empty(reload.ReadAccount(null).Candidates);
        Assert.Empty(reload.ReadAccount("account-a").Verified);
        var partial = new SteamClientIpc.OwnedAnswer(new HashSet<string> { "10" }, ["400", "620"],
            new HashSet<string>(), new HashSet<string>(), Online: true);
        Assert.Equal(["10", "400"], SteamAdapter.WithPreviouslyVerified(partial, () => account.Verified).Order());
        Assert.Equal(["10", "620"], SteamAdapter.WithPreviouslyVerified(partial, () => reload.ReadAccount(Second).Verified).Order());
    }

    [Theory]
    [InlineData("grant")]
    [InlineData("deny")]
    [InlineData("switch")]
    [InlineData("switch-after-read")]
    [InlineData("stale-grant")]
    [InlineData("retry")]
    [InlineData("cancel")]
    public async Task AQueuedActionUsesTheNewerSteamScanForTheSameAccount(string outcome)
    {
        var checking = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var refreshed = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var finish = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var scans = 0;
        var timeout = TimeSpan.FromSeconds(5);
        var adapter = new Scoped(async token =>
        {
            switch (Interlocked.Increment(ref scans))
            {
                case 1: return [Row(false)];
                case 2:
                    var action = SteamCommunityGames.BeginRead("76561197960265839");
                    checking.SetResult();
                    await refreshed.Task.WaitAsync(timeout, token);
                    if (outcome is not ("stale-grant" or "switch-after-read")) action.EnsureCurrent();
                    return [Row(false)];
                case 3:
                    SteamCommunityGames.BeginRead("76561197960265839");
                    refreshed.TrySetResult();
                    await finish.Task.WaitAsync(timeout, token);
                    return outcome is "deny" or "stale-grant" ? [] : [Row(false, "Current")];
                default: throw new InvalidOperationException("Duplicate validation.");
            }
        });
        var service = Library(adapter);
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        using var cancel = CancellationTokenSource.CreateLinkedTokenSource(Ct);
        var pending = service.RevalidateActionGameAsync(CloudId, First, cancel.Token);
        await checking.Task.WaitAsync(timeout, Ct);
        if (outcome is "switch" or "switch-after-read") adapter.Scope = Second;
        Task<IReadOnlyList<GameEntry>>? refresh = null;
        if (outcome == "retry")
        {
            SteamCommunityGames.InvalidateOwnedGames();
            refreshed.SetResult();
        }
        else
        {
            refresh = service.RefreshStoreAsync(StoreKind.Steam, Ct);
            await refreshed.Task.WaitAsync(timeout, Ct);
        }
        try
        {
            if (outcome == "cancel")
            {
                cancel.Cancel();
                await Assert.ThrowsAnyAsync<OperationCanceledException>(() => pending.WaitAsync(timeout, Ct));
                return;
            }
            finish.SetResult();
            var validated = await pending.WaitAsync(timeout, Ct);
            if (outcome is "grant" or "retry") Assert.Equal("Current", validated?.SharedBy);
            else Assert.Null(validated);
        }
        finally
        {
            finish.TrySetResult();
            if (refresh is not null) await refresh.WaitAsync(timeout, Ct);
            SteamCommunityGames.InvalidateOwnedGames();
        }
        Assert.Equal(3, scans);
    }

    private sealed class OwnershipScan(Func<CancellationToken, Task<IReadOnlyList<GameEntry>>> scan,
        Func<IReadOnlySet<string>?> answer)
        : LibraryScanCancellationTests.ScriptedAdapter("steam", "Steam", StoreKind.Steam, scan),
            IStoreAccountScope, IInstalledSteamManifestSource, IAuthoritativeOwnershipSource
    {
        public string? GetActiveAccountScope() => First;
        public IReadOnlySet<string>? LastAuthoritativeOwnedAppIds => answer();
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task ChangingSteamSignInCannotJoinAnOlderLibraryRefresh(bool signOut)
    {
        var signIn = SteamSignInServiceTests.ForBridge();
        if (signOut)
        {
            await signIn.BeginQrAsync(Ct);
            Assert.Equal("done", (await signIn.PollAsync(Ct)).State);
        }
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var finish = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var calls = 0;
        var service = Library(new Scoped(async token =>
        {
            var signedIn = signIn.State().SignedIn;
            if (Interlocked.Increment(ref calls) == 1)
            {
                started.SetResult();
                await finish.Task.WaitAsync(token);
            }
            return signedIn ? [Row(false)] : [];
        }));
        var limit = TimeSpan.FromSeconds(5);
        var before = service.RefreshStoreAsync(StoreKind.Steam, Ct);
        try
        {
            await started.Task.WaitAsync(limit, Ct);
            var webRead = SteamCommunityGames.BeginRead("76561197960265729");
            if (signOut) Assert.True(await signIn.SignOutAsync(Ct));
            else
            {
                await signIn.BeginQrAsync(Ct);
                Assert.Equal("done", (await signIn.PollAsync(Ct)).State);
            }
            var after = service.RefreshStoreAsync(StoreKind.Steam, Ct);
            var another = service.RefreshStoreAsync(StoreKind.Steam, Ct);
            Assert.False(webRead.IsCurrent);
            finish.SetResult();
            await Task.WhenAll(after, another).WaitAsync(limit, Ct);
            Assert.Equal(2, calls);
            Assert.Equal(!signOut, (await after).Any(game => game.Id == CloudId));
            Assert.Equal(!signOut, service.PeekCachedLibrary().Any(game => game.Id == CloudId));
        }
        finally
        {
            finish.TrySetResult();
            await before.WaitAsync(limit, Ct);
            SteamCommunityGames.InvalidateOwnedGames();
        }
    }

    [Fact]
    public async Task CancellingDuringTheFinalScopeProbeKeepsTheCompletedSteamAnswer()
    {
        using var cancel = CancellationTokenSource.CreateLinkedTokenSource(Ct);
        var empty = false;
        Scoped? steam = null;
        steam = new Scoped(_ =>
        {
            if (!empty) return Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]);
            steam!.AfterReadingScope = () =>
            {
                steam.AfterReadingScope = null;
                cancel.Cancel();
            };
            return Task.FromResult<IReadOnlyList<GameEntry>>([]);
        });
        var library = Library(steam);
        Assert.Single(await library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        empty = true;
        Assert.Empty(await library.GetLibraryAsync(force: true, fullScan: true, ct: cancel.Token));
        Assert.True(cancel.IsCancellationRequested);
        Assert.Empty(library.PeekCachedLibrary());
    }

    [Fact]
    public async Task AColdOrdinaryReaderRetriesTheUnscopedPartOfAnInterruptedScan()
    {
        using var cancel = CancellationTokenSource.CreateLinkedTokenSource(Ct);
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var scans = 0;
        var local = new LibraryScanCancellationTests.ScriptedAdapter("local", "Local", StoreKind.Local, async token =>
        {
            if (Interlocked.Increment(ref scans) == 1)
            {
                entered.TrySetResult();
                await Task.Delay(Timeout.InfiniteTimeSpan, token);
            }
            return [new GameEntry { Id = "local:other", Title = "Local Adventure", Store = StoreKind.Local, Installed = true }];
        });
        var answered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        Scoped? steam = null;
        steam = new Scoped(_ =>
        {
            steam!.AfterReadingScope = () => answered.TrySetResult();
            return Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]);
        });
        var library = Library(steam, local);
        var limit = TimeSpan.FromSeconds(5);
        await library.WarmFromDiskAsync();
        var first = library.GetLibraryAsync(ct: cancel.Token);
        await Task.WhenAll(entered.Task, answered.Task).WaitAsync(limit, Ct);
        var queued = library.GetLibraryAsync(ct: Ct);
        cancel.Cancel();
        Assert.DoesNotContain(await first.WaitAsync(limit, Ct), game => game.Store == StoreKind.Local);
        Assert.Contains(await queued.WaitAsync(limit, Ct), game => game.Store == StoreKind.Local);
        Assert.Equal(2, scans);
    }

    [Fact]
    public async Task AnIndependentQueuedRefreshMustRetryAnInterruptedSteamScan()
    {
        using var cancel = CancellationTokenSource.CreateLinkedTokenSource(Ct);
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var scans = 0;
        var library = Library(new Scoped(async token =>
        {
            var scan = Interlocked.Increment(ref scans);
            if (scan == 2)
            {
                entered.TrySetResult();
                await Task.Delay(Timeout.InfiniteTimeSpan, token);
            }
            return [Row(false, scan == 1 ? "First" : "Next")];
        }));
        var limit = TimeSpan.FromSeconds(5);
        Assert.Single(await library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        var interrupted = library.GetLibraryAsync(force: true, fullScan: true, ct: cancel.Token);
        await entered.Task.WaitAsync(limit, Ct);
        var waiting = library.GetLibraryAsync(force: true, ct: Ct);
        cancel.Cancel();
        Assert.Equal("First", Assert.Single(await interrupted.WaitAsync(limit, Ct)).SharedBy);
        Assert.Equal("Next", Assert.Single(await waiting.WaitAsync(limit, Ct)).SharedBy);
        Assert.Equal(3, scans);
    }

    [Fact]
    public async Task QueuedRefreshesShareASameSignInFailureButANewRequestCanRetry()
    {
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var limit = TimeSpan.FromSeconds(5);
        var scans = 0;
        var library = Library(new Scoped(async token =>
        {
            Interlocked.Increment(ref scans);
            started.TrySetResult();
            await release.Task.WaitAsync(token);
            throw new IOException("No Steam connection.");
        }));
        var first = library.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        try
        {
            await started.Task.WaitAsync(limit, Ct);
            var next = library.GetLibraryAsync(force: true, ct: Ct);
            var another = library.GetLibraryAsync(force: true, ct: Ct);
            release.SetResult();
            await Task.WhenAll(first, next, another).WaitAsync(limit, Ct);
            Assert.Equal(1, scans);
            await library.GetLibraryAsync(force: true, ct: Ct);
            Assert.Equal(2, scans);
        }
        finally { release.TrySetResult(); }
    }

    [Fact]
    public async Task AWaitingRefreshCannotAcceptACompletedScanFromAnOlderSteamSignIn()
    {
        var limit = TimeSpan.FromSeconds(5);
        var ready = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var scans = 0;
        Scoped? steam = null;
        steam = new Scoped(_ =>
        {
            if (Interlocked.Increment(ref scans) > 1)
                return Task.FromResult<IReadOnlyList<GameEntry>>([Row(false, "New")]);
            steam!.AfterReadingScope = () =>
            {
                steam.AfterReadingScope = () =>
                {
                    steam.AfterReadingScope = null;
                    SteamCommunityGames.InvalidateOwnedGames(signInChanged: true);
                };
                ready.TrySetResult();
            };
            return Task.FromResult<IReadOnlyList<GameEntry>>([Row(false, "Old")]);
        });
        var epic = new LibraryScanCancellationTests.ScriptedAdapter("epic", "Epic", StoreKind.Epic, async token =>
        {
            await release.Task.WaitAsync(token);
            return [];
        });
        var library = Library(steam, epic);
        var first = library.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        try
        {
            await ready.Task.WaitAsync(limit, Ct);
            var queued = library.GetLibraryAsync(force: true, ct: Ct);
            release.SetResult();
            Assert.Empty(await first.WaitAsync(limit, Ct));
            Assert.Equal("New", Assert.Single(await queued.WaitAsync(limit, Ct)).SharedBy);
            Assert.Equal(2, scans);
        }
        finally
        {
            release.TrySetResult();
            SteamCommunityGames.InvalidateOwnedGames();
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task ABlockedRetryScopeProbeCannotHoldTheLibraryBeyondCancellationOrTimeout(bool cancel)
    {
        var limit = TimeSpan.FromSeconds(4);
        using var release = new ManualResetEventSlim();
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var left = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var scans = 0;
        Scoped? steam = null;
        steam = new Scoped(_ =>
        {
            if (Interlocked.Increment(ref scans) == 1)
            {
                SteamCommunityGames.InvalidateOwnedGames(signInChanged: true);
                steam!.AfterReadingScope = () => steam.AfterReadingScope = () =>
                {
                    steam.AfterReadingScope = null;
                    entered.TrySetResult();
                    try { release.Wait(Ct); }
                    finally { left.TrySetResult(); }
                };
            }
            return Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]);
        });
        var library = Library(steam);
        library.ColdAdapterTimeout = cancel ? TimeSpan.FromSeconds(10) : TimeSpan.FromMilliseconds(600);
        using var caller = CancellationTokenSource.CreateLinkedTokenSource(Ct);
        var pending = library.GetLibraryAsync(force: true, fullScan: true, ct: caller.Token);
        try
        {
            await entered.Task.WaitAsync(limit, Ct);
            if (cancel) caller.Cancel();
            Assert.Empty(await pending.WaitAsync(limit, Ct));
        }
        finally
        {
            release.Set();
            if (entered.Task.IsCompleted) await left.Task.WaitAsync(limit, Ct);
            await pending.WaitAsync(limit, Ct);
            SteamCommunityGames.InvalidateOwnedGames();
        }
        Assert.Equal(1, scans);
        Assert.Empty(library.PeekCachedLibrary());
    }

    [Fact]
    public async Task ABlockedSignInRefreshRetiresCloudClaimsBeforeItCanFail()
    {
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var resume = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var limit = TimeSpan.FromSeconds(5);
        var fail = false;
        var steam = new Scoped(async token =>
        {
            if (!fail) return [Row(true), Row(false)];
            started.TrySetResult();
            await resume.Task.WaitAsync(token);
            throw new IOException("Offline.");
        }) { Minutes = new Dictionary<string, int> { ["499999937"] = 777 } };
        var epic = new LibraryScanCancellationTests.ScriptedAdapter("epic", "Epic", StoreKind.Epic,
            _ => Task.FromResult<IReadOnlyList<GameEntry>>([]));
        var service = Library(steam, epic);
        var first = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        Assert.Equal(777, first.Single(game => game.Installed).PlaytimeMinutes);
        Assert.True(first.Single(game => !game.Installed).CanInstall);
        var before = service.CurrentVersion;
        Flush();
        var hydrated = Library(steam, epic);
        await hydrated.WarmFromDiskAsync();
        Assert.NotNull(hydrated.Find(CloudId));
        fail = true;
        SteamCommunityGames.InvalidateOwnedGames(signInChanged: true);
        var pending = service.RefreshSteamSignInAsync(Ct);
        try
        {
            await started.Task.WaitAsync(limit, Ct);
            Assert.False(service.IsCurrentLibrary(before));
            OnlyTheMachineInstall(service.LibraryForBroadcast(out var clean));
            Assert.True(clean.AccountRevision > before.AccountRevision);
            Assert.Null(service.ReadPageSource(CloudId));
            OnlyTheMachineInstall(hydrated.PeekCachedLibrary());
            Assert.Null(hydrated.Find(CloudId));
            OnlyTheMachineInstall(await hydrated.RefreshStoreAsync(StoreKind.Epic, Ct));
        }
        finally
        {
            resume.TrySetResult();
            await pending.WaitAsync(limit, Ct);
        }
        OnlyTheMachineInstall(service.PeekCachedLibrary());
        OnlyTheMachineInstall(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        OnlyTheMachineInstall(await hydrated.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        OnlyTheMachineInstall(await service.RefreshDerivedStateAsync(Ct));
    }

    [Fact]
    public async Task ChangingCredentialsDuringSuccessfulPublicationRetiresBothReplyAndQueuedScan()
    {
        var ready = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var limit = TimeSpan.FromSeconds(5);
        var scans = 0;
        var library = Library(new Scoped(async token =>
        {
            if (Interlocked.Increment(ref scans) > 1) return [Row(false, "New")];
            ready.TrySetResult();
            await release.Task.WaitAsync(token);
            return [Row(false, "Old")];
        }));
        await library.WarmFromDiskAsync();
        var changed = 0;
        library.LibraryUpdated += () =>
        {
            if (Interlocked.Exchange(ref changed, 1) == 0)
                SteamCommunityGames.InvalidateOwnedGames(signInChanged: true);
        };
        var first = library.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        try
        {
            await ready.Task.WaitAsync(limit, Ct);
            var queued = library.GetLibraryAsync(force: true, ct: Ct);
            release.TrySetResult();
            var original = await first.WaitAsync(limit, Ct);
            Assert.Equal("New", Assert.Single(await queued.WaitAsync(limit, Ct)).SharedBy);
            Assert.Equal(2, scans);
            Assert.Empty(original);
        }
        finally { release.TrySetResult(); }
    }

    private sealed class ScopedEpic(GameEntry row) :
        LibraryScanCancellationTests.ScriptedAdapter("epic", "Epic", StoreKind.Epic,
            _ => Task.FromResult<IReadOnlyList<GameEntry>>([row])), IObservedStoreAccount
    {
        private StoreAccountObservation? _account;
        public StoreAccountObservation Account => LazyInitializer.EnsureInitialized(ref _account, () => new(() => Scope));
        public Action? AfterReadingScope;
        public string Scope = "epic-active";
        public string GetActiveAccountScope()
        {
            AfterReadingScope?.Invoke();
            return Account.Read()!;
        }
    }

    [Fact]
    public async Task ReadingTheSecondStoreCannotHideAnAccountChangeInTheFirst()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var epic = new ScopedEpic(new GameEntry
        {
            Id = "epic:other", Title = Row(false).Title, Store = StoreKind.Epic, Owned = true, CanInstall = true,
        });
        var service = Library(steam, epic);
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        var source = service.ReadPageSource("epic:other", includeSiblings: true)!.Value;
        Assert.Equal(2, source.Game.Variants.Count);
        epic.AfterReadingScope = () =>
        {
            epic.AfterReadingScope = null;
            steam.Scope = Second;
        };
        Assert.False(service.RevalidatePageSource(source));
        var current = service.ReadPageSource("epic:other", includeSiblings: true)!.Value;
        Assert.Empty(current.Game.Variants);
        Assert.True(current.Version.AccountRevision > source.Version.AccountRevision);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task AnExternalVaultChangeCannotAuthorizeAQueuedInstall(bool afterPublication)
    {
        var file = StoreSecretStore.PathFor(StoreSecretVault.FileName);
        var replace = false;
        var adapter = new Scoped(_ =>
        {
            if (replace && !afterPublication) File.WriteAllBytes(file, [1, 3, 5]);
            return Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]);
        });
        var service = Library(adapter);
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        var previous = service.CurrentVersion;
        service.LibraryUpdated += () =>
        {
            if (replace && afterPublication && !File.Exists(file)) File.WriteAllBytes(file, [1, 3, 5]);
        };
        replace = true;
        Assert.Null(await service.RevalidateActionGameAsync(CloudId, First, Ct));
        Assert.True(File.Exists(file));
        Assert.Empty(service.PeekCachedLibrary());
        Assert.True(service.CurrentVersion.AccountRevision > previous.AccountRevision);
    }

    [Theory]
    [InlineData("complete")]
    [InlineData("cancel")]
    [InlineData("switch")]
    public async Task AWaitingCoverResetDoesNotRemoveAFileUntilItCanCommit(string finish)
    {
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var paused = false;
        var adapter = new Scoped(async token =>
        {
            if (paused)
            {
                entered.TrySetResult();
                await release.Task.WaitAsync(token);
            }
            return [Row(false)];
        });
        var settings = new SettingsService();
        var service = new LibraryService([adapter], settings, new SteamOwnershipCatalog(Path.Combine(_dir, "owned.json")), false);
        _services.Add(service);
        var name = "custom-cover-" + new string('c', 64) + ".png";
        var path = Path.Combine(_dir, "covers", name);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllBytes(path, [1, 2, 3]);
        settings.SetCustomCoverImages([CloudId], name);
        var art = new GameArtworkService(service, settings);
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        paused = true;
        var scan = service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        var timeout = TimeSpan.FromSeconds(8);
        using var cancel = CancellationTokenSource.CreateLinkedTokenSource(Ct);
        Task<GameArtworkService.MutationResult>? reset = null;
        bool keptWhileWaiting;
        try
        {
            await entered.Task.WaitAsync(timeout, Ct);
            reset = art.ResetAsync(CloudId, cancel.Token);
            keptWhileWaiting = !reset.IsCompleted && settings.GetCustomCoverImage([CloudId]) == name && File.Exists(path);
            if (finish == "cancel") cancel.Cancel();
            if (finish == "switch") adapter.Scope = Second;
        }
        finally
        {
            release.TrySetResult();
            await scan.WaitAsync(timeout, Ct);
        }
        if (finish == "cancel")
            await Assert.ThrowsAnyAsync<OperationCanceledException>(() => reset!.WaitAsync(timeout, Ct));
        else
        {
            var result = await reset!.WaitAsync(timeout, Ct);
            Assert.Equal(finish == "complete", result.Ok);
            if (result.Ok)
            {
                Assert.NotNull(result.Game);
                Assert.True(result.ArtRevision > 0);
                Assert.NotEqual("custom", result.Game.CoverSource);
            }
            else Assert.Null(result.Game);
        }
        Assert.True(keptWhileWaiting);
        var persisted = new SettingsService();
        persisted.Load();
        Assert.Equal(finish == "complete" ? null : name, persisted.GetCustomCoverImage([CloudId]));
        Assert.Equal(finish != "complete", File.Exists(path));
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task APickedCoverFollowsAnEquivalentScanButCannotCrossAChangeOfMembership(bool addCopy)
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var added = false;
        var other = new LibraryScanCancellationTests.ScriptedAdapter("epic", "Epic", StoreKind.Epic, _ =>
            Task.FromResult<IReadOnlyList<GameEntry>>(added ? [new GameEntry
            {
                Id = "epic:other", Title = Row(false).Title, Store = StoreKind.Epic, Owned = true, CanInstall = true,
            }] : []));
        var settings = new SettingsService();
        var service = new LibraryService([steam, other], settings, new SteamOwnershipCatalog(Path.Combine(_dir, "owned.json")), false);
        _services.Add(service);
        var art = new GameArtworkService(service, settings);
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        Assert.NotNull(service.FindVisualCard(CloudId, out var pickedFor));
        var path = Path.Combine(_dir, "picked.jpg");
        await File.WriteAllBytesAsync(path, await CoverRefetchSafetyTests.Jpeg(37), Ct);
        added = addCopy;
        var refreshed = Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        Assert.Equal(addCopy ? 2 : 0, refreshed.Variants.Count);
        var result = await art.ReplaceAsync(CloudId, path, Ct, pickedFor);
        Assert.Equal(!addCopy, result.Ok);
        Assert.Equal(!addCopy, settings.GetCustomCoverImage([CloudId]) is not null);
        Assert.Null(settings.GetCustomCoverImage(["epic:other"]));
        if (!addCopy) Assert.Equal("custom", result.Game!.CoverSource);
    }

    [Fact]
    public async Task AProtectedSettingsRestoreCannotReportACoverResetAsSaved()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var settings = new SettingsService();
        var service = new LibraryService([steam], settings, new SteamOwnershipCatalog(Path.Combine(_dir, "verified.json")), false);
        _services.Add(service);
        var name = "custom-cover-" + new string('b', 64) + ".png";
        settings.SetCustomCoverImages([CloudId], name);
        settings.KeepRestoredFile();
        var art = new GameArtworkService(service, settings);
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        Assert.False((await art.ResetAsync(CloudId, Ct)).Ok);
        Assert.Equal(name, settings.GetCustomCoverImage([CloudId]));
    }

    [Theory]
    [InlineData("dirty")]
    [InlineData("rescanned")]
    [InlineData("switch")]
    public async Task CoverRefreshRebindsEquivalentScansButStopsAtAnotherPlayer(string change)
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(true), Row(false)]));
        var settings = new SettingsService();
        var service = new LibraryService([steam], settings, new SteamOwnershipCatalog(Path.Combine(_dir, "batch.json")), false);
        _services.Add(service);
        Assert.Equal(2, (await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct)).Count);
        var fetched = new List<string>();
        var art = new GameArtworkService(service, settings, refetch: async (targets, _, token) =>
        {
            fetched.Add(targets.Single().Id);
            if (fetched.Count != 1) return;
            service.Invalidate();
            if (change == "switch") steam.Scope = Second;
            if (change != "dirty") await service.GetLibraryAsync(force: true, fullScan: true, ct: token);
        });
        var refreshed = await art.RefetchAllAsync(ct: Ct);
        if (change == "switch")
        {
            Assert.Single(fetched);
            Assert.Equal(0, refreshed);
        }
        else
        {
            Assert.Equal([InstalledId, CloudId], fetched.Order());
            Assert.Equal(2, refreshed);
            Assert.All(service.PeekCachedLibrary(), game => Assert.True(game.ArtRevision > 0));
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task ACommittedCoverResetCleansUnreferencedFilesEvenWhenTheReplyIsRetired(bool shared)
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var settings = new SettingsService();
        var service = new LibraryService([steam], settings, new SteamOwnershipCatalog(Path.Combine(_dir, "art.json")), false);
        _services.Add(service);
        var name = "custom-cover-" + new string('e', 64) + ".png";
        var path = Path.Combine(_dir, "covers", name);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllBytes(path, [9, 8, 7]);
        settings.SetCustomCoverImages(shared ? [CloudId, InstalledId] : [CloudId], name);
        var art = new GameArtworkService(service, settings);
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        service.LibraryUpdated += service.Invalidate;
        var result = await art.ResetAsync(CloudId, Ct);
        Assert.Null(result.Game);
        Assert.Null(settings.GetCustomCoverImage([CloudId]));
        Assert.Equal(shared, File.Exists(path));
        Assert.Equal(shared ? name : null, settings.GetCustomCoverImage([InstalledId]));
    }

    [Fact]
    public async Task ArtworkRepliesRecheckTheSelectedAccountAfterReadingOverlayPreferences()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var service = Library(steam);
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        Assert.NotNull(service.FindVisualCard(CloudId, out var source));
        steam.AfterReadingScope = () =>
        {
            steam.AfterReadingScope = null;
            steam.Scope = Second;
        };
        Assert.Null(service.CurrentArtworkReply(source));
        Assert.Empty(service.PeekCachedLibrary());
    }

    [Fact]
    public async Task ARefreshBatchSharesOneSourceListAndChecksOnlyParticipatingStoresPerCard()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(true), Row(false)]));
        var epic = new ScopedEpic(new GameEntry
        {
            Id = "epic:other", Title = "Unrelated Adventure", Store = StoreKind.Epic, Owned = true, CanInstall = true,
        });
        var settings = new SettingsService();
        var service = new LibraryService([steam, epic], settings, new SteamOwnershipCatalog(Path.Combine(_dir, "verified.json")), false);
        _services.Add(service);
        Assert.Equal(3, (await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct)).Count);
        var probes = 0;
        epic.AfterReadingScope = () => Interlocked.Increment(ref probes);
        var sources = new List<IEnumerable<GameEntry>>();
        var ids = new List<string>();
        var art = new GameArtworkService(service, settings, refetch: (targets, library, _) =>
        {
            ids.Add(targets.Single().Id);
            sources.Add(library);
            return Task.CompletedTask;
        });
        var count = await art.RefetchAllAsync(new HashSet<string> { "epic:other" }, Ct);
        Assert.Equal(2, count);
        Assert.Equal([InstalledId, CloudId], ids.Order());
        Assert.Equal(2, sources.Count);
        Assert.Same(sources[0], sources[1]);
        Assert.Equal(3, sources[0].Count());
        Assert.Equal(1, Volatile.Read(ref probes));
    }

    [Theory]
    [InlineData("card")]
    [InlineData("sources")]
    [InlineData("all")]
    [InlineData("publish")]
    [InlineData("reply")]
    [InlineData("reset")]
    public async Task RetiredCloudGamesCannotReceiveArtworkOrReturnInItsReply(string operation)
    {
        var file = StoreSecretStore.PathFor(StoreSecretVault.FileName);
        var adapter = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var service = Library(adapter);
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        var settings = new SettingsService();
        var name = "custom-cover-" + new string('c', 64) + ".png";
        settings.SetCustomCoverImages([CloudId], name);
        var art = new GameArtworkService(service, settings);
        if (operation == "reply")
            service.LibraryUpdated += () =>
            {
                if (!File.Exists(file)) File.WriteAllBytes(file, [1, 2, 3]);
            };
        else File.WriteAllBytes(file, [1, 2, 3]);
        switch (operation)
        {
            case "card": Assert.Null(service.FindVisualCard(CloudId)); break;
            case "sources": Assert.Empty(service.FindVisualSources(CloudId)); break;
            case "all": Assert.Empty(service.AllSourceEntries()); break;
            case "reset":
                var changed = await art.ResetAsync(CloudId, Ct);
                Assert.False(changed.Ok);
                Assert.Null(changed.Game);
                Assert.Equal(name, settings.GetCustomCoverImage([CloudId]));
                break;
            default: Assert.Null(await service.PublishArtworkChangeAsync(CloudId, false, Ct)); break;
        }
        Assert.True(File.Exists(file));
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task TheLastEpicProbeCannotHideTheDepartureOfASteamSibling(bool returnImmediately)
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var epic = new ScopedEpic(new GameEntry
        {
            Id = "epic:other", Title = Row(false).Title, Store = StoreKind.Epic, Owned = true, CanInstall = true,
        });
        var service = Library(steam, epic);
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        var source = service.ReadPageSource("epic:other", includeSiblings: true)!.Value;
        Assert.Equal(2, source.Game.Variants.Count);
        var calls = 0;
        epic.AfterReadingScope = () => calls++;
        Assert.True(service.RevalidatePageSource(source));
        Assert.True(calls > 0);
        epic.AfterReadingScope = () =>
        {
            if (--calls != 0) return;
            epic.AfterReadingScope = null;
            steam.Scope = Second;
            if (returnImmediately)
            {
                Assert.Equal(Second, steam.GetActiveAccountScope());
                steam.Scope = First;
                Assert.Equal(First, steam.GetActiveAccountScope());
            }
        };
        Assert.False(service.RevalidatePageSource(source));
        Assert.Equal(0, calls);
        var current = service.ReadPageSource("epic:other", includeSiblings: true)!.Value;
        if (returnImmediately) Assert.Equal(2, current.Game.Variants.Count);
        else
        {
            Assert.Empty(current.Game.Variants);
            Assert.True(current.Version.AccountRevision > source.Version.AccountRevision);
        }
    }

    [Fact]
    public async Task TheLastSteamProbeCannotHideTheDepartureOfAnEpicSibling()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var epic = new ScopedEpic(new GameEntry
        {
            Id = "epic:other", Title = Row(false).Title, Store = StoreKind.Epic, Owned = true, CanInstall = true,
        });
        var service = Library(steam, epic);
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        var source = service.ReadPageSource(CloudId, includeSiblings: true)!.Value;
        Assert.Equal(2, source.Game.Variants.Count);
        var calls = 0;
        steam.AfterReadingScope = () => calls++;
        Assert.True(service.RevalidatePageSource(source));
        Assert.True(calls > 0);
        steam.AfterReadingScope = () =>
        {
            if (--calls != 0) return;
            steam.AfterReadingScope = null;
            epic.Scope = "epic-next";
        };
        Assert.False(service.RevalidatePageSource(source));
        Assert.Equal("epic-next", epic.Scope);
        var current = service.ReadPageSource(CloudId, includeSiblings: true)!.Value;
        Assert.Empty(current.Game.Variants);
        Assert.True(current.Version.AccountRevision > source.Version.AccountRevision);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task AGroupedReadRechecksTheVaultAfterItsLastStoreProbe(bool steamFirst)
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var epic = new ScopedEpic(new GameEntry
        {
            Id = "epic:other", Title = Row(false).Title, Store = StoreKind.Epic, Owned = true, CanInstall = true,
        });
        var service = steamFirst ? Library(steam, epic) : Library(epic, steam);
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        var source = service.ReadPageSource("epic:other", includeSiblings: true)!.Value;
        var calls = 0;
        void OnLastStore(Action? probe)
        {
            if (steamFirst) epic.AfterReadingScope = probe;
            else steam.AfterReadingScope = probe;
        }
        OnLastStore(() => calls++);
        Assert.True(service.RevalidatePageSource(source));
        Assert.True(calls > 0);
        var file = StoreSecretStore.PathFor(StoreSecretVault.FileName);
        OnLastStore(() =>
        {
            if (--calls != 0) return;
            OnLastStore(null);
            File.WriteAllBytes(file, [9, 11, 17]);
        });
        Assert.False(service.RevalidatePageSource(source));
        Assert.True(File.Exists(file));
        var current = service.ReadPageSource("epic:other", includeSiblings: true)!.Value;
        Assert.Empty(current.Game.Variants);
        Assert.True(current.Version.AccountRevision > source.Version.AccountRevision);
    }

    [Fact]
    public async Task AGroupedReadObservesEverySiblingBeforeAnyAccountProbeCanReenter()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var epic = new ScopedEpic(new GameEntry
        {
            Id = "epic:other", Title = Row(false).Title, Store = StoreKind.Epic, Owned = true, CanInstall = true,
        });
        var service = Library(epic, steam);
        Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        var source = service.ReadPageSource(CloudId, includeSiblings: true)!.Value;
        epic.AfterReadingScope = () =>
        {
            epic.AfterReadingScope = null;
            steam.Scope = Second;
            Assert.Equal(Second, steam.GetActiveAccountScope());
            steam.Scope = First;
            Assert.Equal(First, steam.GetActiveAccountScope());
        };
        Assert.False(service.RevalidatePageSource(source));
        Assert.Equal(2, service.ReadPageSource(CloudId, includeSiblings: true)!.Value.Game.Variants.Count);
    }

    [Fact]
    public async Task AChangedVaultCannotRebindWebResultsOrFallbackRowsForTheSameSteamClient()
    {
        const string account = "76561197960265729";
        var path = StoreSecretStore.PathFor(StoreSecretVault.FileName);
        Assert.Equal(Path.TrimEndingDirectorySeparator(Path.GetFullPath(_dir)), Path.GetFullPath(Path.GetDirectoryName(path)!),
            ignoreCase: true);
        var calls = 0;
        Task<(SteamCommunityGames.OwnedGamesResult, SteamFamilyLibrary.Shares?)> Web()
        {
            if (++calls > 1) throw new IOException("Offline.");
            return Task.FromResult<(SteamCommunityGames.OwnedGamesResult, SteamFamilyLibrary.Shares?)>((
                new(true, new HashSet<string> { "499999939" }, new Dictionary<string, int>(), new Dictionary<string, string>()), null));
        }
        SteamCommunityGames.InvalidateOwnedGames();
        var service = Library(new Scoped(async token =>
        {
            var request = SteamCommunityGames.BeginRead(account);
            var (owned, _) = await SteamCommunityGames.LoadOwnedGamesAsync(request, token, Web);
            return owned.AppIds.Contains("499999939") ? [Row(true), Row(false)] : [];
        }));
        try
        {
            Assert.Equal(2, (await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct)).Count);
            var before = service.CurrentVersion;
            Flush();
            File.WriteAllBytes(path, [1, 2, 3]);
            OnlyTheMachineInstall(service.LibraryForBroadcast(out var clean));
            Assert.True(clean.AccountRevision > before.AccountRevision);
            Assert.Null(service.ReadPageSource(CloudId));
            OnlyTheMachineInstall(await service.GetLibraryAsync(force: true, ct: Ct));
            Assert.Equal(2, calls);
            Assert.Null(LibraryDiskCache.TryLoad(Tags(First)));
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Theory]
    [InlineData("locked")]
    [InlineData("corrupt")]
    [InlineData("superseded")]
    public async Task ABlockedRecoveryStillFindsNewSteamInstallsWithoutPublishingAccountClaims(string mode)
    {
        var corrupt = mode == "corrupt";
        var path = Path.Combine(_dir, "recovery.json");
        var scope = SteamPlaytime.HashAccountId("42");
        var original = new SteamOwnershipCatalog(path);
        var proof = new HashSet<string> { "499999937", "499999939", "400" };
        original.RememberVerifiedInstalled(scope,
            [VerifiedRow("499999937", "Installed Adventure"), VerifiedRow("499999939", "Remote Adventure"), VerifiedRow("400", "Portal")], proof);
        using (File.Open(path + ".bak", FileMode.Open, FileAccess.Read, FileShare.Read))
            original.WithdrawVerification(scope, "499999937");
        var pending = path + ".pending";
        Assert.True(File.Exists(pending));
        if (corrupt) File.WriteAllText(pending, "incomplete");
        var apps = Path.Combine(_dir, "steamapps");
        Directory.CreateDirectory(Path.Combine(apps, "common", "Adventure"));
        void Manifest(string id, string title, string folder) =>
            File.WriteAllText(Path.Combine(apps, $"appmanifest_{id}.acf"), $$"""
                "AppState"
                {
                    "appid" "{{id}}"
                    "name" "{{title}}"
                    "installdir" "{{folder}}"
                    "LastOwner" "76561197960265799"
                    "SizeOnDisk" "123"
                    "StateFlags" "4"
                }
                """);
        Manifest("499999937", "Installed Adventure", "Adventure");
        Manifest("400", "Portal", "Missing");
        var adapter = new SteamAdapter(() => (_dir, "42"));
        if (mode == "superseded") adapter.ManifestsScanned = () => SteamCommunityGames.BeginRead("76561197960265770");
        try
        {
            SteamOwnershipCatalog live;
            LibraryService service;
            using (corrupt ? null : File.Open(pending, FileMode.Open, FileAccess.Read, FileShare.None))
            {
                live = new SteamOwnershipCatalog(path);
                Assert.True(live.RecoveryBlocked);
                service = new LibraryService([adapter], new SettingsService(), live, includeMicrosoftStore: false)
                {
                    RecoveryRetryDelays = Enumerable.Repeat(TimeSpan.FromMilliseconds(50), 400).ToArray(),
                };
                _services.Add(service);
                var games = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
                OnlyTheMachineInstall(games);
                Assert.Equal(123, games[0].SizeBytes);
                Assert.Null(adapter.LastAuthoritativeOwnedAppIds);
                Assert.Null(adapter.LastOwnedPlaytimeMinutes);
                Directory.CreateDirectory(Path.Combine(apps, "common", "Other"));
                Manifest("499999939", "Remote Adventure", "Other");
                var more = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
                Assert.Equal([InstalledId, CloudId], more.Select(row => row.Id).Order());
                Assert.All(more, row =>
                {
                    Assert.True(row.Installed);
                    Assert.False(row.Owned || row.CanInstall || row.FamilyShared);
                    Assert.Equal(EntitlementState.Unverified, row.EntitlementState);
                });
                Assert.Null(await service.RevalidateActionGameAsync(InstalledId, scope, Ct));
                Assert.True(live.RecoveryBlocked);
            }
            if (corrupt) return;
            var deadline = DateTime.UtcNow.AddSeconds(15);
            while (!service.PeekCachedLibrary().Any(row => row.Id == CloudId && row.Owned) && DateTime.UtcNow < deadline)
                await Task.Delay(50, Ct);
            Assert.False(live.RecoveryBlocked);
            var published = service.PeekCachedLibrary();
            Assert.True(Assert.Single(published, row => row.Id == CloudId).Owned);
            Assert.False(Assert.Single(published, row => row.Id == InstalledId).Owned);            var request = SteamCommunityGames.BeginRead("76561197960265770");
            var recovered = live.ReadAccount(scope, request);
            Assert.False(live.RecoveryBlocked);
            Assert.Equal(["499999937"], recovered.Withdrawn);
            Assert.Equal(["400", "499999939"], recovered.Verified.Order());
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public async Task ABlockedCatalogCannotSupplyAnIncompleteSnapshotToAnActiveSteamReadOrDiskBootstrap()
    {
        var path = Path.Combine(_dir, "blocked-read.json");
        var catalog = new SteamOwnershipCatalog(path);
        var owned = new HashSet<string> { "400", "620" };
        catalog.RememberVerifiedInstalled(First, [VerifiedRow("400", "Portal"), VerifiedRow("620", "Portal 2")], owned);
        using (File.Open(path + ".bak", FileMode.Open, FileAccess.Read, FileShare.Read))
            catalog.WithdrawVerification(First, "400");
        LibraryDiskCache.Save([Row(true), Row(false)], Tags(First));
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([]));
        var request = SteamCommunityGames.BeginRead("76561197960265729");
        try
        {
            SteamOwnershipCatalog live;
            using (File.Open(path + ".pending", FileMode.Open, FileAccess.Read, FileShare.None))
            {
                live = new SteamOwnershipCatalog(path);
                var service = new LibraryService([steam], new SettingsService(), live, includeMicrosoftStore: false);
                _services.Add(service);
                await service.WarmFromDiskAsync();
                OnlyTheMachineInstall(service.PeekCachedLibrary());
                Assert.Throws<SteamCommunityGames.SupersededReadException>(() => live.ReadAccount(First, request));
            }
            var next = SteamCommunityGames.BeginRead("76561197960265729");
            var proof = live.ReadAccount(First, next);
            Assert.Equal(["620"], proof.Verified);
            Assert.Equal(["400"], proof.Withdrawn);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public async Task ARecoveredExclusionRetiresAnOldLoanBeforeATemporarySubscriptionCanClearIt()
    {
        WriteLogin("0");
        const string account = "76561197960265770";
        var scope = SteamPlaytime.HashAccountId("42");
        var path = Path.Combine(_dir, "lost-denial.json");
        var previous = SteamFamilyShares.FilePath;
        SteamFamilyShares.FilePath = Path.Combine(_dir, "denied-family.json");
        try
        {
            var old = new Dictionary<string, SteamFamilyLibrary.SharedApp>
            {
                ["400"] = new("400", "Portal", ["100"]), ["620"] = new("620", "Portal 2", ["200"]),
            };
            Assert.True(SteamFamilyShares.Remember(scope, old, () => scope));
            var catalog = new SteamOwnershipCatalog(path);
            catalog.RememberVerifiedInstalled(scope, [VerifiedRow("400", "Portal")], new HashSet<string> { "400" });
            using (File.Open(path + ".bak", FileMode.Open, FileAccess.Read, FileShare.Read))
                catalog.WithdrawVerification(scope, "400");
            using var locked = File.Open(path + ".pending", FileMode.Open, FileAccess.Read, FileShare.None);
            var adapter = new SteamAdapter { OwnershipCatalog = new SteamOwnershipCatalog(path) };
            var request = SteamCommunityGames.BeginRead(account);
            var empty = new HashSet<string>();
            _ = await adapter.ReadClientOwnershipAsync(_dir, scope, ["400"], () => new(42, 123, 500), () => scope, _ =>
            {
                locked.Dispose();
                return Task.FromResult<SteamClientIpc.OwnedAnswer?>(new(empty, [], new HashSet<string> { "400" }, empty, true));
            }, Ct, request);
            Assert.Equal(["620"], SteamFamilyShares.Recall(scope)!.Keys);
            Assert.Empty(new SteamOwnershipCatalog(path).ReadAccount(scope).Verified);
        }
        finally
        {
            SteamFamilyShares.FilePath = previous;
            SteamCommunityGames.InvalidateOwnedGames();
        }
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void ALockedPendingCatalogRecoversWithoutLosingNewerWithdrawalsOrClientPurchases(bool denyWhileLocked)
    {
        var path = Path.Combine(_dir, "retry-pending.json");
        var catalog = new SteamOwnershipCatalog(path);
        var owned = new HashSet<string> { "400", "620", "730", "570" };
        catalog.RememberVerifiedInstalled(First, [VerifiedRow("400", "Portal"), VerifiedRow("620", "Portal 2"),
            VerifiedRow("730", "Counter Strike 2")], owned);
        using (File.Open(path + ".bak", FileMode.Open, FileAccess.Read, FileShare.Read))
            catalog.WithdrawVerification(First, "400");
        SteamOwnershipCatalog retry;
        using (File.Open(path + ".pending", FileMode.Open, FileAccess.Read, FileShare.None))
        {
            retry = new SteamOwnershipCatalog(path);
            Assert.Empty(retry.ReadAccount(First).Verified);
            if (denyWhileLocked) retry.WithdrawVerification(First, "620");
            retry.RememberVerifiedInstalled(First, [VerifiedRow("570", "Dota 2")], owned);
        }
        if (!denyWhileLocked) retry.WithdrawVerification(First, "620");
        Assert.Equal(["570", "730"], retry.ReadAccount(First).Verified.Order());
        Assert.False(File.Exists(path + ".pending"));
        File.WriteAllText(path, "{");
        var recovered = new SteamOwnershipCatalog(path).ReadAccount(First);
        Assert.Equal(["570", "730"], recovered.Verified.Order());
        Assert.Equal(["400", "620"], recovered.Withdrawn.Order());
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void APartialClientScanDuringAVaultLockCannotForgetSavedOrPendingFamilyGrants(bool blocked)
    {
        var vault = StoreSecretStore.PathFor(StoreSecretVault.FileName);
        var scope = SteamPlaytime.HashAccountId("42");
        const string account = "76561197960265770";
        var prior = SteamFamilyShares.FilePath;
        var path = SteamFamilyShares.FilePath = Path.Combine(_dir, "busy-family.json");
        var empty = new HashSet<string>();
        try
        {
            var before = SteamCommunityGames.BeginRead(account);
            var apps = new Dictionary<string, SteamFamilyLibrary.SharedApp>
            {
                ["400"] = new("400", "Portal", ["200"]),
                ["620"] = new("620", "Portal 2", ["300"]),
            };
            Assert.True(SteamFamilyShares.Remember(scope, apps, () => scope, empty, read: before));
            apps["400"] = new("400", "Portal", ["500"]);
            using (blocked ? File.Open(path + ".writer.lock", FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None) : null)
                Assert.Equal(!blocked, SteamFamilyShares.Remember(scope, apps, () => scope, empty, read: before));
            File.WriteAllBytes(vault, [7, 4, 1]);
            using (File.Open(vault, FileMode.Open, FileAccess.Read, FileShare.None))
            {
                var read = SteamCommunityGames.BeginRead(account);
                var hidden = SteamFamilyShares.Recall(scope, out var denied, out var hints, read);
                Assert.Empty(hidden!);
                var paid = new HashSet<string> { "730" };
                var excluded = new HashSet<string> { "620" };
                var client = new SteamAdapter.ClientRead(new(paid, ["400"], empty, excluded, true), true);
                var scan = SteamAdapter.ResolveFamily(null, client, empty, true, hidden, excluded, new([], [], []));
                SteamFamilyShares.SaveResolution(read, scope, () => scope, scan, denied, excluded, hints, paid);
                Assert.Empty(SteamFamilyShares.Recall(scope)!);
            }
            DeletionGate.DeleteFile(vault);
            var retry = SteamCommunityGames.BeginRead(account);
            var restored = SteamFamilyShares.Recall(scope, out var revoked, out var inferred, retry);
            Assert.Equal(["500"], Assert.Single(restored!).Value.OwnerAccountIds);
            Assert.Contains("620", revoked);
            var offline = SteamFamilyLibrary.Resolve(null, null, null, true, true, restored);
            SteamFamilyShares.SaveResolution(retry, scope, () => scope, offline, revoked, revoked, inferred, null);
            Assert.Contains("500", File.ReadAllText(path));
        }
        finally
        {
            SteamFamilyShares.FilePath = prior;
            SteamCommunityGames.InvalidateOwnedGames();
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void APartialPublicAnswerWhileTheVaultIsLockedOnlyPrunesProvenExclusions(bool explicitDenial)
    {
        var path = Path.Combine(_dir, "held-grant.json");
        var vault = StoreSecretStore.PathFor(StoreSecretVault.FileName);
        var catalog = new SteamOwnershipCatalog(path);
        var owned = new HashSet<string> { "400" };
        var none = new HashSet<string>();
        var read = SteamCommunityGames.BeginRead("76561197960265729");
        catalog.RememberVerifiedInstalled(First, [VerifiedRow("400", "Portal")], owned,
            new SteamAdapter.LibraryEvidence(First, owned, null, null, none, WebPurchases: owned, Request: read));
        Assert.Equal(["400"], new SteamOwnershipCatalog(path).ReadAccount(First).Verified);
        File.WriteAllBytes(vault, [1, 2, 3]);
        using (File.Open(vault, FileMode.Open, FileAccess.Read, FileShare.None))
        {
            var offline = SteamCommunityGames.BeginRead("76561197960265729");
            Assert.Empty(catalog.ReadAccount(First).Verified);
            catalog.PruneToAuthoritative(First, none, new SteamAdapter.LibraryEvidence(First, none, null, null,
                explicitDenial ? owned : none, WebPurchases: none, Request: offline));
            Assert.Empty(new SteamOwnershipCatalog(path).RestoreMissing(First, [], null));
        }
        DeletionGate.DeleteFile(vault);
        var recovered = new SteamOwnershipCatalog(path).RestoreMissing(First, [], null);
        if (explicitDenial) Assert.Empty(recovered);
        else Assert.Equal("steam:400", Assert.Single(recovered).Id);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task OnlyIndependentSteamClientProofSurvivesAChangedCredentialOffline(bool offlineError)
    {
        var file = StoreSecretStore.PathFor(StoreSecretVault.FileName);
        var path = Path.Combine(_dir, "session-proof.json");
        var catalog = new SteamOwnershipCatalog(path);
        var ids = new HashSet<string> { "400", "620", "730", "570" };
        var independent = new HashSet<string> { "620", "570" };
        var rows = new[] { VerifiedRow("400", "Portal"), VerifiedRow("620", "Portal 2"),
            VerifiedRow("730", "Counter Strike 2"), VerifiedRow("570", "Dota 2") };
        catalog.RememberVerifiedInstalled(First, [rows[2]], ids);
        var read = SteamCommunityGames.BeginRead("76561197960265729");
        var web = new SteamAdapter.LibraryEvidence(First, ids, null, null, new HashSet<string>(),
            LivePurchases: new HashSet<string> { "620" }, WebPurchases: ids, Request: read);
        catalog.RememberVerifiedInstalled(First, rows, ids, web);
        catalog.PruneToAuthoritative(First, ids, web with { LivePurchases = independent });
        Assert.Equal(ids.Order(), new SteamOwnershipCatalog(path).ReadAccount(First).Verified.Order());
        File.WriteAllBytes(file, [3, 1, 4]);
        var disk = new SteamOwnershipCatalog(path);
        Assert.Equal(["570", "620", "730"], disk.ReadAccount(First).Verified.Order());
        Assert.Contains("400", disk.ReadAccount(First).Candidates);
        Assert.Equal(["steam:570", "steam:620", "steam:730"], disk.RestoreMissing(First, [], null).Select(row => row.Id).Order());
        Assert.DoesNotContain(disk.RestoreMissing(First, [], ids, evidence: web), row => row.Id == "steam:400");
        Assert.False(read.IsCurrent);
        var adapter = new OwnershipScan(_ => offlineError ? throw new IOException("Offline") :
            Task.FromResult<IReadOnlyList<GameEntry>>([]), () => null);
        var service = new LibraryService([adapter], new SettingsService(), disk, includeMicrosoftStore: false);
        _services.Add(service);
        var offline = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        Assert.Equal(["steam:570", "steam:620", "steam:730"], offline.Select(row => row.Id).Order());
        Assert.Null(await service.RevalidateActionGameAsync("steam:400", First, Ct));
        var client = SteamCommunityGames.BeginRead("76561197960265729");
        disk.RememberVerifiedInstalled(First, [rows[0]], ids, web with { Request = client, LivePurchases = ids, WebPurchases = null });
        Assert.Contains("400", new SteamOwnershipCatalog(path).ReadAccount(First).Verified);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void AChangedVaultRetiresSavedAndPendingLendersAndWebPurchases(bool blockRenewal)
    {
        var path = Path.Combine(_dir, "family-catalog.json");
        var catalog = new SteamOwnershipCatalog(path);
        var file = StoreSecretStore.PathFor(StoreSecretVault.FileName);
        var scope = SteamPlaytime.HashAccountId("42");
        var prior = SteamFamilyShares.FilePath;
        SteamFamilyShares.FilePath = Path.Combine(_dir, "family.json");
        var empty = new HashSet<string>();
        try
        {
            var read = SteamCommunityGames.BeginRead("76561197960265770");
            var apps = new Dictionary<string, SteamFamilyLibrary.SharedApp>
            {
                ["400"] = new("400", "Portal", ["200"]),
                ["620"] = new("620", "Portal 2", ["300"]),
            };
            Assert.True(SteamFamilyShares.Remember(scope, apps, () => scope, new HashSet<string> { "730" }, read: read));
            var owned = new HashSet<string> { "400" };
            var kept = SteamFamilyShares.Recall(scope, out var previous, out var hints);
            var renewed = new SteamFamilyLibrary.Shares(1, new Dictionary<string, SteamFamilyLibrary.SharedApp>
            {
                ["620"] = apps["620"], ["730"] = new("730", "New loan", ["900"]),
            });
            read.Family = renewed;
            var family = SteamFamilyLibrary.Resolve(renewed, null, owned, true, true, kept);
            using (blockRenewal ? File.Open(SteamFamilyShares.FilePath + ".writer.lock", FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None) : null)
                SteamFamilyShares.SaveResolution(read, scope, () => scope, family, previous, empty, hints, owned, catalog);
            Assert.Equal(["620", "730"], SteamFamilyShares.Recall(scope)!.Keys.Order());
            Assert.Equal(["400"], new SteamOwnershipCatalog(path).ReadAccount(scope).Verified);
            File.WriteAllBytes(file, [4, 5, 6]);
            var offline = SteamCommunityGames.BeginRead("76561197960265770");
            var hidden = SteamFamilyShares.Recall(scope, out var denied, out var inferred);
            var disk = new SteamOwnershipCatalog(path);
            var resolved = SteamFamilyLibrary.Resolve(null, null, null, true, true, hidden, priorOwnership: disk.ReadAccount(scope));
            Assert.Empty(resolved.Apps);
            Assert.Empty(disk.ReadAccount(scope).Verified);
            Assert.Empty(disk.RestoreMissing(scope, [], null));
            SteamFamilyShares.SaveResolution(offline, scope, () => scope, resolved, denied, denied, inferred, null, disk);
            Assert.Empty(SteamFamilyShares.Recall(scope)!);
        }
        finally
        {
            SteamFamilyShares.FilePath = prior;
            SteamCommunityGames.InvalidateOwnedGames();
        }
    }

    [Fact]
    public async Task RenewingTheEncryptedAccessTokenKeepsTheSameSignedInDiskSnapshot()
    {
        var path = StoreSecretStore.PathFor(StoreSecretVault.FileName);
        Assert.Equal(Path.TrimEndingDirectorySeparator(Path.GetFullPath(_dir)), Path.GetFullPath(Path.GetDirectoryName(path)!),
            ignoreCase: true);
        var vault = new StoreSecretVault();
        var signIn = SteamSignInServiceTests.RenewableSession(vault);
        var before = File.ReadAllBytes(path);
        LibraryDiskCache.Save([Row(false)], Tags(First));
        var read = SteamCommunityGames.BeginRead("76561197960265729");
        var revision = SteamCommunityGames.SignInRevision;
        var proof = Path.Combine(_dir, "renewal-catalog.json");
        var ids = new HashSet<string> { "400" };
        var evidence = new SteamAdapter.LibraryEvidence(First, ids, null, null, new HashSet<string>(),
            WebPurchases: ids, Request: read);
        new SteamOwnershipCatalog(proof).RememberVerifiedInstalled(First, [VerifiedRow("400", "Portal")], ids, evidence);
        var tokens = await signIn.FreshTokensAsync(Ct);
        Assert.NotNull(tokens);
        Assert.True(signIn.IsCurrent(tokens));
        Assert.False(before.AsSpan().SequenceEqual(File.ReadAllBytes(path)));
        Assert.Equal(CloudId, Assert.Single(LibraryDiskCache.TryLoad(Tags(First))!).Id);
        Assert.True(read.IsCurrent);
        Assert.Equal(revision, SteamCommunityGames.SignInRevision);
        Assert.Equal(["400"], new SteamOwnershipCatalog(proof).ReadAccount(First).Verified);
        SteamSignInServiceTests.RenewableSession(vault);
        Assert.Empty(new SteamOwnershipCatalog(proof).ReadAccount(First).Verified);
        Assert.False(signIn.IsCurrent(tokens));
        Assert.Null(LibraryDiskCache.TryLoad(Tags(First)));
        Assert.False(read.IsCurrent);
    }

    [Fact]
    public async Task AColdStartCannotReattachPrivateGamesToAReplacedOrLockedVault()
    {
        var path = StoreSecretStore.PathFor(StoreSecretVault.FileName);
        Assert.Equal(Path.TrimEndingDirectorySeparator(Path.GetFullPath(_dir)), Path.GetFullPath(Path.GetDirectoryName(path)!),
            ignoreCase: true);
        LibraryDiskCache.Save([Row(false)], Tags(First));
        Assert.Single(LibraryDiskCache.TryLoad(Tags(First))!);
        File.WriteAllBytes(path, [1, 2, 3]);
        using (File.Open(path, FileMode.Open, FileAccess.Read, FileShare.None))
            Assert.Null(LibraryDiskCache.TryLoad(Tags(First)));
        File.WriteAllBytes(path, [3, 2, 1]);
        Assert.Null(LibraryDiskCache.TryLoad(Tags(First)));
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([]));
        var service = Library(steam);
        await service.WarmFromDiskAsync();
        Assert.Empty(service.PeekCachedLibrary());
        DeletionGate.DeleteFile(path);
        LibraryDiskCache.Save([Row(false)], Tags(First));
        SteamCommunityGames.InvalidateOwnedGames(signInChanged: true);
        Assert.Null(LibraryDiskCache.TryLoad(Tags(First)));
        LibraryDiskCache.Save([Row(false)], Tags(First));
        File.WriteAllText(path + ".clear-pending", "");
        Assert.Null(LibraryDiskCache.TryLoad(Tags(First)));
    }

    [Fact]
    public async Task AFailedSteamRefreshKeepsOnlyVerifiedCatalogGamesForTheActiveAccount()
    {
        var catalog = new SteamOwnershipCatalog(Path.Combine(_dir, "verified.json"));
        var owned = new HashSet<string> { "400", "620" };
        catalog.RememberVerifiedInstalled(First, [VerifiedRow("400", "Portal"), VerifiedRow("620", "Portal 2")], owned);
        catalog.RememberVerifiedInstalled(Second, [VerifiedRow("730", "Other account")], new HashSet<string> { "730" });
        var fail = false;
        var steam = new OwnershipScan(_ => fail ? throw new IOException("Offline.") :
            Task.FromResult<IReadOnlyList<GameEntry>>([]), () => null);
        var library = new LibraryService([steam], new SettingsService(), catalog, includeMicrosoftStore: false);
        _services.Add(library);
        Assert.Equal(2, (await library.GetLibraryAsync(force: true, fullScan: true, ct: Ct)).Count);
        fail = true;
        catalog.WithdrawVerification(First, "400");
        SteamCommunityGames.InvalidateOwnedGames(signInChanged: true);
        await library.RefreshSteamSignInAsync(Ct);
        Assert.Equal("steam:620", Assert.Single(library.LibraryForBroadcast()).Id);
    }

    [Fact]
    public async Task UnlockingTheSteamVaultFinishesAPendingSignOutWithoutRevivingIt()
    {
        var path = StoreSecretStore.PathFor(StoreSecretVault.FileName);
        Assert.Equal(Path.TrimEndingDirectorySeparator(Path.GetFullPath(_dir)), Path.GetFullPath(Path.GetDirectoryName(path)!),
            ignoreCase: true);
        var vault = new StoreSecretVault();
        var changes = 0;
        var signIn = SteamSignInServiceTests.ExpiredSession(() => changes++, vault);
        Assert.True(signIn.State().SignedIn);
        var read = SteamCommunityGames.BeginRead("76561197960265729");
        try
        {
            using (File.Open(path, FileMode.Open, FileAccess.Read, FileShare.None))
            {
                Assert.False(await signIn.SignOutAsync(Ct));
                Assert.False(read.IsCurrent);
                Assert.False(signIn.State().SignedIn);
                Assert.True(File.Exists(path + ".clear-pending"));
            }
            Assert.Null(vault.Read());
            Assert.False(File.Exists(path));
            Assert.False(File.Exists(path + ".clear-pending"));
            Assert.Equal(1, changes);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public async Task ARefreshCannotReuseSteamRowsFromAPreviousSignIn()
    {
        var calls = 0;
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>(
            Interlocked.Increment(ref calls) == 1 ? [Row(false)] : []));
        var service = Library(steam);
        try
        {
            Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
            SteamCommunityGames.InvalidateOwnedGames(signInChanged: true);
            Assert.Empty(await service.GetLibraryAsync(force: true, ct: Ct));
            await service.RefreshSteamSignInAsync(Ct);
            Assert.Equal(2, calls);
            steam.Scope = "Other-account";
            await service.RefreshSteamSignInAsync(Ct);
            Assert.Equal(3, calls);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public async Task AnExpiredCredentialDuringOwnershipFetchStillPublishesThePublicLibrary()
    {
        const ulong steamId = 76561197960265729;
        var changes = 0;
        Task? refresh = null;
        LibraryService? library = null;
        var signIn = SteamSignInServiceTests.ExpiredSession(() =>
        {
            Interlocked.Increment(ref changes);
            refresh = library!.RefreshSteamSignInAsync(Ct);
        });
        var fetches = 0;
        var steam = new Scoped(async token =>
        {
            var read = SteamCommunityGames.BeginRead(steamId.ToString());
            var (owned, _) = await SteamCommunityGames.LoadOwnedGamesAsync(read, token, async () =>
            {
                Interlocked.Increment(ref fetches);
                await signIn.LibraryAsync(steamId, token);
                return (new SteamCommunityGames.OwnedGamesResult(true, new HashSet<string> { "499999939" },
                    new Dictionary<string, int>(), new Dictionary<string, string>()), null);
            });
            return owned.AppIds.Contains("499999939") ? [Row(false)] : [];
        });
        var service = library = Library(steam);
        try
        {
            var games = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
            Assert.Equal(1, changes);
            Assert.NotNull(refresh);
            await refresh.WaitAsync(TimeSpan.FromSeconds(5), Ct);
            Assert.False(signIn.State().SignedIn);
            Assert.Equal("checked", Assert.Single(await service.StoreMatrixAsync(Ct)).checkCode);
            Assert.Equal(CloudId, Assert.Single(games).Id);
            Assert.InRange(fetches, 1, 2);
            await service.RefreshStoreAsync(StoreKind.Steam, Ct);
            Assert.Equal(3, fetches);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public async Task AnOverlappingOfflineRefreshCannotRestoreAnExplicitlyDeniedQueuedInstall()
    {
        var firstAnswer = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var offline = new ManualResetEventSlim();
        var timeout = TimeSpan.FromSeconds(5);
        var scan = 0;
        var adapter = new OwnershipScan(_ =>
        {
            var pass = Interlocked.Increment(ref scan);
            if (pass == 3) offline.Set();
            return Task.FromResult<IReadOnlyList<GameEntry>>(pass == 1 ? [VerifiedRow("400", "Portal")] : []);
        }, () =>
        {
            if (Volatile.Read(ref scan) == 1) return new HashSet<string> { "400" };
            if (Volatile.Read(ref scan) > 2) return null;
            firstAnswer.SetResult();
            Assert.True(offline.Wait(timeout, Ct));
            return new HashSet<string>();
        });
        var service = Library(adapter);
        Assert.Equal("steam:400", Assert.Single(await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct)).Id);
        var pending = service.RevalidateActionGameAsync("steam:400", First, Ct);
        try
        {
            await firstAnswer.Task.WaitAsync(timeout, Ct);
            await service.RefreshStoreAsync(StoreKind.Steam, Ct).WaitAsync(timeout, Ct);
        }
        finally { offline.Set(); }
        Assert.Null(await pending.WaitAsync(timeout, Ct));
        Assert.Empty(await service.RefreshStoreAsync(StoreKind.Steam, Ct));
        Assert.Empty(new SteamOwnershipCatalog(Path.Combine(_dir, "verified.json")).ReadAccount(First).Verified);
    }

    [Fact]
    public async Task AQueuedRequestCannotAdoptTheAccountThatHappensToBeActiveNow()
    {
        var scans = 0;
        var adapter = new Scoped(_ =>
        {
            Interlocked.Increment(ref scans);
            return Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]);
        }) { Scope = Second };
        var library = Library(adapter);
        Assert.Single(await library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
        Assert.Null(await library.RevalidateActionGameAsync(CloudId, First, Ct));
        Assert.Null(await library.RevalidateActionGameAsync(CloudId, Second.ToLowerInvariant(), Ct));
        Assert.Equal(1, scans);
        Assert.NotNull(await library.RevalidateActionGameAsync(CloudId, Second, Ct));
    }

    [Fact]
    public void OnlyFreshEvidenceCanOverruleADenialDuringValidation()
    {
        var previouslyVerified = new HashSet<string> { "400" };
        var offline = new SteamAdapter.LibraryEvidence(First, previouslyVerified, null, null, new HashSet<string>());
        Assert.False(offline.Excludes("400"));
        Assert.False(offline.ConfirmsAccess("400"));
        var denied = offline with { OwnedAppIds = null, Unsubscribed = previouslyVerified };
        Assert.True(denied.Excludes("400"));
        Assert.False(denied.ConfirmsAccess("400"));
        Assert.True((offline with { LivePurchases = previouslyVerified }).ConfirmsAccess("400"));
        Assert.True((offline with { WebPurchases = previouslyVerified }).ConfirmsAccess("400"));
        Assert.True((offline with { FamilyGrants = new Dictionary<string, SteamFamilyLibrary.SharedApp>
        {
            ["400"] = new("400", "Portal", ["200"]),
        } }).ConfirmsAccess("400"));
    }

    private string WriteLogin(string mode, uint account = 42)
    {
        var path = SteamLoginUsers.PathFor(_dir);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllText(path, $$"""
            "users" { "{{SteamLoginUsers.SteamId64Base + account}}" { "AccountName" "Test" "WantsOfflineMode" "{{mode}}" } }
            """);
        return path;
    }

    private static Task<SteamClientIpc.OwnedAnswer?> NotSubscribed() =>
        Task.FromResult<SteamClientIpc.OwnedAnswer?>(new(new HashSet<string>(), [],
            new HashSet<string>(), new HashSet<string> { "400" }, Online: true));

    [Fact]
    public void InheritedOrSupersededEvidenceCannotPromoteAWithdrawnPurchase()
    {
        var path = Path.Combine(_dir, "denial.json");
        var catalog = new SteamOwnershipCatalog(path);
        var ids = new HashSet<string> { "400" };
        var rows = new[] { VerifiedRow("400", "Portal") };
        catalog.RememberVerifiedInstalled(First, rows, ids);
        const string account = "76561197960265839";
        var old = SteamCommunityGames.BeginRead(account);
        var prior = new SteamAdapter.LibraryEvidence(First, ids, null, null, new HashSet<string>(),
            LivePurchases: ids, Request: old);
        var newer = SteamCommunityGames.BeginRead(account);
        try
        {
            catalog.WithdrawSubscriptions(First, ids, null, newer);
            var inherited = prior with { LivePurchases = null, Request = newer };
            foreach (var read in new[] { prior, inherited })
            {
                catalog.RememberVerifiedInstalled(First, rows, ids, read);
                catalog.PruneToAuthoritative(First, ids, read);
                Assert.Empty(catalog.RestoreMissing(First, [], ids, evidence: read));
            }
            var offline = new SteamOwnershipCatalog(path);
            Assert.Empty(offline.ReadAccount(First).Verified);
            Assert.Equal(["400"], offline.ReadAccount(First).Withdrawn);
            Assert.Empty(offline.RestoreMissing(First, [], ids, evidence: inherited));
            var purchased = inherited with { WebPurchases = ids };
            offline.PruneToAuthoritative(First, ids, purchased);
            Assert.Equal("Portal", Assert.Single(new SteamOwnershipCatalog(path).RestoreMissing(First, [], null)).Title);
            Assert.Empty(offline.ReadAccount(First).Withdrawn);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public async Task ANewClientExclusionExpiresTheOlderCachedWebPurchase()
    {
        WriteLogin("0");
        const string account = "76561197960265770";
        var scope = SteamPlaytime.HashAccountId("42");
        var path = Path.Combine(_dir, "cached-web.json");
        var catalog = new SteamOwnershipCatalog(path);
        var adapter = new SteamAdapter { OwnershipCatalog = catalog };
        var owned = new HashSet<string> { "400" };
        var rows = new[] { VerifiedRow("400", "Portal") };
        var granted = new SteamCommunityGames.OwnedGamesResult(true, owned,
            new Dictionary<string, int>(), new Dictionary<string, string>());
        var calls = 0;
        Task<(SteamCommunityGames.OwnedGamesResult, SteamFamilyLibrary.Shares?)> Web() =>
            Task.FromResult<(SteamCommunityGames.OwnedGamesResult, SteamFamilyLibrary.Shares?)>(
                (++calls == 1 ? granted : SteamCommunityGames.OwnedGamesResult.Unavailable, null));
        SteamCommunityGames.InvalidateOwnedGames();
        try
        {
            catalog.RememberVerifiedInstalled(scope, rows, owned);
            await SteamCommunityGames.LoadOwnedGamesAsync(SteamCommunityGames.BeginRead(account), Ct, Web);
            var request = SteamCommunityGames.BeginRead(account);
            var (cached, _) = await SteamCommunityGames.LoadOwnedGamesAsync(request, Ct, Web);
            Assert.Equal(1, calls);
            var answer = await adapter.ReadClientOwnershipAsync(_dir, scope, ["400"], () => new(42, 123, 500),
                () => scope, _ => NotSubscribed(), Ct, request, cached.AppIds);
            Assert.Equal(["400"], answer!.Unsubscribed);
            Assert.Empty(catalog.ReadAccount(scope).Verified);
            var next = SteamCommunityGames.BeginRead(account);
            var (renewed, _) = await SteamCommunityGames.LoadOwnedGamesAsync(next, Ct, Web);
            Assert.Equal(2, calls);
            Assert.Empty(renewed.AppIds);
            catalog.RememberVerifiedInstalled(scope, rows, owned);
            var reused = await adapter.ReadClientOwnershipAsync(_dir, scope, ["400"], () => new(42, 123, 500),
                () => scope, _ => throw new InvalidOperationException("Must reuse the matching client batch."), Ct, next);
            Assert.Same(answer, reused);
            Assert.Empty(catalog.ReadAccount(scope).Verified);
            SteamCommunityGames.InvalidateOwnedGames();
            var fresh = SteamCommunityGames.BeginRead(account);
            var (repurchased, _) = await SteamCommunityGames.LoadOwnedGamesAsync(fresh, Ct, () =>
                Task.FromResult<(SteamCommunityGames.OwnedGamesResult, SteamFamilyLibrary.Shares?)>((granted, null)));
            catalog.RememberVerifiedInstalled(scope, rows, owned);
            _ = await adapter.ReadClientOwnershipAsync(_dir, scope, ["400"], () => new(42, 123, 500),
                () => scope, _ => NotSubscribed(), Ct, fresh, repurchased.AppIds);
            Assert.Null(fresh.StaleWebClaims);
            var repeat = SteamCommunityGames.BeginRead(account);
            var (confirmed, _) = await SteamCommunityGames.LoadOwnedGamesAsync(repeat, Ct, Web);
            _ = await adapter.ReadClientOwnershipAsync(_dir, scope, ["400"], () => new(42, 123, 500),
                () => scope, _ => throw new InvalidOperationException("Must reuse the matching client batch."),
                Ct, repeat, confirmed.AppIds);
            Assert.Null(repeat.StaleWebClaims);
            Assert.Equal(["400"], catalog.ReadAccount(scope).Verified);
            Assert.Equal(2, calls);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task FailedAndUnrelatedRefreshesCannotRepublishAWithdrawnPurchase(bool unrelated)
    {
        var catalog = new SteamOwnershipCatalog(Path.Combine(_dir, "fallback.json"));
        var offline = false;
        var owned = new HashSet<string> { "400", "620" };
        var steam = new OwnershipScan(_ => offline
            ? throw new IOException("Offline.")
            : Task.FromResult<IReadOnlyList<GameEntry>>(
                [VerifiedRow("400", "Portal"), new GameEntry
                {
                    Id = "steam:620", Store = StoreKind.Steam, Title = "Portal 2", Installed = true,
                    Owned = true, LaunchTarget = "620", Path = _dir, SteamAppType = "game",
                }, Row(false)]), () => owned);
        var epic = new LibraryScanCancellationTests.ScriptedAdapter("epic", "Epic", StoreKind.Epic, _ =>
            Task.FromResult<IReadOnlyList<GameEntry>>([]));
        var service = new LibraryService([steam, epic], new SettingsService(), catalog, includeMicrosoftStore: false);
        _services.Add(service);
        var initial = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        Assert.Equal(3, initial.Count);
        offline = true;
        catalog.WithdrawVerification(First, "400");
        catalog.WithdrawVerification(First, "620");
        var changed = await service.RefreshStoreAsync(unrelated ? StoreKind.Epic : StoreKind.Steam, Ct);
        Assert.DoesNotContain(changed, row => row.Id == "steam:400");
        var install = Assert.Single(changed, row => row.Id == "steam:620");
        Assert.True(install.Installed);
        Assert.False(install.Owned);
        Assert.False(install.CanInstall);
        var loan = Assert.Single(changed, row => row.Id == CloudId);
        Assert.True(loan.FamilyShared);
        Assert.True(loan.Owned);
        catalog.NoteLoanExclusions(Second, new HashSet<string> { "499999939" }, null);
        Assert.NotNull(service.Find(CloudId));
        catalog.NoteLoanExclusions(First, new HashSet<string> { "499999939" }, null);
        Assert.Null(service.Find(CloudId));
        var again = await service.RefreshStoreAsync(StoreKind.Steam, Ct);
        Assert.DoesNotContain(again, row => row.Id == CloudId || row.Id == "steam:400");
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task AClientExclusionBlocksUncataloguedAndBorrowedCopiesEvenWhenTheScanStops(bool shared)
    {
        WriteLogin("0");
        const string account = "76561197960265770";
        var scope = SteamPlaytime.HashAccountId("42");
        var path = Path.Combine(_dir, "uncatalogued.json");
        var catalog = new SteamOwnershipCatalog(path);
        var adapter = new SteamAdapter { OwnershipCatalog = catalog };
        var prior = new GameEntry
        {
            Id = "steam:400", Store = StoreKind.Steam, Title = "Portal", LaunchTarget = "400", SteamAppType = "game",
            Installed = true, Path = _dir, Owned = true, FamilyShared = shared, SharedBy = shared ? "Lender" : null,
            EntitlementState = EntitlementState.Owned, UpdateAvailable = true,
        };
        var failed = false;
        var source = new Scoped(_ => failed ? throw new IOException("Later scan unavailable.")
            : Task.FromResult<IReadOnlyList<GameEntry>>([prior])) { Scope = scope };
        var library = new LibraryService([source], new SettingsService(), catalog, includeMicrosoftStore: false);
        _services.Add(library);
        Assert.True(Assert.Single(await library.GetLibraryAsync(force: true, fullScan: true, ct: Ct)).Owned);
        Assert.Empty(catalog.ReadAccount(scope).Candidates);
        var request = SteamCommunityGames.BeginRead(account);
        try
        {
            var answer = await adapter.ReadClientOwnershipAsync(_dir, scope, ["400"], () => new(42, 123, 500),
                () => scope, _ => NotSubscribed(), Ct, request);
            Assert.Equal(["400"], answer!.Unsubscribed);
            SteamCommunityGames.BeginRead(account);
            failed = true;
            var restored = Assert.Single(await library.RefreshStoreAsync(StoreKind.Steam, Ct));
            Assert.True(restored.Installed);
            Assert.False(restored.Owned);
            Assert.False(restored.FamilyShared);
            Assert.Null(restored.SharedBy);
            Assert.Equal(EntitlementState.NotOwned, restored.EntitlementState);
            Assert.False(restored.UpdateAvailable);
            Assert.False(restored.CanInstall);
            Assert.Equal("Buy again", restored.Status);
            Assert.Equal(["400"], new SteamOwnershipCatalog(path).ReadAccount(scope).Withdrawn);
            File.WriteAllText(path, "{");
            var recovered = new SteamOwnershipCatalog(path);
            Assert.Equal(["400"], recovered.ReadAccount(scope).Withdrawn);
            Assert.Empty(recovered.ReadAccount(Second).Withdrawn);
            recovered.RememberVerifiedInstalled(scope, [VerifiedRow("400", "Portal")], new HashSet<string> { "400" });
            Assert.Empty(new SteamOwnershipCatalog(path).ReadAccount(scope).Withdrawn);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public async Task ACurrentFamilyGrantClearsTheClientExclusionButAnOlderCachedOneCannot()
    {
        WriteLogin("0");
        const string account = "76561197960265770";
        var scope = SteamPlaytime.HashAccountId("42");
        var path = Path.Combine(_dir, "borrowed.json");
        var catalog = new SteamOwnershipCatalog(path);
        var adapter = new SteamAdapter { OwnershipCatalog = catalog };
        var family = new SteamFamilyLibrary.Shares(99, new Dictionary<string, SteamFamilyLibrary.SharedApp>
        {
            ["400"] = new("400", "Portal", ["100"]),
            ["620"] = new("620", "Portal 2", ["100"]),
        });
        var calls = 0;
        Task<(SteamCommunityGames.OwnedGamesResult, SteamFamilyLibrary.Shares?)> Web()
        {
            calls++;
            return Task.FromResult<(SteamCommunityGames.OwnedGamesResult, SteamFamilyLibrary.Shares?)>(
                (SteamCommunityGames.OwnedGamesResult.Unavailable, family));
        }
        SteamCommunityGames.InvalidateOwnedGames();
        try
        {
            await SteamCommunityGames.LoadOwnedGamesAsync(SteamCommunityGames.BeginRead(account), Ct, Web);
            var old = SteamCommunityGames.BeginRead(account);
            await SteamCommunityGames.LoadOwnedGamesAsync(old, Ct, Web);
            _ = await adapter.ReadClientOwnershipAsync(_dir, scope, ["400"], () => new(42, 123, 500),
                () => scope, _ => NotSubscribed(), Ct, old);
            Assert.Equal(1, calls);
            Assert.False(old.ConfirmsLoan("400"));
            Assert.True(old.ConfirmsLoan("620"));
            Assert.True(new SteamOwnershipCatalog(path).WithdrawnFor(scope).ExplicitlyDenied("steam:400"));
            var fresh = SteamCommunityGames.BeginRead(account);
            await SteamCommunityGames.LoadOwnedGamesAsync(fresh, Ct, Web);
            _ = await adapter.ReadClientOwnershipAsync(_dir, scope, ["400"], () => new(42, 123, 500),
                () => scope, _ => throw new InvalidOperationException("Expected the same client batch."), Ct, fresh);
            Assert.Equal(2, calls);
            Assert.True(fresh.ConfirmsLoan("400"));
            Assert.False(new SteamOwnershipCatalog(path).WithdrawnFor(scope).Affects("steam:400", shared: true));
            Assert.Empty(catalog.ReadAccount(scope).Verified);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public void AWellFormedCatalogWithANullGameRecoversFromTheHealthyBackup()
    {
        var path = Path.Combine(_dir, "null-game.json");
        var catalog = new SteamOwnershipCatalog(path);
        catalog.RememberVerifiedInstalled(First, [VerifiedRow("400", "Portal")], new HashSet<string> { "400" });
        Assert.True(File.Exists(path + ".bak"));
        File.WriteAllText(path, """{"version":3,"games":[null]}""");
        var repaired = new SteamOwnershipCatalog(path);
        Assert.Equal(["400"], repaired.ReadAccount(First).Verified);
        Assert.Equal(["400"], new SteamOwnershipCatalog(path).ReadAccount(First).Verified);
    }

    [Fact]
    public async Task ATemporarySubscriptionAfterDenialCannotBringBackTheOldLender()
    {
        WriteLogin("0");
        const string account = "76561197960265770";
        var scope = SteamPlaytime.HashAccountId("42");
        var path = Path.Combine(_dir, "old-lender.json");
        var previousFile = SteamFamilyShares.FilePath;
        SteamFamilyShares.FilePath = Path.Combine(_dir, "family.json");
        var catalog = new SteamOwnershipCatalog(path);
        var adapter = new SteamAdapter { OwnershipCatalog = catalog };
        var old = new Dictionary<string, SteamFamilyLibrary.SharedApp>
        {
            ["400"] = new("400", "Portal", ["100"]),
            ["620"] = new("620", "Portal 2", ["200"]),
        };
        try
        {
            Assert.True(SteamFamilyShares.Remember(scope, old, () => scope));
            var request = SteamCommunityGames.BeginRead(account);
            _ = await adapter.ReadClientOwnershipAsync(_dir, scope, ["400"], () => new(42, 123, 500),
                () => scope, _ => NotSubscribed(), Ct, request);
            SteamCommunityGames.InvalidateOwnedGames();
            var next = SteamCommunityGames.BeginRead(account);
            var positive = new SteamClientIpc.OwnedAnswer(new HashSet<string>(), [], new HashSet<string> { "400" },
                new HashSet<string>(), Online: true);
            _ = await adapter.ReadClientOwnershipAsync(_dir, scope, ["400"], () => new(42, 123, 500),
                () => scope, _ => Task.FromResult<SteamClientIpc.OwnedAnswer?>(positive), Ct, next);
            var remembered = SteamFamilyShares.Recall(scope);
            var offline = SteamFamilyLibrary.Resolve(null, null, null, true, true, remembered);
            Assert.Equal(["620"], offline.AppIds);
            Assert.Equal(["200"], offline.Apps["620"].OwnerAccountIds);
            Assert.Empty(new SteamOwnershipCatalog(path).ReadAccount(scope).Verified);
        }
        finally
        {
            SteamFamilyShares.FilePath = previousFile;
            SteamCommunityGames.InvalidateOwnedGames();
        }
    }

    [Fact]
    public async Task AnAcceptedOnlineExclusionOutlivesTheScanThatWasStillReadingManifests()
    {
        WriteLogin("0");
        const string account = "76561197960265770";
        var scope = SteamPlaytime.HashAccountId("42");
        var path = Path.Combine(_dir, "during-scan.json");
        var catalog = new SteamOwnershipCatalog(path);
        var adapter = new SteamAdapter { OwnershipCatalog = catalog };
        var owned = new HashSet<string> { "400", "620" };
        var rows = new[] { VerifiedRow("400", "Portal"), VerifiedRow("620", "Portal 2") };
        catalog.RememberVerifiedInstalled(scope, rows, owned);
        catalog.RememberVerifiedInstalled(Second, rows, owned);
        var request = SteamCommunityGames.BeginRead(account);
        try
        {
            var answer = await adapter.ReadClientOwnershipAsync(_dir, scope, ["400", "620"], () => new(42, 123, 500),
                () => scope, _ => Task.FromResult<SteamClientIpc.OwnedAnswer?>(new(new HashSet<string>(), ["620"],
                    new HashSet<string>(), new HashSet<string> { "400" }, Online: true)), Ct, request);
            Assert.Equal(["400"], answer!.Unsubscribed);
            SteamCommunityGames.BeginRead(account);
            Assert.Throws<SteamCommunityGames.SupersededReadException>(request.EnsureCurrent);
            Assert.Equal(["620"], catalog.ReadAccount(scope).Verified);
            Assert.Equal(["620"], new SteamOwnershipCatalog(path).ReadAccount(scope).Verified);
            File.WriteAllText(path, "{");
            var recovered = new SteamOwnershipCatalog(path);
            Assert.Equal(["620"], recovered.ReadAccount(scope).Verified);
            Assert.Equal(["400", "620"], recovered.ReadAccount(Second).Verified.Order());
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task AGrantFromAnOlderIpcReadCannotAuthorizeANewerScan(bool invalidate)
    {
        WriteLogin("0");
        const string account = "76561197960265770";
        var scope = SteamPlaytime.HashAccountId("42");
        var adapter = new SteamAdapter();
        var first = SteamCommunityGames.BeginRead(account);
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var resume = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var queries = 0;
        var timeout = TimeSpan.FromSeconds(5);
        Task<SteamAdapter.ClientRead?> Check(SteamCommunityGames.LibraryRead request) =>
            adapter.ReadClientOwnershipAsync(_dir, scope, ["400"], () => new(42, 123, 500), () => scope, async current =>
            {
                if (Interlocked.Increment(ref queries) > 1) return await NotSubscribed();
                started.SetResult();
                await resume.Task.WaitAsync(timeout, Ct);
                Assert.False(current());
                return new SteamClientIpc.OwnedAnswer(new HashSet<string>(), [], new HashSet<string> { "400" },
                    new HashSet<string>(), Online: true);
            }, Ct, request);
        try
        {
            var older = Check(first);
            await started.Task.WaitAsync(timeout, Ct);
            if (invalidate) SteamCommunityGames.InvalidateOwnedGames();
            var current = SteamCommunityGames.BeginRead(account);
            var newer = Check(current);
            resume.SetResult();
            Assert.Null(await older.WaitAsync(timeout, Ct));
            var denial = await newer.WaitAsync(timeout, Ct);
            Assert.Equal(["400"], denial!.Unsubscribed);
            Assert.Same(denial, await Check(SteamCommunityGames.BeginRead(account)));
            Assert.Equal(2, queries);
            SteamCommunityGames.InvalidateOwnedGames();
            Assert.NotSame(denial, await Check(SteamCommunityGames.BeginRead(account)));
            Assert.Equal(3, queries);
        }
        finally
        {
            resume.TrySetResult();
            SteamCommunityGames.InvalidateOwnedGames();
        }
    }

    [Fact]
    public async Task SteamOwnershipRequiresANewAnswerAfterEachChangeInOfflineMode()
    {
        var adapter = new SteamAdapter();
        var scope = SteamPlaytime.HashAccountId("42");
        var queried = 0;
        Task<SteamAdapter.ClientRead?> Check() => adapter.ReadClientOwnershipAsync(
            _dir, scope, ["400"], () => new(42, 123, 500), () => scope, current =>
            {
                Assert.True(current());
                queried++;
                return NotSubscribed();
            }, Ct);
        WriteLogin("1");
        var offline = await Check();
        Assert.NotNull(offline);
        Assert.False(offline.Online);
        Assert.Empty(offline.Unsubscribed);
        Assert.Same(offline, await Check());
        WriteLogin("0");
        var online = await Check();
        Assert.NotNull(online);
        Assert.True(online.Online);
        Assert.Equal(["400"], online.Unsubscribed);
        Assert.Same(online, await Check());
        WriteLogin("1");
        Assert.Empty((await Check())!.Unsubscribed);
        Assert.Equal(3, queried);
    }

    [Fact]
    public async Task TheFamilyServiceCanRevokeAManifestLoanEvenIfTheClientHasACachedSubscription()
    {
        var adapter = new SteamAdapter();
        var scope = SteamPlaytime.HashAccountId("42");
        WriteLogin("0");
        var queries = 0;
        Task<SteamAdapter.ClientRead?> Query() => adapter.ReadClientOwnershipAsync(
            _dir, scope, ["400"], () => new(42, 123, 500), () => scope, _ =>
            {
                queries++;
                return Task.FromResult<SteamClientIpc.OwnedAnswer?>(queries == 1
                    ? new(new HashSet<string>(), [], new HashSet<string> { "400" }, new HashSet<string>(), true)
                    : null);
            }, Ct);
        var first = await Query();
        Assert.NotNull(first);
        var cached = await Query();
        Assert.Same(first, cached);
        var denied = adapter.FamilyRevocations(new HashSet<string>(), null, ["400"], cached, null,
            SteamFamilyLibrary.Shares.None, new HashSet<string>());
        Assert.Equal(["400"], denied);
        var unavailable = await Query();
        Assert.Null(unavailable);
        Assert.Equal(2, queries);
        Assert.Equal(["400"], adapter.FamilyRevocations(denied, null, ["400"], unavailable, null, null, new HashSet<string>()));
    }

    [Fact]
    public async Task ASteamRestartCannotReuseExclusionsFromThePreviousProcess()
    {
        var adapter = new SteamAdapter();
        var scope = SteamPlaytime.HashAccountId("42");
        WriteLogin("0");
        var process = new SteamClientReady.Session(42, 123, 500);
        var queried = 0;
        Task<SteamAdapter.ClientRead?> Check() => adapter.ReadClientOwnershipAsync(
            _dir, scope, ["400"], () => process, () => scope, async _ =>
            {
                var answer = await NotSubscribed();
                return answer! with { Online = ++queried == 1 };
            }, Ct);
        Assert.Equal(["400"], (await Check())!.Unsubscribed);
        process = process with { Started = 501 };
        var disconnected = await Check();
        Assert.NotNull(disconnected);
        Assert.False(disconnected.Online);
        Assert.Empty(disconnected.Unsubscribed);
        Assert.Equal(2, queried);
    }


    [Fact]
    public async Task OnlyAReadableUnambiguousOnlineFlagForTheSameAccountPermitsExclusions()
    {
        var adapter = new SteamAdapter();
        var scope = SteamPlaytime.HashAccountId("42");
        async Task Unknown()
        {
            var read = await adapter.ReadClientOwnershipAsync(
                _dir, scope, ["400"], () => new(42, 123, 500), () => scope, _ => NotSubscribed(), Ct);
            Assert.NotNull(read);
            Assert.False(read.Online);
            Assert.Empty(read.Unsubscribed);
        }
        await Unknown();
        WriteLogin("0", 43);
        await Unknown();
        WriteLogin("");
        await Unknown();
        WriteLogin("2");
        await Unknown();
        WriteLogin("0\" \"WantsOfflineMode\" \"1");
        await Unknown();
        var path = WriteLogin("0");
        using (File.Open(path, FileMode.Open, FileAccess.Read, FileShare.None)) await Unknown();
        File.AppendAllText(path, "{");
        await Unknown();
    }

    [Theory]
    [InlineData("mode")]
    [InlineData("active")]
    [InlineData("restart")]
    [InlineData("scope")]
    [InlineData("invalidate")]
    public async Task ChangingTheClientDuringAnOwnershipReadDiscardsTheAnswer(string change)
    {
        var adapter = new SteamAdapter();
        var scope = SteamPlaytime.HashAccountId("42");
        var now = scope;
        var session = new SteamClientReady.Session(42, 123, 500);
        WriteLogin("0");
        var result = await adapter.ReadClientOwnershipAsync(_dir, scope, ["400"], () => session, () => now, current =>
        {
            Assert.True(current());
            if (change == "mode") WriteLogin("1");
            if (change == "active") session = session with { Account = 43 };
            if (change == "restart") session = session with { Started = 600 };
            if (change == "scope") now = SteamPlaytime.HashAccountId("43");
            if (change == "invalidate") adapter.InvalidateClientOwnership();
            if (change != "scope") Assert.False(current());
            return NotSubscribed();
        }, Ct);
        Assert.Null(result);
        WriteLogin("0");
        Assert.Null(await adapter.ReadClientOwnershipAsync(_dir, scope, ["400"], () => new(42, 123, 500), () => scope,
            _ => Task.FromResult<SteamClientIpc.OwnedAnswer?>(null), Ct));
    }


    [Fact]
    public void LegacyOfflineProofWaitsForVerificationBeforeOfferingAnInstall()
    {
        var path = Path.Combine(_dir, "legacy-owned.json");
        File.WriteAllText(path, """
            {"version":3,"games":[{"accountScope":"Account-A","appId":"400","title":"Portal","provenance":"steam-owned-games","steamAppType":"game"}]}
            """);
        var catalog = new SteamOwnershipCatalog(path);
        Assert.Equal(["400"], catalog.ReadAccount(First).Candidates);
        Assert.Empty(catalog.ReadAccount(First).Verified);
        Assert.Empty(catalog.RestoreMissing(First, [], null));
        Assert.Empty(catalog.RestoreMissing(Second, [], new HashSet<string> { "400" }));
        catalog.RememberVerifiedInstalled(First, [VerifiedRow("400", "Portal")], new HashSet<string> { "400" });
        Assert.Equal("Portal", Assert.Single(new SteamOwnershipCatalog(path).RestoreMissing(First, [], null)).Title);
    }

    [Fact]
    public async Task DelayedLibraryEventsRecheckTheAccountBeforeBroadcast()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(true), Row(false)]));
        var service = Library(steam);
        _ = await service.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
        steam.Scope = Second;
        OnlyTheMachineInstall(service.LibraryForBroadcast());
        OnlyTheMachineInstall(service.PeekCachedLibrary());
        Assert.Null(service.Find(CloudId));
    }

    [Theory]
    [InlineData(2)]
    [InlineData(3)]
    [InlineData(4)]
    public void SnapshotsBeforeAccountIsolationNeverSeedTheLibrary(int version)
    {
        LibraryDiskCache.Save([Row(false)], Tags(First));
        var path = PathHelper.LibraryCachePath;
        var old = System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(path))!;
        old["version"] = version;
        File.WriteAllText(path, old.ToJsonString());
        Assert.Null(LibraryDiskCache.TryLoad(Tags(First)));
    }

    [Theory]
    [InlineData("library.get")]
    [InlineData("shell.bootstrap")]
    [InlineData("handover")]
    public async Task AChangeWhileDeliveryIsBlockedRequiresAnotherAccountCheck(string method)
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var services = new AppServices(new AppUpdateService(), adapters: [steam]);
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        using var candidate = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        using var held = new ManualResetEventSlim();
        using var release = new ManualResetEventSlim();
        var waiting = new TaskCompletionSource<Thread>(TaskCreationOptions.RunContinuationsAsynchronously);
        var timeout = TimeSpan.FromSeconds(5);
        Task? blocker = null;
        Task<JsonElement>? delivery = null;
        try
        {
            Assert.Single(await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
            bridge.Attach(primary);
            if (method == "handover")
            {
                bridge.BeginHandover();
                bridge.AttachSecondary(candidate);
            }
            primary.BeforeQueue = () =>
            {
                held.Set();
                release.Wait(Ct);
            };
            var probes = 0;
            steam.AfterReadingScope = () =>
            {
                if (Interlocked.Increment(ref probes) != 2) return;
                steam.AfterReadingScope = null;
                blocker = Task.Run(() => bridge.BroadcastEvent("install.queue", new { queuedGameIds = Array.Empty<string>() }), Ct);
                if (!held.Wait(timeout, Ct)) throw new TimeoutException("Delivery never entered the queue transport.");
                waiting.SetResult(Thread.CurrentThread);
            };
            delivery = Task.Run(async () =>
            {
                if (method == "handover")
                {
                    Assert.True(bridge.MarkHandoverCandidateReady());
                    return await candidate.LibraryUpdated.Task.WaitAsync(timeout, Ct);
                }
                using var reply = await primary.RequestAsync("contended", method, ct: Ct);
                Assert.True(reply.RootElement.GetProperty("ok").GetBoolean(), reply.RootElement.GetRawText());
                var result = reply.RootElement.GetProperty("result");
                return (method == "shell.bootstrap" ? result.GetProperty("library") : result).Clone();
            }, Ct);
            var thread = await waiting.Task.WaitAsync(timeout, Ct);
            Assert.True(SpinWait.SpinUntil(() => (thread.ThreadState & System.Threading.ThreadState.WaitSleepJoin) != 0, timeout));
            steam.Scope = Second;
            release.Set();
            var library = await delivery.WaitAsync(timeout, Ct);
            Assert.Empty(library.GetProperty("games").EnumerateArray());
            Assert.DoesNotContain(CloudId, library.GetRawText());
            Assert.DoesNotContain("Private lender", library.GetRawText());
        }
        finally
        {
            release.Set();
            if (blocker is not null) await blocker.WaitAsync(timeout, Ct);
            if (delivery is not null) await delivery.WaitAsync(timeout, Ct);
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Fact]
    public async Task BootstrapReplyPushAndRefreshShareOneIncreasingLibrarySequence()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var services = new AppServices(new AppUpdateService(), adapters: [steam]);
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            Assert.Single(await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
            bridge.Attach(primary);
            using var boot = await primary.RequestAsync("boot", "shell.bootstrap", ct: Ct);
            var first = boot.RootElement.GetProperty("result").GetProperty("library").GetProperty("sequence").GetInt64();
            Assert.True(first > 0);
            using var get = await primary.RequestAsync("get", "library.get", ct: Ct);
            var after = get.RootElement.GetProperty("result").GetProperty("sequence").GetInt64();
            Assert.True(after > first);
            await services.Library.PublishArtworkChangeAsync(CloudId, recomputeComputedCovers: false, Ct);
            bridge.OnLibraryUpdated();
            var pushed = await primary.LibraryUpdated.Task.WaitAsync(TimeSpan.FromSeconds(5), Ct);
            var change = pushed.GetProperty("sequence").GetInt64();
            Assert.True(change > after);
            using var refresh = await primary.RequestAsync("refresh", "library.refresh", ct: Ct);
            var last = refresh.RootElement.GetProperty("result").GetProperty("sequence").GetInt64();
            Assert.True(last > change);
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Fact]
    public async Task AReadyBootstrapCanBeDeliveredWhileAllScanSlotsAreOccupied()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var services = new AppServices(new AppUpdateService(), adapters: [steam]);
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        var released = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var occupied = 0;
        var timeout = TimeSpan.FromSeconds(5);
        Task<bool>[] blockers = [];
        try
        {
            Assert.Single(await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
            bridge.Attach(primary);
            var field = typeof(WebHostBridge).GetField("_rpcWork", System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic);
            var work = Assert.IsType<RpcWorkScheduler>(field?.GetValue(bridge));
            blockers = Enumerable.Range(0, RpcWorkScheduler.DefaultMaxPerLane).Select(_ =>
                work.RunAsync("library.refresh", async token =>
                {
                    if (Interlocked.Increment(ref occupied) == RpcWorkScheduler.DefaultMaxPerLane) entered.SetResult();
                    await released.Task.WaitAsync(token);
                    return true;
                }, Ct)).ToArray();
            await entered.Task.WaitAsync(timeout, Ct);
            using var reply = await primary.RequestAsync("cached", "shell.bootstrap", ct: Ct).WaitAsync(timeout, Ct);
            Assert.True(reply.RootElement.GetProperty("ok").GetBoolean(), reply.RootElement.GetRawText());
            var library = reply.RootElement.GetProperty("result").GetProperty("library");
            Assert.Equal(CloudId, Assert.Single(library.GetProperty("games").EnumerateArray()).GetProperty("id").GetString());
        }
        finally
        {
            released.TrySetResult();
            await Task.WhenAll(blockers).WaitAsync(timeout, Ct);
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Fact]
    public async Task CoverRefreshBroadcastsMakeProgressBeforeTheLastCoverAndCatchUpAfterward()
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var services = new AppServices(new AppUpdateService(), adapters: [steam]);
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        var changed = new System.Collections.Concurrent.ConcurrentQueue<Task<GameEntry?>>();
        const int total = 16;
        var probes = 0;
        try
        {
            Assert.Single(await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
            bridge.Attach(primary);
            steam.AfterReadingScope = () =>
            {
                if (Interlocked.Increment(ref probes) <= total)
                    changed.Enqueue(services.Library.PublishArtworkChangeAsync(CloudId, recomputeComputedCovers: false, Ct));
            };
            bridge.OnLibraryUpdated();
            var first = await primary.LibraryUpdated.Task.WaitAsync(TimeSpan.FromSeconds(5), Ct);
            steam.AfterReadingScope = null;
            var revision = first.GetProperty("games")[0].GetProperty("artRevision").GetInt64();
            Assert.InRange(revision, 1, total - 1);
            var latest = await Task.WhenAll(changed).WaitAsync(TimeSpan.FromSeconds(5), Ct);
            var last = latest.Max(item => item!.ArtRevision);
            Assert.True(last > revision);
            await primary.WaitForCoverAsync(last, Ct);
        }
        finally
        {
            steam.AfterReadingScope = null;
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Theory]
    [InlineData("library.get")]
    [InlineData("shell.bootstrap")]
    [InlineData("handover")]
    public async Task ContinuousCoverChangesDoNotStarveAnOtherwiseCurrentLibrary(string method)
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var services = new AppServices(new AppUpdateService(), adapters: [steam]);
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        using var candidate = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        var changed = new System.Collections.Concurrent.ConcurrentQueue<Task<GameEntry?>>();
        var probes = 0;
        try
        {
            Assert.Single(await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
            bridge.Attach(primary);
            steam.AfterReadingScope = () =>
            {
                var read = Interlocked.Increment(ref probes);
                if (read > 48) return;
                changed.Enqueue(services.Library.PublishArtworkChangeAsync(CloudId, recomputeComputedCovers: false, Ct));
            };
            JsonElement library;
            if (method == "handover")
            {
                bridge.BeginHandover();
                bridge.AttachSecondary(candidate);
                Assert.True(bridge.MarkHandoverCandidateReady());
                library = await candidate.LibraryUpdated.Task.WaitAsync(TimeSpan.FromSeconds(5), Ct);
            }
            else
            {
                using var reply = await primary.RequestAsync("artwork", method, ct: Ct);
                Assert.True(reply.RootElement.GetProperty("ok").GetBoolean(), reply.RootElement.GetRawText());
                var result = reply.RootElement.GetProperty("result");
                library = (method == "shell.bootstrap" ? result.GetProperty("library") : result).Clone();
            }
            steam.AfterReadingScope = null;
            Assert.NotEmpty(changed);
            Assert.Equal(CloudId, Assert.Single(library.GetProperty("games").EnumerateArray()).GetProperty("id").GetString());
            var latest = await Task.WhenAll(changed).WaitAsync(TimeSpan.FromSeconds(5), Ct);
            Assert.All(latest, item => Assert.NotNull(item));
            var transport = method == "handover" ? candidate : primary;
            var last = latest.Max(item => item!.ArtRevision);
            if (library.GetProperty("games")[0].GetProperty("artRevision").GetInt64() < last)
                await transport.WaitForCoverAsync(last, Ct);
        }
        finally
        {
            steam.AfterReadingScope = null;
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Theory]
    [InlineData("library.get")]
    [InlineData("shell.bootstrap")]
    public async Task AnAccountSwitchDuringProjectionCannotLeakIntoALibraryReply(string method)
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var services = new AppServices(new AppUpdateService(), adapters: [steam]);
        using var transport = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            Assert.Single(await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
            bridge.Attach(transport);
            steam.AfterReadingScope = () =>
            {
                steam.AfterReadingScope = null;
                steam.Scope = Second;
            };
            using var reply = await transport.RequestAsync("switch", method, ct: Ct);
            var envelope = reply.RootElement;
            Assert.True(envelope.GetProperty("ok").GetBoolean(), envelope.GetRawText());
            var result = envelope.GetProperty("result");
            var library = method == "shell.bootstrap" ? result.GetProperty("library") : result;
            Assert.Equal(Second, steam.Scope);
            Assert.DoesNotContain(CloudId, library.GetRawText());
            Assert.DoesNotContain("Private lender", library.GetRawText());
            Assert.Empty(library.GetProperty("games").EnumerateArray());
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task ANewerCoverDuringReplayReachesTheReplacementWindow(bool queued)
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var services = new AppServices(new AppUpdateService(), adapters: [steam]);
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        using var candidate = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        var projected = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var resume = new ManualResetEventSlim();
        var timeout = TimeSpan.FromSeconds(5);
        Task<bool>? ready = null;
        try
        {
            Assert.Single(await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
            bridge.Attach(primary);
            bridge.BeginHandover();
            bridge.AttachSecondary(candidate);
            var probes = 0;
            steam.AfterReadingScope = () =>
            {
                if (Interlocked.Increment(ref probes) != 2) return;
                steam.AfterReadingScope = null;
                projected.TrySetResult();
                resume.Wait(Ct);
            };
            ready = Task.Run(bridge.MarkHandoverCandidateReady, Ct);
            await projected.Task.WaitAsync(timeout, Ct);
            long revision = 17;
            if (queued)
                bridge.BroadcastEvent("library.updated", new LibraryResponseDto
                {
                    Count = 1,
                    Games = [new GamePageDto { Id = CloudId, ArtRevision = revision }],
                });
            else
            {
                var changed = await services.Library.PublishArtworkChangeAsync(CloudId, recomputeComputedCovers: false, Ct);
                Assert.NotNull(changed);
                Assert.True(changed.ArtRevision > 0);
                revision = changed.ArtRevision;
            }
            resume.Set();
            Assert.True(await ready.WaitAsync(timeout, Ct));
            var update = await candidate.LibraryUpdated.Task.WaitAsync(timeout, Ct);
            Assert.Equal(revision, update.GetProperty("games")[0].GetProperty("artRevision").GetInt64());
        }
        finally
        {
            resume.Set();
            if (ready is not null) await ready.WaitAsync(timeout, Ct);
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task HandoverLeavesDeliveryAvailableWhileReadingAccountFiles(bool retire)
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var services = new AppServices(new AppUpdateService(), adapters: [steam]);
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        using var next = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        using var release = new ManualResetEventSlim();
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var timeout = TimeSpan.FromSeconds(5);
        Task<bool>? ready = null;
        Task? concurrent = null;
        try
        {
            Assert.Single(await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct));
            bridge.Attach(primary);
            bridge.BeginHandover();
            bridge.AttachSecondary(next);
            steam.AfterReadingScope = () =>
            {
                steam.AfterReadingScope = null;
                entered.TrySetResult();
                release.Wait(Ct);
            };
            ready = Task.Run(bridge.MarkHandoverCandidateReady, Ct);
            await entered.Task.WaitAsync(timeout, Ct);
            concurrent = Task.Run(() =>
            {
                bridge.BroadcastEvent("install.queue", new { queuedGameIds = new[] { "steam:620" } });
                if (retire) Assert.Same(next, bridge.AbortHandoverCandidate());
            }, Ct);
            await concurrent.WaitAsync(timeout, Ct);
            Assert.Empty(next.LibrarySizes);
            steam.Scope = Second;
            release.Set();
            Assert.Equal(!retire, await ready.WaitAsync(timeout, Ct));
            if (retire)
            {
                Assert.Empty(next.LibrarySizes);
                Assert.False(next.QueueUpdated.Task.IsCompleted);
            }
            else
            {
                Assert.Equal([0], next.LibrarySizes);
                var queue = await next.QueueUpdated.Task.WaitAsync(timeout, Ct);
                Assert.Equal("steam:620", queue.GetProperty("queuedGameIds")[0].GetString());
            }
        }
        finally
        {
            release.Set();
            if (ready is not null) await ready.WaitAsync(timeout, Ct);
            if (concurrent is not null) await concurrent.WaitAsync(timeout, Ct);
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task HandoverRebuildsTheLibraryForTheReceivingAccount(bool queued)
    {
        var steam = new Scoped(_ => Task.FromResult<IReadOnlyList<GameEntry>>([Row(false)]));
        var services = new AppServices(new AppUpdateService(), adapters: [steam]);
        using var primary = new DeferredStartupOrderingTests.RecordingTransport();
        using var next = new DeferredStartupOrderingTests.RecordingTransport();
        var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
        try
        {
            var initial = await services.Library.GetLibraryAsync(force: true, fullScan: true, ct: Ct);
            Assert.Equal(CloudId, Assert.Single(initial).Id);
            bridge.Attach(primary);
            bridge.BeginHandover();
            bridge.AttachSecondary(next);
            if (queued)
            {
                bridge.BroadcastEvent("library.updated", new LibraryResponseDto
                {
                    Count = 1,
                    Games = [new GamePageDto { Id = CloudId, Owned = true, SharedBy = "Private lender" }],
                });
            }
            steam.Scope = Second;
            Assert.True(bridge.MarkHandoverCandidateReady());
            var received = await next.LibraryUpdated.Task.WaitAsync(TimeSpan.FromSeconds(5), Ct);
            Assert.Equal(0, received.GetProperty("count").GetInt32());
            Assert.DoesNotContain(CloudId, received.GetRawText());
            Assert.DoesNotContain("Private lender", received.GetRawText());
            Assert.Null(services.Library.Find(CloudId));
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Fact]
    public void DiskSnapshotsRequireTheSameExplicitSetOfAccountTags()
    {
        LibraryDiskCache.Save([Row(false)], Tags(First));
        Assert.Null(LibraryDiskCache.TryLoad(new Dictionary<string, string?>()));
        Assert.Null(LibraryDiskCache.TryLoad(Tags("account-a")));
        LibraryDiskCache.Save([Row(false)], new Dictionary<string, string?>());
        Assert.Null(LibraryDiskCache.TryLoad(Tags(null)));
    }
}
