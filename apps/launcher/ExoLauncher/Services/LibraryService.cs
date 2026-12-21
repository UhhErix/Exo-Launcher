using System.Collections.Concurrent;
using System.Diagnostics;
using ExoLauncher.Adapters;
using ExoLauncher.Adapters.Cli;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

public sealed class LibraryService
{
    public sealed record StoreBackendStatus(
        string store,
        string displayName,
        bool agentPresent,
        bool clientPresent,
        bool backendPresent,
        bool signedIn,
        bool cachePresent,
        string detail,
        string checkCode,
        DateTimeOffset checkedAtUtc,
        long checkSequence = 0);

    public sealed record StoreLocalCheck(
        string state,
        DateTimeOffset checkedAtUtc,
        string code,
        IReadOnlyList<StoreLocalCheckItem> stores,
        long checkSequence = 0);

    public sealed record StoreLocalCheckItem(
        string store,
        string client,
        string backend,
        string session,
        string cache,
        string readiness,
        string code);

    private readonly IReadOnlyList<IStoreAdapter> _adapters;
    private readonly SettingsService _settings;
    private readonly bool _includeMicrosoftStore;
    private readonly GameCoverImageStore _coverImages = new();
    private readonly SteamOwnershipCatalog _steamOwnershipCatalog;
    private readonly string? _steamScopeKey;
    private readonly object _storeMatrixGate = new();
    private TaskCompletionSource<bool>? _storeMatrixBuild;
    private int _storeProbeWorkers;
    private TaskCompletionSource<bool>? _storeProbeCapacity;
    private Task<StoreLocalCheck>? _manualCheck;
    private long _manualCheckSequence;
    private int _manualProbeWorkers;
    private static readonly TimeSpan StoreMatrixTtl = TimeSpan.FromSeconds(20);
    private readonly ConcurrentDictionary<string, bool> _layoutUnrecognized = new(StringComparer.OrdinalIgnoreCase);
    private IReadOnlyList<StoreBackendStatus>? _storeMatrix;
    private long _storeMatrixAt;
    private long _storeCheckSequence;
    private long _buildingStoreCheck;
    private long _lastStoreCheck;
    private long _lastStoreInvalidation;
    internal long StoreChecksAfter { get { lock (_storeMatrixGate) return _lastStoreInvalidation; } }
    internal event Action? StoreMatrixUpdated;
    // Rows, scope tags and Steam's playtime ledger are published together.
    // Never attach a freshly observed account to a previously painted library.
    private sealed record PublishedLibrary(
        IReadOnlyList<GameEntry> Games,
        IReadOnlyDictionary<string, string?> Scopes,
        long CredentialRevision,
        IReadOnlyDictionary<string, int>? SteamMinutes = null,
        IReadOnlyCollection<string>? PendingAccounts = null,
        long? SteamSignIn = null)
    {
        public bool NeedsRefresh => PendingAccounts is { Count: > 0 };
        internal object Contents { get; init; } = new();
        internal LibraryDiskCache.SteamStamp? DiskStamp { get; init; }
        internal long AccountRevision { get; set; }
        internal SteamOwnershipCatalog.Withdrawals CheckedWithdrawals { get; init; } = SteamOwnershipCatalog.Withdrawals.Empty;
    }

    private long _accountRevision;
    private PublishedLibrary? _published;
    private PublishedLibrary? Published => Volatile.Read(ref _published);
    private IReadOnlyList<GameEntry> CachedGames
    {
        get
        {
            while (Published is { } snapshot)
            {
                if (_steamScopeKey is not null && snapshot.CredentialRevision != SteamCommunityGames.SignInRevision)
                    return RefreshCachedScopes()?.Games ?? [];
                if (ReferenceEquals(snapshot.CheckedWithdrawals, WithdrawnFor(snapshot))) return snapshot.Games;
                var safe = ReconcileWithdrawals(snapshot);
                if (TryPublishAccountChange(snapshot, safe)) return safe.Games;
            }
            return [];
        }
    }
    private readonly Lazy<Task> _diskSnapshotTask;
    private readonly TaskCompletionSource _firstSnapshot = new(TaskCreationOptions.RunContinuationsAsynchronously);

    internal async Task WaitForFirstSnapshotAsync(TimeSpan timeout, CancellationToken ct)
    {
        if (Published is not null) return;
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
        var wait = Task.Delay(timeout, limit.Token);
        var completed = await Task.WhenAny(_firstSnapshot.Task, wait).ConfigureAwait(false);
        if (completed == _firstSnapshot.Task) limit.Cancel();
        else ct.ThrowIfCancellationRequested();
    }
    // Account tags are opaque and case-sensitive, even on case-insensitive filesystems.
    private sealed record LastGood(IReadOnlyList<GameEntry> Rows, long? SteamRevision);
    private readonly Dictionary<string, LastGood> _lastGoodByAdapter = new(StringComparer.Ordinal);
    private readonly ConcurrentDictionary<string, string> _scanErrors =
        new(StringComparer.OrdinalIgnoreCase);
    private readonly ConcurrentDictionary<string, long> _targetedScanRevisions = new(StringComparer.OrdinalIgnoreCase);
    private readonly record struct StoreRefresh(StoreKind Store, long SignInRevision, bool SignInChange = false);
    private readonly ConcurrentDictionary<StoreRefresh, Lazy<Task<IReadOnlyList<GameEntry>>>> _storeRefreshes = new();
    private readonly ConcurrentDictionary<string, AdapterRead> _adapterReads = new(StringComparer.OrdinalIgnoreCase);
    private readonly ConcurrentDictionary<string, AdapterScanResult> _latestAdapterReads = new(StringComparer.OrdinalIgnoreCase);
    private readonly SemaphoreSlim _scanGate = new(1, 1);
    private DateTimeOffset _cacheAt = DateTimeOffset.MinValue;
    private long _scanGeneration;
    private (object Contents, long? SteamSignIn)? _lastScanAttempt;
    private long _invalidationRevision;
    private long _completedInvalidationRevision;
    private long _artRevisionSequence;
    private readonly ConcurrentDictionary<string, long> _artRevisions =
        new(StringComparer.OrdinalIgnoreCase);
    private static readonly TimeSpan Freshness = TimeSpan.FromSeconds(30);
    private readonly LibraryWatchers _watchers = new();
    private int _watchersStarted;
    private readonly ConcurrentDictionary<StoreKind, byte> _dirtyStores = new();
    private int _dirtyAll;
    private int _backgroundScanScheduled;
    private readonly CancellationTokenSource _lifetime = new();
    private readonly object _coverWarmGate = new();
    private bool _coverWarmRunning;
    private Dictionary<string, GameEntry>? _queuedCoverWarm;
    private IReadOnlyList<GameEntry> _queuedCoverWarmLibrary = Array.Empty<GameEntry>();

    internal TimeSpan ColdAdapterTimeout { get; set; } = TimeSpan.FromSeconds(60);
    internal TimeSpan WarmAdapterTimeout { get; set; } = TimeSpan.FromSeconds(35);

    private sealed record AdapterScanResult(
        string Id,
        IReadOnlyList<GameEntry> Items,
        bool Succeeded,
        string? Error,
        bool ProvesInstalledSteamOwnership,
        bool IsAccountScoped,
        string? AccountScope,
        long ElapsedMilliseconds,
        long ReadRevision = 0,
        bool Canceled = false,
        SteamAdapter.LibraryEvidence? Evidence = null,
        bool Superseded = false,
        bool AccountChanged = false,
        long? SteamSignIn = null)
    {
        internal LibraryDiskCache.SteamStamp? DiskStamp { get; init; }
        public bool CurrentSignIn => SteamSignIn is null || SteamSignIn == SteamCommunityGames.SignInRevision;
        public AdapterScanResult Retired() => this with
        {
            Items = [], Succeeded = false, Evidence = null, Canceled = true, Superseded = true
        };
    }

    /// <summary>Raised when the cached library changes or a cover batch lands.</summary>
    public event Action? LibraryUpdated;

    private long _deliveryRevision;

    private void RaiseLibraryUpdated()
    {
        Interlocked.Increment(ref _deliveryRevision);
        NotifyEach(LibraryUpdated);
    }

    /// <summary>Tells every listener, one at a time: a listener that throws is logged and the ones after it still hear.</summary>
    internal static void NotifyEach(Action? listeners)
    {
        if (listeners is null) return;
        foreach (Action listener in listeners.GetInvocationList())
        {
            try { listener(); }
            catch (Exception ex) { AppLog.Warn("Library update listener failed: " + AppLog.FailureTag(ex)); }
        }
    }

    public LibraryService(IReadOnlyList<IStoreAdapter> adapters, SettingsService settings, bool includeMicrosoftStore = true)
        : this(adapters, settings, new SteamOwnershipCatalog(), includeMicrosoftStore)
    {
    }

    internal LibraryService(
        IReadOnlyList<IStoreAdapter> adapters,
        SettingsService settings,
        SteamOwnershipCatalog steamOwnershipCatalog,
        bool includeMicrosoftStore = true)
    {
        _adapters = adapters;
        _settings = settings;
        _includeMicrosoftStore = includeMicrosoftStore;
        _steamOwnershipCatalog = steamOwnershipCatalog;
        _steamScopeKey = adapters.FirstOrDefault(adapter => adapter.Store == StoreKind.Steam && adapter is IStoreAccountScope)?.Id;
        // Re-verify catalog titles through the Steam client even after their
        // manifests/cache files are gone, so they are confirmed, not pruned.
        foreach (var steam in adapters.OfType<SteamAdapter>())
            steam.OwnershipCatalog ??= steamOwnershipCatalog;
        _diskSnapshotTask = new Lazy<Task>(() => Task.Run(TryHydrateDiskSnapshot));
    }

    /// <summary>The library saved at the last run, read once (an update kept for after a game asks which games are running).</summary>
    internal Task WarmFromDiskAsync() => _diskSnapshotTask.Value;

    /// <summary>Cached library for fast search — never triggers a store rescan.</summary>
    public IReadOnlyList<GameEntry> PeekCachedLibrary()
    {
        if (_steamScopeKey is not null) SteamCommunityGames.ObserveCredentials();
        var games = CachedGames;
        return games.Count == 0 ? Array.Empty<GameEntry>() : OverlayUserPrefs(games);
    }

    public void StartWatchers()
    {
        if (Interlocked.Exchange(ref _watchersStarted, 1) != 0) return;
        _watchers.Changed += OnWatchedStoreChanged;
        _watchers.Start();
    }

    public void DisposeWatchers()
    {
        _lifetime.Cancel();
        lock (_storeMatrixGate)
        {
            _storeMatrixBuild?.TrySetCanceled(_lifetime.Token);
            _storeMatrixBuild = null;
            _storeProbeCapacity?.TrySetCanceled(_lifetime.Token);
            _storeProbeCapacity = null;
        }
        _watchers.Changed -= OnWatchedStoreChanged;
        _watchers.Dispose();
    }

    private void OnWatchedStoreChanged(StoreKind? store)
    {
        if (store is { } changed) _dirtyStores[changed] = 0;
        else Interlocked.Exchange(ref _dirtyAll, 1);
        Interlocked.Increment(ref _invalidationRevision);
        _cacheAt = DateTimeOffset.MinValue;
        ScheduleBackgroundScan();
    }

    /// <summary>Stores whose watched roots changed since the last scan. Null
    /// means every adapter must re-read (an unknown watcher source, or a full
    /// scan that consumes all pending marks).</summary>
    private HashSet<StoreKind>? TakeDirtyStores()
    {
        if (Interlocked.Exchange(ref _dirtyAll, 0) == 1) return null;
        var dirty = new HashSet<StoreKind>();
        foreach (var key in _dirtyStores.Keys)
            if (_dirtyStores.TryRemove(key, out _)) dirty.Add(key);
        return dirty;
    }

    /// <summary>
    /// A forced refresh re-reads only adapters whose watched roots changed since
    /// the last scan. An adapter with no successful read yet has nothing to
    /// reuse, so it is always included.
    /// </summary>
    internal static List<IStoreAdapter> AdaptersToRescan(
        IReadOnlyList<IStoreAdapter> adapters,
        IReadOnlySet<StoreKind> dirtyStores,
        IEnumerable<string> readAdapterIds) =>
        adapters.Where(adapter =>
            dirtyStores.Contains(adapter.Store) || !readAdapterIds.Contains(adapter.Id)).ToList();

    private void TryHydrateDiskSnapshot()
    {
        try
        {
            var scopes = CurrentAccountScopes();
            var credentials = SteamCommunityGames.SignInRevision;
            var stamp = _steamScopeKey is null ? null : LibraryDiskCache.CaptureSteam();
            var disk = LibraryDiskCache.TryLoad(scopes, stamp);
            if (disk is { Count: > 0 })
            {
                if (_steamScopeKey is not null && scopes.GetValueOrDefault(_steamScopeKey) is { } steamScope)
                {
                    SteamFamilyShares.Recall(steamScope, out var denied);
                    _steamOwnershipCatalog.NoteLoanExclusions(steamScope, denied, null);
                }
                var checkedDisk = ValidatePublication(new PublishedLibrary(disk, scopes, credentials) { DiskStamp = stamp }, fromDisk: true);
                if (checkedDisk.NeedsRefresh) return;
                SeedLastGoodFrom(checkedDisk);
                PublishScannedLibrary(checkedDisk);
                ReportNames.Add(checkedDisk.Games.Select(game => game.Title));
                _firstSnapshot.TrySetResult();
                RaiseLibraryUpdated();
                // Disk rows can predate cover files that finished warming after
                // the last save. Resolving every row's local art costs over a
                // second cold, so the saved rows answer the first paint and the
                // refreshed URLs follow as a library update. RefreshCovers never
                // replaces a newer scan's rows.
                BackgroundGuard.Queue(() =>
                {
                    try
                    {
                        if (RefreshCoversIfChanged())
                            RaiseLibraryUpdated();
                    }
                    catch (Exception ex) { AppLog.Debug("Library cover refresh after hydration failed: " + ex.GetType().Name); }
                });
            }
        }
        catch (Exception ex)
        {
            // A malformed/stale paint cache must never prevent the real scan.
            AppLog.Debug("Library disk hydration failed: " + ex.GetType().Name);
        }
    }

