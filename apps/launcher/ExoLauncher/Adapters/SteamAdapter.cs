using System.Collections.Concurrent;
using System.Diagnostics;
using ExoLauncher.Adapters.Cli;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Adapters;

/// <summary>
/// Steam library via appmanifest + minimized install/launch.
/// Steam runtime usually remains installed; user should not need to open Steam day-to-day.
/// Anonymous SteamCMD is NOT used for owned paid games.
/// </summary>
public sealed class SteamAdapter : IStoreAdapter, IInstalledSteamManifestSource, IObservedStoreAccount, IAuthoritativeOwnershipSource, IOwnedPlaytimeSource, IStoreRepair
{
    private readonly ConcurrentDictionary<string, InstallProgress> _progress = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>One completed Steam read, kept with its games even when an action starts a second read.</summary>
    internal sealed record LibraryEvidence(
        string? AccountScope,
        IReadOnlySet<string>? OwnedAppIds,
        IReadOnlyDictionary<string, int>? PlaytimeMinutes,
        IReadOnlyDictionary<string, SteamAppInfoNames.Entry>? AppInfo,
        IReadOnlySet<string>? Unsubscribed = null,
        IReadOnlySet<string>? LivePurchases = null,
        IReadOnlySet<string>? WebPurchases = null,
        IReadOnlyDictionary<string, SteamFamilyLibrary.SharedApp>? FamilyGrants = null,
        SteamCommunityGames.LibraryRead? Request = null)
    {
        internal bool ManifestsOnly { get; init; }
        internal IReadOnlyDictionary<string, long>? PurchasedGrants { get; init; }
        internal bool ConfirmsPurchase(string id) =>
            LivePurchases?.Contains(id) == true || WebPurchases?.Contains(id) == true ||
            Unsubscribed is null && OwnedAppIds?.Contains(id) == true;

        internal bool ConfirmsAccess(string id) => ConfirmsPurchase(id) || FamilyGrants?.ContainsKey(id) == true;

        internal bool Excludes(string id) =>
            Unsubscribed?.Contains(id) ?? (OwnedAppIds is not null && !OwnedAppIds.Contains(id));
    }

    private LibraryEvidence? _evidence;
    public IReadOnlySet<string>? LastAuthoritativeOwnedAppIds => Volatile.Read(ref _evidence)?.OwnedAppIds;
    public IReadOnlyDictionary<string, int>? LastOwnedPlaytimeMinutes => Volatile.Read(ref _evidence)?.PlaytimeMinutes;

    public StoreKind Store => StoreKind.Steam;
    public string Id => "steam";
    public string DisplayName => "Steam";

    private readonly StoreAccountObservation _account;
    StoreAccountObservation IObservedStoreAccount.Account => _account;

    private readonly Func<(string? Root, string? AccountId)> _librarySource;

    public SteamAdapter() : this(() =>
    {
        var root = ResolveSteamRoot();
        return (root, root is null ? null : SteamSelfIdentity.LoadLocalAccountId(root));
    }) { }

    internal SteamAdapter(Func<(string? Root, string? AccountId)> librarySource)
    {
        _librarySource = librarySource;
        _account = new(() => ScopeOf(librarySource().AccountId));
    }

    private static string? ScopeOf(string? accountId) => accountId is null ? null : SteamPlaytime.HashAccountId(accountId);

    public string? GetActiveAccountScope() => _account.Read();

    public bool IsAgentPresent() => ResolveSteamExe() is not null;

    /// <summary>
    /// Steam signs in only in its own login window; Exo never collects a Steam
    /// password. The host opens Steam (revealing its window) for a handoff.
    /// </summary>
    public Task<AuthResult> AuthenticateAsync(CancellationToken ct = default) =>
        Task.FromResult(ResolveSteamExe() is null
            ? new AuthResult { Ok = false, RequiresUserAction = true, Message = "Install Steam first." }
            : AuthResult.SignInInClient("Steam"));

    public async Task<IReadOnlyList<GameEntry>> GetLibraryAsync(CancellationToken ct = default) =>
        (await ReadLibraryAsync(ct).ConfigureAwait(false)).Items;

    internal Action? ManifestsScanned { get; set; }

    internal async Task<(IReadOnlyList<GameEntry> Items, LibraryEvidence? Evidence)> ReadLibraryAsync(CancellationToken ct)
    {
        var (steamRoot, accountId) = _librarySource();
        if (steamRoot is null)
        {
            _account.Observe(null);
            Volatile.Write(ref _evidence, null);
            return ([], null);
        }
        // Resolve one identity for the entire scan. A switch between independent
        // lookups could otherwise combine one account's family list, another
        // account's web response and a third set of local ownership candidates.
        // The client check also verifies the signed-in user around each batch.
        var steamId64 = SteamSelfIdentity.ToSteamId64(accountId);
        var request = steamId64 is null ? null : SteamCommunityGames.BeginRead(steamId64);
        var accountScope = _account.Observe(ScopeOf(accountId));
        if (OwnershipCatalog?.RecoverForScan() == false)
        {
            var installs = await ReadManifestsAsync(CollectManifests(steamRoot, ct), SteamAppInfoNames.Load(steamRoot),
                null, null, ct).ConfigureAwait(false);
            ManifestsScanned?.Invoke();
            var local = new LibraryEvidence(accountScope, null, null, null, Request: request) { ManifestsOnly = true };
            if (request is null) Volatile.Write(ref _evidence, local);
            else
            {
                try { request.Publish(() => Volatile.Write(ref _evidence, local)); }
                catch (SteamCommunityGames.SupersededReadException) { }
            }
            return (installs, local);
        }
        var accountApps = OwnershipCatalog?.ReadAccount(accountScope, request) ?? new SteamOwnershipCatalog.AccountApps([], [], []);
        var activeAccount = SteamPlaytime.LoadAccount(steamRoot, accountId);
        // Ownership below is the active account's; only hours may span accounts.
        var hours = SteamPlaytime.LoadHours(steamRoot, activeAccount?.AccountId, allAccounts: true);
        IReadOnlySet<string>? authoritativeOwnedAppIds = null;
        IReadOnlySet<string>? previouslyVerified = null;
        IReadOnlySet<string>? webApiOwned = null;
        IReadOnlyDictionary<string, string>? ownedResultNames = null;
        var ownershipSource = "unavailable";

        // Publish the minutes and licences together when this read finishes.
        // An action may be validating the same game for a different account.
        IReadOnlyDictionary<string, int>? ownedPlaytime = null;
        SteamFamilyLibrary.Shares? familyService = null;
        var ownedTask = request is null ? null : Task.Run(() => SteamCommunityGames.LoadOwnedGamesAsync(request, ct), ct);
        var appNames = new Dictionary<string, SteamAppInfoNames.Entry>(StringComparer.Ordinal);
        foreach (var pair in SteamAppInfoNames.Load(steamRoot))
            appNames[pair.Key] = pair.Value;
        var manifests = CollectManifests(steamRoot, ct);
        if (ownedTask is not null)
        {
            var (ownedResult, shares) = await ownedTask.ConfigureAwait(false);
            familyService = shares;
            if (ownedResult.Authoritative)
            {
                webApiOwned = ownedResult.AppIds;
                ownedResultNames = ownedResult.Names.Count > 0 ? ownedResult.Names : null;
                ownedPlaytime = ownedResult.PlaytimeMinutes.Count > 0
                    ? ownedResult.PlaytimeMinutes
                    : null;
            }
        }
        // The running Steam client is the complete license list. The Web API
        // leaves out free and family licences, so with a key it only adds to
        // the client's answer and never replaces it.
        // The candidate list may contain unverified history; only Verified can fill in a missing answer.
        var candidates = CollectOwnershipCandidates(steamRoot, activeAccount, appNames, accountApps.Candidates);
        if (webApiOwned is not null)
            candidates.AddRange(webApiOwned.Where(id => !candidates.Contains(id)));
        // The family's games are asked about too, as the family service or the last answer lists them: Steam's local
        // app list need not know a game nobody here has opened, and a game the client was never asked about can't
        // stay on its family list.
        var priorExclusions = OwnershipCatalog?.WithdrawnFor(accountScope).Unsubscribed;
        var rememberedFamily = SteamFamilyShares.Recall(accountScope, out var previouslyDenied, out var previousHints, request);
        var familyHints = (familyService?.Apps.Keys ?? []).Concat(rememberedFamily?.Keys ?? []).ToHashSet(StringComparer.Ordinal);
        familyHints.UnionWith(previousHints);
        candidates.AddRange(familyHints.Where(id => !candidates.Contains(id)));
        candidates.AddRange(SteamGameHubs.GameAppIds.Where(id => !candidates.Contains(id)));
        var read = await QueryClientOwnershipAsync(steamRoot, accountScope, candidates, ct, request, webApiOwned).ConfigureAwait(false);
        if (request is not null) SteamCommunityGames.ObserveCredentials();
        request?.EnsureCurrent();
        if (request?.StaleWebClaims is { } stale)
        {
            webApiOwned = webApiOwned?.Where(id => !stale.Contains(id)).ToHashSet(StringComparer.Ordinal);
            if (familyService is not null)
                familyService = familyService with
                {
                    Apps = familyService.Apps.Where(pair => !stale.Contains(pair.Key))
                        .ToDictionary(pair => pair.Key, pair => pair.Value, StringComparer.Ordinal),
                };
        }
        var clientAnswer = read?.Answer;
        // A negative answer requires a matching sign-in with an explicit online flag.
        var clientOffline = read is not { Online: true };
        var unsubscribed = read?.Unsubscribed ?? System.Collections.Frozen.FrozenSet<string>.Empty;
        if (clientOffline && request is not null && accountScope is not null)
            OwnershipCatalog?.WithdrawSubscriptions(accountScope, unsubscribed, webApiOwned, request);
        var denied = OwnershipCatalog?.WithdrawnFor(accountScope).Unsubscribed;
        if (denied is { Count: > 0 } && !unsubscribed.IsSupersetOf(denied))
            unsubscribed = unsubscribed.Union(denied).ToHashSet(StringComparer.Ordinal);
        var revoked = FamilyRevocations(previouslyDenied, rememberedFamily,
            manifests.Select(item => Path.GetFileNameWithoutExtension(item.Acf)["appmanifest_".Length..]).Concat(previousHints),
            read, webApiOwned, familyService, accountApps.Verified);
        if (rememberedFamily is not null)
        {
            bool Retired(string id) => denied?.Contains(id) == true || priorExclusions?.Contains(id) == true;
            if (rememberedFamily.Keys.Any(Retired))
            {
                revoked.UnionWith(rememberedFamily.Keys.Where(id => denied?.Contains(id) == true));
                rememberedFamily = rememberedFamily.Where(pair => !Retired(pair.Key))
                    .ToDictionary(pair => pair.Key, pair => pair.Value, StringComparer.Ordinal);
            }
        }
        var clientOwned = clientAnswer is null ? null : WithPreviouslyVerified(clientAnswer, () => accountApps.Verified);
        if (clientOffline && clientOwned is not null)
            clientOwned = clientOwned.Union(accountApps.Verified).Except(revoked)
                .Except(accountApps.Withdrawn).ToHashSet(StringComparer.Ordinal);
        // The games one app holds are its DLC: they name its card and are no rows of their own, so nothing below (the family
        // list, the ownership catalog) counts them.
        var heldInHubs = clientOwned?.Where(SteamGameHubs.IsHeldGame).ToHashSet(StringComparer.Ordinal);
        clientOwned = clientOwned?.Where(id => !SteamGameHubs.IsHeldGame(id)).ToHashSet(StringComparer.Ordinal);
        if (clientOwned is not null)
        {
            authoritativeOwnedAppIds = webApiOwned is null
                ? clientOwned
                : clientOwned.Union(webApiOwned).ToHashSet(StringComparer.Ordinal);
            ownershipSource = webApiOwned is null ? "steam-client" : "steam-client+webapi";
        }
        else
        {
            // Steam is closed or still signing in, and Exo never starts it to
            // ask. Until the client answers, games Exo verified before stay
            // owned: a Web API-only answer must not prune free or family titles.
            var known = accountApps.Verified;
            if (webApiOwned is not null)
            {
                authoritativeOwnedAppIds = webApiOwned.Union(known).ToHashSet(StringComparer.Ordinal);
                ownershipSource = "webapi+previously-verified";
            }
            else if (known.Count > 0)
            {
                // Not authoritative (nothing is written to or pruned from the
                // catalog): installed titles verified before read as owned,
                // the rest stay unverified until Steam answers.
                previouslyVerified = known;
                ownershipSource = "previously-verified";
            }
            if (SteamClientReady.WatchIfRunning(candidates))
                ownershipSource += " (waiting for Steam)";
        }
        var familyMembers = activeAccount?.FamilyMemberIds;
        var inFamily = familyMembers is { Count: > 0 };
        var family = ResolveFamily(familyService, read, webApiOwned, inFamily, rememberedFamily, unsubscribed, accountApps);
        // A game one app holds (its DLC) names that app's card, here as for the account's own games.
        var familyAppIds = family.AppIds.Where(id => !SteamGameHubs.IsHeldGame(id)).ToHashSet(StringComparer.Ordinal);
        if (familyAppIds.Count > 0 && authoritativeOwnedAppIds is not null)
        {
            // A family game is playable through Steam whether or not this scan's client answer covered it (Steam closed,
            // or a family change the client has not caught up with): the family's own list says so.
            authoritativeOwnedAppIds = authoritativeOwnedAppIds.Union(familyAppIds).ToHashSet(StringComparer.Ordinal);
        }
        if (family.Source != "steam-client" && familyAppIds.Count > 0) ownershipSource += "+family-" + family.Source;
        // Names the family service gave fill in games Steam's local app list has never seen, so they get a row.
        foreach (var app in family.Apps.Values)
            if (app.Name is { } sharedName && !appNames.ContainsKey(app.AppId))
                appNames[app.AppId] = new SteamAppInfoNames.Entry(sharedName, "game");
        string? SharedBy(string appId) => SteamFamilyLibrary.SharedBy(
            family.Apps.GetValueOrDefault(appId), activeAccount?.FamilyMemberNames, activeAccount?.AccountId);
        // The ownership catalog remembers (and prunes to) the account's own
        // titles: a family share is someone else's license.
        var accountOwned = familyAppIds.Count == 0 || authoritativeOwnedAppIds is null
            ? authoritativeOwnedAppIds
            : authoritativeOwnedAppIds.Where(id => !familyAppIds.Contains(id)).ToHashSet(StringComparer.Ordinal);
        var (inferred, savedFamily) = SteamFamilyShares.SaveResolution(request, accountScope, GetActiveAccountScope,
            family, previouslyDenied, revoked, previousHints, accountOwned, OwnershipCatalog, appNames,
            read is { Online: true } ? read.Answer.Owned : null);
        OwnershipCatalog?.NoteLoanExclusions(accountScope, revoked, request);
        AppLog.Info($"Steam ownership source={ownershipSource}; owned={authoritativeOwnedAppIds?.Count.ToString() ?? "n/a"}; family={familyAppIds.Count}.");
        if (ownedResultNames is not null)
        {
            // An owned app appinfo has never seen gets its type from the Steam
            // store; until the store answers it stays untyped and off the shelf.
            var unseen = ownedResultNames
                .Where(pair => !appNames.ContainsKey(pair.Key) && !string.IsNullOrWhiteSpace(pair.Value) &&
                               authoritativeOwnedAppIds?.Contains(pair.Key) == true)
                .Select(pair => pair.Key)
                .ToList();
            IReadOnlyDictionary<string, string> storeTypes = unseen.Count == 0
                ? new Dictionary<string, string>()
                : await SteamStoreAppTypes.ResolveAsync(unseen, ct).ConfigureAwait(false);
            foreach (var pair in ownedResultNames)
            {
                if (appNames.ContainsKey(pair.Key) || string.IsNullOrWhiteSpace(pair.Value))
                    continue;
                appNames[pair.Key] = new SteamAppInfoNames.Entry(pair.Value.Trim(), storeTypes.GetValueOrDefault(pair.Key, ""));
            }
        }

        ManifestAccount Claims(string appId, IReadOnlyDictionary<string, string> fields)
        {
            var play = hours.TryGetValue(appId, out var accountPlay) ? accountPlay : (SteamPlaytime.Entry?)null;
            // App manifests, localconfig entries, app tickets, and
            // librarycache files can all outlive a refund. They prove
            // installation/history, not the current account's license.
            var owned = authoritativeOwnedAppIds?.Contains(appId) ?? previouslyVerified?.Contains(appId) == true;
            var denied = unsubscribed.Contains(appId);
            // A current family answer wins. A manifest is a fallback only
            // for a known family member when Steam has no fresh list.
            var familyShared = webApiOwned?.Contains(appId) != true &&
                (familyAppIds.Contains(appId) ||
                    familyService is null && !owned &&
                    SteamLibraryExtras.ManifestLooksFamilyShared(fields, steamId64, familyMembers,
                        clientDenied: denied || revoked.Contains(appId)));
            return new(owned, denied, familyShared, familyShared ? SharedBy(appId) : null, play);
        }

        var games = await ReadManifestsAsync(manifests, appNames, heldInHubs, Claims, ct).ConfigureAwait(false);
        var presentAppIds = games.Select(game => game.LaunchTarget!).ToHashSet(StringComparer.Ordinal);

        ct.ThrowIfCancellationRequested();
        var knownHintCount = inferred.Count;
        foreach (var game in games)
            if (game.FamilyShared && game.LaunchTarget is { } id && !familyAppIds.Contains(id))
                inferred.Add(id);
        if (inferred.Count != knownHintCount)
            SteamFamilyShares.Remember(accountScope, savedFamily, GetActiveAccountScope, revoked, inferred, request);

        // appinfo names/types are a local index for owned-not-installed rows
        // and for hygiene on installed ACF rows. GetOwnedGames names never
        // invent type=game: unknown ids stay empty-type and drop until
        // appinfo or the Steam store supplies a real game type.
        // With nothing else known (Steam closed, no sign-in, a private profile), the family's own list still lists its
        // games: they are the family's to lend, not a guess at the account's own.
        var listedOwned = authoritativeOwnedAppIds ?? (familyAppIds.Count > 0 ? familyAppIds : null);
        var ownedIds = listedOwned is null
            ? new HashSet<string>(StringComparer.Ordinal)
            : listedOwned.ToHashSet(StringComparer.Ordinal);
        foreach (var extra in SteamAccountLibrary.UninstalledOwnedGames(
                     ownedIds, presentAppIds, appNames, listedOwned, familyAppIds, heldInHubs, SharedBy))
        {
            if (IsAlwaysHiddenSteamEntry(extra.LaunchTarget ?? "", extra.Title, null))
                continue;
            games.Add(extra);
        }

        var keepIds = new HashSet<string>(presentAppIds, StringComparer.Ordinal);
        keepIds.UnionWith(ownedIds);
        keepIds.UnionWith(familyAppIds);
        keepIds.UnionWith(accountApps.Candidates);
        var trimmedInfo = new Dictionary<string, SteamAppInfoNames.Entry>(keepIds.Count, StringComparer.Ordinal);
        foreach (var id in keepIds)
        {
            if (appNames.TryGetValue(id, out var entry))
                trimmedInfo[id] = entry;
        }
        SteamAppInfoNames.RetainOnly(keepIds);
        var evidence = new LibraryEvidence(accountScope, accountOwned, ownedPlaytime, trimmedInfo, unsubscribed,
            read is { Online: true } ? read.Answer.Owned : null, webApiOwned, familyService?.Apps, request)
        {
            PurchasedGrants = family.PurchasedLoans.Length == 0 ? null :
                family.PurchasedLoans.ToDictionary(app => app.AppId, app => app.Grant, StringComparer.Ordinal),
        };
        if (request is null) Volatile.Write(ref _evidence, evidence);
        else request.Publish(() => Volatile.Write(ref _evidence, evidence));
        return (games, evidence);
    }

