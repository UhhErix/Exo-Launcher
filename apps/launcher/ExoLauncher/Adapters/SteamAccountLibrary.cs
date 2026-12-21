using ExoLauncher.Adapters.Cli;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Adapters;

/// <summary>
/// Steam's per-account librarycache filenames plus appinfo names. Cache files
/// are name/history hints only; callers must supply a current authoritative
/// ownership snapshot before this helper emits an installable title.
/// </summary>
internal static class SteamAccountLibrary
{
    public static IReadOnlyList<string> ListCacheAppIds(string? cacheDirectory)
    {
        if (string.IsNullOrWhiteSpace(cacheDirectory) || !Directory.Exists(cacheDirectory))
            return Array.Empty<string>();

        var ids = new List<string>();
        foreach (var file in Directory.EnumerateFiles(cacheDirectory, "*.json"))
        {
            var id = Path.GetFileNameWithoutExtension(file);
            if (SteamProtocol.IsValidAppId(id))
                ids.Add(id);
        }

        return ids;
    }

    /// <summary>
    /// An app manifest's <c>LastOwner</c> (SteamID64 of the license Steam
    /// installs with) names another member of the account's family. Steam
    /// writes it when the download starts, so this holds mid-download too.
    /// </summary>
    internal static bool LastOwnerIsFamilyMember(
        string? lastOwner,
        string? selfSteamId64,
        IReadOnlySet<string>? familyMemberIds)
    {
        if (familyMemberIds is not { Count: > 0 } || SteamSelfIdentity.ToSteamId64(selfSteamId64) is not { } self ||
            SteamSelfIdentity.ToSteamId64(lastOwner) is not { } other || self == other ||
            !ulong.TryParse(other, out var owner))
            return false;
        var accountId = (owner & 0xFFFFFFFF).ToString(System.Globalization.CultureInfo.InvariantCulture);
        return familyMemberIds.Contains(accountId);
    }

    public static IReadOnlyList<GameEntry> UninstalledOwnedGames(
        IEnumerable<string> cacheAppIds,
        IReadOnlySet<string> presentAppIds,
        IReadOnlyDictionary<string, SteamAppInfoNames.Entry> names,
        IReadOnlySet<string>? authoritativeOwnedAppIds = null,
        IReadOnlySet<string>? familyAppIds = null,
        IReadOnlySet<string>? heldInHubs = null,
        Func<string, string?>? sharedBy = null)
    {
        ArgumentNullException.ThrowIfNull(cacheAppIds);
        ArgumentNullException.ThrowIfNull(presentAppIds);
        ArgumentNullException.ThrowIfNull(names);

        // librarycache filenames are account-local UI history, not a current
        // license list. Without an authoritative snapshot (Web API or the
        // signed-in Steam client via SteamClientIpc.QueryOwnedAsync) the
        // entitlement is unknown, so an uninstalled row must not become
        // Install/Download.
        if (authoritativeOwnedAppIds is null)
            return Array.Empty<GameEntry>();

        var games = new List<GameEntry>();
        foreach (var appId in cacheAppIds.Distinct(StringComparer.Ordinal))
        {
            if (!SteamProtocol.IsValidAppId(appId) || presentAppIds.Contains(appId))
                continue;
            if (!authoritativeOwnedAppIds.Contains(appId))
                continue;
            // Games only: type exactly "game", no parent (DLC, soundtrack,
            // bonus content, mod uploader), not a Steamworks/test app, and
            // not an extras title. Show tools never widens this shelf.
            if (!names.TryGetValue(appId, out var info) ||
                string.IsNullOrWhiteSpace(info.Name) ||
                !CatalogHygiene.IsOwnedUninstalledSteamGame(appId, info.Name, info.Type, info.ParentAppId))
                continue;

            var family = familyAppIds?.Contains(appId) == true;
            var includes = SteamGameHubs.Includes(appId, info.Name.Trim(), heldInHubs, null);
            games.Add(new GameEntry
            {
                Id = "steam:" + appId,
                Title = includes?[0].Title ?? info.Name.Trim(),
                Includes = includes,
                Store = StoreKind.Steam,
                Installed = false,
                Owned = true,
                FamilyShared = family,
                SharedBy = family ? sharedBy?.Invoke(appId) : null,
                EntitlementState = EntitlementState.Owned,
                CanInstall = true,
                UpdateAvailable = false,
                LaunchTarget = appId,
                ParentAppId = string.IsNullOrWhiteSpace(info.ParentAppId) ? null : info.ParentAppId,
                SteamAppType = "game",
                CoverSource = "steam",
                SizeBytes = info.SizeBytes is > 0 ? info.SizeBytes : null,
                Status = "Not installed",
                Deps = new[] { "Steam client" },
                LaunchNote = family
                    ? FamilyNote(sharedBy?.Invoke(appId), "Installs through Steam.")
                    : "Installs through Steam.",
            });
        }

        return games;
    }

    /// <summary>"Shared by Sam through Steam Family. …", or without a name when Steam's family names nobody.</summary>
    internal static string FamilyNote(string? sharedBy, string how) =>
        (string.IsNullOrWhiteSpace(sharedBy) ? "Shared through Steam Family. " : $"Shared by {sharedBy} through Steam Family. ") + how;
}
