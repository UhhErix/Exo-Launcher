using System.Text.Json;
using ExoLauncher.Adapters.Cli;
using ExoLauncher.Services;
using SharedApp = ExoLauncher.Adapters.SteamFamilyLibrary.SharedApp;

namespace ExoLauncher.Adapters;

/// <summary>
/// The games a Steam account's family shares with it, as Steam's family service or the running client last listed
/// them, kept per account (<c>steam-family.json</c>: each game's id, name and owners' account ids). Exo closes an idle
/// Steam and the family service needs a sign-in: without this, every family game left the library until Steam ran again
/// (107 of 217 games). Written only from an answer that can see the whole family (<see cref="SteamFamilyLibrary.Resolve"/>);
/// read while none can. A share someone stops is dropped at the next answer, and a game bought since counts as the
/// account's own. The file written before 3.26.0 (ids only) still reads.
/// </summary>
internal static class SteamFamilyShares
{
    internal static string FilePath { get; set; } = Path.Combine(PathHelper.AppDataDir, "steam-family.json");

    private static readonly object Gate = new();
    private sealed record LoanChange(bool Denied, SharedApp? Loan);
    private static readonly Dictionary<(string Path, string Scope), Dictionary<string, LoanChange>> PendingChanges = new();

    private sealed record Kept(string? Name, string[]? Owners, long? Grant, Guid? Session);
    private sealed record Account(Dictionary<string, SharedApp> Apps, HashSet<string> Denied, HashSet<string> Inferred);
    private const string InferredKey = "$inferred";
    private const string DeniedKey = "$denied";

    /// <summary>
    /// The current family list for <paramref name="scope"/> (empty when the account left its family), the account that
    /// started the scan. <paramref name="activeScope"/> is Steam's signed-in account as it is now, read just before the
    /// write: when someone else signed in meanwhile, the list (the first account's) is not kept, so it can never be
    /// read back as the second account's family. False when nothing was written for that reason or no scope is known.
    /// </summary>
    internal static bool Remember(string? scope, IReadOnlyDictionary<string, SharedApp> apps, Func<string?> activeScope,
        IReadOnlySet<string>? denied = null, IReadOnlySet<string>? inferred = null,
        SteamCommunityGames.LibraryRead? read = null, IReadOnlySet<string>? previousDenials = null)
    {
        if (string.IsNullOrWhiteSpace(scope)) return false;
        var session = read is null ? SteamCommunityGames.ObserveCredentials().Session : read.Session;
        if (session is null)
        {
            if (read is not null && denied is { Count: > 0 }) DiscardExcludedLoans(scope, denied, activeScope, read);
            return false;
        }
        if (apps.Count > 0)
        {
            if (apps.Values.Any(app => app.LibrarySession is { } owner && owner != session))
                return false;
            apps = apps.ToDictionary(pair => pair.Key, pair => pair.Value with { LibrarySession = session }, StringComparer.Ordinal);
        }
        lock (Gate)
        {
            read?.EnsureCurrent();
            if (!IsActive(scope, activeScope)) return false;
            var key = (FilePath, scope);
            if (read is not null && denied is not null &&
                (apps.Count > 0 || denied.Count > 0 || previousDenials?.Count > 0 || PendingChanges.ContainsKey(key)))
            {
                var changes = denied.ToDictionary(id => id, _ => new LoanChange(true, null), StringComparer.Ordinal);
                void Reconcile(string id)
                {
                    if (!denied.Contains(id)) changes[id] = new(false, apps.GetValueOrDefault(id));
                }
                foreach (var id in apps.Keys) Reconcile(id);
                if (previousDenials is not null)
                    foreach (var id in previousDenials) Reconcile(id);
                if (PendingChanges.TryGetValue(key, out var prior))
                    foreach (var id in prior.Keys) Reconcile(id);
                read.Publish(() => PendingChanges[key] = changes);
            }
            using var writer = TryLockWriter(scope, activeScope, read);
            if (writer is null) return false;
            read?.EnsureCurrent();
            var all = Read(out var available, out var original);
            if (!available) return false;
            all.TryGetValue(scope, out var kept);
            var exclusions = (denied ?? kept?.Denied)?.ToHashSet(StringComparer.Ordinal) ?? [];
            exclusions.ExceptWith(apps.Keys);
            var hints = (inferred ?? kept?.Inferred)?.ToHashSet(StringComparer.Ordinal) ?? [];
            hints.ExceptWith(exclusions);
            hints.ExceptWith(apps.Keys);
            if (kept is not null && Same(kept.Apps, apps) && kept.Denied.SetEquals(exclusions) && kept.Inferred.SetEquals(hints))
            {
                PendingChanges.Remove(key);
                return true;
            }
            var updated = new Account(apps.ToDictionary(p => p.Key, p => p.Value, StringComparer.Ordinal), exclusions, hints);
            if (!Persist(scope, updated, original, activeScope, read)) return false;
            PendingChanges.Remove(key);
            return true;
        }
    }