    /// <summary>
    /// The current account's catalog, read once for this scan. Older titles
    /// are candidates for Steam's check, while only account-verified titles
    /// can supply ownership when the check is unavailable or partial.
    /// </summary>
    internal SteamOwnershipCatalog? OwnershipCatalog { get; set; }

    private static readonly TimeSpan ClientOwnershipTtl = TimeSpan.FromMinutes(2);
    private static readonly TimeSpan ClientOwnershipRetry = TimeSpan.FromSeconds(30);
    private readonly SemaphoreSlim _clientOwnershipGate = new(1, 1);
    internal sealed record ClientRead(SteamClientIpc.OwnedAnswer Answer, bool Online)
    {
        internal IReadOnlySet<string> Unsubscribed =>
            Online ? Answer.Unsubscribed : System.Collections.Frozen.FrozenSet<string>.Empty;
    }

    internal static SteamFamilyLibrary.Resolved ResolveFamily(
        SteamFamilyLibrary.Shares? familyService, ClientRead? read, IReadOnlySet<string>? webApiOwned,
        bool inFamily, IReadOnlyDictionary<string, SteamFamilyLibrary.SharedApp>? rememberedFamily,
        IReadOnlySet<string> unsubscribed, SteamOwnershipCatalog.AccountApps accountApps)
    {
        var clientAnswer = read?.Answer;
        var clientOffline = read is not { Online: true };
        // A subscription without a purchase can confirm a known loan. It can also be a free weekend.
        var clientLicensed = clientAnswer?.Owned.Where(id => !SteamGameHubs.IsHeldGame(id)).ToHashSet(StringComparer.Ordinal);
        if (clientLicensed is not null && rememberedFamily is { Count: > 0 })
            clientLicensed.UnionWith(rememberedFamily.Keys.Where(id =>
                clientAnswer!.SubscribedWithoutPurchase.Contains(id) && !SteamGameHubs.IsHeldGame(id)));
        if (!clientOffline && clientAnswer is { Owned.Count: > 0 })
            webApiOwned = webApiOwned is null ? clientAnswer.Owned :
                webApiOwned.Union(clientAnswer.Owned).ToHashSet(StringComparer.Ordinal);
        return SteamFamilyLibrary.Resolve(
            familyService, clientLicensed, webApiOwned, inFamily, clientOffline, rememberedFamily, clientAnswer?.Unchecked,
            unsubscribed, accountApps);
    }

    private sealed record CachedClientRead(string Scope, string[] Candidates, SteamClientReady.Session Session,
        bool? Online, long Epoch, long? CacheRevision, long Order, long At, ClientRead? Read);
    private CachedClientRead? _clientOwnership;
    private long _clientOwnershipEpoch;

    /// <summary>
    /// A partial answer prunes nothing it did not check: titles Exo verified
    /// before stay owned until Steam answers for them.
    /// </summary>
    internal static IReadOnlySet<string> WithPreviouslyVerified(
        SteamClientIpc.OwnedAnswer answer,
        Func<IEnumerable<string>>? previouslyVerified)
    {
        if (answer.Unchecked.Count == 0) return answer.Owned;
        IEnumerable<string> known;
        try { known = previouslyVerified?.Invoke() ?? []; }
        catch { known = []; }
        var pending = answer.Unchecked.ToHashSet(StringComparer.Ordinal);
        var result = answer.Owned.ToHashSet(StringComparer.Ordinal);
        result.UnionWith(known.Where(pending.Contains));
        return result;
    }

    /// <summary>
    /// Candidate ids for the Steam-client license check: every installed
    /// manifest (any type — an installed tool must not flip to "Buy again"),
    /// plus game ids from localconfig, the account's librarycache,
    /// appinfo, and the verified catalog. Unverified cache hints must pass
    /// <see cref="CatalogHygiene.IsOwnedUninstalledSteamGame"/> so DLC, tools,
    /// soundtracks and companion apps never become a row. packageinfo.vdf is not read: appinfo already carries
    /// every app the client has licensed metadata for.
    /// </summary>
    internal static List<string> CollectOwnershipCandidates(
        string steamRoot,
        SteamPlaytime.AccountSnapshot? activeAccount,
        IReadOnlyDictionary<string, SteamAppInfoNames.Entry> appNames,
        IReadOnlyList<string> accountCandidates)
    {
        var ordered = new List<string>();
        var seen = new HashSet<string>(StringComparer.Ordinal);
        void Add(string? id, bool requireGameType)
        {
            if (!SteamClientIpc.IsQueryableAppId(id) || seen.Contains(id)) return;
            if (requireGameType && (!appNames.TryGetValue(id, out var info) ||
                               !CatalogHygiene.IsOwnedUninstalledSteamGame(id, info.Name, info.Type, info.ParentAppId)))
                return;
            seen.Add(id);
            ordered.Add(id);
        }

        foreach (var lib in CollectLibraryFolders(steamRoot))
        {
            try
            {
                var steamApps = Path.Combine(lib, "steamapps");
                if (!Directory.Exists(steamApps)) continue;
                foreach (var acf in Directory.EnumerateFiles(steamApps, "appmanifest_*.acf"))
                {
                    var name = Path.GetFileNameWithoutExtension(acf);
                    Add(name["appmanifest_".Length..], requireGameType: false);
                }
            }
            catch { /* one library failed */ }
        }

        if (activeAccount is not null)
        {
            foreach (var id in activeAccount.Entries.Keys) Add(id, requireGameType: true);
            foreach (var id in activeAccount.AppTicketIds) Add(id, requireGameType: true);
        }

        if (activeAccount?.AccountId is { } accountId)
        {
            try
            {
                foreach (var id in SteamAccountLibrary.ListCacheAppIds(
                             Path.Combine(steamRoot, "userdata", accountId, "config", "librarycache")))
                    Add(id, requireGameType: true);
            }
            catch { /* cache is a hint only */ }
        }

        foreach (var id in accountCandidates) Add(id, requireGameType: false);
        foreach (var id in appNames.Keys) Add(id, requireGameType: true);
        return ordered;
    }

    /// <summary>Forget the cached client answer so the next scan asks Steam again.</summary>
    internal void InvalidateClientOwnership() => Interlocked.Increment(ref _clientOwnershipEpoch);