    public async Task<IReadOnlyList<GameEntry>> GetLibraryAsync(bool force = false, bool fullScan = false, CancellationToken ct = default)
    {
        // A cold boot can ask from several rooms at once. Share one disk read
        // off the UI thread, and never reload an old disk snapshot after the
        // in-memory library intentionally becomes empty.
        await _diskSnapshotTask.Value.WaitAsync(ct).ConfigureAwait(false);

        // Scope probes read store account files. Ask once before the gate and
        // once after it (a scan that held the gate may have moved the scopes).
        var observed = Published;
        var cached = RefreshCachedScopes();

        // A switch waits for its first scan. A failed or cancelled attempt leaves
        // safe rows to paint while a subsequent ordinary read retries in the background.
        if (!force && cached is not null && ReferenceEquals(observed, cached))
        {
            if (cached.NeedsRefresh || _cacheAt == DateTimeOffset.MinValue || DateTimeOffset.UtcNow - _cacheAt >= Freshness)
                ScheduleBackgroundScan();
            return OverlayUserPrefs(cached.Games);
        }

        var observedGeneration = Interlocked.Read(ref _scanGeneration);
        var observedInvalidation = Interlocked.Read(ref _invalidationRevision);
        await _scanGate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            cached = RefreshCachedScopes();
            var freshScope = cached is { NeedsRefresh: false };
            // Callers queued during a scan share its attempt for the same credentials,
            // including a failure. A new request still retries a failed store or a
            // sign-in revision without a successful publication.
            if (!fullScan && Interlocked.Read(ref _scanGeneration) != observedGeneration &&
                Interlocked.Read(ref _completedInvalidationRevision) >= observedInvalidation &&
                _lastScanAttempt is { } attempt && ReferenceEquals(cached?.Contents, attempt.Contents) &&
                (_steamScopeKey is null || attempt.SteamSignIn == SteamCommunityGames.SignInRevision))
                return OverlayUserPrefs(CachedGames);
            if (!force && cached is not null && DateTimeOffset.UtcNow - _cacheAt < Freshness &&
                freshScope)
                return OverlayUserPrefs(CachedGames);
            var scanRevision = Interlocked.Read(ref _invalidationRevision);
            HashSet<StoreKind>? dirty = null;
            if (force && !fullScan && cached is not null && freshScope)
            {
                dirty = TakeDirtyStores();
                if (_steamScopeKey is not null && cached.SteamSignIn != SteamCommunityGames.SignInRevision)
                    dirty?.Add(StoreKind.Steam);
                if (dirty is { Count: 0 } && _adapters.All(adapter => _latestAdapterReads.ContainsKey(adapter.Id)))
                {
                    // No watched store changed and every adapter already has a
                    // read to reuse. The cache is verified as of now without
                    // waking a single store adapter.
                    _cacheAt = DateTimeOffset.UtcNow;
                    Interlocked.Exchange(ref _completedInvalidationRevision, scanRevision);
                    Interlocked.Increment(ref _scanGeneration);
                    return OverlayUserPrefs(CachedGames);
                }
            }
            else if (force)
            {
                // A full scan satisfies every pending dirty mark.
                Interlocked.Exchange(ref _dirtyAll, 0);
                _dirtyStores.Clear();
            }
            // A manual full scan refreshes Steam ownership; manifest changes during downloads reuse it.
            if (force && fullScan) SteamCommunityGames.InvalidateOwnedGames();
            var result = await ScanLibraryAsync(force, ct, dirtyStores: dirty).ConfigureAwait(false);
            Interlocked.Exchange(ref _completedInvalidationRevision, scanRevision);
            if (Interlocked.Read(ref _invalidationRevision) != scanRevision)
                _cacheAt = DateTimeOffset.MinValue;
            Interlocked.Increment(ref _scanGeneration);
            return result;
        }
        finally
        {
            _scanGate.Release();
        }
    }

    internal TimeSpan[] RecoveryRetryDelays { get; set; } =
    [
        TimeSpan.FromSeconds(5), TimeSpan.FromSeconds(15), TimeSpan.FromSeconds(30),
        TimeSpan.FromMinutes(1), TimeSpan.FromMinutes(2), TimeSpan.FromMinutes(5),
    ];
    private int _recoveryAttempts;
    private int _recoveryRetryQueued;

    private void ScheduleRecoveryRetry()
    {
        if (Interlocked.CompareExchange(ref _recoveryRetryQueued, 1, 0) != 0) return;
        var delays = RecoveryRetryDelays;
        var attempt = Interlocked.Increment(ref _recoveryAttempts) - 1;
        if (attempt >= delays.Length)
        {
            Interlocked.Exchange(ref _recoveryRetryQueued, 0);
            return;
        }
        BackgroundGuard.QueueAsync(async () =>
        {
            try { await Task.Delay(delays[attempt], _lifetime.Token).ConfigureAwait(false); }
            catch (Exception ex) when (ex is OperationCanceledException or ObjectDisposedException) { return; }
            finally { Interlocked.Exchange(ref _recoveryRetryQueued, 0); }
            ScheduleBackgroundScan();
        });
    }

    private void ScheduleBackgroundScan()
    {
        if (Interlocked.CompareExchange(ref _backgroundScanScheduled, 1, 0) != 0) return;
        BackgroundGuard.QueueAsync(async () =>
        {
            var completed = false;
            try
            {
                await GetLibraryAsync(force: true).ConfigureAwait(false);
                completed = true;
            }
            catch (Exception ex)
            {
                AppLog.Warn("Background library scan failed: " + ex.Message);
            }
            finally
            {
                Interlocked.Exchange(ref _backgroundScanScheduled, 0);
                // A manifest may change after its adapter has already read it.
                // Run once more instead of marking that newer event as scanned.
                if (completed && Interlocked.Read(ref _completedInvalidationRevision) <
                    Interlocked.Read(ref _invalidationRevision))
                    ScheduleBackgroundScan();
            }
        });
    }

    private sealed record AdapterRead(long Revision, Lazy<Task<AdapterScanResult>> Result);

    private Task<AdapterScanResult> ScanAdapterAsync(IStoreAdapter adapter, CancellationToken ct, bool followSignIn = false)
    {
        var timeout = _latestAdapterReads.ContainsKey(adapter.Id) ? WarmAdapterTimeout : ColdAdapterTimeout;
        var started = Stopwatch.GetTimestamp();
        AdapterRead Start(long revision) => new(revision, new(() => ScanAsync(revision, followSignIn)));
        return _adapterReads.AddOrUpdate(adapter.Id, _ => Start(1), (_, last) => Start(last.Revision + 1)).Result.Value;

        async Task<AdapterScanResult> ScanAsync(long revision, bool canRetry)
        {
            long? signIn = adapter.Store == StoreKind.Steam ? SteamCommunityGames.SignInRevision : null;
            var result = (await ReadAdapterAsync(adapter, ct, started, timeout).ConfigureAwait(false)) with
            {
                ReadRevision = revision, SteamSignIn = signIn
            };
            if (!result.CurrentSignIn)
            {
                // An expired sign-in can retire this read. Retry within the original deadline, behind any newer read.
                var last = _adapterReads[adapter.Id];
                if (canRetry && Stopwatch.GetElapsedTime(started) < timeout && !ct.IsCancellationRequested &&
                    !_lifetime.IsCancellationRequested && last.Revision == revision)
                {
                    var retry = new AdapterRead(revision + 1, new(() => ScanAsync(revision + 1, false)));
                    if (_adapterReads.TryUpdate(adapter.Id, retry, last))
                        return await retry.Result.Value.ConfigureAwait(false);
                }
                return result.Retired();
            }
            if (result.Succeeded)
                _latestAdapterReads.AddOrUpdate(adapter.Id, result, (_, previous) =>
                    previous.ReadRevision > result.ReadRevision ? previous : result);
            return result;
        }
    }
    private async Task<AdapterScanResult?> ValidateSteamReadAsync(IStoreAdapter adapter, AdapterScanResult result,
        string expectedScope, long credentials, string appId, CancellationToken ct)
    {
        var retried = false;
        var denied = false;
        for (var followed = 0; ; followed++)
        {
            ct.ThrowIfCancellationRequested();
            if (result.AccountChanged || !string.Equals(result.AccountScope, expectedScope, StringComparison.Ordinal) ||
                adapter is not IStoreAccountScope account || account.GetActiveAccountScope() != expectedScope) return null;
            if (result.SteamSignIn != credentials || !result.CurrentSignIn || result.Evidence?.ManifestsOnly == true) return null;
            if (result.Succeeded && result.Evidence is { } evidence)
            {
                if (evidence.ConfirmsAccess(appId)) denied = false;
                else if (evidence.Excludes(appId)) denied = true;
            }
            var latest = _adapterReads[adapter.Id];
            if (latest.Revision > result.ReadRevision)
            {
                if (followed >= 4) return null;
                result = await latest.Result.Value.WaitAsync(ct).ConfigureAwait(false);
                continue;
            }
            if (result.Succeeded || retried || !(result.Superseded || result.Canceled) || followed >= 4) break;
            retried = true;
            result = await ScanAdapterAsync(adapter, ct).ConfigureAwait(false);
        }
        if (!denied) return result;
        if (result.Evidence?.Request is null) _steamOwnershipCatalog.WithdrawVerification(expectedScope, appId);
        Invalidate();
        ScheduleBackgroundScan();
        return null;
    }

    private static async Task<(IReadOnlyList<GameEntry> Items, SteamAdapter.LibraryEvidence? Evidence)> ReadStoreAsync(
        IStoreAdapter adapter, string? scope, CancellationToken ct)
    {
        if (adapter is SteamAdapter steam) return await steam.ReadLibraryAsync(ct).ConfigureAwait(false);
        var items = await adapter.GetLibraryAsync(ct).ConfigureAwait(false);
        if (adapter.Store != StoreKind.Steam) return (items, null);
        return (items, new SteamAdapter.LibraryEvidence(scope,
            (adapter as IAuthoritativeOwnershipSource)?.LastAuthoritativeOwnedAppIds,
            (adapter as IOwnedPlaytimeSource)?.LastOwnedPlaytimeMinutes, null));
    }

    private async Task<AdapterScanResult> ReadAdapterAsync(IStoreAdapter adapter, CancellationToken ct,
        long started, TimeSpan budget)
    {
        var accountScoped = adapter is IStoreAccountScope;
        string? scopeBefore = null;
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(_lifetime.Token);
        using var cancelRead = ct.UnsafeRegister(static source => ((CancellationTokenSource)source!).Cancel(), timeout);
        var token = timeout.Token;
        try
        {
            token.ThrowIfCancellationRequested();
            var remaining = budget - Stopwatch.GetElapsedTime(started);
            if (remaining <= TimeSpan.Zero) throw new OperationCanceledException(token);
            timeout.CancelAfter(remaining);
            // Scope probes and adapters can block before their first await or
            // ignore cancellation entirely. Bound the wait independently of the
            // worker, including scheduling and both account checks.
            return await Task.Run(ReadAsync, token).WaitAsync(token).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested || _lifetime.IsCancellationRequested)
        {
            return Failed("Canceled.", canceled: true);
        }
        catch (OperationCanceledException)
        {
            return Failed($"Timed out after {(int)Math.Ceiling(budget.TotalSeconds)}s.");
        }
        catch (Exception ex)
        {
            return Failed(ex.Message, superseded: ex is SteamCommunityGames.SupersededReadException);
        }

        long Elapsed() => (long)Stopwatch.GetElapsedTime(started).TotalMilliseconds;
        AdapterScanResult Failed(string error, bool canceled = false, bool superseded = false) =>
            new(adapter.Id, [], false, error, false, accountScoped, Volatile.Read(ref scopeBefore),
                Elapsed(), Canceled: canceled, Superseded: superseded);

        async Task<AdapterScanResult> ReadAsync()
        {
            var account = adapter as IStoreAccountScope;
            var scope = account?.GetActiveAccountScope();
            Volatile.Write(ref scopeBefore, scope);
            token.ThrowIfCancellationRequested();
            var stamp = adapter.Id == _steamScopeKey ? LibraryDiskCache.CaptureSteam() : null;
            var (items, evidence) = await ReadStoreAsync(adapter, scope, token).ConfigureAwait(false);
            // Finish validating an answered store even if the caller cancels another one. The deadline still applies.
            cancelRead.Unregister();
            token.ThrowIfCancellationRequested();
            var manifestsOnly = evidence?.ManifestsOnly == true;
            if (manifestsOnly) items = InstalledWithoutAccountClaims(items);
            else if (adapter.Store == StoreKind.Steam &&
                adapter is IInstalledSteamManifestSource && adapter is IAuthoritativeOwnershipSource)
            {
                // Defense in depth: an adapter row cannot turn install
                // history into a current license. A verified exclusion
                // remains visible only when files are still installed.
                var offline = evidence?.OwnedAppIds is null && !string.IsNullOrWhiteSpace(scope)
                    ? _steamOwnershipCatalog.ReadAccount(scope).Verified : null;
                items = ReconcileSteamOwnership(items, evidence?.OwnedAppIds, offline, evidence?.Unsubscribed);
            }
            var scopeAfter = account?.GetActiveAccountScope();
            if (adapter.Id == _steamScopeKey) SteamCommunityGames.ObserveCredentials();
            token.ThrowIfCancellationRequested();
            if (accountScoped && (!string.Equals(scope, scopeAfter, StringComparison.Ordinal) ||
                evidence is not null && !string.Equals(scope, evidence.AccountScope, StringComparison.Ordinal)))
            {
                return new AdapterScanResult(adapter.Id, [], false,
                    "Store account changed during scan; retrying with the active account.", false,
                    true, scopeAfter, Elapsed(), AccountChanged: true);
            }
            if (!manifestsOnly && accountScoped && string.IsNullOrWhiteSpace(scope))
            {
                // With no active account, preserve the verified installation
                // and strip ownership, lenders, playtime and other personal data.
                items = InstalledWithoutAccountClaims(items);
                evidence = null;
            }
            return new AdapterScanResult(adapter.Id, items, true, null,
                !manifestsOnly && adapter.Store == StoreKind.Steam && adapter is IInstalledSteamManifestSource,
                accountScoped, scope, Elapsed(), Evidence: evidence) { DiskStamp = stamp };
        }
    }
    /// <summary>
    /// One cover warm runs at a time. Targets that arrive meanwhile merge into a
    /// single queued pass (latest row per id wins), so a burst of store refreshes
    /// cannot stack whole-library warms.
    /// </summary>
    private void QueueLibraryCoverWarm(IReadOnlyList<GameEntry> targets, IReadOnlyList<GameEntry> activeLibrary)
    {
        lock (_coverWarmGate)
        {
            _queuedCoverWarm ??= new Dictionary<string, GameEntry>(StringComparer.OrdinalIgnoreCase);
            foreach (var target in targets) _queuedCoverWarm[target.Id] = target;
            // Cache maintenance protects the whole library, not just the targets.
            _queuedCoverWarmLibrary = activeLibrary;
            if (_coverWarmRunning) return;
            _coverWarmRunning = true;
        }
        _ = RunLibraryCoverWarmsAsync();
    }

    private async Task RunLibraryCoverWarmsAsync()
    {
        while (true)
        {
            GameEntry[] targets;
            IReadOnlyList<GameEntry> activeLibrary;
            lock (_coverWarmGate)
            {
                if (_queuedCoverWarm is not { Count: > 0 } || _lifetime.IsCancellationRequested)
                {
                    _queuedCoverWarm = null;
                    _coverWarmRunning = false;
                    return;
                }
                targets = _queuedCoverWarm.Values.ToArray();
                activeLibrary = _queuedCoverWarmLibrary;
                _queuedCoverWarm = null;
            }
            try
            {
                await CoverArtService.WarmCacheAsync(targets,
                    () => { if (!_lifetime.IsCancellationRequested) OnCoverWarmBatch(); },
                    requested: false, deferForFirstPaint: true, activeLibrary: activeLibrary,
                    cancellationToken: _lifetime.Token).ConfigureAwait(false);
            }
            catch (OperationCanceledException) when (_lifetime.IsCancellationRequested) { }
            catch (Exception ex) { AppLog.Warn("Cover warm failed: " + ex.Message); }
        }
    }

    private void OnCoverWarmBatch()
    {
        // Re-expand first. WithCover used to clone the grouped card and
        // drop Variants, which hid Epic/GOG hours on a Steam-preferred tile.
        if (RefreshCoversIfChanged())
            RaiseLibraryUpdated();
    }

    private async Task<IReadOnlyList<GameEntry>> ScanLibraryAsync(bool force, CancellationToken ct,
        IReadOnlyList<AdapterScanResult>? precomputed = null, IReadOnlySet<StoreKind>? dirtyStores = null)
    {
        var scanStopwatch = Stopwatch.StartNew();
        var discovered = new List<GameEntry>();
        // Several adapters still do registry and directory traversal before
        // returning their first incomplete Task. Run each adapter entry point on
        // the pool so a cold scan cannot synchronously stall the WebView thread.
        var tasks = precomputed is null
            ? (dirtyStores is null ? _adapters
                : AdaptersToRescan(_adapters, dirtyStores, _latestAdapterReads.Keys))
                    .Select(adapter => ScanAdapterAsync(adapter, ct, followSignIn: true)).ToArray()
            : [];

        var completed = precomputed ?? await Task.WhenAll(tasks).ConfigureAwait(false);
        var scanned = completed.Select(result => result.Id).ToHashSet(StringComparer.OrdinalIgnoreCase);
        if (precomputed is null && dirtyStores is not null)
        {
            // Adapters left out of this forced scan contribute their most recent
            // successful read, which flows through the same merge and last-good
            // handling as a fresh result.
            completed = completed.Concat(_adapters
                .Where(adapter => !scanned.Contains(adapter.Id))
                .Select(adapter => _latestAdapterReads.TryGetValue(adapter.Id, out var read) ? read : null)
                .OfType<AdapterScanResult>()).ToArray();
        }
        var mergeRevision = SteamCommunityGames.SignInRevision;
        var previous = Published;
        var scopes = CurrentAccountScopes();
        var retry = new HashSet<string>(previous?.PendingAccounts ?? [], StringComparer.OrdinalIgnoreCase);
        var results = completed.Select(result =>
        {
            if (_latestAdapterReads.TryGetValue(result.Id, out var newer) && newer.CurrentSignIn &&
                newer.ReadRevision > result.ReadRevision &&
                (!newer.IsAccountScoped || Matches(scopes, newer.Id, newer.AccountScope)))
                result = newer;
            if (!result.CurrentSignIn) result = result.Retired();
            if (!result.IsAccountScoped || Matches(scopes, result.Id, result.AccountScope)) return result;
            retry.Add(result.Id);
            return new AdapterScanResult(result.Id, [], false, "Store account changed during scan.", false, true,
                scopes.GetValueOrDefault(result.Id), result.ElapsedMilliseconds, result.ReadRevision, result.Canceled,
                AccountChanged: true);
        }).ToArray();
        if (precomputed is not null)
        {
            foreach (var other in _adapters.Where(adapter => !scanned.Contains(adapter.Id)))
            {
                var painted = PaintedRowsForAdapter(other.Id).ToArray();
                if (other is IStoreAccountScope && !Matches(previous?.Scopes, other.Id, scopes[other.Id]))
                {
                    retry.Add(other.Id);
                    discovered.AddRange(InstalledWithoutAccountClaims(painted));
                }
                else discovered.AddRange(painted);
            }
        }
        foreach (var result in results)
        {
            if (result.IsAccountScoped && !result.Succeeded && !Matches(previous?.Scopes, result.Id, result.AccountScope))
                retry.Add(result.Id);
            NoteLayoutCheck(result);
            if (result.Succeeded)
            {
                if (result.Evidence?.ManifestsOnly == true) retry.Add(result.Id);
                else retry.Remove(result.Id);
                _scanErrors.TryRemove(result.Id, out _);
                if (!result.IsAccountScoped || !string.IsNullOrWhiteSpace(result.AccountScope))
                    _lastGoodByAdapter[LastGoodKey(result.Id, result.AccountScope, result.IsAccountScoped)] = new(result.Items, result.SteamSignIn);
                discovered.AddRange(result.Items);
            }
            else if (result.Canceled)
            {
                AppLog.Info($"Library scan canceled for {result.Id}.");
                if (_adapters.FirstOrDefault(adapter => adapter.Id == result.Id) is { } canceled)
                    _dirtyStores[canceled.Store] = 0;
                discovered.AddRange(FallbackRowsForFailedAdapter(result));
            }
            else
            {
                _scanErrors[result.Id] = result.Error ?? "Unknown scan error";
                AppLog.Warn($"Library scan failed for {result.Id}: {result.Error}");
                // The change this read was for is still unread: the next forced scan reads the store again
                // instead of reusing its older successful read.
                if (_adapters.FirstOrDefault(adapter => adapter.Id == result.Id) is { } failed)
                    _dirtyStores[failed.Store] = 0;
                discovered.AddRange(FallbackRowsForFailedAdapter(result));
            }
        }

        // Each cancelled store has already contributed its own fallback. A successful
        // empty result from another store must still retire its previous games.
        // Drop test fixtures and non-games junk. Local is a real wired backend.
        // Current is a detached settings snapshot; capture the flag once rather
        // than cloning all preferences for every discovered game.
        var showLibraryTools = _settings.Current.ShowLibraryTools;
        discovered = discovered
            .Where(g => !IsTestPollution(g))
            .Where(g => !IsNonGameTitle(g))
            .Where(g => CatalogHygiene.KeepLibraryEntry(g, showLibraryTools))
            .ToList();

        // Steam removes appmanifest_<id>.acf during uninstall. Persist only the
        // intersection between an installed row and the authoritative current-
        // account owned-games snapshot, then rehydrate it inside that exact
        // opaque account scope. A manifest by itself is never ownership proof.
        foreach (var steamResult in results.Where(result =>
                     result.Succeeded && result.ProvesInstalledSteamOwnership))
        {
            var authoritativeSteamOwned = steamResult.Evidence?.OwnedAppIds;
            // Catalog rows carry only a title; current appinfo supplies the type
            // and parent that keep non-games off the owned-not-installed shelf.
            var steamAppInfo = steamResult.Evidence?.AppInfo;
            var manifestProvenSteamGames = steamResult.Items
                .Where(game => !IsTestPollution(game))
                .Where(game => !IsNonGameTitle(game))
                .Where(game => CatalogHygiene.KeepLibraryEntry(game, showLibraryTools))
                .ToList();
            if (!string.IsNullOrWhiteSpace(steamResult.AccountScope))
            {
                if (authoritativeSteamOwned is not null && scanned.Contains(steamResult.Id))
                {
                    _steamOwnershipCatalog.RememberVerifiedInstalled(
                        steamResult.AccountScope!, manifestProvenSteamGames, authoritativeSteamOwned, steamResult.Evidence);
                    _steamOwnershipCatalog.PruneToAuthoritative(steamResult.AccountScope!, authoritativeSteamOwned, steamResult.Evidence);
                }
                var restored = _steamOwnershipCatalog.RestoreMissing(
                        steamResult.AccountScope!, discovered, authoritativeSteamOwned, steamAppInfo, steamResult.Evidence)
                    .Where(game => CatalogHygiene.KeepLibraryEntry(game, showLibraryTools)).ToArray();
                if (restored.Length != 0)
                {
                    discovered.AddRange(restored);
                    // An offline retry needs the verified catalog titles as well as
                    // the raw scan. Publication still applies any newer withdrawals.
                    _lastGoodByAdapter[LastGoodKey(steamResult.Id, steamResult.AccountScope, true)] =
                        new([..steamResult.Items, ..restored], steamResult.SteamSignIn);
                }
            }
            else if (!steamResult.IsAccountScoped)
            {
                // Lightweight fixture/third-party adapter compatibility. The
                // real Steam adapter implements IStoreAccountScope and never
                // enters this legacy branch.
                if (authoritativeSteamOwned is not null)
                {
                    _steamOwnershipCatalog.RememberVerifiedInstalled(
                        "legacy-unscoped", manifestProvenSteamGames, authoritativeSteamOwned);
                    _steamOwnershipCatalog.PruneToAuthoritative("legacy-unscoped", authoritativeSteamOwned);
                }
                discovered.AddRange(_steamOwnershipCatalog.RestoreMissing(
                        "legacy-unscoped", discovered, authoritativeSteamOwned, steamAppInfo)
                    .Where(game => CatalogHygiene.KeepLibraryEntry(game, showLibraryTools)));
            }
        }

        // Dedupe by id
        var byId = new Dictionary<string, GameEntry>(StringComparer.OrdinalIgnoreCase);
        foreach (var g in discovered)
            byId[g.Id] = g;

        var ordered = byId.Values
            .OrderBy(g => g.Title, StringComparer.OrdinalIgnoreCase)
            .ToList();

        // Store playtime for every title (Steam VDF and Web API, GOG, Epic), else Galaxy, else a tracker.
        var epicMinutes = EpicPlaytime.GetCachedMinutes();
        var steamMinutes = SteamAccountMinutes(results, scopes, previous);
        ordered = PlaytimeService.Enrich(ordered, steamMinutes, epicMinutes).ToList();
        ordered = EpicPlaytime.Apply(ordered, epicMinutes).ToList();
        EpicPlaytime.RefreshCachedMinutes();

        // Keep source rows intact through every enrichment step, then project
        // exact-title matches into one card at the boundary consumed by the UI.
        // The projected card still uses one real source as its top-level entry;
        // it is never a synthetic launch target or a sum of store statistics.
        // A single-store refresh re-covers and re-warms only that store's rows;
        // every other row is the painted card, which already carries its cover.
        var refreshedStores = precomputed is null
            ? null
            : _adapters.Where(adapter => scanned.Contains(adapter.Id)).Select(adapter => adapter.Store).ToHashSet();
        var deduplicated = CatalogHygiene.DeduplicateById(ordered);
        var grouped = GroupVariants(refreshedStores is null
            ? CoverArtService.WithCovers(deduplicated)
            : deduplicated.Select(game => refreshedStores.Contains(game.Store) ? CoverArtService.WithCover(game) : game).ToList());
        var steamRead = results.FirstOrDefault(result => result.Id == _steamScopeKey);
        var signIn = steamRead is null ? previous?.SteamSignIn : steamRead.Succeeded ? steamRead.SteamSignIn : null;
        var credentials = steamRead?.SteamSignIn ?? previous?.CredentialRevision ?? mergeRevision;
        var next = ValidatePublication(new PublishedLibrary(grouped, scopes, credentials, steamMinutes, retry, signIn)
        {
            DiskStamp = steamRead is null ? previous?.DiskStamp : steamRead.DiskStamp,
        });
        if (precomputed is null)
            _lastScanAttempt = results.All(result => !result.Canceled && !result.AccountChanged &&
                (!result.IsAccountScoped || Matches(next.Scopes, result.Id, result.AccountScope)))
                ? (next.Contents, steamRead?.SteamSignIn) : null;
        PublishScannedLibrary(next);
        ReportNames.Add(next.Games.Select(game => game.Title));
        // Fire once immediately so UI gets CDN URLs, then again as disk art lands.
        RaiseLibraryUpdated();
        // Every real library title may fill its portrait cache in the background;
        // installed and pinned titles are also eligible for missing wide art.
        var warmLibrary = OverlayUserPrefs(next.Games)
            .Where(CoverArtService.ShouldWarmLibraryCover)
            .ToArray();
        // A broad scan is never a user-requested cover operation. Queue the
        // warm at background priority and let the scan return immediately;
        // search keeps the requested/high-priority path for its visible results.
        QueueLibraryCoverWarm(
            refreshedStores is null
                ? warmLibrary
                : warmLibrary.Where(card => refreshedStores.Contains(card.Store) ||
                    card.Variants.Any(variant => refreshedStores.Contains(variant.Store))).ToArray(),
            warmLibrary);
        if (precomputed is null)
            _cacheAt = _lastScanAttempt is null ? DateTimeOffset.MinValue : DateTimeOffset.UtcNow;
        _firstSnapshot.TrySetResult();
        scanStopwatch.Stop();
        var adapterTimings = string.Join(' ', results.Select(result => scanned.Contains(result.Id)
            ? $"{result.Id}:{result.ElapsedMilliseconds}ms/{result.Items.Count}/{(result.Succeeded ? "ok" : "failed")}"
            : $"{result.Id}:reused"));
        AppLog.Info(
            $"PERF library-scan totalMs={scanStopwatch.ElapsedMilliseconds} force={force.ToString().ToLowerInvariant()} adapters=\"{adapterTimings}\"");
        if (results.Any(result => result.Succeeded && result.Evidence?.ManifestsOnly == true)) ScheduleRecoveryRetry();
        else if (results.Any(result => result.Succeeded && result.Evidence is { ManifestsOnly: false }))
            Interlocked.Exchange(ref _recoveryAttempts, 0);
        if (!next.NeedsRefresh && results.All(result => result.Succeeded || !result.IsAccountScoped))
            LibraryDiskCache.QueueSave(next.Games, next.Scopes, next.DiskStamp);
        return OverlayUserPrefs(CachedGames);
    }

    private IReadOnlyDictionary<string, string?> CurrentAccountScopes()
    {
        var map = new Dictionary<string, string?>(StringComparer.OrdinalIgnoreCase);
        foreach (var adapter in _adapters)
        {
            if (adapter is IStoreAccountScope scoped)
                map[adapter.Id] = scoped.GetActiveAccountScope();
        }
        if (_steamScopeKey is not null) SteamCommunityGames.ObserveCredentials();
        return map;
    }

    private static GameEntry? FindCard(IReadOnlyList<GameEntry> games, string id)
    {
        foreach (var card in games)
        {
            if (string.Equals(card.Id, id, StringComparison.OrdinalIgnoreCase)) return card;
            foreach (var copy in card.Variants)
                if (string.Equals(copy.Id, id, StringComparison.OrdinalIgnoreCase)) return card;
        }
        return null;
    }

    private static GameEntry? ExactSource(GameEntry card, string id, bool includeSiblings)
    {
        if (card.Variants.Count == 0) return card;
        foreach (var copy in card.Variants)
            if (string.Equals(copy.Id, id, StringComparison.OrdinalIgnoreCase))
                return copy.ToGameEntry(card, includeSiblings);
        return null;
    }

    internal static GameEntry? FindSource(IReadOnlyList<GameEntry> games, string id) =>
        FindCard(games, id) is { } card ? ExactSource(card, id, includeSiblings: false) : null;

    internal readonly record struct PageSource(GameEntry Game, LibraryVersion Version);

    internal PageSource? ReadPageSource(string id, bool includeSiblings = false)
    {
        for (var attempt = 0; attempt < 2; attempt++)
        {
            var version = CurrentVersion;
            if (version.Publication is not PublishedLibrary snapshot || FindCard(snapshot.Games, id) is not { } card)
                return null;
            var updated = OverlayUserPrefs([card], selectPreferredSource: false)[0];
            if (ExactSource(updated, id, includeSiblings) is not { } game) return null;
            var page = new PageSource(game, version);
            if (RevalidatePageSource(page)) return page;
        }
        return null;
    }

    internal bool RevalidatePageSource(PageSource source, bool refreshOnFailure = true)
    {
        if (source.Version.Publication is not PublishedLibrary snapshot) return false;
        var copies = source.Game.Variants;
        List<(string Id, IStoreAccountScope Scope, StoreAccountObservation? Account, object? Version)>? group = null;
        var steam = false;
        foreach (var adapter in _adapters)
        {
            if (adapter is not IStoreAccountScope scoped || adapter.Store != source.Game.Store &&
                !copies.Any(copy => copy.Store == adapter.Store)) continue;
            steam |= adapter.Id == _steamScopeKey;
            if (copies.Count == 0)
            {
                if (!Matches(snapshot.Scopes, adapter.Id, scoped.GetActiveAccountScope())) return Changed();
                continue;
            }
            var account = (scoped as IObservedStoreAccount)?.Account;
            (group ??= []).Add((adapter.Id, scoped, account, account?.Version));
        }
        if (group is not null)
        {
            foreach (var (id, scope, _, _) in group)
                if (!Matches(snapshot.Scopes, id, scope.GetActiveAccountScope())) return Changed();
            foreach (var (id, scope, account, _) in group)
            {
                var active = account is null ? scope.GetActiveAccountScope() : account.Read();
                if (!Matches(snapshot.Scopes, id, active)) return Changed();
            }
        }
        if (steam) SteamCommunityGames.ObserveCredentials();
        if (group is not null)
            foreach (var (_, _, account, version) in group)
                if (!ReferenceEquals(version, account?.Version)) return Changed();
        return IsCurrentLibrary(source.Version, allowNewCovers: true) || Changed();

        bool Changed()
        {
            if (refreshOnFailure) RefreshCachedScopes();
            return false;
        }
    }

    public GameEntry? Find(string id)
    {
        if (_steamScopeKey is not null) SteamCommunityGames.ObserveCredentials();
        var games = CachedGames;
        var hit = games.FirstOrDefault(g => string.Equals(g.Id, id, StringComparison.OrdinalIgnoreCase));
        if (hit is not null) return OverlayUserPrefs(new[] { hit }, selectPreferredSource: false)[0];

        // A variant id remains a valid bridge/action id even though it is no
        // longer a separate visible card. Resolve it back to an exact source
        // row; do not route its action through the preferred sibling store.
        var grouped = games.FirstOrDefault(card => card.Variants.Any(variant =>
            string.Equals(variant.Id, id, StringComparison.OrdinalIgnoreCase)));
        if (grouped is null) return null;
        var selected = grouped.Variants.First(variant =>
            string.Equals(variant.Id, id, StringComparison.OrdinalIgnoreCase));
        return OverlayUserPrefs(new[] { MaterializeVariant(grouped, selected) }, selectPreferredSource: false)[0];
    }

    /// <summary>
    /// Reads only the action's store before returning an exact current-account
    /// source. Queued mutations use this immediately before adapter work so an
    /// account switch or refund cannot inherit the authority of the old row.
    /// </summary>
    internal Task<IReadOnlyList<GameEntry>> RefreshStoreAsync(StoreKind store, CancellationToken ct = default)
    {
        var key = new StoreRefresh(store, store == StoreKind.Steam ? SteamCommunityGames.ObserveCredentials().Revision : 0);
        return RefreshStoreAsync(key, ct);
    }

    internal Task RefreshSteamSignInAsync(CancellationToken ct) =>
        RefreshStoreAsync(new StoreRefresh(StoreKind.Steam, SteamCommunityGames.SignInRevision, true), ct);

    private Task<IReadOnlyList<GameEntry>> RefreshStoreAsync(StoreRefresh key, CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        return _storeRefreshes.GetOrAdd(key, request => new(() => RefreshStoreCoreAsync(request))).Value.WaitAsync(ct);
    }

    private async Task<IReadOnlyList<GameEntry>> RefreshStoreCoreAsync(StoreRefresh request)
    {
        var store = request.Store;
        var entered = false;
        try
        {
            var ct = _lifetime.Token;
            await _diskSnapshotTask.Value.WaitAsync(ct).ConfigureAwait(ConfigureAwaitOptions.ForceYielding);
            RefreshCachedScopes();
            await _scanGate.WaitAsync(ct).ConfigureAwait(false);
            entered = true;
            var adapter = _adapters.FirstOrDefault(candidate => candidate.Store == store);
            if (adapter is null) return PeekCachedLibrary();
            if (store == StoreKind.Steam)
            {
                if (request.SignInRevision != SteamCommunityGames.SignInRevision) return PeekCachedLibrary();
                if (request.SignInChange && RefreshCachedScopes() is { } snapshot &&
                    snapshot.SteamSignIn == request.SignInRevision && snapshot.PendingAccounts?.Contains(adapter.Id) != true)
                    return OverlayUserPrefs(snapshot.Games);
                SteamCommunityGames.InvalidateOwnedGames();
            }
            var result = await ScanAdapterAsync(adapter, ct).ConfigureAwait(false);
            ct.ThrowIfCancellationRequested();
            if (store == StoreKind.Steam && request.SignInRevision != SteamCommunityGames.SignInRevision)
                return PeekCachedLibrary();
            return await ScanLibraryAsync(force: false, ct, new[] { result }).ConfigureAwait(false);
        }
        finally
        {
            if (entered) _scanGate.Release();
            _storeRefreshes.TryRemove(request, out _);
        }
    }

    internal async Task<GameEntry?> RevalidateActionGameAsync(
        string id, string expectedScope,
        CancellationToken ct = default)
    {
        if (string.IsNullOrWhiteSpace(id) || string.IsNullOrWhiteSpace(expectedScope)) return null;
        await _diskSnapshotTask.Value.WaitAsync(ct).ConfigureAwait(false);
        if (RefreshCachedScopes() is not { } starting || FindSource(starting.Games, id) is not { } selected) return null;
        var adapter = _adapters.FirstOrDefault(candidate => candidate.Store == selected.Store);
        if (adapter is not IStoreAccountScope account || account.GetActiveAccountScope() != expectedScope) return null;
        var revision = _targetedScanRevisions.AddOrUpdate(adapter.Id, 1, (_, value) => value + 1);
        var fullScan = Interlocked.Read(ref _scanGeneration);
        var invalidation = Interlocked.Read(ref _invalidationRevision);
        if (adapter.Store == StoreKind.Steam) SteamCommunityGames.InvalidateOwnedGames();
        var result = await ScanAdapterAsync(adapter, ct).ConfigureAwait(false);
        if (adapter.Store == StoreKind.Steam)
            result = await ValidateSteamReadAsync(adapter, result, expectedScope, starting.CredentialRevision,
                id.StartsWith("steam:", StringComparison.OrdinalIgnoreCase) ? id["steam:".Length..] : id, ct).ConfigureAwait(false);
        ct.ThrowIfCancellationRequested();
        if (result is not { Succeeded: true } || result.AccountScope != expectedScope ||
            account.GetActiveAccountScope() != expectedScope) return null;
        // Publication can wait behind an existing broad scan. Authorization
        // uses this fresh source directly, so an unrelated store cannot delay it.
        _ = PublishTargetedScanAsync(adapter, result, revision, fullScan, invalidation);
        var showLibraryTools = _settings.Current.ShowLibraryTools;
        bool Keep(GameEntry row) => !IsTestPollution(row) && !IsNonGameTitle(row) &&
                                    CatalogHygiene.KeepLibraryEntry(row, showLibraryTools);
        bool Match(GameEntry row) => string.Equals(row.Id, id, StringComparison.OrdinalIgnoreCase);
        var current = result.Items.FirstOrDefault(row => Match(row) && Keep(row));
        if (current is null && result.ProvesInstalledSteamOwnership && !string.IsNullOrWhiteSpace(result.AccountScope))
        {
            // Owned-not-installed Steam rows usually come from the verified
            // ownership catalog, not the adapter (see ScanLibraryAsync). Rebuild
            // them the same way, against this fresh ownership snapshot, or every
            // queued Steam install looks unowned and is cancelled.
            var owned = result.Evidence?.OwnedAppIds;
            var appInfo = result.Evidence?.AppInfo;
            current = _steamOwnershipCatalog
                .RestoreMissing(result.AccountScope!, result.Items.Where(Keep).ToList(), owned, appInfo, result.Evidence)
                .FirstOrDefault(row => Match(row) && Keep(row));
        }
        if (current is null) return null;
        var action = OverlayUserPrefs([current], selectPreferredSource: false)[0];
        if (account.GetActiveAccountScope() != expectedScope || adapter.Store == StoreKind.Steam &&
            SteamCommunityGames.ObserveCredentials().Revision != starting.CredentialRevision) return null;
        ct.ThrowIfCancellationRequested();
        return action;
    }

    private async Task PublishTargetedScanAsync(IStoreAdapter adapter, AdapterScanResult result,
        long revision, long fullScan, long invalidation)
    {
        await _scanGate.WaitAsync().ConfigureAwait(false);
        try
        {
            if (!result.CurrentSignIn || _targetedScanRevisions.GetValueOrDefault(adapter.Id) != revision ||
                adapter is IStoreAccountScope account &&
                !string.Equals(result.AccountScope, account.GetActiveAccountScope(), StringComparison.Ordinal)) return;
            if (Interlocked.Read(ref _scanGeneration) != fullScan || Interlocked.Read(ref _invalidationRevision) != invalidation)
            {
                if (result.Succeeded && Published?.PendingAccounts?.Contains(adapter.Id, StringComparer.OrdinalIgnoreCase) == true)
                    ScheduleBackgroundScan();
                return;
            }
            await ScanLibraryAsync(force: false, CancellationToken.None, new[] { result }).ConfigureAwait(false);
        }
        catch (Exception ex) { AppLog.Debug("Targeted library publication failed: " + ex.Message); }
        finally { _scanGate.Release(); }
    }

    /// <summary>
    /// Finds the visual library card that owns an exact source id. Artwork is a
    /// card-level concern, so callers must not accidentally update only the
    /// currently selected store variant.
    /// </summary>
    public GameEntry? FindVisualCard(string id) => FindVisualCard(id, out _);

    internal GameEntry? FindVisualCard(string id, out PageSource source)
    {
        source = default;
        if (ReadVisualSource(id) is not { } current) return null;
        source = current;
        return OverlayUserPrefs([current.Game])[0];
    }

    private PageSource? ReadVisualSource(string id)
    {
        var version = CurrentVersion;
        if (string.IsNullOrWhiteSpace(id) || version.Publication is not PublishedLibrary snapshot ||
            FindCard(snapshot.Games, id) is not { } card) return null;
        var source = new PageSource(card, version);
        return RevalidatePageSource(source) ? source : null;
    }

    /// <summary>Computed source rows behind one visual card, without user art overlays.</summary>
    public IReadOnlyList<GameEntry> FindVisualSources(string id) =>
        ReadVisualSource(id) is { } source ? ExpandVariants([source.Game]) : [];

    internal sealed record ArtworkBatch(LibraryVersion Version, Dictionary<string, PageSource> Cards, IReadOnlyList<GameEntry> Library);

    internal async Task<ArtworkBatch> ReadArtworkBatchAsync(IReadOnlySet<string>? skip, CancellationToken ct)
    {
        if (Interlocked.Read(ref _completedInvalidationRevision) < Interlocked.Read(ref _invalidationRevision))
            await GetLibraryAsync(force: true, ct: ct).ConfigureAwait(false);
        var visible = LibraryForBroadcast(out var version);
        var cards = new Dictionary<string, PageSource>(StringComparer.OrdinalIgnoreCase);
        if (version.Publication is not PublishedLibrary snapshot) return new(version, cards, []);
        for (var index = 0; index < visible.Count; index++)
        {
            var game = visible[index];
            if ((!game.Installed && !game.Owned) || game.Id.Equals("local:add", StringComparison.OrdinalIgnoreCase) ||
                string.Equals(game.CoverSource, "custom", StringComparison.OrdinalIgnoreCase) ||
                skip is not null && (skip.Contains(game.Id) || game.Variants.Any(copy => skip.Contains(copy.Id)))) continue;
            var raw = snapshot.Games[index];
            cards.TryAdd(raw.Id, new(raw, version));
        }
        return new(version, cards, cards.Count == 0 ? [] : ExpandVariants(snapshot.Games));
    }

    internal static IReadOnlyList<GameEntry> ArtworkTargets(PageSource source) => ExpandVariants([source.Game]);

    internal bool TryReadArtworkSources(PageSource source, out IReadOnlyList<GameEntry> sources, out IReadOnlyList<GameEntry> library)
    {
        sources = library = [];
        if (RefreshCachedScopes() is not { } snapshot || !IsCurrentLibrary(source.Version, allowNewCovers: true))
            return false;
        sources = ExpandVariants([source.Game]);
        library = ExpandVariants(snapshot.Games);
        return true;
    }

    internal IReadOnlyList<GameEntry> AllSourceEntries() =>
        RefreshCachedScopes() is { } snapshot ? ExpandVariants(snapshot.Games) : [];

    /// <summary>
    /// Repaints computed covers when requested, bumps one revision across every
    /// source on the visual card, and publishes the authoritative card. A null
    /// cover is a valid reset result and is never replaced with stale UI state.
    /// </summary>
    public async Task<GameEntry?> PublishArtworkChangeAsync(string id, bool recomputeComputedCovers, CancellationToken ct = default) =>
        (await PublishArtworkChangeAsync(id, recomputeComputedCovers, ct, null).ConfigureAwait(false))?.Game;

    internal bool SameArtworkTarget(PageSource earlier, PageSource current)
    {
        if (earlier.Version.AccountRevision != current.Version.AccountRevision ||
            earlier.Version.Invalidation != current.Version.Invalidation &&
            Interlocked.Read(ref _completedInvalidationRevision) < current.Version.Invalidation) return false;
        if (ReferenceEquals(earlier.Game, current.Game)) return true;
        return CanonicalTitleKeyFor(earlier.Game) == CanonicalTitleKeyFor(current.Game) &&
            SourceIdsFor(earlier.Game).ToHashSet(StringComparer.OrdinalIgnoreCase).SetEquals(SourceIdsFor(current.Game));
    }

    internal PageSource? CurrentArtworkReply(PageSource source)
    {
        if (ReadVisualSource(source.Game.Id) is not { } current || !SameArtworkTarget(source, current)) return null;
        var presented = OverlayUserPrefs([current.Game])[0];
        return (presented.Installed || presented.Owned) && RevalidatePageSource(current)
            ? current with { Game = presented } : null;
    }

    internal async Task<PageSource?> PublishArtworkChangeAsync(string id, bool recomputeComputedCovers,
        CancellationToken ct, PageSource? expected, Action<IReadOnlyList<string>, Func<bool>>? commit = null,
        bool notifyOnly = false)
    {
        var requested = expected?.Version ?? CurrentVersion;
        bool Unchanged()
        {
            if (_steamScopeKey is not null) SteamCommunityGames.ObserveCredentials();
            return IsCurrentLibrary(requested, allowNewCovers: true);
        }

        PageSource target;
        await _scanGate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            var version = CurrentVersion;
            if (version.Publication is not PublishedLibrary prior || FindCard(prior.Games, id) is not { } baseCard)
                return null;
            target = new(baseCard, version);
            if (expected is { } original && !SameArtworkTarget(original, target)) return null;
            if (commit is not null)
            {
                var presented = OverlayUserPrefs([baseCard])[0];
                if (!presented.Owned && !presented.Installed) return null;
            }

            GameEntry[]? games = null;
            if (recomputeComputedCovers)
            {
                // A user cover operation touches one visual card. Keep every
                // unrelated row and its computed art without another disk pass.
                var refreshed = GroupVariants(CoverArtService.WithCovers(ExpandVariants([baseCard])));
                if (refreshed.Count != 1) return null;
                games = prior.Games.ToArray();
                var index = Array.IndexOf(games, baseCard);
                if (index < 0) return null;
                games[index] = refreshed[0];
            }

            if (expected is null ? !Unchanged() : !RevalidatePageSource(target)) return null;
            ct.ThrowIfCancellationRequested();
            var sourceIds = SourceIdsFor(baseCard);
            commit?.Invoke(sourceIds, () => !ct.IsCancellationRequested && RevalidatePageSource(target, refreshOnFailure: false));
            if (games is not null) Interlocked.CompareExchange(ref _published, prior with { Games = games }, prior);
            var revision = Interlocked.Increment(ref _artRevisionSequence);
            foreach (var sourceId in sourceIds) _artRevisions[sourceId] = revision;
        }
        finally
        {
            _scanGate.Release();
        }

        RaiseLibraryUpdated();
        if (notifyOnly) return target;
        if (expected is not null) return CurrentArtworkReply(target);
        if (!Unchanged() || FindCard(CachedGames, id) is not { } changed) return null;
        return new(OverlayUserPrefs([changed])[0], CurrentVersion);
    }

    /// <summary>Something outside the watchers changed the library (install,
    /// uninstall, account work). The next forced scan re-reads every adapter.</summary>
    public void Invalidate()
    {
        Interlocked.Increment(ref _invalidationRevision);
        Interlocked.Exchange(ref _dirtyAll, 1);
        _cacheAt = DateTimeOffset.MinValue;
    }

    /// <summary>Re-apply cover URLs after cache warm without full rediscovery.</summary>
    public IReadOnlyList<GameEntry> RefreshCovers()
    {
        RefreshCoversIfChanged();
        return OverlayUserPrefs(CachedGames);
    }

    private bool RefreshCoversIfChanged()
    {
        var snapshot = Published;
        if (snapshot is null || snapshot.Games.Count == 0) return false;
        var refreshed = GroupVariants(CoverArtService.WithCovers(ExpandVariants(snapshot.Games)));
        if (!CoversDiffer(snapshot.Games, refreshed)) return false;
        // Warming runs outside the scan gate (and may be called while it is
        // held). Never replace a newer scan or artwork publication with this
        // older snapshot; its next warm callback will apply the cached cover.
        return ReferenceEquals(Interlocked.CompareExchange(ref _published, snapshot with { Games = refreshed }, snapshot), snapshot);
    }

    private static bool CoversDiffer(IReadOnlyList<GameEntry> before, IReadOnlyList<GameEntry> after)
    {
        if (before.Count != after.Count) return true;
        for (var i = 0; i < before.Count; i++)
        {
            var a = before[i];
            var b = after[i];
            if (!string.Equals(a.Id, b.Id, StringComparison.Ordinal) ||
                !string.Equals(a.CoverUrl, b.CoverUrl, StringComparison.Ordinal) ||
                !string.Equals(a.CoverSource, b.CoverSource, StringComparison.Ordinal) ||
                a.ArtRevision != b.ArtRevision)
                return true;
        }
        return false;
    }

    /// <summary>A partial or failed scan may reuse only the Steam ledger belonging to the same published account.</summary>
    private IReadOnlyDictionary<string, int>? SteamAccountMinutes(IEnumerable<AdapterScanResult> results,
        IReadOnlyDictionary<string, string?> scopes, PublishedLibrary? previous)
    {
        var steam = _adapters.FirstOrDefault(adapter => adapter.Store == StoreKind.Steam);
        if (steam is null) return null;
        var read = results.FirstOrDefault(result => result.Id == steam.Id);
        if (read is { Succeeded: true }) return read.Evidence?.PlaytimeMinutes;
        if (steam is IStoreAccountScope && !Matches(previous?.Scopes, steam.Id, scopes[steam.Id])) return null;
        return previous?.CredentialRevision == SteamCommunityGames.SignInRevision ? previous.SteamMinutes : null;
    }

    /// <summary>
    /// Recompute settings overlays and local/cloud playtime against the current
    /// library without asking every store client to rediscover its catalog.
    /// </summary>
    public async Task<IReadOnlyList<GameEntry>> RefreshDerivedStateAsync(CancellationToken ct = default)
    {
        IReadOnlyList<GameEntry> result;
        await _scanGate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            var previous = Published;
            if (previous is null || previous.Games.Count == 0) return [];
            var next = ValidatePublication(previous);
            var games = GroupVariants(CoverArtService.WithCovers(
                EpicPlaytime.Apply(
                    PlaytimeService.Enrich(ExpandVariants(next.Games), next.SteamMinutes),
                    EpicPlaytime.GetCachedMinutes())));
            next = ValidatePublication(next with { Games = games, Contents = new() });
            var unchanged = ReferenceEquals(previous.Scopes, next.Scopes) && previous.CredentialRevision == next.CredentialRevision &&
                ReferenceEquals(previous.CheckedWithdrawals, next.CheckedWithdrawals);
            var applied = unchanged
                ? ReferenceEquals(Interlocked.CompareExchange(ref _published, next, previous), previous)
                : TryPublishAccountChange(previous, next);
            result = OverlayUserPrefs(applied ? next.Games : RefreshCachedScopes()?.Games ?? []);
        }
        finally
        {
            _scanGate.Release();
        }

        RaiseLibraryUpdated();
        return result;
    }

    /// <summary>
    /// Presence and sign-in probes hit the registry, vendor config files, and
    /// Steam's localconfig. library.get, profile.get, and stores.matrix all ask
    /// for this, so a short cache keeps opening a page off the disk. Library
    /// scans and successful store authentication clear it.
    /// </summary>
    public IReadOnlyList<StoreBackendStatus> StoreMatrix() =>
        StoreMatrixAsync(_lifetime.Token).GetAwaiter().GetResult();

    internal async Task<IReadOnlyList<StoreBackendStatus>> StoreMatrixAsync(CancellationToken ct) =>
        await TryStoreMatrixAsync(TimeSpan.FromSeconds(30), ct, retireOnTimeout: true).ConfigureAwait(false)
            ?? throw new InvalidOperationException("The stores could not be checked. Please retry.");

    internal async Task<IReadOnlyList<StoreBackendStatus>?> TryStoreMatrixAsync(
        TimeSpan timeout, CancellationToken ct, bool retireOnTimeout = false)
    {
        var started = Stopwatch.GetTimestamp();
        var attempts = 0;
        while (attempts < 4)
        {
            ct.ThrowIfCancellationRequested();
            var remaining = timeout - Stopwatch.GetElapsedTime(started);
            if (remaining <= TimeSpan.Zero) return null;
            Task<bool> build;
            var waitingForCapacity = false;
            lock (_storeMatrixGate)
            {
                _lifetime.Token.ThrowIfCancellationRequested();
                if (_storeMatrix is not null && Stopwatch.GetElapsedTime(_storeMatrixAt) < StoreMatrixTtl)
                    return _storeMatrix;
                if (_storeMatrixBuild is null && _storeProbeWorkers >= 2)
                {
                    _storeProbeCapacity ??= new(TaskCreationOptions.RunContinuationsAsynchronously);
                    build = _storeProbeCapacity.Task;
                    waitingForCapacity = true;
                }
                else
                {
                    if (_storeMatrixBuild is null)
                    {
                        _storeProbeWorkers++;
                        var sequence = _buildingStoreCheck = ++_storeCheckSequence;
                        _storeMatrixBuild = new(TaskCreationOptions.RunContinuationsAsynchronously);
                        _ = Task.Run(() => BuildStoreMatrixAndKeep(sequence));
                    }
                    build = _storeMatrixBuild.Task;
                }
            }
            try
            {
                if (!await build.WaitAsync(remaining, ct).ConfigureAwait(false)) return null;
            }
            catch (TimeoutException)
            {
                lock (_storeMatrixGate)
                {
                    if (retireOnTimeout && ReferenceEquals(_storeMatrixBuild?.Task, build))
                        SettleStoreProbeLocked(_buildingStoreCheck, true);
                    return _storeMatrix is not null && Stopwatch.GetElapsedTime(_storeMatrixAt) < StoreMatrixTtl
                        ? _storeMatrix : null;
                }
            }
            if (!waitingForCapacity) attempts++;
            lock (_storeMatrixGate)
                if (_storeMatrix is not null && Stopwatch.GetElapsedTime(_storeMatrixAt) < StoreMatrixTtl) return _storeMatrix;
        }
        return null;
    }

    private void KeepStoreMatrix(long sequence, IReadOnlyList<StoreBackendStatus> fresh, bool automatic)
    {
        lock (_storeMatrixGate)
        {
            if (sequence <= _lastStoreCheck || _lifetime.IsCancellationRequested) return;
            if (automatic && (_storeMatrixBuild is null || sequence != _buildingStoreCheck)) return;
            _lastStoreCheck = sequence;
            _storeMatrix = fresh;
            _storeMatrixAt = Stopwatch.GetTimestamp();
            SettleStoreProbeLocked(sequence, true);
            WakeStoreReadersLocked();
            Interlocked.Increment(ref _deliveryRevision);
        }
        NotifyEach(StoreMatrixUpdated);
    }

    private void SettleStoreProbeLocked(long sequence, bool succeeded)
    {
        if (_storeMatrixBuild is null || sequence < _buildingStoreCheck) return;
        _storeMatrixBuild.TrySetResult(succeeded);
        _storeMatrixBuild = null;
    }

    private void WakeStoreReadersLocked()
    {
        _storeProbeCapacity?.TrySetResult(true);
        _storeProbeCapacity = null;
    }

    private void BuildStoreMatrixAndKeep(long sequence)
    {
        try
        {
            IReadOnlyList<StoreBackendStatus> fresh;
            try { fresh = BuildStoreMatrix(DateTimeOffset.UtcNow, sequence); }
            finally
            {
                lock (_storeMatrixGate)
                {
                    _storeProbeWorkers--;
                    WakeStoreReadersLocked();
                }
            }
            KeepStoreMatrix(sequence, fresh, automatic: true);
        }
        catch (Exception ex)
        {
            lock (_storeMatrixGate)
                if (_buildingStoreCheck == sequence) SettleStoreProbeLocked(sequence, false);
            AppLog.Debug("Store check failed: " + ex.GetType().Name);
        }
    }

    /// <summary>
    /// Refresh only bounded local capability signals. This never authenticates,
    /// starts a client/helper, downloads anything, calls HTTP, or scans a store
    /// library. The bridge runs it on a worker thread.
    /// </summary>
    public StoreLocalCheck CheckStoresLocal() =>
        CheckStoresLocalAsync(TimeSpan.FromSeconds(20), _lifetime.Token, join: false).GetAwaiter().GetResult();

    internal async Task<StoreLocalCheck> CheckStoresLocalAsync(
        TimeSpan timeout, CancellationToken ct, long retrySequence = 0, bool join = true)
    {
        ct.ThrowIfCancellationRequested();
        Task<StoreLocalCheck> check;
        long sequence;
        lock (_storeMatrixGate)
        {
            _lifetime.Token.ThrowIfCancellationRequested();
            var running = _manualCheck is { IsCompleted: false } && _manualCheckSequence > _lastStoreCheck;
            var retry = _manualCheckSequence == _lastStoreCheck && _storeMatrix is not null &&
                retrySequence == _manualCheckSequence && Stopwatch.GetElapsedTime(_storeMatrixAt) < StoreMatrixTtl;
            if (running && !join)
                return new("failed", DateTimeOffset.UtcNow, "local_check_failed", []);
            if (_manualCheck is null || (!running && !retry))
            {
                if (_manualProbeWorkers >= 2)
                    return new("failed", DateTimeOffset.UtcNow, "local_check_busy", []);
                _manualProbeWorkers++;
                var next = _manualCheckSequence = ++_storeCheckSequence;
                _manualCheck = Task.Run(() =>
                {
                    try { return RunLocalStoreCheck(next); }
                    finally { lock (_storeMatrixGate) _manualProbeWorkers--; }
                });
            }
            sequence = _manualCheckSequence;
            check = _manualCheck;
        }

        StoreLocalCheck result;
        try { result = await check.WaitAsync(timeout, ct).ConfigureAwait(false); }
        catch (TimeoutException)
        {
            return new("pending", DateTimeOffset.UtcNow, "local_check_pending", [], sequence);
        }

        lock (_storeMatrixGate)
        {
            if (ReferenceEquals(check, _manualCheck)) _manualCheck = null;
            if (sequence <= _lastStoreInvalidation)
                return new("failed", result.checkedAtUtc, "local_check_superseded", [], sequence);
        }
        return result;
    }

    private StoreLocalCheck RunLocalStoreCheck(long sequence)
    {
        var checkedAtUtc = DateTimeOffset.UtcNow;
        IReadOnlyList<StoreBackendStatus> fresh;
        try
        {
            fresh = BuildStoreMatrix(checkedAtUtc, sequence, includeAbsent: true);
            KeepStoreMatrix(sequence, fresh.Where(IsVisibleStoreStatus).ToList(), automatic: false);
        }
        catch
        {
            return new StoreLocalCheck(
                "failed",
                checkedAtUtc,
                "local_check_failed",
                Array.Empty<StoreLocalCheckItem>());
        }

        var items = fresh.Select(MapLocalCheckItem).ToList();
        var partial = fresh.Any(status => status.checkCode == "probe_failed");
        return new StoreLocalCheck(
            partial ? "partial" : "complete",
            checkedAtUtc,
            partial ? "local_check_partial" : "local_check_complete",
            items, sequence);
    }

    /// <summary>
    /// Last built matrix, or null when nothing has been probed yet. Does not
    /// walk the registry. Invalidated by a library scan or successful auth.
    /// </summary>
    public IReadOnlyList<StoreBackendStatus>? PeekStoreMatrix()
    {
        lock (_storeMatrixGate) return _storeMatrix;
    }

    private void StampAccounts(PublishedLibrary? prior, PublishedLibrary next)
    {
        next.AccountRevision = prior is not null &&
            (_steamScopeKey is null || prior.CredentialRevision == next.CredentialRevision) &&
            prior.Scopes.Count == next.Scopes.Count &&
            next.Scopes.All(pair => Matches(prior.Scopes, pair.Key, pair.Value))
            ? prior.AccountRevision : ++_accountRevision;
    }

    // A probe started after invalidation must see the new rows when it computes cachePresent.
    private void PublishScannedLibrary(PublishedLibrary next)
    {
        lock (_storeMatrixGate)
        {
            StampAccounts(Published, next);
            Volatile.Write(ref _published, next);
            InvalidateStoreMatrixLocked();
        }
    }

    private bool TryPublishAccountChange(PublishedLibrary prior, PublishedLibrary next)
    {
        lock (_storeMatrixGate)
        {
            StampAccounts(prior, next);
            if (!ReferenceEquals(Interlocked.CompareExchange(ref _published, next, prior), prior)) return false;
            InvalidateStoreMatrixLocked();
            return true;
        }
    }

    internal void InvalidateStoreMatrix()
    {
        lock (_storeMatrixGate) InvalidateStoreMatrixLocked();
    }

    private void InvalidateStoreMatrixLocked()
    {
        _lastStoreInvalidation = _lastStoreCheck = ++_storeCheckSequence;
        _storeMatrix = null;
        SettleStoreProbeLocked(_lastStoreInvalidation, true);
    }

    internal const string LayoutUnrecognizedCode = "layout_unrecognized";

    /// <summary>
    /// A client is installed, its read succeeded, and it still found no games: the store probably moved its data
    /// to a layout Exo does not read. A failed read is excluded (its scan error already shows).
    /// </summary>
    internal static bool IsLayoutUnrecognized(bool clientPresent, bool scanSucceeded, int games, bool layoutRecognized = false) =>
        clientPresent && scanSucceeded && games == 0 && !layoutRecognized;

    private static bool ClientPresent(IStoreAdapter a) =>
        a is IStoreClientPresence client ? client.IsClientPresent() : a.IsAgentPresent();

    /// <summary>
    /// Records the self-check for one finished read and logs the first time a store trips it. Local is excluded:
    /// it has no vendor client, so "present" means nothing to count games against.
    /// </summary>
    private void NoteLayoutCheck(AdapterScanResult result)
    {
        var adapter = _adapters.FirstOrDefault(a => a.Id == result.Id);
        if (adapter is null || adapter is LocalAdapter) return;
        var layoutRecognized = adapter is IStoreLayoutProbe probe && probe.IsLayoutRecognized();
        if (!IsLayoutUnrecognized(ClientPresent(adapter), result.Succeeded, result.Items.Count, layoutRecognized))
        {
            _layoutUnrecognized.TryRemove(result.Id, out _);
            return;
        }
        if (_layoutUnrecognized.TryAdd(result.Id, true))
            AppLog.Warn($"Store layout not recognized: {adapter.DisplayName} is installed, but its library read found no games. Its data may have moved to a layout Exo does not read.");
    }

    private IEnumerable<GameEntry> FallbackRowsForFailedAdapter(AdapterScanResult result)
    {
        if (result.Id == _steamScopeKey && _steamOwnershipCatalog.RecoveryBlocked)
            return InstalledWithoutAccountClaims(PaintedRowsForAdapter(result.Id).ToArray());
        var lastGoodKey = LastGoodKey(result.Id, result.AccountScope, result.IsAccountScoped);
        if ((!result.IsAccountScoped || !string.IsNullOrWhiteSpace(result.AccountScope)) &&
            _lastGoodByAdapter.TryGetValue(lastGoodKey, out var lastGood) &&
            (lastGood.SteamRevision is null || lastGood.SteamRevision == SteamCommunityGames.SignInRevision))
            return lastGood.Rows;
        if (_latestAdapterReads.TryGetValue(result.Id, out var latest) &&
            latest.Succeeded && latest.CurrentSignIn &&
            (!result.IsAccountScoped || !string.IsNullOrWhiteSpace(result.AccountScope) &&
                string.Equals(latest.AccountScope, result.AccountScope, StringComparison.Ordinal)))
            return latest.Items;
        var painted = PaintedRowsForAdapter(result.Id).ToArray();
        if (!result.IsAccountScoped)
            return _cacheAt == DateTimeOffset.MinValue || result.Canceled ? painted : [];
        var installs = InstalledWithoutAccountClaims(painted);
        if (result.Id != _steamScopeKey || string.IsNullOrWhiteSpace(result.AccountScope) ||
            !_adapters.Any(a => a.Id == result.Id && a is IInstalledSteamManifestSource)) return installs;
        return installs.Concat(_steamOwnershipCatalog.RestoreMissing(result.AccountScope, installs, null));
    }

    private IReadOnlyList<StoreBackendStatus> BuildStoreMatrix(
        DateTimeOffset checkedAtUtc, long sequence,
        bool includeAbsent = false)
    {
        var cachedStores = CachedStores();
        var adapters = _adapters;
        var statuses = new StoreBackendStatus[adapters.Count];
        if (adapters.Count is > 1 and <= 64)
        {
            Parallel.For(0, adapters.Count, new ParallelOptions { MaxDegreeOfParallelism = Math.Min(adapters.Count, 8) },
                index => statuses[index] = StatusOf(adapters[index], cachedStores, checkedAtUtc, sequence));
        }
        else
        {
            for (var index = 0; index < adapters.Count; index++)
                statuses[index] = StatusOf(adapters[index], cachedStores, checkedAtUtc, sequence);
        }

        var matrix = new List<StoreBackendStatus>(statuses.Length + 1);
        foreach (var status in statuses)
            if (includeAbsent || IsVisibleStoreStatus(status)) matrix.Add(status);
        if (_includeMicrosoftStore)
        {
            // Adapter fixtures can opt out of this additional machine-level probe.
            var microsoft = MicrosoftStoreStatus(checkedAtUtc, sequence);
            if (includeAbsent || IsVisibleStoreStatus(microsoft)) matrix.Add(microsoft);
        }
        return matrix;
    }

    private StoreBackendStatus StatusOf(IStoreAdapter adapter, HashSet<StoreKind> cachedStores, DateTimeOffset checkedAtUtc, long sequence)
    {
        try
        {
            var agentPresent = adapter.IsAgentPresent();
            // The visible vendor client and Exo's headless backend are
            // distinct. Epic/GOG/Amazon adapters intentionally report both
            // through IsAgentPresent, so resolve their actual helper here.
            var clientPresent = ClientPresent(adapter);
            var backendPresent = IsStoreBackendPresent(adapter, clientPresent);
            var signedIn = IsStoreSignedIn(adapter);
            var cachePresent = cachedStores.Contains(adapter.Store);
            var detail = StoreDetail(adapter.Id, clientPresent, backendPresent, signedIn, cachePresent);
            var scanFailed = _scanErrors.ContainsKey(adapter.Id);
            return new StoreBackendStatus(
                adapter.Id,
                adapter.DisplayName,
                agentPresent,
                clientPresent,
                backendPresent,
                signedIn,
                cachePresent,
                scanFailed
                    ? $"{detail} · Scan unavailable"
                    : detail,
                scanFailed ? "scan_failed" : _layoutUnrecognized.ContainsKey(adapter.Id) ? LayoutUnrecognizedCode : "checked",
                checkedAtUtc, sequence);
        }
        catch
        {
            return new StoreBackendStatus(
                adapter.Id,
                adapter.DisplayName,
                false,
                false,
                false,
                false,
                cachedStores.Contains(adapter.Store),
                "Check unavailable",
                "probe_failed",
                checkedAtUtc, sequence);
        }
    }

    /// <summary>Every store the cached library holds, read once per matrix instead of rescanning it per store.</summary>
    private HashSet<StoreKind> CachedStores()
    {
        var stores = new HashSet<StoreKind>();
        foreach (var game in CachedGames)
        {
            stores.Add(game.Store);
            foreach (var variant in game.Variants) stores.Add(variant.Store);
        }
        return stores;
    }

    private static StoreBackendStatus MicrosoftStoreStatus(DateTimeOffset checkedAtUtc, long sequence)
    {
        var present = ExoLauncher.Ui.ExoUrlLaunch.IsMicrosoftStoreInstalled();
        return new StoreBackendStatus("microsoft-store", "Microsoft Store", present, present, false,
            false, false, present ? "Client present" : "Not installed", "checked", checkedAtUtc, sequence);
    }

    private static bool IsVisibleStoreStatus(StoreBackendStatus status) =>
        status.agentPresent ||
        status.clientPresent ||
        status.backendPresent ||
        status.signedIn ||
        status.cachePresent ||
        status.checkCode is "probe_failed" or "scan_failed" ||
        string.Equals(status.store, "local", StringComparison.OrdinalIgnoreCase);

    private static bool IsStoreBackendPresent(IStoreAdapter adapter, bool clientPresent)
    {
        return adapter.Id.ToLowerInvariant() switch
        {
            "epic" => adapter is EpicAdapter && EpicAdapter.ResolveLegendary() is not null,
            "gog" => adapter is GogAdapter && GogAdapter.ResolveGogdl() is not null,
            "amazon" => adapter is AmazonAdapter && AmazonAdapter.IsNilePresent(),
            "steam" or "riot" => clientPresent,
            "local" => true,
            _ => false,
        };
    }

    private static bool IsStoreSignedIn(IStoreAdapter adapter)
    {
        return adapter.Id.ToLowerInvariant() switch
        {
            "riot" => adapter is RiotAdapter && LocalStoreSessions.HasSession("riot"),
            "battlenet" or "ea" or "ubisoft" or "xbox" or "minecraft"
                or "paradox" or "rockstar" or "roblox" or "wargaming" =>
                adapter is AgentPresentAdapterBase && LocalStoreSessions.HasSession(adapter.Id),
            // Steam's active local account is the only session signal Exo can
            // read. It proves Exo can act for that account, not that it is online.
            "steam" => adapter.GetType() == typeof(SteamAdapter) && SteamSessionProbe.HasReadableAccount(),
            "epic" => adapter is EpicAdapter && EpicPlaytime.GetActiveAccountScope() is not null,
            "gog" => adapter is GogAdapter && IsGogSignedIn(),
            "amazon" => adapter is AmazonAdapter && NileCli.HasLocalSession(),
            "local" => true,
            _ => false,
        };
    }

    // The same sign-in GOG uses everywhere, so a sign-out in Exo is not undone by Heroic's.
    private static bool IsGogSignedIn() => GogAuthService.FindExistingAuthConfigPath() is not null;

    private static string StoreDetail(
        string storeId,
        bool clientPresent,
        bool backendPresent,
        bool signedIn,
        bool cachePresent)
    {
        // "Missing" was ambiguous and made an unavailable store look like a
        // transient scan state. This is installation state, not connectivity.
        if (!clientPresent && !backendPresent && !signedIn)
            return cachePresent ? "Cached library" : "Not installed";
        // Steam's resolved local account is a session Exo can read, not an
        // online account, so it never borrows Epic/GOG's "Signed in".
        if (storeId is "steam")
            return signedIn ? "Account ready" : (clientPresent ? "Client present" : "Account found");
        if (signedIn && backendPresent) return "Signed in";
        if (signedIn) return "Session found · Backend not installed";
        if (backendPresent && storeId is "epic" or "gog" or "amazon") return "Sign-in needed";
        // Riot is ready when the client is present; Epic / GOG need Sign in.
        if (storeId is "riot" && clientPresent) return "Client present";
        return "Found";
    }

    private static StoreLocalCheckItem MapLocalCheckItem(StoreBackendStatus status)
    {
        var readiness = StoreReadiness(status);
        return new StoreLocalCheckItem(
            status.store,
            status.clientPresent ? "present" : "missing",
            BackendProbeSupported(status.store)
                ? (status.backendPresent ? "present" : "missing")
                : "unavailable",
            SessionProbeSupported(status.store)
                ? (status.signedIn ? "present" : "missing")
                : "unavailable",
            status.cachePresent ? "present" : "missing",
            readiness,
            status.checkCode == "probe_failed" ? "probe_failed" : ReadinessCode(status, readiness));
    }

    private static bool SessionProbeSupported(string storeId) =>
        storeId is "steam" or "epic" or "gog" or "amazon" or "local";

    private static bool BackendProbeSupported(string storeId) =>
        storeId is "steam" or "epic" or "gog" or "amazon" or "riot" or "local";

    private static string StoreReadiness(StoreBackendStatus status)
    {
        if (status.checkCode == "probe_failed") return "unknown";
        return status.store switch
        {
            "local" => "ready",
            "steam" => status.clientPresent && status.signedIn
                ? "ready"
                : (status.clientPresent || status.cachePresent ? "limited" : "not_detected"),
            "epic" or "gog" or "amazon" => status.backendPresent && status.signedIn
                ? "ready"
                : (status.backendPresent || status.signedIn || status.clientPresent || status.cachePresent
                    ? "limited"
                    : "not_detected"),
            "riot" => status.clientPresent ? "ready" : (status.cachePresent ? "limited" : "not_detected"),
            _ => status.clientPresent || status.cachePresent ? "limited" : "not_detected",
        };
    }

    private static string ReadinessCode(StoreBackendStatus status, string readiness)
    {
        if (readiness == "ready") return "ready";
        if (status.cachePresent && !status.clientPresent && !status.backendPresent) return "cache_only";
        if (status.store is "epic" or "gog" or "amazon")
        {
            if (!status.backendPresent && status.signedIn) return "backend_required";
            if (status.backendPresent && !status.signedIn) return "sign_in_required";
        }
        if (!status.clientPresent && status.store is "steam" or "riot") return "client_required";
        return readiness == "limited" ? "limited" : "not_detected";
    }

    private IReadOnlyList<GameEntry> OverlayUserPrefs(IReadOnlyList<GameEntry> games, bool selectPreferredSource = true)
    {
        var preferences = _settings.GetLibraryPreferences();
        List<GameEntry>? updated = null;
        for (var index = 0; index < games.Count; index++)
        {
            var next = Apply(games[index]);
            if (ReferenceEquals(next, games[index])) continue;
            updated ??= new List<GameEntry>(games);
            updated[index] = next;
        }
        return updated ?? games;

        GameEntry Apply(GameEntry g)
        {
            if (selectPreferredSource) g = SelectPreferredSource(g, preferences.PreferredGameSources);
            string? customFile = null;
            var artRevision = g.ArtRevision;
            var last = g.LastPlayedUtc;
            void ReadSource(string id)
            {
                if (customFile is null && preferences.CustomCovers.TryGetValue(id, out var name)) customFile = name;
                if (_artRevisions.TryGetValue(id, out var revision)) artRevision = Math.Max(artRevision, revision);
                if (preferences.LastPlayed.TryGetValue(id, out var played) && (last is null || played > last)) last = played;
            }
            if (g.Variants.Count == 0) ReadSource(g.Id);
            // Exo stamps a launch against the exact source it launched, so the
            // stamp lands on that variant before the card takes the newest of
            // them. Without this pass a just-launched grouped card kept showing
            // whatever reading it had before the launch, and switching sources in
            // the details overlay showed that stale reading too.
            List<GameVariant>? variants = null;
            for (var index = 0; index < g.Variants.Count; index++)
            {
                var variant = g.Variants[index];
                ReadSource(variant.Id);
                if (variant.LastPlayedUtc is { } variantLast && (last is null || variantLast > last)) last = variantLast;
                if (preferences.LastPlayed.TryGetValue(variant.Id, out var recorded) &&
                    (variant.LastPlayedUtc is null || recorded > variant.LastPlayedUtc))
                {
                    variants ??= new List<GameVariant>(g.Variants);
                    variants[index] = variant with { LastPlayedUtc = recorded };
                }
            }
            var customUrl = _coverImages.ResolveUrl(customFile);
            if (last == g.LastPlayedUtc && variants is null &&
                (customUrl is null || customUrl == g.CoverUrl && g.CoverSource == "custom") && artRevision == g.ArtRevision)
                return g;
            return new GameEntry
            {
                Id = g.Id,
                Title = g.Title,
                Store = g.Store,
                Installed = g.Installed,
                Owned = g.Owned,
                EntitlementState = g.EntitlementState,
                UpdateAvailable = g.UpdateAvailable,
                CanInstall = g.CanInstall,
                Path = g.Path,
                CoverUrl = customUrl ?? g.CoverUrl,
                CoverSource = customUrl is null ? g.CoverSource : "custom",
                ArtRevision = artRevision,
                FamilyShared = g.FamilyShared,
                SharedBy = g.SharedBy,
                PlaytimeMinutes = g.PlaytimeMinutes,
                PlaytimeKind = g.PlaytimeKind,
                PlaytimeSeedMinutes = g.PlaytimeSeedMinutes,
                SizeBytes = g.SizeBytes,
                Status = g.Status,
                Deps = g.Deps,
                LaunchNote = g.LaunchNote,
                LaunchTarget = g.LaunchTarget,
                ParentAppId = g.ParentAppId,
                Includes = g.Includes,
                SteamAppType = g.SteamAppType,
                LastPlayedUtc = last,
                CanonicalTitleKey = g.CanonicalTitleKey,
                SelectedVariantId = g.SelectedVariantId,
                Variants = variants ?? g.Variants,
            };
        }
    }

    /// <summary>
    /// Projects exact same-title entries from two or more stores into one card.
    /// Title matching is deliberately conservative: after Unicode/case/punctuation
    /// normalization it must be exact. Editions, DLC, and same-store duplicates
    /// therefore stay distinct until an authoritative product mapping exists.
    /// </summary>
    internal static IReadOnlyList<GameEntry> GroupVariants(IReadOnlyList<GameEntry> entries)
    {
        if (entries.Count < 2) return entries;

        var groups = new Dictionary<string, object>(entries.Count, StringComparer.Ordinal);
        for (var i = 0; i < entries.Count; i++)
        {
            var entry = entries[i];
            var key = CanonicalTitleKeyFor(entry);
            if (!groups.TryGetValue(key, out var existing))
            {
                groups[key] = entry;
            }
            else if (existing is GameEntry single)
            {
                groups[key] = new List<GameEntry>(2) { single, entry };
            }
            else
            {
                ((List<GameEntry>)existing).Add(entry);
            }
        }

        var output = new List<GameEntry>(entries.Count);
        foreach (var (key, value) in groups)
        {
            if (value is GameEntry single)
            {
                output.Add(single);
                continue;
            }

            var rows = (List<GameEntry>)value;
            var firstStore = rows[0].Store;
            var multiStore = false;
            for (var i = 1; i < rows.Count; i++)
            {
                if (rows[i].Store != firstStore)
                {
                    multiStore = true;
                    break;
                }
            }
            if (!multiStore)
            {
                output.AddRange(rows);
                continue;
            }

            var selected = rows[0];
            for (var i = 1; i < rows.Count; i++)
            {
                if (CompareVariantCandidate(rows[i], selected) < 0)
                    selected = rows[i];
            }

            var selectedId = selected.Id;
            rows.Sort((a, b) => CompareVariantOrder(a, b, selectedId));
            var variants = new GameVariant[rows.Count];
            for (var i = 0; i < rows.Count; i++)
                variants[i] = GameVariant.FromGame(rows[i]);

            output.Add(CopyWithVariants(selected, key, variants));
        }

        var result = output.ToArray();
        Array.Sort(result, static (a, b) =>
        {
            var c = StringComparer.OrdinalIgnoreCase.Compare(a.Title, b.Title);
            return c != 0 ? c : StringComparer.OrdinalIgnoreCase.Compare(a.Id, b.Id);
        });
        return result;
    }

    private static int CompareVariantCandidate(GameEntry a, GameEntry b)
    {
        var c = b.Installed.CompareTo(a.Installed);
        if (c != 0) return c;
        // Never hide a real pending update behind an equally
        // installed sibling whose action is only Play.
        c = b.UpdateAvailable.CompareTo(a.UpdateAvailable);
        if (c != 0) return c;
        c = (b.PrimaryAction == "play").CompareTo(a.PrimaryAction == "play");
        if (c != 0) return c;
        c = b.Owned.CompareTo(a.Owned);
        if (c != 0) return c;
        c = StorePreference(a.Store).CompareTo(StorePreference(b.Store));
        if (c != 0) return c;
        return StringComparer.OrdinalIgnoreCase.Compare(a.Id, b.Id);
    }

    private static int CompareVariantOrder(GameEntry a, GameEntry b, string selectedId)
    {
        var aSel = string.Equals(a.Id, selectedId, StringComparison.OrdinalIgnoreCase);
        var bSel = string.Equals(b.Id, selectedId, StringComparison.OrdinalIgnoreCase);
        var c = bSel.CompareTo(aSel);
        if (c != 0) return c;
        c = b.Installed.CompareTo(a.Installed);
        if (c != 0) return c;
        c = StorePreference(a.Store).CompareTo(StorePreference(b.Store));
        if (c != 0) return c;
        return StringComparer.OrdinalIgnoreCase.Compare(a.Id, b.Id);
    }

    internal static string CanonicalTitleKeyFor(GameEntry game)
    {
        var raw = game.Title ?? string.Empty;
        var ascii = true;
        for (var i = 0; i < raw.Length; i++)
        {
            if (raw[i] >= 128)
            {
                ascii = false;
                break;
            }
        }
        if (ascii)
        {
            if (raw.Length == 0) return "id:" + game.Id.ToLowerInvariant();
            Span<char> buf = raw.Length <= 256 ? stackalloc char[raw.Length] : new char[raw.Length];
            var len = 0;
            for (var i = 0; i < raw.Length; i++)
            {
                var ch = raw[i];
                if ((uint)(ch - 'a') <= ('z' - 'a') || (uint)(ch - '0') <= ('9' - '0'))
                    buf[len++] = ch;
                else if ((uint)(ch - 'A') <= ('Z' - 'A'))
                    buf[len++] = (char)(ch | 0x20);
            }
            return len == 0 ? "id:" + game.Id.ToLowerInvariant() : new string(buf[..len]);
        }

        var title = raw.Normalize(System.Text.NormalizationForm.FormD);
        var builder = new System.Text.StringBuilder(title.Length);
        foreach (var character in title)
        {
            if (System.Globalization.CharUnicodeInfo.GetUnicodeCategory(character) ==
                System.Globalization.UnicodeCategory.NonSpacingMark)
                continue;
            if (char.IsLetterOrDigit(character)) builder.Append(char.ToLowerInvariant(character));
        }
        // An empty/unusable display name must never make unrelated broken rows
        // share a card.
        return builder.Length == 0 ? "id:" + game.Id.ToLowerInvariant() : builder.ToString();
    }

    private static int StorePreference(StoreKind store) => store switch
    {
        StoreKind.Steam => 0,
        StoreKind.Epic => 1,
        StoreKind.Gog => 2,
        StoreKind.Riot => 3,
        StoreKind.Local => 4,
        _ => 10,
    };

    private static IReadOnlyList<GameEntry> ExpandVariants(IReadOnlyList<GameEntry> entries) =>
        entries.SelectMany(entry => entry.Variants.Count == 0
            ? new[] { entry }
            : entry.Variants.Select(variant => MaterializeVariant(entry, variant)))
            .ToArray();

    private static GameEntry MaterializeVariant(GameEntry card, GameVariant variant) => variant.ToGameEntry(card);

    internal static IReadOnlyList<string> SourceIdsFor(GameEntry card) =>
        card.Variants.Count == 0
            ? [card.Id]
            : card.Variants.Select(variant => variant.Id)
                .Distinct(StringComparer.OrdinalIgnoreCase)
                .ToArray();

    private static IReadOnlyList<GameEntry> InstalledWithoutAccountClaims(IReadOnlyList<GameEntry> entries) =>
        entries
            .Where(entry => entry.Installed &&
                            !string.IsNullOrWhiteSpace(entry.Path) &&
                            (Directory.Exists(entry.Path) || File.Exists(entry.Path)))
            .Select(entry => new GameEntry
            {
                Id = entry.Id,
                Title = entry.Title,
                Store = entry.Store,
                Installed = true,
                Owned = false,
                EntitlementState = EntitlementState.Unverified,
                UpdateAvailable = entry.UpdateAvailable,
                CanInstall = false,
                Path = entry.Path,
                CoverUrl = entry.CoverUrl,
                CoverSource = entry.CoverSource,
                PlaytimeMinutes = null,
                SizeBytes = entry.SizeBytes,
                Status = "Ownership unverified",
                Deps = entry.Deps,
                LaunchNote = "Installed files found. Ownership is unverified for this account.",
                LaunchTarget = entry.LaunchTarget,
                ParentAppId = entry.ParentAppId,
                SteamAppType = entry.SteamAppType,
                LastPlayedUtc = null,
            })
            .ToArray();

    /// <summary>
    /// Reconciles machine-local Steam rows with the current account's verified
    /// owned-games snapshot. Null is unavailable, not false; an explicit empty
    /// set is a verified exclusion. Uninstalled history is never a library row
    /// unless ownership is currently verified (or restored separately from the
    /// same account's last verified catalog).
    /// </summary>
    internal static IReadOnlyList<GameEntry> ReconcileSteamOwnership(
        IReadOnlyList<GameEntry> entries,
        IReadOnlySet<string>? authoritativeOwnedAppIds,
        IReadOnlySet<string>? offline = null,
        IReadOnlySet<string>? unsubscribed = null)
    {
        var reconciled = new List<GameEntry>(entries.Count);
        foreach (var entry in entries)
        {
            if (entry.Store != StoreKind.Steam)
            {
                reconciled.Add(entry);
                continue;
            }

            var appId = entry.LaunchTarget;
            if (string.IsNullOrWhiteSpace(appId) &&
                entry.Id.StartsWith("steam:", StringComparison.OrdinalIgnoreCase) &&
                entry.Id.Length > "steam:".Length)
                appId = entry.Id["steam:".Length..];
            var retained = entry.Installed && authoritativeOwnedAppIds is null &&
                           !string.IsNullOrWhiteSpace(appId) && offline?.Contains(appId) == true;
            var owned = entry.FamilyShared || retained ||
                        (!string.IsNullOrWhiteSpace(appId) && authoritativeOwnedAppIds?.Contains(appId) == true);
            var verified = owned || (unsubscribed is null
                ? authoritativeOwnedAppIds is not null
                : appId is not null && unsubscribed.Contains(appId));
            if (!entry.Installed && !owned)
                continue;

            reconciled.Add(new GameEntry
            {
                Id = entry.Id,
                Title = entry.Title,
                Store = entry.Store,
                Installed = entry.Installed,
                Owned = owned,
                FamilyShared = entry.FamilyShared,
                SharedBy = entry.SharedBy,
                EntitlementState = !verified && !entry.FamilyShared
                    ? EntitlementState.Unverified
                    : owned ? EntitlementState.Owned : EntitlementState.NotOwned,
                // Unverified (Steam closed, no Web API key) is not "not owned": the update stays.
                UpdateAvailable = (owned || !verified) && entry.UpdateAvailable,
                // A finished preload installs itself on release day; Steam refuses an install before.
                CanInstall = !entry.Installed && owned && entry.Status != "Preloaded",
                Path = entry.Path,
                CoverUrl = entry.CoverUrl,
                CoverSource = entry.CoverSource,
                ArtRevision = entry.ArtRevision,
                PlaytimeMinutes = entry.PlaytimeMinutes,
                PlaytimeKind = entry.PlaytimeKind,
                PlaytimeSeedMinutes = entry.PlaytimeSeedMinutes,
                SizeBytes = entry.SizeBytes,
                Status = owned
                    ? entry.Status
                    : verified ? "Buy again" : "Ownership unverified",
                Deps = entry.Deps,
                LaunchNote = entry.FamilyShared
                    ? entry.LaunchNote
                    : owned
                        ? retained ? "Ownership was last verified through Steam for this account. Launches through Steam."
                            : "Ownership verified for this Steam account. Launches through Steam."
                        : verified
                            ? "Installed files found, but this Steam account does not currently own the game. Buy it again through Steam."
                            : "Installed files found. Ownership is unverified for the active Steam account.",
                LaunchTarget = entry.LaunchTarget,
                // Hygiene reads both: without the type an owned or family
                // title that is not installed (or still downloading) drops.
                ParentAppId = entry.ParentAppId,
                Includes = entry.Includes,
                SteamAppType = entry.SteamAppType,
                LastPlayedUtc = entry.LastPlayedUtc,
                CanonicalTitleKey = entry.CanonicalTitleKey,
                SelectedVariantId = entry.SelectedVariantId,
                Variants = entry.Variants,
            });
        }

        return reconciled;
    }

    /// <summary>
    /// Lifetime for a grouped card: each store's own best reading, added up over
    /// the distinct stores behind it. A store counter only ever covers sessions
    /// that store launched, so two different stores never describe the same
    /// hours. Two rows from one store are one history, so the larger reading wins
    /// instead of being added. A store that reports nothing contributes nothing —
    /// never a zero that reads like a fact.
    /// </summary>
    private static (int? Minutes, PlaytimeKind Kind) CombinedPlaytime(IReadOnlyList<GameVariant> variants)
    {
        var groups = variants.GroupBy(variant => variant.Store).ToList();
        // A Riot row's hours are Exo's own counter, counted once, not a store's ledger, so a
        // card that also has Steam/Epic/etc. must not add them on.
        var official = groups.Where(store => store.Key != StoreKind.Riot).ToList();
        var chosen = official.Count > 0 ? official : groups;
        var total = 0L;
        var kind = PlaytimeKind.Exact;
        foreach (var store in chosen)
        {
            var best = store
                .Where(variant => variant.PlaytimeMinutes is > 0)
                .MaxBy(variant => variant.PlaytimeMinutes!.Value);
            if (best?.PlaytimeMinutes is not > 0) continue;
            // Tracker-only: every store row carries the same account-wide total, so it counts once.
            if (official.Count > 0)
            {
                total += best.PlaytimeMinutes.Value;
                kind = PlaytimeKind.Exact;
            }
            else if (best.PlaytimeMinutes.Value >= total)
            {
                total = best.PlaytimeMinutes.Value;
                kind = best.PlaytimeKind;
            }
        }

        return total > 0 ? ((int)Math.Min(total, int.MaxValue), kind) : (null, PlaytimeKind.Exact);
    }

    /// <summary>
    /// Last played for a grouped card is the newest session across every store
    /// behind it — the user played this game then, whichever copy started.
    /// </summary>
    private static DateTimeOffset? NewestLastPlayed(IReadOnlyList<GameVariant> variants) =>
        variants.Max(variant => variant.LastPlayedUtc);

    private static GameEntry CopyWithVariants(
        GameEntry source,
        string canonicalTitleKey,
        IReadOnlyList<GameVariant> variants) => new()
    {
        Id = source.Id,
        Title = source.Title,
        Store = source.Store,
        Installed = source.Installed,
        Owned = source.Owned,
        FamilyShared = source.FamilyShared,
        SharedBy = source.SharedBy,
        EntitlementState = source.EntitlementState,
        // Store actions must reflect this source. Sibling update indicators stay
        // on their variants and must never turn this source's Play into Update.
        UpdateAvailable = source.UpdateAvailable,
        CanInstall = source.CanInstall,
        Path = source.Path,
        CoverUrl = source.CoverUrl,
        CoverSource = source.CoverSource,
        ArtRevision = source.ArtRevision,
        // The card is the game, not the projected source. Showing only the
        // selected store's counter made a two-store card claim one store's hours
        // while its label named both, and hid the sibling that was played last.
        PlaytimeMinutes = CombinedPlaytime(variants).Minutes ?? source.PlaytimeMinutes,
        PlaytimeKind = CombinedPlaytime(variants).Minutes is not null ? CombinedPlaytime(variants).Kind : source.PlaytimeKind,
        PlaytimeSeedMinutes = source.PlaytimeSeedMinutes,
        SizeBytes = source.SizeBytes,
        Status = source.Status,
        Deps = source.Deps,
        LaunchNote = source.LaunchNote,
        LaunchTarget = source.LaunchTarget,
        ParentAppId = source.ParentAppId,
        Includes = source.Includes,
        SteamAppType = source.SteamAppType,
        LastPlayedUtc = NewestLastPlayed(variants),
        CanonicalTitleKey = canonicalTitleKey,
        SelectedVariantId = source.Id,
        Variants = variants,
    };

    internal static GameEntry LibraryCardForPage(GameEntry game)
    {
        if (game.Variants.Count < 2 || game.CanonicalTitleKey is not { Length: > 0 } key ||
            string.Equals(game.Id, game.Variants[0].Id, StringComparison.OrdinalIgnoreCase)) return game;
        return CopyWithVariants(MaterializeVariant(game, game.Variants[0]), key, game.Variants);
    }

    internal static GameEntry SelectPreferredSource(GameEntry card, IReadOnlyDictionary<string, string> preferences)
    {
        if (card.Variants.Count < 2 || string.IsNullOrEmpty(card.CanonicalTitleKey) ||
            !preferences.TryGetValue(card.CanonicalTitleKey, out var id)) return card;
        var selected = card.Variants.FirstOrDefault(variant =>
            variant.Installed && string.Equals(variant.Id, id, StringComparison.OrdinalIgnoreCase));
        // A remembered launcher only selects an installed copy. If it was
        // uninstalled, retain the current library projection's installed source.
        if (selected is null || string.Equals(selected.Id, card.Id, StringComparison.OrdinalIgnoreCase)) return card;
        return CopyWithVariants(MaterializeVariant(card, selected), card.CanonicalTitleKey,
            card.Variants);
    }

    private static bool Matches(IReadOnlyDictionary<string, string?>? scopes, string id, string? scope) =>
        scopes is not null && scopes.TryGetValue(id, out var known) && string.Equals(known, scope, StringComparison.Ordinal);

    private PublishedLibrary? RefreshCachedScopes()
    {
        while (Published is { } snapshot)
        {
            var safe = ValidatePublication(snapshot);
            if (ReferenceEquals(snapshot, safe))
            {
                if (ReferenceEquals(snapshot, Published)) return snapshot;
                continue;
            }
            if (!TryPublishAccountChange(snapshot, safe)) continue;
            RaiseLibraryUpdated();
            return safe;
        }
        return null;
    }

    /// <summary>Recheck account files on the background broadcaster before it serializes cached titles.</summary>
    internal IReadOnlyList<GameEntry> LibraryForBroadcast() => LibraryForBroadcast(out _);

    internal readonly record struct LibraryVersion(object? Publication, long Revision, long Invalidation)
    {
        internal long AccountRevision => (Publication as PublishedLibrary)?.AccountRevision ?? 0;
    }

    internal LibraryVersion CurrentVersion =>
        new(Published, Interlocked.Read(ref _deliveryRevision), Interlocked.Read(ref _invalidationRevision));

    internal IReadOnlyList<GameEntry> LibraryForBroadcast(out LibraryVersion version)
    {
        var invalidation = Interlocked.Read(ref _invalidationRevision);
        var safe = RefreshCachedScopes();
        version = new(safe, Interlocked.Read(ref _deliveryRevision), invalidation);
        return safe is null ? [] : OverlayUserPrefs(safe.Games);
    }

    internal bool RevalidateBroadcast(LibraryVersion version, bool allowNewCovers)
    {
        RefreshCachedScopes();
        return IsCurrentLibrary(version, allowNewCovers);
    }

    internal bool IsCurrentLibrary(LibraryVersion version, bool allowNewCovers = false)
    {
        var current = Published;
        if (_steamScopeKey is not null && current is not null && current.CredentialRevision != SteamCommunityGames.SignInRevision) return false;
        if (Interlocked.Read(ref _invalidationRevision) != version.Invalidation ||
            current is not null && !ReferenceEquals(WithdrawnFor(current), current.CheckedWithdrawals)) return false;
        if (allowNewCovers && version.Publication is PublishedLibrary source)
            return ReferenceEquals(current?.Contents, source.Contents);
        return ReferenceEquals(current, version.Publication) && Interlocked.Read(ref _deliveryRevision) == version.Revision;
    }

    private SteamOwnershipCatalog.Withdrawals WithdrawnFor(PublishedLibrary snapshot) =>
        _steamOwnershipCatalog.WithdrawnFor(_steamScopeKey is null ? null : snapshot.Scopes.GetValueOrDefault(_steamScopeKey));

    private PublishedLibrary ReconcileWithdrawals(PublishedLibrary snapshot)
    {
        var denied = WithdrawnFor(snapshot);
        if (ReferenceEquals(snapshot.CheckedWithdrawals, denied)) return snapshot;
        bool Affected(GameEntry row) => (row.Owned || row.FamilyShared || row.CanInstall ||
            row.EntitlementState == EntitlementState.Owned ||
            row.EntitlementState != EntitlementState.NotOwned && denied.ExplicitlyDenied(row.Id)) &&
            denied.Affects(row.Id, row.FamilyShared);
        if (denied.Purchases.Count + denied.Loans.Count == 0 || !snapshot.Games.Any(card =>
            Affected(card) || card.Variants.Any(variant => denied.Affects(variant.Id, variant.FamilyShared))))
            return snapshot with { CheckedWithdrawals = denied, Contents = new() };
        var rows = new List<GameEntry>(snapshot.Games.Count);
        foreach (var row in ExpandVariants(snapshot.Games))
        {
            if (!Affected(row)) rows.Add(row);
            else if (row.Installed)
            {
                IReadOnlyList<GameEntry> installed = row.FamilyShared ? InstalledWithoutAccountClaims([row]) : [row];
                rows.AddRange(ReconcileSteamOwnership(installed, null, unsubscribed: denied.Unsubscribed));
            }
        }
        return snapshot with { Games = GroupVariants(rows), CheckedWithdrawals = denied, Contents = new() };
    }

    private PublishedLibrary ValidatePublication(PublishedLibrary snapshot, bool fromDisk = false)
    {
        var current = CurrentAccountScopes();
        var credentials = SteamCommunityGames.SignInRevision;
        var changed = new HashSet<StoreKind>();
        HashSet<string>? pending = null;
        foreach (var adapter in _adapters)
        {
            if (adapter is not IStoreAccountScope) continue;
            if (!Matches(snapshot.Scopes, adapter.Id, current[adapter.Id]) ||
                adapter.Id == _steamScopeKey && snapshot.CredentialRevision != credentials)
            {
                pending ??= new HashSet<string>(snapshot.PendingAccounts ?? [], StringComparer.OrdinalIgnoreCase);
                pending.Add(adapter.Id);
                changed.Add(adapter.Store);
            }
            else if (fromDisk && (string.IsNullOrWhiteSpace(current[adapter.Id]) ||
                adapter.Id == _steamScopeKey && _steamOwnershipCatalog.RecoveryBlocked))
                changed.Add(adapter.Store);
        }
        if (fromDisk && pending is not null) return snapshot with { PendingAccounts = pending };
        if (changed.Count == 0 || fromDisk && !snapshot.Games.Any(game =>
                changed.Contains(game.Store) || game.Variants.Any(variant => changed.Contains(variant.Store))))
            return ReconcileWithdrawals(snapshot);
        var rows = ExpandVariants(snapshot.Games);
        var keep = rows.Where(row => !changed.Contains(row.Store));
        var installs = InstalledWithoutAccountClaims(rows.Where(row => changed.Contains(row.Store)).ToArray());
        return ReconcileWithdrawals(new PublishedLibrary(GroupVariants(keep.Concat(installs).OrderBy(game => game.Title, StringComparer.OrdinalIgnoreCase).ToArray()),
            current, credentials, changed.Contains(StoreKind.Steam) ? null : snapshot.SteamMinutes, pending,
            changed.Contains(StoreKind.Steam) ? null : snapshot.SteamSignIn)
        {
            DiskStamp = changed.Contains(StoreKind.Steam) ? null : snapshot.DiskStamp,
        });
    }

    private void SeedLastGoodFrom(PublishedLibrary disk)
    {
        foreach (var group in ExpandVariants(disk.Games).GroupBy(game => game.Store))
        {
            var adapter = _adapters.FirstOrDefault(candidate => candidate.Store == group.Key);
            if (adapter is null) continue;
            var accountScoped = adapter is IStoreAccountScope;
            var scope = disk.Scopes.GetValueOrDefault(adapter.Id);
            if (accountScoped && string.IsNullOrWhiteSpace(scope)) continue;
            var key = LastGoodKey(adapter.Id, scope, accountScoped);
            _lastGoodByAdapter.TryAdd(key, new(group.ToArray(), adapter.Id == _steamScopeKey ? disk.CredentialRevision : null));
        }
    }

    private IEnumerable<GameEntry> PaintedRowsForAdapter(string adapterId)
    {
        var adapter = _adapters.FirstOrDefault(candidate =>
            string.Equals(candidate.Id, adapterId, StringComparison.OrdinalIgnoreCase));
        if (adapter is null || CachedGames.Count == 0) return Array.Empty<GameEntry>();
        return ExpandVariants(CachedGames).Where(game => game.Store == adapter.Store);
    }

    private static string LastGoodKey(string adapterId, string? accountScope, bool accountScoped) =>
        accountScoped ? adapterId + "\0" + (accountScope ?? "unverified") : adapterId;

    private static bool IsTestPollution(GameEntry g)
    {
        if (g.Id.Contains("exo-launcher-test", StringComparison.OrdinalIgnoreCase))
            return true;
        if (!string.IsNullOrWhiteSpace(g.Path) &&
            g.Path.Contains("exo-launcher-test", StringComparison.OrdinalIgnoreCase))
            return true;
        if (!string.IsNullOrWhiteSpace(g.Title) &&
            g.Title.StartsWith("exo-launcher-test", StringComparison.OrdinalIgnoreCase))
            return true;
        return false;
    }

    private static bool IsNonGameTitle(GameEntry g)
    {
        if (g.Store == StoreKind.Steam && !string.IsNullOrWhiteSpace(g.LaunchTarget))
            return SteamAdapter.IsNonGameSteamEntry(g.LaunchTarget, g.Title, Path.GetFileName(g.Path));
        var t = (g.Title ?? "").ToLowerInvariant();
        return t.Contains("steamworks", StringComparison.Ordinal)
               || t.Contains("redistributable", StringComparison.Ordinal)
               || t.Contains("dedicated server", StringComparison.Ordinal);
    }
}