    private static FileStream? TryLockWriter(string scope, Func<string?> activeScope, SteamCommunityGames.LibraryRead? read)
    {
        for (var delay = 10; ; delay *= 2)
        {
            read?.EnsureCurrent();
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(FilePath)!);
                return new FileStream(FilePath + ".writer.lock", FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None);
            }
            catch (IOException ex) when ((ex.HResult & 0xffff) is 32 or 33 && delay <= 160)
            {
                Thread.Sleep(delay);
                if (!IsActive(scope, activeScope)) return null;
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
                return null;
            }
        }
    }

    private static bool IsActive(string scope, Func<string?> activeScope)
    {
        try { return string.Equals(scope, activeScope(), StringComparison.Ordinal); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException)
        {
            return false;
        }
    }

    private static bool MatchesSource(byte[] original)
    {
        using var source = new FileStream(FilePath, FileMode.Open, FileAccess.Read, FileShare.Read);
        if (source.Length != original.Length) return false;
        var bytes = new byte[original.Length];
        source.ReadExactly(bytes);
        return original.AsSpan().SequenceEqual(bytes);
    }

    private static bool Persist(string scope, Account updated, byte[]? original, Func<string?> activeScope,
        SteamCommunityGames.LibraryRead? read)
    {
        var temp = FilePath + "." + Guid.NewGuid().ToString("N") + ".tmp";
        try
        {
            read?.EnsureCurrent();
            var json = original is null ? new Dictionary<string, JsonElement>(StringComparer.Ordinal)
                : JsonSerializer.Deserialize<Dictionary<string, JsonElement>>(JsonBody(original).Span)!;
            json[scope] = JsonSerializer.SerializeToElement(Encode(updated), SaveJsonOpts);
            Directory.CreateDirectory(Path.GetDirectoryName(FilePath)!);
            File.WriteAllBytes(temp, JsonSerializer.SerializeToUtf8Bytes(json, SaveJsonOpts));
            if (!IsActive(scope, activeScope)) return false;
            if (original is not null && !MatchesSource(original)) return false;
            void Promote() => File.Move(temp, FilePath, overwrite: original is not null);
            if (read is null) Promote();
            else read.Publish(Promote);
            return true;
        }
        catch (SteamCommunityGames.SupersededReadException) { throw; }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException)
        {
            AppLog.Debug("Steam family shares not saved: " + ex.GetType().Name);
            return false;
        }
        finally
        {
            try { if (File.Exists(temp)) DeletionGate.DeleteFile(temp); } catch { }
        }
    }

    private static readonly JsonSerializerOptions SaveJsonOpts = new()
    {
        DefaultIgnoreCondition = System.Text.Json.Serialization.JsonIgnoreCondition.WhenWritingNull,
    };

    /// <summary>The family list last kept for <paramref name="scope"/>, or null when none ever was.</summary>
    internal static IReadOnlyDictionary<string, SharedApp>? Recall(string? scope) => Recall(scope, out _);

    internal static IReadOnlyDictionary<string, SharedApp>? Recall(string? scope, out IReadOnlySet<string> denied) =>
        Recall(scope, out denied, out _);

    internal static IReadOnlyDictionary<string, SharedApp>? Recall(string? scope, out IReadOnlySet<string> denied,
        out IReadOnlySet<string> inferred, SteamCommunityGames.LibraryRead? read = null)
    {
        inferred = denied = System.Collections.Frozen.FrozenSet<string>.Empty;
        if (string.IsNullOrWhiteSpace(scope)) return null;
        var session = read is null ? SteamCommunityGames.ObserveCredentials().Session : read.Session;
        lock (Gate)
        {
            read?.EnsureCurrent();
            var kept = Read().GetValueOrDefault(scope);
            if (PendingChanges.TryGetValue((FilePath, scope), out var pending))
            {
                kept ??= new(new(StringComparer.Ordinal), new(StringComparer.Ordinal), new(StringComparer.Ordinal));
                ApplyChanges(kept, pending, session);
            }
            if (kept is null) return null;
            foreach (var (id, app) in kept.Apps.ToArray())
            {
                if (session is not null && (app.LibrarySession == session ||
                    app.LibrarySession is null && read is null && session == Guid.Empty)) continue;
                kept.Apps.Remove(id);
                if (app.LibrarySession is null) kept.Inferred.Add(id);
            }
            denied = kept.Denied;
            inferred = kept.Inferred;
            return kept.Apps;
        }
    }

    internal static bool DiscardExcludedLoans(string scope, IReadOnlySet<string> excluded,
        Func<string?> activeScope, SteamCommunityGames.LibraryRead read)
    {
        if (excluded.Count == 0) return true;
        lock (Gate)
        {
            read.EnsureCurrent();
            if (PendingChanges.TryGetValue((FilePath, scope), out var pending) && excluded.Overlaps(pending.Keys))
            {
                if (!IsActive(scope, activeScope)) return false;
                var retired = pending.Keys.Where(excluded.Contains).ToArray();
                read.Publish(() =>
                {
                    foreach (var id in retired) pending[id] = new(true, null);
                });
            }
            using var writer = TryLockWriter(scope, activeScope, read);
            if (writer is null) return false;
            read.EnsureCurrent();
            var all = Read(out var available, out var original);
            if (!available) return false;
            if (!all.TryGetValue(scope, out var kept)) return true;
            var removed = kept.Apps.Keys.Concat(kept.Inferred).Where(excluded.Contains).ToArray();
            if (removed.Length == 0) return true;
            Exclude(kept, removed);
            return Persist(scope, kept, original, activeScope, read);
        }
    }

    private static void Exclude(Account kept, IEnumerable<string> excluded)
    {
        foreach (var id in excluded)
        {
            kept.Apps.Remove(id);
            kept.Inferred.Remove(id);
            kept.Denied.Add(id);
        }
    }

    private static void ApplyChanges(Account kept, Dictionary<string, LoanChange> changes, Guid? session)
    {
        foreach (var (id, change) in changes)
        {
            if (change.Loan is { } loan && (session is null || loan.LibrarySession != session)) continue;
            kept.Inferred.Remove(id);
            if (change.Denied) kept.Denied.Add(id);
            else kept.Denied.Remove(id);
            if (change.Loan is { } current) kept.Apps[id] = current;
            else kept.Apps.Remove(id);
        }
    }

    internal static IReadOnlySet<string>? PendingGrants(string scope, SteamCommunityGames.LibraryRead read)
    {
        lock (Gate)
        {
            if (!PendingChanges.TryGetValue((FilePath, scope), out var pending)) return null;
            return pending.Where(item => item.Value.Loan?.LibrarySession is { } owner && owner == read.Session)
                .Select(item => item.Key).ToHashSet(StringComparer.Ordinal);
        }
    }

    private static void RetryChanges(string scope, Func<string?> activeScope, SteamCommunityGames.LibraryRead? read,
        string[] purchasedLoans)
    {
        lock (Gate)
        {
            var key = (FilePath, scope);
            var pending = PendingChanges.GetValueOrDefault(key);
            if (pending is null && purchasedLoans.Length == 0 || !IsActive(scope, activeScope)) return;
            if (purchasedLoans.Length > 0)
            {
                pending ??= new(StringComparer.Ordinal);
                void Retire()
                {
                    foreach (var id in purchasedLoans) pending[id] = new(false, null);
                    PendingChanges[key] = pending;
                }
                if (read is null) Retire();
                else read.Publish(Retire);
            }
            if (pending is null) return;
            var current = pending.Where(pair => pair.Value.Loan is null ||
                    pair.Value.Loan.LibrarySession is { } owner && owner == read?.Session)
                .ToDictionary(pair => pair.Key, pair => pair.Value, StringComparer.Ordinal);
            if (current.Count == 0) return;
            using var writer = TryLockWriter(scope, activeScope, read);
            if (writer is null) return;
            read?.EnsureCurrent();
            var all = Read(out var available, out var original);
            if (!available) return;
            var kept = all.GetValueOrDefault(scope) ??
                new Account(new(StringComparer.Ordinal), new(StringComparer.Ordinal), new(StringComparer.Ordinal));
            ApplyChanges(kept, current, read?.Session);
            if (!Persist(scope, kept, original, activeScope, read)) return;
            foreach (var id in current.Keys) pending.Remove(id);
            if (pending.Count == 0) PendingChanges.Remove(key);
        }
    }

    internal static (HashSet<string> Inferred, IReadOnlyDictionary<string, SharedApp> SavedApps) SaveResolution(
        SteamCommunityGames.LibraryRead? read, string? scope, Func<string?> activeScope,
        SteamFamilyLibrary.Resolved family, IReadOnlySet<string> previousDenials, IReadOnlySet<string> revoked,
        IReadOnlySet<string> previousHints, IReadOnlySet<string>? accountOwned,
        SteamOwnershipCatalog? catalog = null, IReadOnlyDictionary<string, SteamAppInfoNames.Entry>? metadata = null,
        IReadOnlySet<string>? clientPurchases = null)
    {
        read?.EnsureCurrent();
        var purchased = family.PurchasedLoans.Select(app => app.AppId).ToArray();
        Dictionary<string, SharedApp>? fallback = null;
        Dictionary<string, SharedApp> Writable() => fallback ??= new(family.Apps, StringComparer.Ordinal);
        foreach (var kept in family.RetainedLoans) Writable()[kept.AppId] = kept;
        if ((purchased.Length != 0 || family.RenewedLoans.Length != 0) && catalog is not null)
        {
            if (read is null || string.IsNullOrWhiteSpace(scope) ||
                !ulong.TryParse(read.SteamId64, System.Globalization.NumberStyles.None,
                    System.Globalization.CultureInfo.InvariantCulture, out var steamId) ||
                SteamFamilyLibrary.AccountIdOf(steamId) is not { } account ||
                SteamPlaytime.HashAccountId(account) != scope ||
                purchased.Length > 0 && accountOwned?.IsSupersetOf(purchased) != true ||
                read.StaleWebClaims?.Overlaps(purchased) == true)
                throw new SteamCommunityGames.SupersededReadException();

            if (purchased.Length > 0)
            {
                var durable = catalog.RememberPurchasedLoans(scope, read, family, metadata,
                    () => IsActive(scope, activeScope), clientPurchases);
                foreach (var app in family.PurchasedLoans)
                    if (!durable.Contains(app.AppId)) Writable()[app.AppId] = app;
                purchased = purchased.Where(durable.Contains).ToArray();
            }
        }
        var toKeep = fallback ?? family.Apps;
        var inferred = previousHints.ToHashSet(StringComparer.Ordinal);
        inferred.ExceptWith(revoked);
        inferred.ExceptWith(family.AppIds);
        if (accountOwned is not null) inferred.ExceptWith(accountOwned);
        if (family.Remember || family.RenewedLoans.Length != 0 || !revoked.SetEquals(previousDenials) || !inferred.SetEquals(previousHints))
        {
            var affected = purchased.Length == 0 && family.RenewedLoans.Length == 0 ? previousDenials :
                previousDenials.Concat(purchased).Concat(family.RenewedLoans).ToHashSet(StringComparer.Ordinal);
            var saved = Remember(scope, toKeep, activeScope, revoked, inferred, read, affected);
            if (saved && family.RenewedLoans.Length != 0 && catalog is not null && read is not null && scope is not null)
                catalog.RetireRenewedPurchases(scope, read, family.RenewedLoans, () => IsActive(scope, activeScope));
        }
        else if (!string.IsNullOrWhiteSpace(scope)) RetryChanges(scope, activeScope, read, purchased);
        return (inferred, toKeep);
    }

    internal static HashSet<string> Revocations(
        IReadOnlySet<string> previous, IReadOnlyDictionary<string, SharedApp>? remembered,
        IEnumerable<string> installed, SteamAdapter.ClientRead? client,
        IReadOnlySet<string>? purchased, SteamFamilyLibrary.Shares? service, IReadOnlySet<string>? verified = null)
    {
        var denied = previous.ToHashSet(StringComparer.Ordinal);
        if (remembered is not null)
            foreach (var id in remembered.Keys)
                if (client?.Unsubscribed.Contains(id) == true || service is not null && !service.Apps.ContainsKey(id))
                    denied.Add(id);
        if (service is not null || client is { Online: true })
            foreach (var id in installed)
                if (SteamProtocol.IsValidAppId(id) && (client?.Unsubscribed.Contains(id) == true ||
                    service is not null && !service.Apps.ContainsKey(id) && verified?.Contains(id) != true))
                    denied.Add(id);
        if (client is { Online: true })
        {
            denied.ExceptWith(client.Answer.Owned);
            if (service is null) denied.ExceptWith(client.Answer.SubscribedWithoutPurchase);
        }
        if (purchased is not null) denied.ExceptWith(purchased);
        if (service is not null) denied.ExceptWith(service.Apps.Keys);
        return denied;
    }

    private static Dictionary<string, object> Encode(Account account)
    {
        var values = new Dictionary<string, object>(StringComparer.Ordinal);
        foreach (var (id, app) in account.Apps.OrderBy(pair => pair.Key, StringComparer.Ordinal))
            values[id] = new Kept(app.Name, app.OwnerAccountIds.Count == 0 ? null : app.OwnerAccountIds.ToArray(),
                app.Grant == 0 ? null : app.Grant, app.LibrarySession);
        if (account.Denied.Count > 0) values[DeniedKey] = account.Denied.Order(StringComparer.Ordinal).ToArray();
        if (account.Inferred.Count > 0) values[InferredKey] = account.Inferred.Order(StringComparer.Ordinal).ToArray();
        return values;
    }

    private static bool Same(Dictionary<string, SharedApp> kept, IReadOnlyDictionary<string, SharedApp> apps) =>
        kept.Count == apps.Count && apps.All(p => kept.TryGetValue(p.Key, out var k) &&
            k.Name == p.Value.Name && k.Grant == p.Value.Grant && k.LibrarySession == p.Value.LibrarySession &&
            k.OwnerAccountIds.SequenceEqual(p.Value.OwnerAccountIds));

    private static ReadOnlyMemory<byte> JsonBody(byte[] bytes) =>
        bytes.AsSpan().StartsWith(System.Text.Encoding.UTF8.Preamble) ? bytes.AsMemory(3) : bytes;

    private static Dictionary<string, Account> Read() => Read(out _, out _);

    private static Dictionary<string, Account> Read(out bool available, out byte[]? original)
    {
        available = true;
        original = null;
        var all = new Dictionary<string, Account>(StringComparer.Ordinal);
        try
        {
            original = File.ReadAllBytes(FilePath);
            using var doc = JsonDocument.Parse(JsonBody(original));
            if (doc.RootElement.ValueKind != JsonValueKind.Object)
            {
                available = false;
                return all;
            }
            foreach (var scope in doc.RootElement.EnumerateObject())
            {
                if (all.ContainsKey(scope.Name)) available = false;
                var apps = new Dictionary<string, SharedApp>(StringComparer.Ordinal);
                var denied = new HashSet<string>(StringComparer.Ordinal);
                var inferred = new HashSet<string>(StringComparer.Ordinal);
                if (scope.Value.ValueKind == JsonValueKind.Array)
                {
                    // Before 3.26.0: the ids alone.
                    foreach (var id in scope.Value.EnumerateArray())
                        if (id.ValueKind == JsonValueKind.String && id.GetString() is { } text && SteamProtocol.IsValidAppId(text))
                            apps[text] = new SharedApp(text, null, []);
                }
                else if (scope.Value.ValueKind == JsonValueKind.Object)
                {
                    ReadIds(DeniedKey, denied);
                    ReadIds(InferredKey, inferred);
                    void ReadIds(string key, HashSet<string> target)
                    {
                        if (!scope.Value.TryGetProperty(key, out var ids) || ids.ValueKind != JsonValueKind.Array) return;
                        foreach (var id in ids.EnumerateArray())
                            if (id.ValueKind == JsonValueKind.String && id.GetString() is { } text && SteamProtocol.IsValidAppId(text))
                                target.Add(text);
                    }
                    foreach (var app in scope.Value.EnumerateObject())
                    {
                        if (!SteamProtocol.IsValidAppId(app.Name) || app.Value.ValueKind != JsonValueKind.Object) continue;
                        var name = app.Value.TryGetProperty("Name", out var n) && n.ValueKind == JsonValueKind.String && !string.IsNullOrWhiteSpace(n.GetString())
                            ? n.GetString()
                            : null;
                        var owners = app.Value.TryGetProperty("Owners", out var o) && o.ValueKind == JsonValueKind.Array
                            ? o.EnumerateArray().Where(e => e.ValueKind == JsonValueKind.String).Select(e => e.GetString()!)
                                .Where(id => id.Length is > 0 and <= 10 && id.All(char.IsAsciiDigit)).ToArray()
                            : [];
                        var grant = app.Value.TryGetProperty("Grant", out var value) && value.ValueKind == JsonValueKind.Number &&
                            value.TryGetInt64(out var order) && order is > 0 and < long.MaxValue ? order : 0;
                        Guid? session = null;
                        if (app.Value.TryGetProperty("Session", out var stamp))
                        {
                            if (stamp.ValueKind != JsonValueKind.String || !stamp.TryGetGuid(out var parsed)) continue;
                            session = parsed;
                        }
                        apps[app.Name] = new SharedApp(app.Name, name, owners) { Grant = grant, LibrarySession = session };
                    }
                }
                else continue;
                foreach (var id in denied) apps.Remove(id);
                inferred.ExceptWith(denied);
                inferred.ExceptWith(apps.Keys);
                all[scope.Name] = new(apps, denied, inferred);
            }
            return all;
        }
        catch (Exception ex) when (ex is FileNotFoundException or DirectoryNotFoundException) { return all; }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException)
        {
            available = false;
            return new(StringComparer.Ordinal);
        }
    }
}
