using System.Collections.Concurrent;
using System.Collections.Frozen;
using System.Text.Json;
using ExoLauncher.Adapters;
using ExoLauncher.Adapters.Cli;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

/// <summary>
/// Durable, account-scoped proof that a Steam title was in a current
/// authoritative owned-games snapshot (Web API or the signed-in Steam client),
/// installed or not, so owned titles survive Steam being closed. An appmanifest
/// alone never writes this catalog.
/// </summary>
internal sealed class SteamOwnershipCatalog
{
    private const int CurrentVersion = 3;
    private const string VerifiedProvenance = "steam-owned-games";
    private static readonly object FileGate = new();
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
        WriteIndented = true,
    };

    private readonly object _gate = new();
    private readonly string _path;
    private readonly string _backupPath;
    private readonly string _recoveryPath;
    private bool _recoveryBlocked;
    private readonly Dictionary<string, CatalogEntry> _entries =
        new(StringComparer.Ordinal);
    private bool _primaryHealthy;
    private bool _dirty;
    private bool _revocationPending;
    private readonly Dictionary<(string Scope, string Id), long> _pendingRetirements = new();

    public SteamOwnershipCatalog()
        : this(Path.Combine(PathHelper.AppDataDir, "steam-owned.json"))
    {
    }

    internal SteamOwnershipCatalog(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        _path = Path.GetFullPath(path);
        _backupPath = _path + ".bak";
        _recoveryPath = _path + ".pending";
        Load();
    }

    /// <summary>
    /// Record installed or owned-uninstalled titles only when the same current-account ownership
    /// snapshot confirms a purchase. An inherited offline claim cannot promote a candidate.
    /// </summary>
    internal void RememberVerifiedInstalled(
        string accountScope,
        IEnumerable<GameEntry> games,
        IReadOnlySet<string> authoritativeOwnedAppIds,
        Adapters.SteamAdapter.LibraryEvidence? evidence = null)
    {
        ArgumentNullException.ThrowIfNull(games);
        ArgumentNullException.ThrowIfNull(authoritativeOwnedAppIds);
        if (string.IsNullOrWhiteSpace(accountScope)) return;
        lock (_gate)
        {
            RetryRecovery();
            if (evidence is not null && (evidence.AccountScope != accountScope || evidence.Request is { IsCurrent: false })) return;
            var changed = false;
            foreach (var game in games)
            {
                if (!TryCreateEntry(accountScope, game, authoritativeOwnedAppIds, out var entry) ||
                    evidence?.ConfirmsPurchase(entry.AppId) == false) continue;
                entry = VerifiedBy(entry, evidence);
                if (!entry.AccountVerified) continue;
                if (evidence?.PurchasedGrants?.TryGetValue(entry.AppId, out var grant) == true)
                    entry = entry with { ReplacedLoan = grant };
                changed |= Record(entry);
            }
            FlushChanges(accountScope, changed);
        }
    }

    internal IReadOnlySet<string> RememberPurchasedLoans(string scope, SteamCommunityGames.LibraryRead read,
        SteamFamilyLibrary.Resolved family, IReadOnlyDictionary<string, SteamAppInfoNames.Entry>? metadata,
        Func<bool> stillActive, IReadOnlySet<string>? clientPurchases)
    {
        var purchased = family.PurchasedLoans;
        var entries = new List<CatalogEntry>(purchased.Length);
        foreach (var app in purchased)
        {
            var id = app.AppId;
            if (!IsValidAppId(id) || read.StaleWebClaims?.Contains(id) == true || SteamGameHubs.IsHeldGame(id))
                continue;
            var info = metadata?.GetValueOrDefault(id) ?? default;
            var title = (string.IsNullOrWhiteSpace(info.Name) ? app.Name : info.Name)?.Trim();
            var type = string.IsNullOrWhiteSpace(info.Type) && !string.IsNullOrWhiteSpace(app.Name)
                ? "game" : info.Type;
            if (title is not { Length: > 0 and <= 512 } ||
                !CatalogHygiene.IsOwnedUninstalledSteamGame(id, title, type, info.ParentAppId) ||
                SteamAdapter.IsNonGameSteamEntry(id, title, null)) continue;
            var client = clientPurchases?.Contains(id) == true;
            if (!client && read.Session is null) continue;
            entries.Add(new(scope, id, title, info.SizeBytes is > 0 ? info.SizeBytes : null,
                VerifiedProvenance, "game", AccountVerified: true, ReplacedLoan: app.Grant,
                ClientVerified: client, WebSession: client ? null : read.Session));
        }
        lock (_gate)
        {
            RetryRecovery();
            if (!stillActive()) throw new SteamCommunityGames.SupersededReadException();
            var changed = false;
            read.Publish(() =>
            {
                foreach (var entry in entries) changed |= Record(entry);
            });
            FlushChanges(scope, changed);
            return _dirty ? FrozenSet<string>.Empty : entries.Select(entry => entry.AppId).ToHashSet(StringComparer.Ordinal);
        }
    }

    internal void RetireRenewedPurchases(string scope, SteamCommunityGames.LibraryRead read,
        string[] ids, Func<bool> stillActive)
    {
        lock (_gate)
        {
            RetryRecovery();
            if (!stillActive()) throw new SteamCommunityGames.SupersededReadException();
            var changed = false;
            read.Publish(() =>
            {
                foreach (var id in ids)
                {
                    var key = EntryKey(scope, id);
                    if (!_entries.TryGetValue(key, out var prior) || !prior.AccountVerified) continue;
                    NoteRetirement(prior);
                    _entries[key] = prior with { AccountVerified = false, Withdrawn = true, ReplacedLoan = null };
                    _revocationPending = changed = true;
                }
            });
            FlushChanges(scope, changed);
        }
    }

    private void NoteRetirement(CatalogEntry entry)
    {
        if (!entry.AccountVerified) return;
        var key = (entry.AccountScope, entry.AppId);
        _pendingRetirements[key] = Math.Max(_pendingRetirements.GetValueOrDefault(key), entry.ReplacedLoan ?? 0);
    }

    private static CatalogEntry VerifiedBy(CatalogEntry entry, SteamAdapter.LibraryEvidence? proof)
    {
        var client = proof is null || proof.LivePurchases?.Contains(entry.AppId) == true ||
            proof.Request is null && proof.WebPurchases?.Contains(entry.AppId) != true;
        return entry with
        {
            AccountVerified = client || proof?.Request?.Session is not null,
            ClientVerified = client,
            WebSession = client ? null : proof?.Request?.Session,
            Withdrawn = false,
        };
    }

    private bool Record(CatalogEntry entry)
    {
        var changed = _denied.GetValueOrDefault(entry.AccountScope)?.Remove(entry.AppId) == true;
        var key = EntryKey(entry.AccountScope, entry.AppId);
        if (_entries.TryGetValue(key, out var existing))
        {
            if (existing is { AccountVerified: true, ClientVerified: true, Withdrawn: false } && !entry.ClientVerified)
                entry = entry with { ClientVerified = true, WebSession = null, Title = existing.Title, SizeBytes = existing.SizeBytes };
            if (entry.SizeBytes is null && existing.SizeBytes is not null) entry = entry with { SizeBytes = existing.SizeBytes };
            if (existing is { AccountVerified: true, ReplacedLoan: { } grant } &&
                (entry.ReplacedLoan is null || entry.ReplacedLoan < grant))
                entry = entry with { ReplacedLoan = grant };
        }
        if (_pendingRetirements.TryGetValue((entry.AccountScope, entry.AppId), out var pending) &&
            pending > (entry.ReplacedLoan ?? 0))
            entry = entry with { ReplacedLoan = pending };
        if (existing == entry) return changed;
        _entries[key] = entry;
        return true;
    }

    private void FlushChanges(string scope, bool changed)
    {
        if (changed)
        {
            UpdateWithdrawals(scope);
            _dirty = true;
        }
        if (!_dirty) return;
        try
        {
            Save();
            _dirty = false;
        }
        catch (Exception ex) { AppLog.Warn("Steam ownership catalog save failed: " + ex.Message); }
    }

    internal sealed record Withdrawals(IReadOnlySet<string> Purchases, IReadOnlySet<string> Loans,
        IReadOnlySet<string> Unsubscribed)
    {
        internal static readonly Withdrawals Empty = new(FrozenSet<string>.Empty, FrozenSet<string>.Empty,
            FrozenSet<string>.Empty);

        internal bool ExplicitlyDenied(string id) =>
            Purchases.Contains(id) && Unsubscribed.Contains(id["steam:".Length..]);

        internal bool Affects(string id, bool shared) =>
            shared ? Loans.Contains(id) || ExplicitlyDenied(id) : Purchases.Contains(id);
    }

    private readonly Dictionary<string, HashSet<string>> _denied = new(StringComparer.Ordinal);
    private readonly ConcurrentDictionary<string, Withdrawals> _withdrawals = new(StringComparer.Ordinal);

    internal Withdrawals WithdrawnFor(string? scope) => string.IsNullOrWhiteSpace(scope)
        ? Withdrawals.Empty : _withdrawals.GetValueOrDefault(scope, Withdrawals.Empty);

    internal bool RecoveryBlocked => Volatile.Read(ref _recoveryBlocked);

    internal bool RecoverForScan()
    {
        if (!RecoveryBlocked) return true;
        lock (_gate)
        {
            RetryRecovery();
            return !_recoveryBlocked;
        }
    }

    internal Withdrawals BeforeClientAnswer(string scope, SteamCommunityGames.LibraryRead request)
    {
        lock (_gate)
        {
            RetryRecovery();
            request.EnsureCurrent();
            if (_recoveryBlocked) throw new SteamCommunityGames.SupersededReadException();
            return WithdrawnFor(scope);
        }
    }

    private void UpdateWithdrawals(string scope)
    {
        var known = WithdrawnFor(scope);
        var confirmed = _denied.TryGetValue(scope, out var refused)
            ? refused.ToFrozenSet(StringComparer.Ordinal) : FrozenSet<string>.Empty;
        var ids = _entries.Values.Where(entry => entry.Withdrawn && entry.AccountScope == scope)
            .Select(entry => entry.AppId).Concat(confirmed)
            .Select(id => "steam:" + id).ToFrozenSet(StringComparer.OrdinalIgnoreCase);
        if (!known.Purchases.SetEquals(ids) || !known.Unsubscribed.SetEquals(confirmed))
            _withdrawals[scope] = known with { Purchases = ids, Unsubscribed = confirmed };
    }

    internal void NoteLoanExclusions(string? scope, IReadOnlySet<string> ids, SteamCommunityGames.LibraryRead? read)
    {
        if (string.IsNullOrWhiteSpace(scope)) return;
        lock (_gate)
        {
            RetryRecovery();
            read?.EnsureCurrent();
            var known = WithdrawnFor(scope);
            if (known.Loans.Count == 0 && ids.Count == 0) return;
            var games = ids.Select(id => "steam:" + id).ToFrozenSet(StringComparer.OrdinalIgnoreCase);
            if (!known.Loans.SetEquals(games))
                _withdrawals[scope] = known with { Loans = games };
        }
    }

    internal sealed record AccountApps(string[] Candidates, HashSet<string> Verified, string[] Withdrawn)
    {
        internal IReadOnlyDictionary<string, long> ReplacedLoans { get; init; } = FrozenDictionary<string, long>.Empty;

        internal long? ReplacedThrough(string id) => ReplacedLoans.TryGetValue(id, out var grant)
            ? grant : Verified.Contains(id) ? 0 : null;
    }

    /// <summary>Old versions merged accounts during offline scans. Retain those ids only as candidates for Steam to check.</summary>
    internal AccountApps ReadAccount(string? accountScope, SteamCommunityGames.LibraryRead? read = null)
    {
        if (string.IsNullOrWhiteSpace(accountScope)) return new([], [], []);
        var session = read is null ? SteamCommunityGames.ObserveCredentials().Session : read.Session;
        read?.EnsureCurrent();
        lock (_gate)
        {
            RetryRecovery();
            if (read is not null && _recoveryBlocked) throw new SteamCommunityGames.SupersededReadException();
            var entries = _entries.Values.Where(entry =>
                string.Equals(entry.AccountScope, accountScope, StringComparison.Ordinal)).ToArray();
            var replaced = entries.Where(entry => entry.Eligible(session) && entry.ReplacedLoan.HasValue)
                .ToDictionary(entry => entry.AppId, entry => entry.ReplacedLoan!.Value, StringComparer.Ordinal);
            foreach (var (key, grant) in _pendingRetirements)
                if (key.Scope == accountScope) replaced[key.Id] = Math.Max(replaced.GetValueOrDefault(key.Id), grant);
            return new(entries.Select(entry => entry.AppId).ToArray(),
                entries.Where(entry => entry.Eligible(session)).Select(entry => entry.AppId).ToHashSet(StringComparer.Ordinal),
                entries.Where(entry => entry.Withdrawn).Select(entry => entry.AppId)
                    .Union(WithdrawnFor(accountScope).Unsubscribed, StringComparer.Ordinal).ToArray())
            {
                ReplacedLoans = replaced,
            };
        }
    }

    /// <summary>
    /// Return verified titles absent from the current scan, optionally
    /// intersected with a current authoritative Steam ownership snapshot. A
    /// verified empty set therefore removes stale/refunded install claims while
    /// a null set preserves the offline-safe historical behavior.
    /// </summary>
    internal IReadOnlyList<GameEntry> RestoreMissing(
        string accountScope,
        IEnumerable<GameEntry> currentGames,
        IReadOnlySet<string>? authoritativeOwnedAppIds,
        IReadOnlyDictionary<string, Adapters.SteamAppInfoNames.Entry>? appInfo = null,
        Adapters.SteamAdapter.LibraryEvidence? evidence = null)
    {
        ArgumentNullException.ThrowIfNull(currentGames);
        if (string.IsNullOrWhiteSpace(accountScope)) return Array.Empty<GameEntry>();
        var session = SteamCommunityGames.ObserveCredentials().Session;
        lock (_gate)
        {
            RetryRecovery();
            var present = currentGames
                .Select(game => game.Id)
                .ToHashSet(StringComparer.OrdinalIgnoreCase);
            return _entries.Values
                .Where(entry => string.Equals(entry.AccountScope, accountScope, StringComparison.Ordinal))
                .Where(entry => authoritativeOwnedAppIds?.Contains(entry.AppId) != false)
                .Where(entry => entry.Eligible(session) || authoritativeOwnedAppIds is not null &&
                    (evidence is null ? !entry.Withdrawn : evidence.AccountScope == accountScope &&
                        evidence.Request is not { IsCurrent: false } && evidence.ConfirmsPurchase(entry.AppId)))
                .Where(entry => !present.Contains("steam:" + entry.AppId))
                .OrderBy(entry => entry.Title, StringComparer.OrdinalIgnoreCase)
                .Select(entry => ToUninstalledGame(entry, appInfo))
                .ToList();
        }
    }

    /// <summary>
    /// Permanently remove cached ownership proof that a verified Steam ownership
    /// snapshot says this account no longer owns. This prevents a refunded title
    /// from returning as installable after a later offline refresh.
    /// </summary>
    internal void PruneToAuthoritative(string accountScope, IReadOnlySet<string> authoritativeOwnedAppIds,
        Adapters.SteamAdapter.LibraryEvidence? evidence = null)
    {
        ArgumentNullException.ThrowIfNull(authoritativeOwnedAppIds);
        if (string.IsNullOrWhiteSpace(accountScope)) return;

        var owned = authoritativeOwnedAppIds.ToHashSet(StringComparer.OrdinalIgnoreCase);
        var pending = evidence?.Request is null ? null : SteamFamilyShares.PendingGrants(accountScope, evidence.Request);
        lock (_gate)
        {
            RetryRecovery();
            if (evidence is not null && (evidence.AccountScope != accountScope || evidence.Request is { IsCurrent: false })) return;
            bool MayRemove(CatalogEntry entry) =>
                evidence is null || evidence.Excludes(entry.AppId) ||
                evidence.FamilyGrants?.ContainsKey(entry.AppId) == true || entry.Eligible(evidence.Request?.Session);
            var removed = _entries
                .Where(pair => string.Equals(pair.Value.AccountScope, accountScope, StringComparison.Ordinal) &&
                               pair.Value.AccountVerified && !owned.Contains(pair.Value.AppId) &&
                               MayRemove(pair.Value) && pending?.Contains(pair.Value.AppId) != true)
                .Select(pair => pair.Key)
                .ToList();
            var confirmed = _entries.Values
                .Where(entry => entry.AccountScope == accountScope && owned.Contains(entry.AppId) &&
                    evidence?.ConfirmsPurchase(entry.AppId) != false &&
                    (!entry.AccountVerified || !entry.ClientVerified &&
                        (entry.WebSession != evidence?.Request?.Session || evidence?.LivePurchases?.Contains(entry.AppId) == true ||
                            evidence?.Request is null)))
                .ToArray();
            var changed = false;
            foreach (var prior in confirmed)
            {
                var entry = VerifiedBy(prior, evidence);
                if (!entry.AccountVerified) continue;
                if (evidence?.PurchasedGrants?.TryGetValue(entry.AppId, out var grant) == true)
                    entry = entry with { ReplacedLoan = grant };
                changed |= Record(entry);
            }
            if (!changed && removed.Count == 0) return;
            foreach (var key in removed)
            {
                NoteRetirement(_entries[key]);
                _entries.Remove(key);
            }
            UpdateWithdrawals(accountScope);
            SaveRevocation();
        }
    }

    internal void WithdrawSubscriptions(string accountScope, IReadOnlySet<string> excluded,
        IReadOnlySet<string>? purchases, SteamCommunityGames.LibraryRead? request,
        SteamClientIpc.OwnedAnswer? client = null)
    {
        if (string.IsNullOrWhiteSpace(accountScope)) return;
        lock (_gate)
        {
            RetryRecovery();
            request?.EnsureCurrent();
            var denied = _denied.GetValueOrDefault(accountScope);
            if (excluded.Count == 0 && denied is not { Count: > 0 }) return;
            denied ??= _denied[accountScope] = new(StringComparer.Ordinal);
            bool Purchased(string id) => client?.Owned.Contains(id) == true ||
                purchases?.Contains(id) == true && request?.StaleWebClaims?.Contains(id) != true;
            bool Borrowed(string id) => request?.ConfirmsLoan(id) == true;
            var changed = denied.RemoveWhere(id => Purchased(id) || Borrowed(id) ||
                client?.SubscribedWithoutPurchase.Contains(id) == true) > 0;
            foreach (var id in excluded)
            {
                if (!IsValidAppId(id) || Purchased(id)) continue;
                if (!Borrowed(id)) changed |= denied.Add(id);
                var key = EntryKey(accountScope, id);
                if (!_entries.TryGetValue(key, out var kept) || kept.Withdrawn) continue;
                NoteRetirement(kept);
                _entries[key] = kept with { AccountVerified = false, Withdrawn = true };
                changed = true;
            }
            if (!changed && !_revocationPending) return;
            UpdateWithdrawals(accountScope);
            SaveRevocation();
        }
    }

    internal void WithdrawVerification(string accountScope, string appId) =>
        WithdrawSubscriptions(accountScope, new HashSet<string>(StringComparer.Ordinal) { appId }, null, null);

    private void SaveRevocation()
    {
        _revocationPending = _dirty = true;
        try
        {
            // Revocation must update both recovery copies. Keeping the
            // previous owned set in .bak could resurrect a refunded title
            // after unrelated primary-file corruption.
            Save(replaceBackupWithCurrent: true);
            _dirty = false;
        }
        catch (Exception ex) { AppLog.Warn("Steam ownership catalog prune failed: " + ex.Message); }
    }

    private void Load()
    {
        lock (FileGate)
        {
            if (File.Exists(_recoveryPath))
            {
                if (!TryRead(_recoveryPath, out var pending))
                {
                    _recoveryBlocked = true;
                    AppLog.Warn("Pending Steam ownership recovery cannot be read. Offline proof is unavailable.");
                    return;
                }
                ReplaceEntries(pending);
                SaveRevocation();
                return;
            }
            if (TryRead(_path, out var primary))
            {
                ReplaceEntries(primary);
                _primaryHealthy = true;
                return;
            }

            if (File.Exists(_path))
            {
                try { File.Copy(_path, _path + ".corrupt", overwrite: true); }
                catch (Exception ex) { AppLog.Debug("Steam ownership quarantine: " + ex.Message); }
            }

            if (TryRead(_backupPath, out var backup))
            {
                ReplaceEntries(backup);
                AppLog.Warn("Steam ownership catalog recovered from backup.");
                _dirty = true;
                try
                {
                    Save();
                    _dirty = false;
                }
                catch (Exception ex)
                {
                    AppLog.Warn("Steam ownership catalog primary repair failed: " + ex.Message);
                }
            }
        }
    }

    private void RetryRecovery()
    {
        if (!_recoveryBlocked) return;
        lock (FileGate)
        {
            if (!TryRead(File.Exists(_recoveryPath) ? _recoveryPath : _path, out var recovered)) return;
            var updates = _entries.Values.ToArray();
            var exclusions = _denied.ToArray();
            ReplaceEntries(recovered);
            foreach (var entry in updates)
            {
                if (entry.Withdrawn) _entries[EntryKey(entry.AccountScope, entry.AppId)] = entry;
                else Record(entry);
            }
            foreach (var (scope, ids) in exclusions)
            {
                if (!_denied.TryGetValue(scope, out var denied)) _denied[scope] = denied = new(StringComparer.Ordinal);
                denied.UnionWith(ids);
                foreach (var id in ids)
                {
                    var key = EntryKey(scope, id);
                    if (_entries.TryGetValue(key, out var kept))
                        _entries[key] = kept with { AccountVerified = false, Withdrawn = true };
                }
            }
            foreach (var scope in updates.Select(entry => entry.AccountScope).Concat(exclusions.Select(pair => pair.Key)).Distinct())
                UpdateWithdrawals(scope);
            Volatile.Write(ref _recoveryBlocked, false);
            SaveRevocation();
        }
    }

    private bool TryRead(string path, out CatalogDocument loaded)
    {
        loaded = null!;
        if (!File.Exists(path)) return false;
        try
        {
            var document = JsonSerializer.Deserialize<CatalogDocument>(
                File.ReadAllText(path),
                JsonOptions);
            if (document?.Version != CurrentVersion || document.Games is null ||
                document.Games.Any(entry => entry is null || !IsValidEntry(entry)) ||
                document.Denied?.Any(pair => string.IsNullOrWhiteSpace(pair.Key) || pair.Key.Length > 128 ||
                    pair.Value is null || pair.Value.Any(id => !IsValidAppId(id))) == true)
                return false;
            loaded = document;
            return true;
        }
        catch (Exception ex)
        {
            AppLog.Debug("Steam ownership catalog read: " + ex.Message);
            return false;
        }
    }

    private void ReplaceEntries(CatalogDocument document)
    {
        _entries.Clear();
        _denied.Clear();
        if (document.Denied is not null)
            foreach (var (scope, ids) in document.Denied)
                _denied[scope] = ids.ToHashSet(StringComparer.Ordinal);
        foreach (var entry in document.Games!)
        {
            var excluded = entry.Withdrawn || _denied.GetValueOrDefault(entry.AccountScope)?.Contains(entry.AppId) == true;
            _entries[EntryKey(entry.AccountScope, entry.AppId)] = excluded
                ? entry with { AccountVerified = false, Withdrawn = true } : entry;
        }
        foreach (var scope in _entries.Values.Where(entry => entry.Withdrawn)
                     .Select(entry => entry.AccountScope).Concat(_denied.Keys).Distinct(StringComparer.Ordinal))
            UpdateWithdrawals(scope);
    }

    private void Save(bool replaceBackupWithCurrent = false)
    {
        lock (FileGate)
        {
            if (_recoveryBlocked) throw new IOException("Pending ownership recovery must finish first.");
            var directory = Path.GetDirectoryName(_path);
            if (!string.IsNullOrWhiteSpace(directory))
                Directory.CreateDirectory(directory);

            var document = new CatalogDocument
            {
                Version = CurrentVersion,
                Denied = _denied.Where(pair => pair.Value.Count > 0).ToDictionary(pair => pair.Key,
                    pair => pair.Value.Order(StringComparer.Ordinal).ToArray(), StringComparer.Ordinal),
                Games = _entries.Values
                    .OrderBy(entry => entry.Title, StringComparer.OrdinalIgnoreCase)
                    .ThenBy(entry => entry.AppId, StringComparer.Ordinal)
                    .ToList(),
            };
            var temp = _path + ".tmp";
            try
            {
                File.WriteAllText(temp, JsonSerializer.Serialize(document, JsonOptions));
                if (replaceBackupWithCurrent || _revocationPending || File.Exists(_recoveryPath))
                {
                    // The pending document wins on restart until both copies agree.
                    // Keep it intact if the primary or the backup is locked, so a
                    // damaged primary cannot revive a withdrawn license from .bak.
                    File.Move(temp, _recoveryPath, overwrite: true);
                    File.Copy(_recoveryPath, temp);
                    File.Move(temp, _path, overwrite: true);
                    _primaryHealthy = true;
                    File.Move(_recoveryPath, _backupPath, overwrite: true);
                }
                else
                {
                    if (_primaryHealthy && TryRead(_path, out _))
                        File.Copy(_path, _backupPath, overwrite: true);
                    File.Move(temp, _path, overwrite: true);
                    _primaryHealthy = true;
                    if (!TryRead(_backupPath, out _)) File.Copy(_path, _backupPath, overwrite: true);
                }
                _revocationPending = false;
                _pendingRetirements.Clear();
            }
            finally
            {
                try { if (File.Exists(temp)) DeletionGate.DeleteFile(temp); } catch { /* best effort */ }
            }
        }
    }

    private static bool TryCreateEntry(
        string accountScope,
        GameEntry game,
        IReadOnlySet<string> authoritativeOwnedAppIds,
        out CatalogEntry entry)
    {
        entry = default!;
        // Installed rows and owned-but-uninstalled rows both qualify; the
        // authoritative snapshot check below is the ownership proof. Family
        // shares are someone else's license and are never remembered.
        if (game.Store != StoreKind.Steam || game.FamilyShared || (!game.Installed && !game.Owned))
            return false;
        var appId = (game.LaunchTarget ?? "").Trim();
        if (!IsValidAppId(appId) ||
            !string.Equals(game.Id, "steam:" + appId, StringComparison.OrdinalIgnoreCase) ||
            !authoritativeOwnedAppIds.Contains(appId))
            return false;
        var title = (game.Title ?? "").Trim();
        if (title.Length is 0 or > 512) return false;
        entry = new CatalogEntry(accountScope, appId, title, game.SizeBytes, VerifiedProvenance,
            string.IsNullOrWhiteSpace(game.SteamAppType) ? null : game.SteamAppType.Trim(), AccountVerified: true);
        return true;
    }

    private static bool IsValidEntry(CatalogEntry entry) =>
        !string.IsNullOrWhiteSpace(entry.AccountScope) && entry.AccountScope.Length <= 128 &&
        IsValidAppId(entry.AppId) &&
        entry.ReplacedLoan is null or (>= 0 and < long.MaxValue) &&
        !string.IsNullOrWhiteSpace(entry.Title) &&
        entry.Title.Length <= 512 &&
        string.Equals(entry.Provenance, VerifiedProvenance, StringComparison.Ordinal);

    private static bool IsValidAppId(string appId) => SteamProtocol.IsValidAppId(appId);

    /// <remarks>
    /// Current appinfo wins over the stored type: entries written before the
    /// games-only rule may be tools, soundtracks or companion apps, and
    /// <see cref="CatalogHygiene.KeepLibraryEntry"/> needs the real type and
    /// parent to keep them off the owned-not-installed shelf.
    /// </remarks>
    private static GameEntry ToUninstalledGame(
        CatalogEntry entry,
        IReadOnlyDictionary<string, Adapters.SteamAppInfoNames.Entry>? appInfo)
    {
        Adapters.SteamAppInfoNames.Entry info = default;
        var known = appInfo is not null && appInfo.TryGetValue(entry.AppId, out info);
        return ToUninstalledGame(
            entry,
            known && !string.IsNullOrWhiteSpace(info.Type) ? info.Type : null,
            known && !string.IsNullOrWhiteSpace(info.ParentAppId) ? info.ParentAppId : null);
    }

    private static GameEntry ToUninstalledGame(CatalogEntry entry, string? currentType, string? parentAppId) => new()
    {
        Id = "steam:" + entry.AppId,
        Title = entry.Title,
        Store = StoreKind.Steam,
        Installed = false,
        Owned = true,
        EntitlementState = EntitlementState.Owned,
        CanInstall = true,
        UpdateAvailable = false,
        Path = null,
        CoverUrl = "https://cdn.cloudflare.steamstatic.com/steam/apps/" + entry.AppId + "/library_600x900_2x.jpg",
        CoverSource = "steam",
        SizeBytes = entry.SizeBytes,
        Status = "Not installed",
        Deps = new[] { "Steam client" },
        LaunchNote = "Ownership was last verified through Steam for this account. Installs through Steam.",
        LaunchTarget = entry.AppId,
        ParentAppId = parentAppId,
        // Entries written before the type was stored were installed games.
        SteamAppType = currentType ?? entry.SteamAppType ?? "game",
    };

    private sealed class CatalogDocument
    {
        public int Version { get; init; }
        public List<CatalogEntry>? Games { get; init; }
        public Dictionary<string, string[]>? Denied { get; init; }
    }

    private static string EntryKey(string accountScope, string appId) => accountScope + "\0" + appId;

    private sealed record CatalogEntry(
        string AccountScope,
        string AppId,
        string Title,
        long? SizeBytes,
        string Provenance,
        string? SteamAppType = null,
        bool AccountVerified = false,
        bool Withdrawn = false,
        [property: System.Text.Json.Serialization.JsonIgnore(Condition = System.Text.Json.Serialization.JsonIgnoreCondition.WhenWritingNull)]
        long? ReplacedLoan = null,
        bool ClientVerified = false,
        Guid? WebSession = null)
    {
        internal bool Eligible(Guid? session) => AccountVerified && !Withdrawn &&
            (ClientVerified || WebSession is not null && WebSession == session);
    }
}