    internal static bool IsCurrentClient(string? accountScope, uint active) =>
        active != 0 && string.Equals(accountScope,
            SteamPlaytime.HashAccountId(active.ToString(System.Globalization.CultureInfo.InvariantCulture)),
            StringComparison.Ordinal);

    internal HashSet<string> FamilyRevocations(
        IReadOnlySet<string> previous, IReadOnlyDictionary<string, SteamFamilyLibrary.SharedApp>? remembered,
        IEnumerable<string> installed, ClientRead? client, IReadOnlySet<string>? purchased,
        SteamFamilyLibrary.Shares? service, IReadOnlySet<string> verified)
    {
        var denied = SteamFamilyShares.Revocations(previous, remembered, installed, client, purchased, service, verified);
        if (service is not null && denied.Count > 0 &&
            (!denied.IsSubsetOf(previous) || client?.Answer.SubscribedWithoutPurchase.Overlaps(denied) == true))
            InvalidateClientOwnership();
        return denied;
    }

    private static bool? ReadOnline(string steamRoot, uint active)
    {
        var text = SteamPlaytime.ReadSharedText(SteamLoginUsers.PathFor(steamRoot));
        if (text is null || text.Contains('\uFFFD') || SteamKeyValues.ParseUniqueText(text) is not { Keys.Count: 1 } root)
            return null;
        var id = (SteamLoginUsers.SteamId64Base + active).ToString(System.Globalization.CultureInfo.InvariantCulture);
        var account = root.Section("users").Section(id);
        if (string.IsNullOrWhiteSpace(account.Value("AccountName"))) return null;
        return account.Value(SteamLoginUsers.WantsOfflineKey) switch { "0" => true, "1" => false, _ => null };
    }

    /// <summary>A cached answer applies to exactly one account, candidate list and sign-in mode.</summary>
    private Task<ClientRead?> QueryClientOwnershipAsync(
        string steamRoot, string? accountScope, IReadOnlyList<string> candidates, CancellationToken ct,
        SteamCommunityGames.LibraryRead? request, IReadOnlySet<string>? webPurchases)
    {
        // A closed Steam cannot answer; asking would only start the IPC helper for nothing.
        if (string.IsNullOrWhiteSpace(accountScope) || candidates.Count == 0 || !ProcessHelper.IsProcessRunning("steam"))
            return Task.FromResult<ClientRead?>(null);
        return ReadClientOwnershipAsync(steamRoot, accountScope, candidates,
            SteamClientReady.ReadSession, GetActiveAccountScope,
            current => SteamClientIpc.QueryOwnedAsync(candidates, ct, accountIsCurrent: current), ct, request, webPurchases);
    }

