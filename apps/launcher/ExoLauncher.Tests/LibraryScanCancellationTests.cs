using ExoLauncher.Adapters;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class LibraryScanCancellationTests : IDisposable
{
    private readonly string _dir = Directory.CreateTempSubdirectory("exo-lib-cancel-").FullName;

    public void Dispose() => DeletionGate.DeleteDirectory(_dir, recursive: true);

    private static SettingsService CreateSettings() => new();

    private static GameEntry Game(string id, string title, StoreKind store) => new()
    {
        Id = id,
        Title = title,
        Store = store,
        Installed = true,
        Owned = true,
        Path = @"C:\Games\" + title,
        LaunchTarget = id,
        Status = "Ready",
    };

    internal class ScriptedAdapter(
        string id,
        string displayName,
        StoreKind store,
        Func<CancellationToken, Task<IReadOnlyList<GameEntry>>> scan,
        bool clientPresent = true,
        bool? layoutRecognized = null) : IStoreAdapter, IStoreClientPresence, IStoreLayoutProbe
    {
        public StoreKind Store => store;
        public string Id => id;
        public string DisplayName => displayName;
        public virtual bool IsAgentPresent() => clientPresent;
        public bool IsClientPresent() => clientPresent;
        public bool IsLayoutRecognized() => layoutRecognized ?? false;
        public Task<AuthResult> AuthenticateAsync(CancellationToken ct = default) => Task.FromResult(new AuthResult { Ok = true });
        public Task<IReadOnlyList<GameEntry>> GetLibraryAsync(CancellationToken ct = default) => scan(ct);
        public Task<InstallResult> InstallAsync(GameEntry game, string? installPath, IProgress<InstallProgress>? progress, CancellationToken ct = default) => Task.FromResult(new InstallResult { Ok = false });
        public Task<InstallResult> UpdateAsync(GameEntry game, IProgress<InstallProgress>? progress, CancellationToken ct = default) => Task.FromResult(new InstallResult { Ok = false });
        public Task<LaunchResult> LaunchAsync(GameEntry game, LaunchOptions options, CancellationToken ct = default) => Task.FromResult(new LaunchResult { Ok = false });
        public Task<InstallResult> UninstallAsync(GameEntry game, CancellationToken ct = default) => Task.FromResult(new InstallResult { Ok = false });
        public InstallProgress GetDownloadProgress(string gameId) => new();
        public Task CleanupAfterExitAsync(GameEntry game, LaunchOptions options, CancellationToken ct = default) => Task.CompletedTask;
    }

    [Fact]
    public async Task CanceledScanPreservesLastGoodLibraryAndDoesNotMarkStoresUnavailable()
    {
        var shouldBlock = false;
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);

        IStoreAdapter MakeAdapter(string id, string name, StoreKind store, string title) =>
            new ScriptedAdapter(id, name, store, async ct =>
            {
                if (!shouldBlock) return [Game(id + ":1", title, store)];
                started.TrySetResult();
                await Task.Delay(Timeout.InfiniteTimeSpan, ct);
                return [];
            });

        var service = new LibraryService(
            [
                MakeAdapter("steam", "Steam", StoreKind.Steam, "Half-Life 2"),
                MakeAdapter("riot", "Riot", StoreKind.Riot, "VALORANT"),
                MakeAdapter("itch", "itch", StoreKind.Itch, "Celeste"),
            ],
            CreateSettings(),
            includeMicrosoftStore: false);

        var testCt = TestContext.Current.CancellationToken;
        var initial = await service.GetLibraryAsync(force: true, fullScan: true, ct: testCt);
        Assert.Equal(3, initial.Count);

        shouldBlock = true;
        using var cts = new CancellationTokenSource();
        var canceledScan = service.GetLibraryAsync(force: true, fullScan: true, ct: cts.Token);
        await started.Task.WaitAsync(TimeSpan.FromSeconds(2), testCt);
        cts.Cancel();

        var afterCancel = await canceledScan;
        Assert.Equal(3, afterCancel.Count);
        Assert.Equal(3, service.PeekCachedLibrary().Count);

        var matrix = service.StoreMatrix();
        Assert.All(matrix, row => Assert.DoesNotContain("Scan unavailable", row.detail, StringComparison.OrdinalIgnoreCase));
    }

    [Fact]
    public async Task TimedOutAdapterPreservesLastGoodEntriesAndReportsTimeoutClearly()
    {
        var stall = false;
        var adapter = new ScriptedAdapter("itch", "itch", StoreKind.Itch, async ct =>
        {
            if (!stall) return [Game("itch:1", "A Short Hike", StoreKind.Itch)];
            await Task.Delay(Timeout.InfiniteTimeSpan, ct);
            return [];
        });

        var service = new LibraryService([adapter], CreateSettings(), includeMicrosoftStore: false)
        {
            ColdAdapterTimeout = TimeSpan.FromMilliseconds(120),
            WarmAdapterTimeout = TimeSpan.FromMilliseconds(120),
        };

        var testCt = TestContext.Current.CancellationToken;
        var first = await service.GetLibraryAsync(force: true, fullScan: true, ct: testCt);
        Assert.Single(first);

        stall = true;
        var second = await service.GetLibraryAsync(force: true, fullScan: true, ct: testCt);
        Assert.Single(second);
        Assert.Equal("A Short Hike", second[0].Title);
    }

    private sealed class DelayedProbe(Action probe) : ScriptedAdapter("local", "Local", StoreKind.Local,
        _ => Task.FromResult<IReadOnlyList<GameEntry>>([]))
    {
        public override bool IsAgentPresent()
        {
            probe();
            return true;
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task AReplacementStoreCheckReleasesSettingsBeforeTheOldProbeReturns(bool invalidate)
    {
        var ct = TestContext.Current.CancellationToken;
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var left = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var release = new ManualResetEventSlim();
        var probes = 0;
        var adapter = new DelayedProbe(() =>
        {
            if (Interlocked.Increment(ref probes) != 1) return;
            started.SetResult();
            release.Wait(ct);
            left.SetResult();
            throw new IOException("Retired check");
        });
        var service = new LibraryService([adapter], CreateSettings(), includeMicrosoftStore: false);
        var work = new RpcWorkScheduler();
        var limit = TimeSpan.FromSeconds(5);
        Task<IReadOnlyList<LibraryService.StoreBackendStatus>> Load() =>
            work.RunAsync("stores.matrix", service.StoreMatrixAsync, ct, coalesceKey: "stores.matrix");
        var first = Load();
        try
        {
            await started.Task.WaitAsync(limit, ct);
            if (invalidate) service.InvalidateStoreMatrix();
            else Assert.Equal("complete", service.CheckStoresLocal().state);
            var second = Load();
            var latest = await service.StoreMatrixAsync(ct).WaitAsync(limit, ct);
            await Task.WhenAll(first, second).WaitAsync(limit, ct);
            Assert.Same(latest, await first);
            Assert.Same(latest, await second);
            Assert.Equal("checked", Assert.Single(latest).checkCode);
            Assert.False(left.Task.IsCompleted);
            Assert.Equal(2, probes);
        }
        finally
        {
            release.Set();
            await left.Task.WaitAsync(limit, ct);
            service.DisposeWatchers();
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task AShortStoreWaitRetiresOnlyTheProbeOfAnExplicitRequest(bool retire)
    {
        var ct = TestContext.Current.CancellationToken;
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var left = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var release = new ManualResetEventSlim();
        var probes = 0;
        var adapter = new DelayedProbe(() =>
        {
            if (Interlocked.Increment(ref probes) != 1) return;
            started.SetResult();
            release.Wait(ct);
            left.SetResult();
        });
        var service = new LibraryService([adapter], CreateSettings(), includeMicrosoftStore: false);
        var limit = TimeSpan.FromSeconds(5);
        try
        {
            var explicitRead = service.StoreMatrixAsync(ct);
            await started.Task.WaitAsync(limit, ct);
            using var canceled = CancellationTokenSource.CreateLinkedTokenSource(ct);
            var other = service.StoreMatrixAsync(canceled.Token);
            canceled.Cancel();
            await Assert.ThrowsAnyAsync<OperationCanceledException>(() => other);
            Assert.Null(await service.TryStoreMatrixAsync(TimeSpan.FromMilliseconds(20), ct, retire));
            if (!retire)
            {
                Assert.False(explicitRead.IsCompleted);
                release.Set();
            }
            var answer = await explicitRead.WaitAsync(limit, ct);
            Assert.Same(answer, service.PeekStoreMatrix());
            Assert.Equal(retire ? 2 : 1, probes);
        }
        finally
        {
            release.Set();
            await left.Task.WaitAsync(limit, ct);
            service.DisposeWatchers();
        }
    }

    [Fact]
    public async Task TimingOutAProbeCannotRetireAManualCheckWhichStartedLater()
    {
        var ct = TestContext.Current.CancellationToken;
        var firstEntered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var secondEntered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var left = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var firstRelease = new ManualResetEventSlim();
        using var secondRelease = new ManualResetEventSlim();
        var probes = 0;
        var adapter = new DelayedProbe(() =>
        {
            if (Interlocked.Increment(ref probes) == 1)
            {
                firstEntered.SetResult();
                firstRelease.Wait(ct);
                left.SetResult();
                throw new IOException("Old check");
            }
            secondEntered.SetResult();
            secondRelease.Wait(ct);
        });
        var service = new LibraryService([adapter], CreateSettings(), includeMicrosoftStore: false);
        var limit = TimeSpan.FromSeconds(5);
        try
        {
            using var waiting = CancellationTokenSource.CreateLinkedTokenSource(ct);
            var reader = service.StoreMatrixAsync(waiting.Token);
            await firstEntered.Task.WaitAsync(limit, ct);
            var manual = Task.Run(service.CheckStoresLocal, ct);
            await secondEntered.Task.WaitAsync(limit, ct);
            Assert.Equal("failed", service.CheckStoresLocal().state);
            Assert.Equal(2, probes);
            waiting.Cancel();
            await Assert.ThrowsAnyAsync<OperationCanceledException>(() => reader);
            Assert.Null(await service.TryStoreMatrixAsync(TimeSpan.FromMilliseconds(20), ct, retireOnTimeout: true));
            secondRelease.Set();
            Assert.Equal("complete", (await manual.WaitAsync(limit, ct)).state);
            Assert.Equal("checked", Assert.Single(service.PeekStoreMatrix()!).checkCode);
            Assert.Equal(2, probes);
        }
        finally
        {
            firstRelease.Set();
            secondRelease.Set();
            await left.Task.WaitAsync(limit, ct);
            service.DisposeWatchers();
        }
    }

    [Fact]
    public async Task RetryingAnUnresponsiveStoreCannotStartUnboundedProbes()
    {
        var ct = TestContext.Current.CancellationToken;
        using var release = new ManualResetEventSlim();
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var finished = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var probes = 0;
        var left = 0;
        var adapter = new DelayedProbe(() =>
        {
            if (Interlocked.Increment(ref probes) == 2) entered.SetResult();
            release.Wait(ct);
            if (Interlocked.Increment(ref left) == 2) finished.SetResult();
        });
        var service = new LibraryService([adapter], CreateSettings(), includeMicrosoftStore: false);
        var limit = TimeSpan.FromSeconds(5);
        try
        {
            for (var i = 0; i < 6; i++)
                Assert.Null(await service.TryStoreMatrixAsync(TimeSpan.FromMilliseconds(50), ct, retireOnTimeout: true));
            await entered.Task.WaitAsync(limit, ct);
            Assert.Equal(2, Volatile.Read(ref probes));
        }
        finally
        {
            release.Set();
            await finished.Task.WaitAsync(limit, ct);
            service.DisposeWatchers();
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task ASettingsReaderWaitsForCapacityWhenTwoRetiredProbesAreStillRunning(bool manual)
    {
        var ct = TestContext.Current.CancellationToken;
        using var release = new ManualResetEventSlim();
        var first = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var second = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var left = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var probes = 0;
        var retired = 0;
        var adapter = new DelayedProbe(() =>
        {
            var number = Interlocked.Increment(ref probes);
            if (number > 2) return;
            (number == 1 ? first : second).SetResult();
            release.Wait(ct);
            if (Interlocked.Increment(ref retired) == 2) left.SetResult();
            throw new IOException("Retired");
        });
        var service = new LibraryService([adapter], CreateSettings(), includeMicrosoftStore: false);
        var limit = TimeSpan.FromSeconds(5);
        try
        {
            var reader = service.StoreMatrixAsync(ct);
            await first.Task.WaitAsync(limit, ct);
            service.InvalidateStoreMatrix();
            await second.Task.WaitAsync(limit, ct);
            service.InvalidateStoreMatrix();
            using var cancel = CancellationTokenSource.CreateLinkedTokenSource(ct);
            var separate = service.StoreMatrixAsync(cancel.Token);
            cancel.Cancel();
            await Assert.ThrowsAnyAsync<OperationCanceledException>(() => separate);
            var after = service.StoreChecksAfter;
            if (manual) Assert.Equal("complete", service.CheckStoresLocal().state);
            else release.Set();
            var result = await reader.WaitAsync(limit, ct);
            Assert.Same(result, service.PeekStoreMatrix());
            Assert.True(Assert.Single(result).checkSequence > after);
            Assert.Equal("checked", result[0].checkCode);
            Assert.Equal(3, probes);
        }
        finally
        {
            release.Set();
            await left.Task.WaitAsync(limit, ct);
            service.DisposeWatchers();
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task ManualRetryUsesAStillRunningOrJustCompletedCheckAfterTimeout(bool finishBeforeRetry)
    {
        var ct = TestContext.Current.CancellationToken;
        using var release = new ManualResetEventSlim();
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var published = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var probes = 0;
        var adapter = new DelayedProbe(() =>
        {
            if (Interlocked.Increment(ref probes) != 1) return;
            entered.SetResult();
            release.Wait(ct);
        });
        var service = new LibraryService([adapter], CreateSettings(), includeMicrosoftStore: false);
        service.StoreMatrixUpdated += () => published.TrySetResult();
        var limit = TimeSpan.FromSeconds(5);
        try
        {
            var first = service.CheckStoresLocalAsync(TimeSpan.FromMilliseconds(50), ct);
            await entered.Task.WaitAsync(limit, ct);
            var slow = await first;
            Assert.Equal("pending", slow.state);
            if (finishBeforeRetry)
            {
                release.Set();
                await published.Task.WaitAsync(limit, ct);
            }
            var retry = service.CheckStoresLocalAsync(limit, ct, slow.checkSequence);
            release.Set();
            var current = await retry;
            Assert.Equal("complete", current.state);
            Assert.Equal(slow.checkSequence, current.checkSequence);
            Assert.Equal(current.checkSequence, Assert.Single(service.PeekStoreMatrix()!).checkSequence);
            Assert.Equal(1, probes);
            var another = await service.CheckStoresLocalAsync(limit, ct);
            Assert.True(another.checkSequence > current.checkSequence);
            Assert.Equal(2, probes);
        }
        finally
        {
            release.Set();
            service.DisposeWatchers();
        }
    }

    [Fact]
    public async Task ANewManualCheckProbesAgainAfterTheLateResultHasBeenSeen()
    {
        var ct = TestContext.Current.CancellationToken;
        using var release = new ManualResetEventSlim();
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var seen = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var probes = 0;
        var adapter = new DelayedProbe(() =>
        {
            if (Interlocked.Increment(ref probes) != 1) return;
            entered.SetResult();
            release.Wait(ct);
        });
        var service = new LibraryService([adapter], CreateSettings(), includeMicrosoftStore: false);
        service.StoreMatrixUpdated += () => seen.TrySetResult();
        var limit = TimeSpan.FromSeconds(5);
        try
        {
            var first = service.CheckStoresLocalAsync(TimeSpan.FromMilliseconds(50), ct);
            await entered.Task.WaitAsync(limit, ct);
            var slow = await first;
            Assert.Equal("pending", slow.state);
            release.Set();
            await seen.Task.WaitAsync(limit, ct);
            var fresh = await service.CheckStoresLocalAsync(limit, ct);
            Assert.True(fresh.checkSequence > slow.checkSequence);
            Assert.Equal(2, probes);
        }
        finally
        {
            release.Set();
            service.DisposeWatchers();
        }
    }

    [Theory]
    [InlineData(false, false)]
    [InlineData(false, true)]
    [InlineData(true, false)]
    public async Task AManualProbeRetiresOnlyAfterAReplacementIsAccepted(bool replacementWins, bool releaseFallbackFirst)
    {
        var ct = TestContext.Current.CancellationToken;
        using var manualRelease = new ManualResetEventSlim();
        using var fallbackRelease = new ManualResetEventSlim();
        var fallbackLeft = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var fallbackScheduled = false;
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var left = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var signalAtWorkerExit = new AsyncLocal<TaskCompletionSource?>(change =>
        {
            if (change.ThreadContextChanged && change.CurrentValue is null)
                change.PreviousValue?.TrySetResult();
        });
        var probes = 0;
        var adapter = new DelayedProbe(() =>
        {
            if (Interlocked.Increment(ref probes) == 1)
            {
                started.SetResult();
                manualRelease.Wait(ct);
                signalAtWorkerExit.Value = left;
            }
            else if (!replacementWins)
            {
                fallbackRelease.Wait(ct);
                signalAtWorkerExit.Value = fallbackLeft;
            }
        });
        var service = new LibraryService([adapter], CreateSettings(), includeMicrosoftStore: false);
        var limit = TimeSpan.FromSeconds(5);
        try
        {
            var check = service.CheckStoresLocalAsync(TimeSpan.FromMilliseconds(50), ct);
            await started.Task.WaitAsync(limit, ct);
            var original = await check;
            Assert.Equal("pending", original.state);
            var after = service.StoreChecksAfter;
            var fallback = service.TryStoreMatrixAsync(
                replacementWins ? limit : TimeSpan.FromMilliseconds(50), ct, retireOnTimeout: true);
            fallbackScheduled = true;
            var replacement = await fallback;
            if (replacementWins)
            {
                var next = Assert.Single(replacement!).checkSequence;
                var fresh = await service.CheckStoresLocalAsync(limit, ct);
                Assert.True(fresh.checkSequence > next);
                Assert.Equal("complete", fresh.state);
                Assert.Equal(3, probes);
            }
            else
            {
                Assert.Null(replacement);
                Assert.Equal(after, service.StoreChecksAfter);
                if (releaseFallbackFirst)
                {
                    fallbackRelease.Set();
                    await fallbackLeft.Task.WaitAsync(limit, ct);
                    Assert.Null(service.PeekStoreMatrix());
                }
                var retry = service.CheckStoresLocalAsync(limit, ct, original.checkSequence);
                manualRelease.Set();
                var result = await retry;
                Assert.Equal("complete", result.state);
                Assert.Equal(original.checkSequence, Assert.Single(service.PeekStoreMatrix()!).checkSequence);
            }
        }
        finally
        {
            manualRelease.Set();
            fallbackRelease.Set();
            try
            {
                if (fallbackScheduled && !replacementWins) await fallbackLeft.Task.WaitAsync(limit, ct);
                if (started.Task.IsCompleted) await left.Task.WaitAsync(limit, ct);
            }
            finally { service.DisposeWatchers(); }
        }
    }

    [Fact]
    public async Task PermanentlyBlockedManualChecksHaveLimitedReplacementCapacity()
    {
        var ct = TestContext.Current.CancellationToken;
        using var release = new ManualResetEventSlim();
        var both = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var left = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var probes = 0;
        var retired = 0;
        var adapter = new DelayedProbe(() =>
        {
            if (Interlocked.Increment(ref probes) == 2) both.SetResult();
            release.Wait(ct);
            if (Interlocked.Increment(ref retired) == 2) left.SetResult();
        });
        var service = new LibraryService([adapter], CreateSettings(), includeMicrosoftStore: false);
        var limit = TimeSpan.FromSeconds(5);
        try
        {
            for (var i = 0; i < 6; ++i)
            {
                service.InvalidateStoreMatrix();
                var outcome = await service.CheckStoresLocalAsync(TimeSpan.FromMilliseconds(50), ct);
                Assert.Equal(i < 2 ? "pending" : "failed", outcome.state);
            }
            await both.Task.WaitAsync(limit, ct);
            Assert.Equal(2, probes);
        }
        finally
        {
            release.Set();
            if (both.Task.IsCompleted) await left.Task.WaitAsync(limit, ct);
            service.DisposeWatchers();
        }
    }

    [Fact]
    public async Task SettingsReloadJoiningAnInvalidatedStoreProbeReceivesTheReplacement()
    {
        var ct = TestContext.Current.CancellationToken;
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var release = new ManualResetEventSlim();
        var probes = 0;
        var adapter = new DelayedProbe(() =>
        {
            if (Interlocked.Increment(ref probes) != 1) return;
            started.SetResult();
            release.Wait(ct);
            throw new IOException("Old check");
        });
        var service = new LibraryService([adapter], CreateSettings(), includeMicrosoftStore: false);
        var work = new RpcWorkScheduler();
        var limit = TimeSpan.FromSeconds(5);
        Task<IReadOnlyList<LibraryService.StoreBackendStatus>> Load() =>
            work.RunAsync("stores.matrix", service.StoreMatrix, ct, coalesceKey: "stores.matrix");
        var initial = Load();
        try
        {
            await started.Task.WaitAsync(limit, ct);
            service.InvalidateStoreMatrix();
            var joined = Load();
            release.Set();
            var both = await Task.WhenAll(initial, joined).WaitAsync(limit, ct);
            Assert.Same(both[0], both[1]);
            Assert.Equal("checked", Assert.Single(both[0]).checkCode);
            Assert.Same(both[0], service.PeekStoreMatrix());
            Assert.Equal(2, probes);
        }
        finally
        {
            release.Set();
            service.DisposeWatchers();
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task ADelayedStoreProbeCannotUndoANewerCheckOrInvalidation(bool invalidate)
    {
        var ct = TestContext.Current.CancellationToken;
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var release = new ManualResetEventSlim();
        var probes = 0;
        var adapter = new DelayedProbe(() =>
        {
            if (Interlocked.Increment(ref probes) != 1) return;
            started.SetResult();
            release.Wait(ct);
            throw new IOException("First check failed");
        });
        var service = new LibraryService([adapter], CreateSettings(), includeMicrosoftStore: false);
        var earlier = Task.Run(service.StoreMatrix, ct);
        var limit = TimeSpan.FromSeconds(5);
        try
        {
            await started.Task.WaitAsync(limit, ct);
            if (invalidate) service.InvalidateStoreMatrix();
            else Assert.Equal("complete", service.CheckStoresLocal().state);
        }
        finally
        {
            release.Set();
            await earlier.WaitAsync(limit, ct);
            service.DisposeWatchers();
        }
        Assert.Equal("checked", Assert.Single(service.PeekStoreMatrix()!).checkCode);
        Assert.Same(service.PeekStoreMatrix(), await earlier);
        Assert.Equal(2, probes);
    }

    [Fact]
    public void StoreChecksKeepOneSequenceAcrossCachedReadsAndBothBridgePaths()
    {
        var service = new LibraryService([
            new ScriptedAdapter("a", "One", StoreKind.Local, _ => Task.FromResult<IReadOnlyList<GameEntry>>([])),
            new ScriptedAdapter("b", "Two", StoreKind.Local, _ => Task.FromResult<IReadOnlyList<GameEntry>>([])),
        ], CreateSettings(), includeMicrosoftStore: false);
        try
        {
            var first = service.StoreMatrix();
            var sequence = Assert.Single(first.Select(check => check.checkSequence).Distinct());
            Assert.True(sequence > 0);
            Assert.Same(first, service.StoreMatrix());
            var response = WebHostBridge.BuildLibraryResponse([], 0, first, new(), [], [], "", []);
            var wire = System.Text.Json.JsonSerializer.SerializeToElement(response.Stores);
            Assert.Equal(sequence, wire[0].GetProperty("checkSequence").GetInt64());
            Assert.Equal("complete", service.CheckStoresLocal().state);
            var local = service.StoreMatrix();
            Assert.All(local, check => Assert.True(check.checkSequence > sequence));
            service.InvalidateStoreMatrix();
            var renewed = service.StoreMatrix();
            Assert.All(renewed, check => Assert.True(check.checkSequence > local[0].checkSequence));
        }
        finally { service.DisposeWatchers(); }
    }

    [Fact]
    public async Task FullScanNamesTheFailedStoreAndClearsItAfterRecovery()
    {
        var fail = true;
        var adapter = new ScriptedAdapter("epic", "Epic Games", StoreKind.Epic,
            _ => fail ? throw new IOException("offline") : Task.FromResult<IReadOnlyList<GameEntry>>([Game("epic:one", "Recovered", StoreKind.Epic)]));
        var service = new LibraryService([adapter], CreateSettings(), includeMicrosoftStore: false);
        var ct = TestContext.Current.CancellationToken;
        await service.GetLibraryAsync(force: true, fullScan: true, ct: ct);
        Assert.Contains(service.StoreMatrix(), row => row.store == "epic" && row.checkCode == "scan_failed");
        fail = false;
        await service.GetLibraryAsync(force: true, fullScan: true, ct: ct);
        Assert.Contains(service.StoreMatrix(), row => row.store == "epic" && row.checkCode == "checked");
    }

    [Fact]
    public void ColdAdapterTimeoutGivesRoomForFirstRunColdDisks()
    {
        var service = new LibraryService([], CreateSettings(), includeMicrosoftStore: false);
        Assert.True(service.ColdAdapterTimeout >= TimeSpan.FromSeconds(60));
        Assert.True(service.ColdAdapterTimeout >= service.WarmAdapterTimeout);
    }

    [Fact]
    public async Task RecognizedEmptyStoreLayoutIsNotFlaggedAsUnrecognized()
    {
        var epicEmpty = new ScriptedAdapter(
            "epic",
            "Epic",
            StoreKind.Epic,
            _ => Task.FromResult<IReadOnlyList<GameEntry>>([]),
            clientPresent: true,
            layoutRecognized: true);
        var unknownEmpty = new ScriptedAdapter(
            "ubisoft",
            "Ubisoft",
            StoreKind.Ubisoft,
            _ => Task.FromResult<IReadOnlyList<GameEntry>>([]),
            clientPresent: true,
            layoutRecognized: false);

        var service = new LibraryService([epicEmpty, unknownEmpty], CreateSettings(), includeMicrosoftStore: false);
        await service.GetLibraryAsync(force: true, fullScan: true, ct: TestContext.Current.CancellationToken);

        var matrix = service.StoreMatrix().ToDictionary(s => s.store, StringComparer.OrdinalIgnoreCase);
        Assert.Equal("checked", matrix["epic"].checkCode);
        Assert.Equal(LibraryService.LayoutUnrecognizedCode, matrix["ubisoft"].checkCode);
    }
}
