using ExoLauncher.Adapters;

namespace ExoLauncher.Services;

/// <summary>Read-only Steam family-share hint from an app manifest.</summary>
internal static class SteamLibraryExtras
{
    internal static bool ManifestLooksFamilyShared(IReadOnlyDictionary<string, string> fields, string? steamId64,
        IReadOnlySet<string>? familyMemberIds = null, bool clientDenied = false)
    {
        if (clientDenied) return false;
        // A shared PC's manifests can remember an unrelated account's install.
        bool Lender(string key) => SteamAccountLibrary.LastOwnerIsFamilyMember(
            fields.GetValueOrDefault(key), steamId64, familyMemberIds);
        return Lender("LastOwner") || Lender("OwnerSteamID") || Lender("SharedBy") || Lender("BorrowedFrom");
    }
}