    internal async Task<ClientRead?> ReadClientOwnershipAsync(
        string steamRoot, string accountScope, IReadOnlyList<string> candidates,
        Func<SteamClientReady.Session> currentSession, Func<string?> currentScope, Func<Func<bool>, Task<SteamClientIpc.OwnedAnswer?>> query,
        CancellationToken ct, SteamCommunityGames.LibraryRead? request = null, IReadOnlySet<string>? webPurchases = null)
    {
        await _clientOwnershipGate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            if (request is { IsCurrent: false }) return null;
            var epoch = Volatile.Read(ref _clientOwnershipEpoch);
            var session = currentSession();
            var active = session.Account;
            if (session.ProcessId <= 0 || session.Started <= 0 || !IsCurrentClient(accountScope, active)) return null;
            var online = ReadOnline(steamRoot, active);
            bool Current() => request is not { IsCurrent: false } &&
                              currentSession() == session && ReadOnline(steamRoot, active) == online &&
                              epoch == Volatile.Read(ref _clientOwnershipEpoch);
            bool StillSignedIn() => string.Equals(accountScope, currentScope(), StringComparison.Ordinal) && Current();
            void ApplyExclusions(ClientRead? current, long clientOrder)
            {
                if (current is not { Online: true } || request is null) return;
                request.CheckWebClaims(clientOrder, current.Unsubscribed);
                if (OwnershipCatalog is not { } catalog) return;
                var before = catalog.BeforeClientAnswer(accountScope, request).Unsubscribed;
                var answer = current.Answer;
                if (before.Overlaps(answer.SubscribedWithoutPurchase) &&
                    !SteamFamilyShares.DiscardExcludedLoans(accountScope, before, currentScope, request))
                    answer = answer with { SubscribedWithoutPurchase = System.Collections.Frozen.FrozenSet<string>.Empty };
                catalog.WithdrawSubscriptions(accountScope, current.Unsubscribed, webPurchases, request, answer);
                var after = catalog.WithdrawnFor(accountScope).Unsubscribed;
                if (!ReferenceEquals(before, after) && after.Count > 0)
                    SteamFamilyShares.DiscardExcludedLoans(accountScope, after, currentScope, request);
            }
            if (_clientOwnership is { } cached && cached.Epoch == epoch && cached.Online == online && cached.Session == session &&
                cached.CacheRevision == request?.CacheRevision && cached.Scope == accountScope &&
                cached.Candidates.SequenceEqual(candidates, StringComparer.Ordinal) &&
                Stopwatch.GetElapsedTime(cached.At) <
                    (cached.Read is { Online: true, Answer.Unchecked.Count: 0 } ? ClientOwnershipTtl : ClientOwnershipRetry))
            {
                if (!StillSignedIn()) return null;
                ApplyExclusions(cached.Read, cached.Order);
                return cached.Read;
            }

            _clientOwnership = null;
            var answer = await query(Current).ConfigureAwait(false);
            ct.ThrowIfCancellationRequested();
            if (!StillSignedIn()) return null;
            var read = answer is null ? null : new ClientRead(answer, online == true && answer.Online);
            var order = request?.Order ?? 0;
            ApplyExclusions(read, order);
            var entry = new CachedClientRead(accountScope, candidates.ToArray(), session, online, epoch,
                request?.CacheRevision, order, Stopwatch.GetTimestamp(), read);
            if (request is null) _clientOwnership = entry;
            else request.Publish(() => _clientOwnership = entry);
            return read;
        }
        finally
        {
            _clientOwnershipGate.Release();
        }
    }

    /// <summary>
    /// Redistributables and runtimes that are never a library tile.
    /// </summary>
    internal static bool IsAlwaysHiddenSteamEntry(string appId, string name, string? installDir)
    {
        _ = installDir;
        if (appId is "228980" // Steamworks Common Redistributables
            or "1070560" // Steam Linux Runtime
            or "1391110" or "1493710" or "1628350" // Proton / Steam Linux runtimes
            or "2180100" or "2805730")
            return true;

        var n = (name ?? "").Trim();
        if (n.Length == 0) return true;
        var lower = n.ToLowerInvariant();
        string[] junk =
        [
            "steamworks common redistributables",
            "steamworks redistributable",
            "redistributable",
            "directx redistributable",
            "visual c++",
            "microsoft visual c",
            "proton ",
            "steam linux runtime",
            "steamworks sdk",
            "software development kit",
        ];
        foreach (var j in junk)
        {
            if (lower.Contains(j, StringComparison.Ordinal)) return true;
        }

        var dir = (installDir ?? "").ToLowerInvariant();
        return dir.Contains("steamworks shared", StringComparison.Ordinal) ||
               (dir.Contains("steamworks", StringComparison.Ordinal) && dir.Contains("redist", StringComparison.Ordinal));
    }

    /// <summary>
    /// Steam library includes tools and redistributables that are not playable titles.
    /// </summary>
    internal static bool IsNonGameSteamEntry(string appId, string name, string? installDir)
    {
        if (IsAlwaysHiddenSteamEntry(appId, name, installDir)) return true;
        if (CatalogHygiene.IsDemoTitle(name)) return true;
        return CatalogHygiene.IsDedicatedServerTitle(name);
    }

    public async Task<InstallResult> InstallAsync(
        GameEntry game,
        string? installPath,
        IProgress<InstallProgress>? progress,
        CancellationToken ct = default)
    {
        if (HostMode.IsDisposable) return new InstallResult { Ok = false, Message = HostMode.Refusal };
        // installPath is ignored for Steam — library folders are managed by the Steam client.
        _ = installPath;
        var appId = game.LaunchTarget;
        if (!SteamProtocol.IsValidAppId(appId))
            return new InstallResult { Ok = false, Message = "Missing or invalid Steam app id." };

        var steamExe = ResolveSteamExe();
        if (steamExe is null)
            return new InstallResult { Ok = false, Message = "Steam is not installed." };

        var sink = Track(progress);
        Report(game.Id, sink, InstallPhase.Preparing, null, "Starting Steam…");

        // Cancel may only undo what this request created. A manifest that already
        // exists is the user's install (a paused or partially downloaded game
        // still has one), and uninstalling it on cancel deleted real files.
        var appManifestExistedBeforeRequest = FindAppManifestPath(appId) is not null;

        using var hider = StoreWindowHider.ForSteam();

        try
        {
            hider.Start(TimeSpan.FromMinutes(90));
            if (!ProcessHelper.IsProcessRunning("steam"))
            {
                // What waited in Exo's record goes in before Steam starts: closed, the files are free to write.
                await SteamPendingSettings.BeforeStartAsync(ct, () =>
                {
                    using (ProcessHelper.StartHidden(steamExe, SteamUpdateCommandPlan.HiddenClientStartArguments())) { }
                }).ConfigureAwait(false);
                await WaitForSteamCommandListenerAsync(ct).ConfigureAwait(false);
            }

            Report(game.Id, sink, InstallPhase.Downloading, null,
                "Starting Steam install…");
            using var gameEula = SteamGameEulaPromptAutomator.Arm(
                steamExe, game.Title, TimeSpan.FromMinutes(12), ct);
            using var progressWatcher = SteamClientIpc.StartProgressWatcher(appId, game.Id, sink, install: true);
            if (await CommandSteamIpcAsync("install", appId, ct).ConfigureAwait(false) != SteamIpcStatus.Ok)
                NudgeSteamUpdate(steamExe, game, appId);

            var start = DateTimeOffset.UtcNow;
            var sawManifest = false;
            // One follow-up request per click if Steam has not written the
            // manifest 20 s in (a cold client can drop the first); never a
            // steam:// launch every 20 s for the whole two-hour wait.
            var followUpAt = start.AddSeconds(20);
            var followedUp = false;
            long lastSize = 0;
            var stableTicks = 0;
            var steamRoot = ResolveSteamRoot();
            var baseline = ReadAppManifestSnapshot(appId);
            var sampler = new SteamWatchSampler();
            // A big game can take hours. Give up only when Steam never takes
            // the request, or its download stops moving for two hours.
            var lastMovedAt = start;
            long? lastMoved = null;

            while (!ct.IsCancellationRequested)
            {
                var now = DateTimeOffset.UtcNow;
                var elapsed = (now - start).TotalSeconds;
                var hit = FindInstalled(appId);
                var snap = ReadAppManifestSnapshot(appId);
                var transfer = sampler.ReadTransfer(appId, steamRoot, snap, baseline);
                if (hit is not null || snap.StateFlags is not null || transfer.ToDownload is not null)
                    sawManifest = true;
                var moved = transfer.Downloaded ?? snap.BytesDownloaded;
                if (moved != lastMoved)
                {
                    lastMoved = moved;
                    lastMovedAt = now;
                }

                var size = hit is not null ? sampler.ReadInstalledSize(hit.Value.Path) : 0L;
                progressWatcher.ReportFallback(() =>
                {
                    var hasDownload = transfer.ToDownload is > 0 || snap.BytesToDownload is > 0;
                    var liveBytes = transfer.ToDownload is > 0 &&
                                    transfer.Downloaded is not null &&
                                    transfer.Percent is > 0;
                    var stalled = liveBytes ? null
                        : ((snap.BytesDownloaded ?? 0) == 0 ? SteamDownloadError(snap.UpdateResult) : null) ??
                          (SteamContentLogProgress.CantReachServers(steamRoot) ? CantReachServersMessage : null);
                    var status = stalled is not null
                        ? stalled
                        : liveBytes
                        ? $"Downloading {game.Title}… ({FormatBytes(transfer.Downloaded ?? 0)} / {FormatBytes(transfer.ToDownload!.Value)})"
                        : hasDownload || snap.StateFlags is not null
                            ? $"Downloading {game.Title}…"
                            : size > 0
                                ? $"Downloading {game.Title}… ({FormatBytes(size)})"
                                : sawManifest
                                    ? $"Installing {game.Title}…"
                                    : "Starting Steam install…";
                    var phase = transfer.Phase == "downloading" && !hasDownload
                        ? InstallPhase.Installing : SteamTransferProgress.InstallStage(transfer.Phase);
                    Report(game.Id, sink, phase, transfer.Percent, phase switch
                    {
                        InstallPhase.Verifying => "Verifying files…",
                        InstallPhase.Allocating => "Preparing…",
                        InstallPhase.Installing => $"Installing {game.Title}…",
                        _ => status,
                    }, transfer.Downloaded, transfer.ToDownload);
                });

                if (hit is not null)
                {
                    var pending = HasOpenSteamTransfer(snap, baseline);
                    var liveFolder = SteamContentLogProgress.HasLiveTransferFolder(steamRoot, appId);
                    var transferOpen = transfer.Percent is > 0 and < 100 ||
                                       (transfer.Downloaded is > 0 &&
                                        transfer.ToDownload is > 0 &&
                                        transfer.Downloaded < transfer.ToDownload);
                    var ready = SteamStateFlags.IsFullyInstalled(snap.StateFlags) &&
                                !SteamStateFlags.IsBusy(snap.StateFlags, snap.BytesToDownload, snap.BytesDownloaded) &&
                                !pending &&
                                !liveFolder &&
                                !transferOpen;
                    if (ready)
                    {
                        if (size >= lastSize) stableTicks++;
                        else stableTicks = 0;
                        lastSize = size;
                        // Workshop jobs start a few seconds after the app
                        // depot commits. Two 400ms ticks used to mark Play
                        // while MECCHA was still pulling 2.6 GB of workshop.
                        if (stableTicks >= 15)
                        {
                            Report(game.Id, sink, InstallPhase.Completed, 100, "Installed.");
                            return new InstallResult
                            {
                                Ok = true,
                                Message = "Installed via Steam.",
                                Path = hit.Value.Path,
                            };
                        }
                    }
                    else
                    {
                        stableTicks = 0;
                        lastSize = size;
                    }
                }

                if (!sawManifest && !followedUp && DateTimeOffset.UtcNow >= followUpAt)
                {
                    followedUp = true;
                    if (await CommandSteamIpcAsync("install", appId, ct).ConfigureAwait(false) != SteamIpcStatus.Ok)
                        NudgeSteamUpdate(steamExe, game, appId);
                }

                if (!sawManifest && elapsed > 20 * 60 || (now - lastMovedAt).TotalMinutes > 120)
                {
                    var why = sawManifest
                        ? "Steam's download made no progress for two hours. Check it in Steam."
                        : "Steam did not start the install. Check it in Steam.";
                    Report(game.Id, sink, InstallPhase.Failed, null, why);
                    return new InstallResult { Ok = false, Message = why };
                }

                await Task.Delay(400, ct).ConfigureAwait(false);
            }

            await StopFreshSteamInstallAsync(appId, appManifestExistedBeforeRequest).ConfigureAwait(false);
            const string cancelled = "Canceled.";
            Report(game.Id, sink, InstallPhase.Cancelled, null, cancelled);
            return new InstallResult { Ok = false, Message = cancelled };
        }
        catch (OperationCanceledException)
        {
            await StopFreshSteamInstallAsync(appId, appManifestExistedBeforeRequest).ConfigureAwait(false);
            const string cancelled = "Canceled.";
            Report(game.Id, sink, InstallPhase.Cancelled, null, cancelled);
            return new InstallResult { Ok = false, Message = cancelled };
        }
        catch (Exception ex)
        {
            var failed = CliFailure.Describe("Steam", "install", game.Title, ex);
            Report(game.Id, sink, InstallPhase.Failed, null, failed);
            return new InstallResult { Ok = false, Message = failed };
        }
    }

    private static async Task StopFreshSteamInstallAsync(string appId, bool appManifestExistedBeforeRequest)
    {
        if (!SteamStateFlags.CanRollBackCancelledInstall(appManifestExistedBeforeRequest))
        {
            AppLog.Info(
                $"Steam install cancel: appId={appId}; left the pre-existing install in place.");
            return;
        }

        // The game's folder, read before Steam drops its manifest: Steam removes the files it downloaded but leaves
        // the folder, empty, in the library.
        string? folder = null;
        try
        {
            if (FindAppManifestPath(appId) is { } manifest &&
                SteamProtocol.TryParseAppManifest(SteamProtocol.ParseAcfFields(File.ReadAllText(manifest)), out _, out _, out var dir, out _) &&
                !string.IsNullOrWhiteSpace(dir) && dir.IndexOfAny(Path.GetInvalidFileNameChars()) < 0)
                folder = Path.Combine(Path.GetDirectoryName(manifest)!, "common", dir);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }

        using var cleanup = new CancellationTokenSource(TimeSpan.FromSeconds(2));
        SteamIpcStatus status;
        try { status = await SteamClientIpc.CommandAsync("uninstall", appId, cleanup.Token).ConfigureAwait(false); }
        catch (OperationCanceledException) { status = SteamIpcStatus.Unavailable; }
        AppLog.Info($"Steam install cancel: appId={appId}; ipc={status}.");
        if (folder is not null && status == SteamIpcStatus.Ok) _ = RemoveEmptyFolderAsync(folder);
    }

    private static Task RemoveEmptyFolderAsync(string folder) =>
        DeletionGate.TryDeleteDirectoryWithBackoffAsync(
            folder,
            maxAttempts: 10,
            initialDelay: TimeSpan.FromSeconds(1),
            onlyWhenNoFiles: true,
            waitBeforeFirstAttempt: true);

    /// <summary>
    /// Re-send the exact selected app's install/update request as a fallback
    /// if Steam IPC is missing or this client interface is too new.
    /// </summary>
    private static void NudgeSteamUpdate(string steamExe, GameEntry game, string appId)
    {
        foreach (var command in SteamUpdateCommandPlan.BuildNudge(appId))
        {
            try
            {
                AppLog.Info(
                    $"Steam update request: gameId={game.Id}; appId={appId}; purpose={command.Purpose}.");
                ProcessHelper.StartHidden(steamExe, command.Arguments);
                StoreWindowHider.HideOnce(StoreWindowHider.SteamProcessNames);
            }
            catch (Exception ex)
            {
                AppLog.Debug($"Steam update request failed for gameId={game.Id}; appId={appId}: {ex.Message}");
            }
        }
    }

    private static async Task<SteamIpcStatus> CommandSteamIpcAsync(
        string action,
        string appId,
        CancellationToken ct,
        bool retryCommandFailure = true)
    {
        var last = SteamIpcStatus.Unavailable;
        using var budget = CancellationTokenSource.CreateLinkedTokenSource(ct);
        budget.CancelAfter(TimeSpan.FromSeconds(25));
        try
        {
        for (var attempt = 0; attempt < 4; attempt++)
        {
            budget.Token.ThrowIfCancellationRequested();
            last = await SteamClientIpc.CommandAsync(action, appId, budget.Token).ConfigureAwait(false);
            if (last == SteamIpcStatus.Ok)
                return last;
            // A missing helper is not a transient failure. Four more spawns and
            // 4.5s of delay only postponed the protocol fallback the caller
            // already has.
            if (last == SteamIpcStatus.HostMissing)
                return last;
            if (last == SteamIpcStatus.CommandFailed && !retryCommandFailure)
                return last;
            if (attempt < 3) await Task.Delay(1500, budget.Token).ConfigureAwait(false);
        }
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested) { return SteamIpcStatus.Unavailable; }

        return last;
    }

    private static async Task WaitForSteamCommandListenerAsync(CancellationToken ct)
    {
        // steam.exe appears before its single-instance command listener is ready.
        // Waiting for the UI helper (with a bounded fallback) prevents the first
        // exact app request from being lost during a cold client start.
        var deadline = DateTimeOffset.UtcNow.AddSeconds(15);
        while (DateTimeOffset.UtcNow < deadline
               && (!ProcessHelper.IsProcessRunning("steam")
                   || !ProcessHelper.IsProcessRunning("steamwebhelper")))
        {
            await Task.Delay(350, ct).ConfigureAwait(false);
        }

        await Task.Delay(750, ct).ConfigureAwait(false);
    }

    public async Task<InstallResult> UpdateAsync(GameEntry game, IProgress<InstallProgress>? progress, CancellationToken ct = default)
    {
        if (HostMode.IsDisposable) return new InstallResult { Ok = false, Message = HostMode.Refusal };
        // Real Steam game update: request install/update URI, then poll appmanifest until ready.
        var appId = game.LaunchTarget;
        if (!SteamProtocol.IsValidAppId(appId))
            return new InstallResult { Ok = false, Message = "Missing or invalid Steam app id." };

        var steamExe = ResolveSteamExe();
        if (steamExe is null)
            return new InstallResult { Ok = false, Message = "Steam is not installed." };

        using var hider = StoreWindowHider.ForSteam();
        // Above the try: the catch blocks must end the tracked progress too, or
        // a cancelled update stays "busy" in GetDownloadProgress until restart.
        var sink = Track(progress);

        try
        {
            // Arm suppression before starting or messaging Steam so protocol
            // handling cannot flash or foreground the store window.
            hider.Start(TimeSpan.FromMinutes(90));
            Report(game.Id, sink, InstallPhase.Preparing, null, "Starting Steam…");
            if (!ProcessHelper.IsProcessRunning("steam"))
            {
                // What waited in Exo's record goes in before Steam starts: closed, the files are free to write.
                await SteamPendingSettings.BeforeStartAsync(ct, () =>
                {
                    using (ProcessHelper.StartHidden(steamExe, SteamUpdateCommandPlan.HiddenClientStartArguments())) { }
                }).ConfigureAwait(false);
                await WaitForSteamCommandListenerAsync(ct).ConfigureAwait(false);
            }

            var steamRoot = ResolveSteamRoot();
            var initial = ReadAppManifestSnapshotFrom(steamRoot is null ? null : FindAppManifestPath(steamRoot, appId));
            if (string.IsNullOrWhiteSpace(initial.Name) ||
                !string.Equals(initial.Name.Trim(), game.Title.Trim(), StringComparison.OrdinalIgnoreCase))
            {
                const string identityError =
                    "Exo did not start the update because Steam lists a different name for this game. Refresh the library and try again.";
                Report(game.Id, sink, InstallPhase.Failed, null, identityError);
                return new InstallResult { Ok = false, Message = identityError };
            }

            var queuedAtStart = initial.BytesToDownload is > 0
                && (initial.BytesDownloaded is null or 0);
            var neededAtStart = game.UpdateAvailable || SnapshotNeedsUpdate(initial) || queuedAtStart;

            Report(game.Id, sink, InstallPhase.Downloading, null, "Starting Steam update…");
            using var gameEula = SteamGameEulaPromptAutomator.Arm(
                steamExe, game.Title, TimeSpan.FromMinutes(12), ct);
            var stoppingLogOffset = SteamStoppingLog.Offset(steamRoot);
            var baseline = new SteamRequestedUpdateBaseline(initial.Revision, stoppingLogOffset);
            using var progressWatcher = SteamClientIpc.StartProgressWatcher(appId, game.Id, sink, install: false, baseline);

            async Task RequestUpdateAsync(CancellationToken token)
            {
                if (await CommandSteamIpcAsync("update", appId, token).ConfigureAwait(false) != SteamIpcStatus.Ok)
                    NudgeSteamUpdate(steamExe, game, appId);
            }

            await RequestUpdateAsync(ct).ConfigureAwait(false);
            return await WatchRequestedUpdateAsync(game.Id, appId, steamRoot, initial, neededAtStart, sink,
                progressWatcher, RequestUpdateAsync, token => Task.Delay(400, token), ct, stoppingLogOffset).ConfigureAwait(false);
        }
        catch (OperationCanceledException)
        {
            const string cancelled = "Canceled.";
            Report(game.Id, sink, InstallPhase.Cancelled, null, cancelled);
            return new InstallResult { Ok = false, Message = cancelled };
        }
        catch (Exception ex)
        {
            var failed = CliFailure.Describe("Steam", "update", game.Title, ex);
            Report(game.Id, sink, InstallPhase.Failed, null, failed);
            return new InstallResult { Ok = false, Message = failed };
        }
    }

    internal async Task<InstallResult> WatchRequestedUpdateAsync(string gameId, string appId, string? steamRoot,
        AppManifestSnapshot initial, bool neededAtStart, IProgress<InstallProgress> sink, SteamProgressWatcher progressWatcher,
        Func<CancellationToken, Task> requestUpdate, Func<CancellationToken, Task> waitForPoll, CancellationToken ct,
        long? stoppingLogOffset = null)
    {
        var start = DateTimeOffset.UtcNow;
        // One follow-up request per click, 20 s in, if Steam still has the
        // update queued: a client still loading its download queue can drop
        // the first one. After that the queue is Steam's and the stall
        // deadline ends the wait. Re-sending every 12 s launched steam.exe
        // with the install URI 26 times for one Update.
        var followUpAt = start.AddSeconds(20);
        var followedUp = false;
        var queuedStallDeadline = start.AddSeconds(120);
        var sawDownloadProgress = false;
        var watch = new SteamUpdateWatch(gameId, initial, neededAtStart,
            () => SteamStoppingLog.ReportedSince(steamRoot, appId, stoppingLogOffset));

        long lastDownloaded = -1;
        // A big update can take hours; give up only after two hours with
        // no new bytes and no phase change.
        var lastMovedAt = start;
        var lastState = "";
        void ReportFallback(InstallPhase phase, double? percent, string status, long? downloaded = null, long? toDownload = null)
        {
            progressWatcher.ReportFallback(() => Report(gameId, sink, phase, percent, status, downloaded, toDownload));
        }

        while (true)
        {
            ct.ThrowIfCancellationRequested();
            var snap = ReadAppManifestSnapshotFrom(steamRoot is null ? null : FindAppManifestPath(steamRoot, appId));
            var liveFolder = SteamContentLogProgress.HasLiveTransferFolder(steamRoot, appId);
            var step = watch.Poll(steamRoot, appId, snap, progressWatcher.HasActiveTransfer, liveFolder);
            var busy = step.Busy;
            var updateNeeded = step.UpdateNeeded;
            var transfer = step.Transfer;
            var transferPct = transfer.Percent;
            var openTransfer = step.OpenTransfer;
            var state = $"{snap.StateFlags ?? ""}|{transfer.Phase}|{transfer.Downloaded ?? snap.BytesDownloaded}|{snap.BytesStaged}";
            if (state != lastState)
            {
                lastState = state;
                lastMovedAt = DateTimeOffset.UtcNow;
            }

            if (transferPct is > 0 and < 100 &&
                transfer.Downloaded is long d &&
                d > lastDownloaded)
            {
                sawDownloadProgress = true;
                lastDownloaded = d;
            }

            var decision = step.Decision;
            if (step.End is not null || progressWatcher.StoppedUpdateResult is not null)
            {
                progressWatcher.EndPublication();
                var end = progressWatcher.StoppedUpdateResult is { } stopped ? watch.Stop(stopped) : step.End!.Value;
                sink.Report(end.Progress);
                return end.Result;
            }
            if (decision.Finalizing)
                ReportFallback(InstallPhase.Finalizing, null, "Finalizing in Steam…");
            else if (transfer.Phase is "verifying" or "allocating")
                ReportFallback(SteamTransferProgress.InstallStage(transfer.Phase), null,
                    transfer.Phase == "verifying" ? "Verifying files…" : "Preparing…");
            else if (decision.Queued || (!busy && !openTransfer && updateNeeded && !sawDownloadProgress))
            {
                ReportFallback(InstallPhase.Downloading, transferPct,
                    "Requesting this game's queued Steam update…");

                if (!sawDownloadProgress && !progressWatcher.HasActiveTransfer && DateTimeOffset.UtcNow >= queuedStallDeadline)
                {
                    const string stalled =
                        "Steam did not start this game's update.";
                    Report(gameId, sink, InstallPhase.Failed, null, stalled);
                    return new InstallResult { Ok = false, Message = stalled };
                }

                if (!followedUp && DateTimeOffset.UtcNow >= followUpAt)
                {
                    followedUp = true;
                    await requestUpdate(ct).ConfigureAwait(false);
                }
            }
            else if ((busy || openTransfer || liveFolder || transferPct is > 0 and < 100) &&
                (snap.BytesToDownload is > 0 || snap.BytesToStage is > 0 || transferPct is > 0 and < 100 || liveFolder))
            {
                // Steam keeps the final byte totals after a successful update; byte progress only while busy.
                var to = step.To;
                var done = step.Done;
                var liveBytes = step.LiveBytes;
                ReportFallback(transfer.Phase == "installing" ? InstallPhase.Installing : InstallPhase.Downloading, transferPct,
                    liveBytes
                        ? $"{(transfer.Phase == "installing" ? "Applying update" : "Downloading")}… {FormatBytes(done)} / {FormatBytes(to!.Value)}"
                        : SteamContentLogProgress.CantReachServers(steamRoot)
                            ? CantReachServersMessage
                            : "Steam is applying the update…",
                    liveBytes && transfer.Phase == "downloading" ? done : null,
                    liveBytes && transfer.Phase == "downloading" ? to : null);
            }
            else if (busy)
            {
                ReportFallback(InstallPhase.Installing, null,
                    "Steam is applying the update…");
            }
            else
            {
                ReportFallback(InstallPhase.Downloading, null,
                    "Waiting for Steam to start this game's update…");
            }

            if ((DateTimeOffset.UtcNow - lastMovedAt).TotalMinutes > 120)
            {
                const string stalledLong = "Steam's update made no progress for two hours. Check it in Steam.";
                Report(gameId, sink, InstallPhase.Failed, null, stalledLong);
                return new InstallResult { Ok = false, Message = stalledLong };
            }

            await waitForPoll(ct).ConfigureAwait(false);
        }
    }

    private static SteamUpdateObservation.Snapshot UpdateSnapshot(AppManifestSnapshot snapshot) =>
        new(snapshot.Name is not null && snapshot.BuildId is not null && SteamStateFlags.TryParse(snapshot.StateFlags, out _),
            snapshot.StateFlags, snapshot.BytesDownloaded, snapshot.BytesToDownload,
            snapshot.BytesStaged, snapshot.BytesToStage, snapshot.BuildId, snapshot.TargetBuildId, snapshot.UpdateResult);

    internal readonly record struct SteamUpdateEnd(InstallProgress Progress, InstallResult Result);

    internal readonly record struct SteamUpdateStep(
        bool Busy,
        bool UpdateNeeded,
        bool OpenTransfer,
        SteamTransferProgress.Sample Transfer,
        long Done,
        long? To,
        bool LiveBytes,
        SteamUpdateObservation.Decision Decision,
        SteamUpdateEnd? End);

    internal sealed class SteamUpdateWatch(string gameId, AppManifestSnapshot initial, bool neededAtStart,
        Func<bool>? stoppingReported = null)
    {
        private readonly SteamUpdateObservation _observation = new(UpdateSnapshot(initial), initial.Revision, neededAtStart, stoppingReported);
        private readonly SteamWatchSampler _sampler = new();

        internal SteamUpdateStep Poll(string? steamRoot, string appId, AppManifestSnapshot snap, bool liveIpc, bool liveFolder)
        {
            var busy = SteamStateFlags.IsBusy(snap.StateFlags, snap.BytesToDownload, snap.BytesDownloaded);
            var updateNeeded = SnapshotNeedsUpdate(snap);
            var transfer = _sampler.ReadTransfer(appId, steamRoot, snap, initial);
            var openTransfer = HasOpenSteamTransfer(snap, initial);
            var to = transfer.ToDownload ?? snap.BytesToDownload;
            var done = transfer.Downloaded ?? snap.BytesDownloaded ?? 0;
            var liveBytes = transfer.Percent is not null && to is > 0 && done <= to.Value;
            var decision = _observation.Observe(UpdateSnapshot(snap), snap.Revision, liveIpc, liveFolder);
            return new SteamUpdateStep(busy, updateNeeded, openTransfer, transfer, done, to, liveBytes, decision,
                EndOf(decision));
        }

        private SteamUpdateEnd? EndOf(SteamUpdateObservation.Decision decision)
        {
            if (decision.StoppedResult is { } stopped) return Stop(stopped);
            if (!decision.Completed) return null;
            return new SteamUpdateEnd(
                new InstallProgress
                {
                    GameId = gameId, Phase = InstallPhase.Completed, Percent = 100, Status = "Up to date.",
                    CanCancel = false,
                },
                new InstallResult { Ok = true, Message = "Game is up to date." });
        }

        internal SteamUpdateEnd Stop(int result)
        {
            var status = result switch
            {
                2 => "Update paused.",
                3 => "Update cancelled.",
                _ => SteamDownloadError(result) ?? LostTrackMessage,
            };
            var phase = result is 2 or 3 ? InstallPhase.Cancelled : InstallPhase.Failed;
            return new SteamUpdateEnd(
                new InstallProgress
                {
                    GameId = gameId, Phase = phase, Status = status, CanCancel = false,
                },
                new InstallResult { Ok = false, Message = status });
        }
    }

    /// <summary>
    /// Steam's own reason a download is not moving, from the manifest's
    /// UpdateResult, worded for the progress line. Steam keeps retrying on its
    /// own; null when there is no error to report.
    /// </summary>
    private const string CantReachServersMessage =
        "Steam can't reach its download servers. Check your connection; Steam keeps trying.";

    /// <summary>What Exo says when it cannot read how Steam ended a download (the Library and the notice both show it).</summary>
    internal const string LostTrackMessage = "Exo lost track of Steam's download. Check Steam's Downloads.";

    private static string? SteamDownloadError(int? updateResult) => updateResult switch
    {
        null or 0 or 2 or 3 => null, // none, paused, canceled
        6 or 7 => CantReachServersMessage,
        12 => "Not enough disk space for this download.",
        _ => $"Steam stopped the download (error {updateResult}). Resume it in Steam's Downloads.",
    };

    internal static SteamTransferReading ObserveTransfer(string appId) => ObserveTransfer(appId, out _);

    internal static SteamTransferReading ObserveTransfer(string steamRoot, string appId) =>
        ObserveTransfer(steamRoot, appId, out _);

    internal static SteamTransferReading ObserveTransfer(string appId, out bool unreadable)
    {
        if (ResolveSteamRoot() is { } root) return ObserveTransfer(root, appId, out unreadable);
        unreadable = true;
        return default;
    }

    internal static SteamTransferReading ObserveTransfer(string steamRoot, string appId, out bool unreadable)
    {
        var observed = Observe(steamRoot, appId);
        unreadable = observed.Unreadable;
        return observed.Reading;
    }

    internal static SteamScanReport ScanTransfers() =>
        ResolveSteamRoot() is { } root ? SteamTransferScan.Scan(root) : new SteamScanReport([], false);

    internal static SteamScanReport ScanTransfers(string steamRoot) =>
        SteamTransferScan.Scan(steamRoot);

    internal static SteamTransferReading Classify(SteamManifestFacts facts, SteamTransferLog log) =>
        facts.Classify(log);

    /// <summary>Whether Steam has this app downloaded as a preload, waiting for its release (<see cref="SteamStateFlags.IsPreloaded"/>).</summary>
    internal static bool Preloaded(string appId)
    {
        var snap = ReadAppManifestSnapshot(appId);
        return SteamStateFlags.IsPreloaded(snap.StateFlags, snap.BytesToDownload, snap.BytesDownloaded);
    }

    /// <summary>
    /// Follows a transfer Steam started itself (its own auto-update, or one started in Steam) with the live reader
    /// Exo's own Steam jobs use, until Steam stops moving the files. Nothing is asked of Steam and no window is touched.
    /// </summary>
    private static readonly TimeSpan TransferUnreadableLimit = TimeSpan.FromSeconds(10);

    internal static Task<SteamFollowResult> FollowAsync(GameEntry game, IProgress<InstallProgress> progress, CancellationToken ct) =>
        ResolveSteamRoot() is { } root
            ? FollowAsync(game, progress, ct, root)
            : Task.FromResult(new SteamFollowResult(SteamFollowOutcome.Idle));

    internal static async Task<SteamFollowResult> FollowAsync(GameEntry game, IProgress<InstallProgress> progress, CancellationToken ct,
        string steamRoot)
    {
        if (game.LaunchTarget is not { Length: > 0 } appId) return new SteamFollowResult(SteamFollowOutcome.Idle);
        var (reading, facts, unreadable) = Observe(steamRoot, appId);
        DateTimeOffset? unreadableSince = unreadable ? DateTimeOffset.UtcNow : null;
        while (unreadable && !ct.IsCancellationRequested)
        {
            if (DateTimeOffset.UtcNow - unreadableSince!.Value >= TransferUnreadableLimit)
                return new SteamFollowResult(SteamFollowOutcome.Failed, LostTrackMessage);
            await Task.Delay(TimeSpan.FromSeconds(1), ct).ConfigureAwait(false);
            (reading, facts, unreadable) = Observe(steamRoot, appId);
            if (!unreadable) unreadableSince = null;
        }
        if (!reading.IsActive) return new SteamFollowResult(SteamFollowOutcome.Idle);
        var targetBuildId = PendingTarget(facts);
        long? lastDone = null;
        var lastAt = DateTimeOffset.UtcNow;
        while (!ct.IsCancellationRequested && reading.IsActive)
        {
            var now = DateTimeOffset.UtcNow;
            var elapsed = Math.Max(0.001, (now - lastAt).TotalSeconds);
            var speed = lastDone is long previous && reading.Done is long current && current >= previous
                ? (current - previous) / elapsed
                : 0;
            progress?.Report(new InstallProgress
            {
                GameId = game.Id,
                Phase = SteamTransferProgress.InstallStage(reading.Phase),
                Percent = reading.Percent,
                BytesDownloaded = reading.Done,
                BytesToDownload = reading.Total,
                BytesPerSecond = speed,
                Status = reading.Status,
                CanCancel = false,
            });
            lastDone = reading.Done;
            lastAt = now;
            await Task.Delay(TimeSpan.FromSeconds(1), ct).ConfigureAwait(false);
            var (nextReading, nextFacts, nextUnreadable) = Observe(steamRoot, appId);
            if (nextUnreadable)
            {
                unreadableSince ??= DateTimeOffset.UtcNow;
                if (DateTimeOffset.UtcNow - unreadableSince.Value >= TransferUnreadableLimit)
                    return new SteamFollowResult(SteamFollowOutcome.Failed, LostTrackMessage);
                continue;
            }
            unreadableSince = null;
            reading = nextReading;
            facts = nextFacts;
            targetBuildId ??= PendingTarget(facts);
        }
        return FollowOutcome(facts is not null, facts?.UpdateResult, facts?.BytesToDownload, facts?.BytesDownloaded,
            reading.State, facts?.BuildId, targetBuildId);
    }

    private static string? PendingTarget(SteamManifestFacts? facts) =>
        facts is { } known && SteamStateFlags.HasPendingTargetBuild(known.BuildId, known.TargetBuildId)
            ? facts.TargetBuildId
            : null;

    private static (SteamTransferReading Reading, SteamManifestFacts? Facts, bool Unreadable) Observe(
        string steamRoot, string appId)
    {
        var read = SteamTransferScan.Read(steamRoot, appId);
        if (read.Facts is not { } facts) return (default, null, read.Unreadable);
        var log = facts.NeedsLog ? SteamContentLogProgress.TryReadPhase(steamRoot, appId) : SteamTransferLog.Empty;
        return (facts.Classify(log), facts, false);
    }

    /// <summary>
    /// How a followed transfer ended, from Steam's own record. Completed only when the record could be read, Steam's
    /// UpdateResult is 0 and every byte is down. A paused or canceled one is Idle (the user stopped it); anything else
    /// Failed, with the reason Steam gave.
    /// </summary>
    internal static SteamFollowResult FollowOutcome(bool manifestReadable, int? updateResult, long? toDownload, long? downloaded,
        SteamTransferState finalState = SteamTransferState.None, string? buildId = null, string? targetBuildId = null)
    {
        if (!manifestReadable) return new SteamFollowResult(SteamFollowOutcome.Failed, LostTrackMessage);
        if (finalState is SteamTransferState.Paused or SteamTransferState.Queued) return new SteamFollowResult(SteamFollowOutcome.Idle);
        if (updateResult is 2 or 3) return new SteamFollowResult(SteamFollowOutcome.Idle);
        if (updateResult is null) return new SteamFollowResult(SteamFollowOutcome.Failed, LostTrackMessage);
        if (updateResult is not 0) return new SteamFollowResult(SteamFollowOutcome.Failed, SteamDownloadError(updateResult) ?? LostTrackMessage);
        if (toDownload is > 0 && (downloaded ?? 0) < toDownload) return new SteamFollowResult(SteamFollowOutcome.Failed, "Steam's download did not finish.");
        if (targetBuildId is { } target && !BuildLanded(buildId, target))
            return new SteamFollowResult(SteamFollowOutcome.Failed, "Steam's download did not finish.");
        return new SteamFollowResult(SteamFollowOutcome.Completed);
    }

    internal static bool BuildLanded(string? buildId, string target) =>
        buildId is not null &&
        (long.TryParse(buildId.Trim(), out var landed) && long.TryParse(target.Trim(), out var wanted)
            ? landed >= wanted
            : string.Equals(buildId.Trim(), target.Trim(), StringComparison.Ordinal));

    internal sealed record AppManifestSnapshot(
        string? Name,
        string? StateFlags,
        long? BytesToDownload,
        long? BytesDownloaded,
        long? BytesToStage,
        long? BytesStaged,
        string? BuildId,
        string? TargetBuildId,
        int? UpdateResult = null,
        SteamManifestRevision Revision = default);

    private static bool HasOpenSteamTransfer(AppManifestSnapshot snap, AppManifestSnapshot baseline)
    {
        var downloadOpen = snap.BytesToDownload is > 0 &&
                           (snap.BytesDownloaded is null || snap.BytesDownloaded < snap.BytesToDownload);
        var stageOpen = snap.BytesToStage is > 0 &&
                        (snap.BytesStaged is null || snap.BytesStaged < snap.BytesToStage);
        if (!downloadOpen && !stageOpen) return false;
        return snap.BytesToDownload != baseline.BytesToDownload ||
               snap.BytesDownloaded != baseline.BytesDownloaded ||
               snap.BytesToStage != baseline.BytesToStage ||
               snap.BytesStaged != baseline.BytesStaged;
    }

    private static bool SnapshotNeedsUpdate(AppManifestSnapshot snapshot)
    {
        var flags = snapshot.StateFlags ?? "";
        return SteamStateFlags.IsUpdateAvailable(flags, installed: true, snapshot.BytesToDownload, snapshot.BytesDownloaded) ||
               SteamStateFlags.HasPendingTargetBuild(snapshot.BuildId, snapshot.TargetBuildId);
    }

    private static AppManifestSnapshot ReadAppManifestSnapshot(string appId) => ReadAppManifestSnapshotFrom(FindAppManifestPath(appId));

    internal static AppManifestSnapshot ReadAppManifestSnapshot(string steamRoot, string appId) =>
        ReadAppManifestSnapshotFrom(FindAppManifestPath(steamRoot, appId));

    private static AppManifestSnapshot ReadAppManifestSnapshotFrom(string? path)
    {
        if (path is null || !File.Exists(path))
            return new AppManifestSnapshot(null, null, null, null, null, null, null, null);
        try
        {
            var file = SteamManifestFile.Read(path);
            if (!file.Readable)
                return new AppManifestSnapshot(null, null, null, null, null, null, null, null);
            var fields = SteamProtocol.ParseAcfFields(file.Text!);
            // A manifest whose StateFlags do not parse cannot describe a transfer:
            // its byte counters are not a sample of anything Steam is doing.
            if (!SteamStateFlags.TryParse(fields.GetValueOrDefault("StateFlags"), out _))
                return new AppManifestSnapshot(null, null, null, null, null, null, null, null);
            var name = fields.GetValueOrDefault("name");
            var flags = fields.GetValueOrDefault("StateFlags");
            long? to = null, done = null, toStage = null, staged = null;
            if (long.TryParse(fields.GetValueOrDefault("BytesToDownload"), out var btd))
                to = btd;
            if (long.TryParse(fields.GetValueOrDefault("BytesDownloaded"), out var bd))
                done = bd;
            if (long.TryParse(fields.GetValueOrDefault("BytesToStage"), out var bts))
                toStage = bts;
            if (long.TryParse(fields.GetValueOrDefault("BytesStaged"), out var bs))
                staged = bs;
            var buildId = fields.GetValueOrDefault("buildid");
            var targetBuildId = fields.GetValueOrDefault("TargetBuildID");
            int? updateResult = int.TryParse(fields.GetValueOrDefault("UpdateResult"), out var ur) ? ur : null;
            var revision = new SteamManifestRevision(updateResult,
                long.TryParse(fields.GetValueOrDefault("LastUpdated"), out var updated) ? updated : null,
                file.Length, file.WrittenAt,
                long.TryParse(targetBuildId, out var target) ? target : null);
            return new AppManifestSnapshot(name, flags, to, done, toStage, staged, buildId, targetBuildId, updateResult, revision);
        }
        catch
        {
            return new AppManifestSnapshot(null, null, null, null, null, null, null, null);
        }
    }

    /// <summary>
    /// The content log tail and the downloading/install directory walks are the
    /// expensive part of an install watch. Re-reading them on every 400ms tick
    /// spent hundreds of milliseconds of disk I/O per second against the same
    /// drive Steam is writing the download to. The ACF counters stay live; only
    /// these two samples are held for a beat.
    /// </summary>
    private sealed class SteamWatchSampler
    {
        private static readonly TimeSpan SampleInterval = TimeSpan.FromSeconds(2);

        private DateTimeOffset _contentAtUtc = DateTimeOffset.MinValue;
        private SteamContentLogProgress.Job? _job;
        private DateTimeOffset _sizeAtUtc = DateTimeOffset.MinValue;
        private long _installedBytes;

        public SteamTransferProgress.Sample ReadTransfer(
            string appId,
            string? steamRoot,
            AppManifestSnapshot snap,
            AppManifestSnapshot baseline)
        {
            var now = DateTimeOffset.UtcNow;
            if (now - _contentAtUtc >= SampleInterval)
            {
                _job = SteamContentLogProgress.TryReadLatest(steamRoot, appId);
                _contentAtUtc = now;
            }

            var busy = SteamStateFlags.IsBusy(
                snap.StateFlags, snap.BytesToDownload, snap.BytesDownloaded);
            return SteamTransferProgress.Resolve(
                snap.BytesDownloaded,
                snap.BytesToDownload,
                snap.BytesStaged,
                snap.BytesToStage,
                busy,
                baseline.BytesDownloaded,
                baseline.BytesToDownload,
                _job,
                baselineStaged: baseline.BytesStaged,
                baselineToStage: baseline.BytesToStage,
                stateFlags: long.TryParse(snap.StateFlags, out var state) ? state : null);
        }

        public long ReadInstalledSize(string? path)
        {
            var now = DateTimeOffset.UtcNow;
            if (now - _sizeAtUtc < SampleInterval)
                return _installedBytes;
            _installedBytes = TryDirSize(path);
            _sizeAtUtc = now;
            return _installedBytes;
        }
    }

    private readonly record struct ManifestAccount(bool Owned, bool Denied, bool FamilyShared, string? Lender, SteamPlaytime.Entry? Play);

    private static async Task<List<GameEntry>> ReadManifestsAsync(IReadOnlyList<(string SteamApps, string Acf)> manifests,
        IReadOnlyDictionary<string, SteamAppInfoNames.Entry> appNames, IReadOnlySet<string>? heldInHubs,
        Func<string, IReadOnlyDictionary<string, string>, ManifestAccount>? claims, CancellationToken ct)
    {
        if (manifests.Count == 0) return [];
        var entries = new GameEntry?[manifests.Count];
        var indices = Enumerable.Range(0, manifests.Count);
        await Parallel.ForEachAsync(indices, new ParallelOptions
        {
            CancellationToken = ct,
            MaxDegreeOfParallelism = Math.Clamp(Environment.ProcessorCount, 2, 8),
        }, async (index, token) =>
        {
            token.ThrowIfCancellationRequested();
            var (steamApps, acf) = manifests[index];
            try
            {
                var manifest = await File.ReadAllTextAsync(acf, token).ConfigureAwait(false);
                var fields = SteamProtocol.ParseAcfFields(manifest);
                if (!SteamProtocol.TryParseAppManifest(fields, out var appId, out var name, out var installDir, out var size)
                    || appId is null || name is null)
                    return;

                var path = string.IsNullOrWhiteSpace(installDir)
                    ? null
                    : Path.Combine(steamApps, "common", installDir);
                var pathExists = path is not null && Directory.Exists(path);

                // Hide redistributables / runtimes. Demos never become
                // tiles. Tools and soundtracks stay until LibraryService
                // applies Show tools.
                if (IsAlwaysHiddenSteamEntry(appId, name, installDir))
                    return;

                string? steamType = null;
                string? parentAppId = null;
                if (appNames.TryGetValue(appId, out var appInfo))
                {
                    if (!string.IsNullOrWhiteSpace(appInfo.Type))
                        steamType = appInfo.Type;
                    if (!string.IsNullOrWhiteSpace(appInfo.ParentAppId))
                        parentAppId = appInfo.ParentAppId;
                }

                // StateFlags is a bitfield — do not compare to the string "4".
                var stateFlags = fields.GetValueOrDefault("StateFlags");
                var installed = SteamStateFlags.IsInstalledPresence(pathExists, stateFlags, fields.GetValueOrDefault("buildid"));
                if (claims is null && !installed) return;
                if (!CatalogHygiene.KeepSteamType(steamType, showTools: true, installed: installed))
                    return;
                long? bytesToDownload = null;
                long? bytesDownloaded = null;
                if (long.TryParse(fields.GetValueOrDefault("BytesToDownload"), out var btd) && btd > 0)
                    bytesToDownload = btd;
                if (long.TryParse(fields.GetValueOrDefault("BytesDownloaded"), out var bd) && bd >= 0)
                    bytesDownloaded = bd;
                var buildId = fields.GetValueOrDefault("buildid");
                var targetBuildId = fields.GetValueOrDefault("TargetBuildID");
                var updateAvailable = SteamStateFlags.IsUpdateAvailable(
                    stateFlags, installed, bytesToDownload, bytesDownloaded) ||
                    SteamStateFlags.HasPendingTargetBuild(buildId, targetBuildId);
                var account = claims?.Invoke(appId, fields) ?? default;
                var play = account.Play;
                var ownedByActiveAccount = account.Owned;
                var ownershipVerified = ownedByActiveAccount || account.Denied;
                var familyShared = account.FamilyShared;
                var playable = ownedByActiveAccount || familyShared;
                var preloaded = !installed && SteamStateFlags.IsPreloaded(stateFlags, bytesToDownload, bytesDownloaded);
                var entitlementStatus = !ownershipVerified && !familyShared
                    ? "Ownership unverified"
                    : playable
                        ? (installed ? (updateAvailable ? "Update" : "Ready") : preloaded ? "Preloaded" : "Not installed")
                        : "Buy again";

                var includes = claims is null ? null : SteamGameHubs.Includes(appId, name, heldInHubs, manifest);
                entries[index] = new GameEntry
                {
                    Id = "steam:" + appId,
                    Title = includes?[0].Title ?? name,
                    Includes = includes,
                    Store = StoreKind.Steam,
                    Installed = installed,
                    Owned = playable,
                    FamilyShared = familyShared,
                    SharedBy = account.Lender,
                    EntitlementState = !ownershipVerified && !familyShared
                        ? EntitlementState.Unverified
                        : playable
                            ? EntitlementState.Owned
                            : EntitlementState.NotOwned,
                    // A preload is downloaded: Steam installs it on release day and refuses before.
                    CanInstall = !installed && playable && !preloaded,
                    // The manifest is this PC's own word that Steam wants an update. Only a license
                    // known to be gone hides it; Steam closed (no answer on ownership) does not.
                    UpdateAvailable = updateAvailable && (playable || !ownershipVerified),
                    Path = path,
                    LaunchTarget = appId,
                    ParentAppId = parentAppId,
                    SteamAppType = steamType,
                    // Native CoverArtService resolves official Steam art into its cache.
                    CoverUrl = null,
                    SizeBytes = size,
                    PlaytimeMinutes = play is { Minutes: > 0 } ? play.Value.Minutes : null,
                    LastPlayedUtc = play is { Minutes: > 0 } ? play.Value.LastPlayedUtc : null,
                    Status = entitlementStatus,
                    Deps = new[] { "Steam client" },
                    LaunchNote = familyShared
                        ? SteamAccountLibrary.FamilyNote(account.Lender, "Launches through Steam.")
                        : !ownershipVerified
                            ? "Installed files found. Ownership is unverified for the active Steam account."
                            : ownedByActiveAccount
                                ? "Ownership verified for this Steam account. Launches through Steam."
                                : "Installed files found, but this Steam account does not currently own the game. Buy it again through Steam.",
                };
            }
            catch (OperationCanceledException) when (token.IsCancellationRequested) { throw; }
            catch { /* skip corrupt manifests */ }
        }).ConfigureAwait(false);
        return entries.OfType<GameEntry>().ToList();
    }

    private static List<(string SteamApps, string Acf)> CollectManifests(string steamRoot, CancellationToken ct)
    {
        var manifests = new List<(string SteamApps, string Acf)>();
        foreach (var lib in CollectLibraryFolders(steamRoot))
        {
            ct.ThrowIfCancellationRequested();
            var steamApps = Path.Combine(lib, "steamapps");
            if (!Directory.Exists(steamApps)) continue;
            foreach (var acf in Directory.EnumerateFiles(steamApps, "appmanifest_*.acf"))
                manifests.Add((steamApps, acf));
        }
        return manifests;
    }

    private static string? FindAppManifestPath(string appId) =>
        ResolveSteamRoot() is { } root ? FindAppManifestPath(root, appId) : null;

    internal static string? FindAppManifestPath(string steamRoot, string appId)
    {
        foreach (var lib in CollectLibraryFolders(steamRoot))
        {
            var p = Path.Combine(lib, "steamapps", $"appmanifest_{appId}.acf");
            if (File.Exists(p)) return p;
        }
        return null;
    }

    public bool CanRepair(GameEntry game) =>
        game.Installed && SteamProtocol.IsValidAppId(game.LaunchTarget) && ResolveSteamExe() is not null;

    public async Task<InstallResult> RepairAsync(
        GameEntry game,
        IProgress<InstallProgress>? progress,
        CancellationToken ct = default)
    {
        var appId = game.LaunchTarget;
        if (!SteamProtocol.IsValidAppId(appId))
            return new InstallResult { Ok = false, Message = "Missing or invalid Steam app id." };
        var steamExe = ResolveSteamExe();
        if (steamExe is null)
            return new InstallResult { Ok = false, Message = "Steam is not installed." };

        Report(game.Id, progress, InstallPhase.Verifying, null, "Asking Steam to verify files…");
        try
        {
            using var hider = StoreWindowHider.ForSteam();
            hider.Start(TimeSpan.FromMinutes(35));
            if (!ProcessHelper.IsProcessRunning("steam"))
            {
                // What waited in Exo's record goes in before Steam starts: closed, the files are free to write.
                await SteamPendingSettings.BeforeStartAsync(ct, () =>
                {
                    using (ProcessHelper.StartHidden(steamExe, SteamUpdateCommandPlan.HiddenClientStartArguments())) { }
                }).ConfigureAwait(false);
                await WaitForSteamCommandListenerAsync(ct).ConfigureAwait(false);
            }

            using var verificationRequest = ProcessHelper.StartHidden(
                steamExe,
                [.. SteamUpdateCommandPlan.HiddenClientStartArguments(), SteamProtocol.ValidateUri(appId)]);
            if (verificationRequest is null)
                return new InstallResult { Ok = false, Message = "Steam verification could not be started." };

            var start = DateTimeOffset.UtcNow;
            var verification = new SteamVerificationEvidence();
            while (!ct.IsCancellationRequested)
            {
                var snap = ReadAppManifestSnapshot(appId);
                var state = verification.Observe(snap.StateFlags, snap.BytesToDownload, snap.BytesDownloaded,
                    DateTimeOffset.UtcNow - start, ct.IsCancellationRequested);
                if (state == SteamVerificationStatus.Confirmed)
                {
                    Report(game.Id, progress, InstallPhase.Completed, 100, "Files verified.");
                    return new InstallResult { Ok = true, Message = "Steam verified the files.", Path = game.Path };
                }

                if (state == SteamVerificationStatus.Unconfirmed)
                {
                    const string message = "Steam received the request, but Exo could not confirm verification. Check Steam Downloads.";
                    Report(game.Id, progress, InstallPhase.Failed, null, message);
                    return new InstallResult { Ok = false, Message = message };
                }

                if (state == SteamVerificationStatus.TimedOut)
                {
                    Report(game.Id, progress, InstallPhase.Failed, null, "Steam verify timed out.");
                    return new InstallResult { Ok = false, Message = "Steam did not finish verifying files." };
                }

                Report(game.Id, progress, InstallPhase.Verifying,
                    null, state == SteamVerificationStatus.Verifying ? "Steam is verifying files…" : "Waiting for Steam to start verification…");
                await Task.Delay(500, ct).ConfigureAwait(false);
            }

            Report(game.Id, progress, InstallPhase.Cancelled, null, "Canceled.");
            return new InstallResult { Ok = false, Message = "Canceled." };
        }
        catch (OperationCanceledException)
        {
            Report(game.Id, progress, InstallPhase.Cancelled, null, "Canceled.");
            return new InstallResult { Ok = false, Message = "Canceled." };
        }
        catch (Exception ex)
        {
            var failed = CliFailure.Describe("Steam", "verify", game.Title, ex);
            Report(game.Id, progress, InstallPhase.Failed, null, failed);
            return new InstallResult { Ok = false, Message = failed };
        }
    }

    public async Task<LaunchResult> LaunchAsync(GameEntry game, LaunchOptions options, CancellationToken ct = default)
    {
        HiddenStoreRuntime.EndHeldReveal(StoreKind.Steam); // what an earlier launch left open for the player ends with it
        var appId = game.LaunchTarget;
        if (!SteamProtocol.IsValidAppId(appId))
            return new LaunchResult { Ok = false, Message = "Missing or invalid Steam app id." };

        var steamExe = ResolveSteamExe();
        if (steamExe is null)
            return new LaunchResult { Ok = false, Message = "Steam could not be found. Open Steam once, then try Play again." };

        // "Launch without anti-cheat" in Properties: Steam's own entry for it, by its option word. Frame generation and the
        // rest were judged for that entry as the launch began; an entry Steam no longer offers is never swapped for the
        // protected one here, where what went into the game for the other was not taken out.
        var withoutAntiCheat = Services.AntiCheatCheck.WithoutAntiCheatLaunch(game);
        if (withoutAntiCheat is null && Services.AntiCheatCheck.ChoseWithoutAntiCheat(game))
            return new LaunchResult { Ok = false, Message = $"Steam no longer offers {game.Title} without its anti-cheat. Pick Launch with anti-cheat in Properties." };

        var installPath = FindInstalled(appId)?.Path ?? game.Path;
        ct.ThrowIfCancellationRequested();

        // Suppress Steam chrome for the whole handoff. The old
        // 5s hide + Restore on dispose was exactly what flashed Steam on Play.
        using var hider = StoreWindowHider.ForSteam();
        if (options.MinimizeStoreUi)
            hider.Start(SteamProcessPath.LaunchChromeSuppressionTimeout);

        void QuietSteam()
        {
            if (options.MinimizeStoreUi && !HiddenStoreRuntime.IsSuspended(StoreKind.Steam))
                MinimizeSteamUi();
        }
        async Task RevealSteamAsync()
        {
            // Ends when Steam closes, with the next launch through Steam, or in 30 minutes.
            HiddenStoreRuntime.HoldUntilNextLaunch(StoreKind.Steam, "steam launch needs the player", TimeSpan.FromMinutes(30));
            hider.Dispose();
            StoreWindowHider.RestoreStoreWindows(StoreWindowHider.SteamProcessNames);
            try
            {
                // Steam may be closed here: what waited goes in before it starts and reads its settings.
                await SteamPendingSettings.BeforeStartAsync(ct, () =>
                {
                    using (ProcessHelper.StartHidden(steamExe, [SteamProtocol.OpenMainUri()])) { }
                }).ConfigureAwait(false);
            }
            catch (OperationCanceledException) when (ct.IsCancellationRequested) { throw; }
            catch { }
        }

        try
        {
            var alreadyRunningPid = FindEligibleRunningPid(installPath);
            if (alreadyRunningPid is int pid)
            {
                QuietSteam();
                return new LaunchResult
                {
                    Ok = true,
                    Message = "Already running",
                    ProcessId = pid,
                    BackendStarted = "steam",
                };
            }

            if (!ProcessHelper.IsProcessRunning("steam"))
            {
                ct.ThrowIfCancellationRequested();
                // What waited in Exo's record goes in before Steam starts: closed, the files are free to write.
                await SteamPendingSettings.BeforeStartAsync(ct, () =>
                {
                    using (ProcessHelper.StartHidden(steamExe, SteamUpdateCommandPlan.HiddenClientStartArguments())) { }
                }).ConfigureAwait(false);
                await WaitForSteamCommandListenerAsync(ct).ConfigureAwait(false);
            }

            // Address the resolved installation directly. The OS protocol handler
            // can still point at an old drive after Steam has been moved.
            var processIdsBeforeLaunch = SnapshotRunningPids(installPath);
            ct.ThrowIfCancellationRequested();
            using var gameEula = SteamGameEulaPromptAutomator.Arm(
                steamExe, game.Title, SteamProcessPath.LaunchChromeSuppressionTimeout, ct);
            if (withoutAntiCheat is not null)
            {
                // steam://launch/<id>/<option> runs that Play-menu entry with no dialog; it carries no arguments.
                if (!string.IsNullOrWhiteSpace(options.ExtraArgs)) AppLog.Info($"Steam launch without anti-cheat: {game.Title} starts without Exo's launch options.");
                ProcessHelper.StartHidden(steamExe, [SteamProtocol.LaunchEntryUri(appId, withoutAntiCheat.Option)]);
            }
            else
                ProcessHelper.StartHidden(steamExe,
                    SteamProtocol.LaunchArguments(appId, options.ExtraArgs));

            QuietSteam();

            // Wait for a real game process — keep poking hide while we wait.
            var gamePid = await WaitForGameProcessAsync(
                    installPath,
                    appId,
                    SteamProcessPath.LaunchHandoffTimeout,
                    ct,
                    processIdsBeforeLaunch,
                    onPoll: QuietSteam)
                .ConfigureAwait(false);

            ct.ThrowIfCancellationRequested();

            QuietSteam();

            if (gamePid is null && !SteamStateFlags.IsAppRunning(ReadAppManifestSnapshot(appId).StateFlags))
            {
                // Steam never finished signing in because its servers are down: Play offers its offline mode, Steam stays hidden.
                if (Path.GetDirectoryName(steamExe) is { } steamRoot && SteamOutage.ForPlay(steamRoot, launchStalled: true) is { } outage)
                    return SteamOutage.PlayAnswer(outage.Cause, outage.Offer);
                await RevealSteamAsync().ConfigureAwait(false);
                return new LaunchResult
                {
                    Ok = false,
                    Message = SteamProcessPath.LaunchNeedsAttention,
                    BackendStarted = "steam",
                };
            }

            QuietSteam();
            return new LaunchResult
            {
                Ok = true,
                Message = "Running",
                ProcessId = gamePid,
                BackendStarted = "steam",
            };
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            return new LaunchResult { Ok = false, Message = CliFailure.Launch(game.Title, ex), BackendStarted = "steam" };
        }
        finally
        {
            QuietSteam();
        }
    }

    /// <summary>
    /// PID of a process whose executable is actually below the install folder.
    /// </summary>
    private static async Task<int?> WaitForGameProcessAsync(
        string? installPath,
        string appId,
        TimeSpan timeout,
        CancellationToken ct,
        ISet<int> processIdsBeforeLaunch,
        Action? onPoll = null)
    {
        var deadline = DateTimeOffset.UtcNow + timeout;
        var busyDeadline = deadline + SteamProcessPath.LaunchBusyExtension;
        while (!ct.IsCancellationRequested)
        {
            try { onPoll?.Invoke(); } catch { /* */ }

            var snap = ReadAppManifestSnapshot(appId);
            if (SteamStateFlags.IsAppRunning(snap.StateFlags))
                return FindRunningPid(installPath, processIdsBeforeLaunch);

            var hit = FindRunningPid(installPath, processIdsBeforeLaunch);
            if (hit is int candidatePid)
            {
                // A launcher/bootstrap can briefly exist below the install folder
                // even when Steam did not start a real game. Do not credit the
                // handoff until the fresh candidate survives a short grace.
                await Task.Delay(SteamProcessPath.LaunchProcessConfirmationWindow, ct)
                    .ConfigureAwait(false);
                var confirmed = SteamProcessPath.ConfirmFreshGameProcess(
                    candidatePid,
                    IsProcessStillAlive);
                if (confirmed is not null) return confirmed;
            }

            var now = DateTimeOffset.UtcNow;
            var busy = SteamStateFlags.IsBusy(snap.StateFlags, snap.BytesToDownload, snap.BytesDownloaded);
            if (!SteamProcessPath.ShouldKeepWaiting(now, deadline, busyDeadline, busy))
                break;

            await Task.Delay(400, ct).ConfigureAwait(false);
        }

        ct.ThrowIfCancellationRequested();
        return FindRunningPid(installPath, processIdsBeforeLaunch);
    }

    private static bool IsProcessStillAlive(int processId)
    {
        try
        {
            using var process = Process.GetProcessById(processId);
            return !process.HasExited;
        }
        catch { return false; }
    }

    private static HashSet<int> SnapshotRunningPids(string? installPath)
    {
        var processIds = new HashSet<int>();
        if (string.IsNullOrWhiteSpace(installPath) || !Directory.Exists(installPath))
            return processIds;

        foreach (var row in ProcessSnapshot.Read())
        {
            if (row.Pid <= 4) continue;
            var path = ProcessHelper.TryGetExecutablePath(row.Pid);
            if (!string.IsNullOrWhiteSpace(path) && SteamProcessPath.IsWithinInstall(installPath, path))
                processIds.Add(row.Pid);
        }

        return processIds;
    }

    private static int? FindEligibleRunningPid(string? installPath) =>
        FindRunningPid(installPath, processIdsBeforeLaunch: null);

    private static int? FindRunningPid(string? installPath, ISet<int>? processIdsBeforeLaunch)
    {
        if (string.IsNullOrWhiteSpace(installPath) || !Directory.Exists(installPath))
            return null;
        foreach (var row in ProcessSnapshot.Read())
        {
            if (row.Pid <= 4) continue;
            var path = ProcessHelper.TryGetExecutablePath(row.Pid);
            if (string.IsNullOrWhiteSpace(path)) continue;
            var name = ProcessSnapshot.StripExe(row.Name);
            var eligible = processIdsBeforeLaunch is null
                ? SteamProcessPath.IsEligibleGameProcess(row.Pid, name, path, installPath)
                : SteamProcessPath.IsEligibleNewGameProcess(
                    row.Pid, name, path, installPath, processIdsBeforeLaunch);
            if (eligible)
                return row.Pid;
        }
        return null;
    }

    public async Task<InstallResult> UninstallAsync(GameEntry game, CancellationToken ct = default)
    {
        var appId = game.LaunchTarget;
        if (!SteamProtocol.IsValidAppId(appId))
            return new InstallResult { Ok = false, Message = "Missing or invalid Steam app id." };

        var steamExe = ResolveSteamExe();
        if (steamExe is null)
            return new InstallResult { Ok = false, Message = "Steam is not installed." };

        try
        {
            if (FindAppManifestPath(appId) is null)
                return new InstallResult { Ok = true, Message = "Already removed from Steam." };

            using var hider = StoreWindowHider.ForSteam();
            hider.Start(TimeSpan.FromMinutes(60));
            if (!ProcessHelper.IsProcessRunning("steam"))
            {
                // What waited in Exo's record goes in before Steam starts: closed, the files are free to write.
                await SteamPendingSettings.BeforeStartAsync(ct, () =>
                {
                    using (ProcessHelper.StartHidden(steamExe, SteamUpdateCommandPlan.HiddenClientStartArguments())) { }
                }).ConfigureAwait(false);
                await WaitForSteamCommandListenerAsync(ct).ConfigureAwait(false);
            }

            AppLog.Info($"Steam uninstall request: gameId={game.Id}; appId={appId}.");
            var ipc = await CommandSteamIpcAsync(
                    "uninstall",
                    appId,
                    ct,
                    retryCommandFailure: false)
                .ConfigureAwait(false);
            // IPC targets the app ID. Never click a generic client dialog:
            // reused Steam processes do not identify this removal operation.
            // steam://uninstall asks to confirm in Steam's own dialog: held until this removal is over.
            using var confirmation = ipc != SteamIpcStatus.Ok
                ? HiddenStoreRuntime.Suspend(StoreKind.Steam, "steam uninstall confirmation", TimeSpan.FromMinutes(15))
                : null;
            if (ipc != SteamIpcStatus.Ok)
            {
                ProcessHelper.StartHidden(
                    steamExe,
                    [.. SteamUpdateCommandPlan.HiddenClientStartArguments(), SteamProtocol.UninstallUri(appId)]);
            }

            var uninstallingSeen = false;
            // Steam's dialog waits for the user, so its answer gets a minute; the helper's request starts at once.
            var deadline = DateTimeOffset.UtcNow + TimeSpan.FromSeconds(ipc == SteamIpcStatus.Ok ? 10 : 60);
            while (DateTimeOffset.UtcNow < deadline)
            {
                ct.ThrowIfCancellationRequested();
                await Task.Delay(500, ct).ConfigureAwait(false);
                if (FindAppManifestPath(appId) is null)
                {
                    return new InstallResult { Ok = true, Message = "Removed from Steam." };
                }

                var snap = ReadAppManifestSnapshot(appId);
                if (!uninstallingSeen &&
                    SteamStateFlags.TryParse(snap.StateFlags, out var flags) &&
                    (flags & SteamStateFlags.Uninstalling) != 0)
                {
                    uninstallingSeen = true;
                    deadline = DateTimeOffset.UtcNow + TimeSpan.FromMinutes(15);
                }
            }

            if (!uninstallingSeen)
            {
                hider.Dispose();
                return await StoreClientOpener.UninstallHandoffAsync(StoreKind.Steam, "Steam",
                    steamExe, StoreWindowHider.SteamMainProcessNames, ct).ConfigureAwait(false);
            }
            return new InstallResult
            {
                Ok = false,
                Message = "Steam is still removing this game. Try again in a minute.",
            };
        }
        catch (OperationCanceledException) { throw; }
        catch (Exception ex)
        {
            return new InstallResult { Ok = false, Message = CliFailure.Describe("Steam", "uninstall", game.Title, ex) };
        }
    }

    public InstallProgress GetDownloadProgress(string gameId) =>
        _progress.TryGetValue(gameId, out var p) ? p : new InstallProgress { GameId = gameId, Phase = InstallPhase.Idle };

    public Task CleanupAfterExitAsync(GameEntry game, LaunchOptions options, CancellationToken ct = default)
    {
        // Leave Steam alone after launch — closing steamwebhelper made chrome
        // flash back and also fought the user opening Steam manually.
        _ = game;
        _ = options;
        _ = ct;
        return Task.CompletedTask;
    }

    private void Report(
        string gameId,
        IProgress<InstallProgress>? progress,
        InstallPhase phase,
        double? pct,
        string status,
        long? downloaded = null,
        long? toDownload = null)
    {
        var p = new InstallProgress
        {
            GameId = gameId,
            Phase = phase,
            Percent = pct,
            BytesDownloaded = downloaded,
            BytesToDownload = toDownload,
            Status = status,
            CanCancel = phase is InstallPhase.Preparing or InstallPhase.Downloading or InstallPhase.Installing
                or InstallPhase.Verifying or InstallPhase.Allocating,
        };
        if (progress is not null) progress.Report(p);
        else _progress[gameId] = p;
    }

    /// <summary>
    /// Watcher JSON and adapter Reports both have to land in
    /// <see cref="GetDownloadProgress"/> or the orchestrator's 400ms resample
    /// republishes a stale "Starting…" snapshot and wipes the bar.
    /// </summary>
    private IProgress<InstallProgress> Track(IProgress<InstallProgress>? inner) =>
        new RelayProgress(p =>
        {
            if (!string.IsNullOrWhiteSpace(p.GameId))
                _progress[p.GameId] = p;
            inner?.Report(p);
        });

    private sealed class RelayProgress(Action<InstallProgress> on) : IProgress<InstallProgress>
    {
        public void Report(InstallProgress value) => on(value);
    }

    private static void MinimizeSteamUi() =>
        StoreWindowHider.HideOnce(StoreWindowHider.SteamProcessNames);

    private static (string Path, bool Installed)? FindInstalled(string appId)
    {
        var root = ResolveSteamRoot();
        if (root is null) return null;
        foreach (var lib in CollectLibraryFolders(root))
        {
            var acf = Path.Combine(lib, "steamapps", $"appmanifest_{appId}.acf");
            if (!File.Exists(acf)) continue;
            try
            {
                var fields = SteamProtocol.ParseAcfFields(File.ReadAllText(acf));
                if (!SteamProtocol.TryParseAppManifest(fields, out _, out _, out var installDir, out _))
                    continue;
                if (string.IsNullOrWhiteSpace(installDir)) continue;
                var path = Path.Combine(lib, "steamapps", "common", installDir);
                return (path, Directory.Exists(path));
            }
            catch { }
        }
        return null;
    }

    // Install/update/uninstall watches resolve the root and its library folders
    // on every poll tick. The registry read plus libraryfolders.vdf parse cost
    // more than the manifest read they exist to find; a few seconds of staleness
    // is invisible because a new library folder only matters on the next scan.
    private static readonly TimeSpan SteamPathTtl = TimeSpan.FromSeconds(5);
    private static readonly object SteamPathGate = new();
    private static string? _steamRoot;
    private static DateTimeOffset _steamRootAtUtc = DateTimeOffset.MinValue;
    private static string? _libraryFoldersRoot;
    private static List<string>? _libraryFolders;
    private static DateTimeOffset _libraryFoldersAtUtc = DateTimeOffset.MinValue;

    private static string? ResolveSteamRoot()
    {
        lock (SteamPathGate)
        {
            if (DateTimeOffset.UtcNow - _steamRootAtUtc < SteamPathTtl)
                return _steamRoot;
        }

        var resolved = ReadSteamRoot();
        lock (SteamPathGate)
        {
            _steamRoot = resolved;
            _steamRootAtUtc = DateTimeOffset.UtcNow;
        }
        return resolved;
    }

    private static string? ReadSteamRoot() => SteamInstallation.ResolveRoot();

    /// <summary>Public for Settings → Open Steam.</summary>
    public static string? TryResolveSteamExePublic() => ResolveSteamExe();

    private static string? ResolveSteamExe()
    {
        var root = ResolveSteamRoot();
        if (root is null) return null;
        var exe = Path.Combine(root, "steam.exe");
        return File.Exists(exe) ? exe : null;
    }

    private static IReadOnlyList<string> CollectLibraryFolders(string steamRoot)
    {
        lock (SteamPathGate)
        {
            if (_libraryFolders is not null &&
                string.Equals(_libraryFoldersRoot, steamRoot, StringComparison.OrdinalIgnoreCase) &&
                DateTimeOffset.UtcNow - _libraryFoldersAtUtc < SteamPathTtl)
                return _libraryFolders;
        }

        var folders = ReadLibraryFolders(steamRoot);
        lock (SteamPathGate)
        {
            _libraryFoldersRoot = steamRoot;
            _libraryFolders = folders;
            _libraryFoldersAtUtc = DateTimeOffset.UtcNow;
        }
        return folders;
    }

    private static List<string> ReadLibraryFolders(string steamRoot) =>
        [.. SteamTransferScan.LibraryFolders(steamRoot)];

    private static long TryDirSize(string? dir)
    {
        if (string.IsNullOrWhiteSpace(dir) || !Directory.Exists(dir)) return 0;
        try
        {
            long total = 0;
            var n = 0;
            foreach (var f in Directory.EnumerateFiles(dir, "*", SearchOption.AllDirectories))
            {
                try { total += new FileInfo(f).Length; } catch { }
                if (++n > 8000) break;
            }
            return total;
        }
        catch { return 0; }
    }

    private static string FormatBytes(long bytes)
    {
        if (bytes < 1024 * 1024) return $"{bytes / 1024.0:0.#} KB";
        if (bytes < 1024L * 1024 * 1024) return $"{bytes / (1024.0 * 1024):0.#} MB";
        return $"{bytes / (1024.0 * 1024 * 1024):0.##} GB";
    }
}

/// <summary>How a followed Steam transfer ended (see <see cref="SteamAdapter.FollowOutcome"/>).</summary>
internal enum SteamFollowOutcome { Idle, Completed, Failed }

internal sealed record SteamFollowResult(SteamFollowOutcome Outcome, string? Message = null);
