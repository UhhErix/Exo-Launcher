using System.Security.Cryptography;
using System.Text;

namespace ExoLauncher.Adapters;

internal static class SteamMoveSelection
{
    internal const int AlreadyMoving = 5;
    internal const int LibraryChanged = 6;

    internal static bool ValidFolders(int? source, IReadOnlyList<string> folders)
    {
        if (source is null or < 0 || source >= folders.Count || folders.Count is < 2 or > 64) return false;
        var unique = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var folder in folders)
        {
            if (string.IsNullOrWhiteSpace(folder) || !Path.IsPathFullyQualified(folder) ||
                folder.Contains('\0') || folder.Contains('\uFFFD')) return false;
            try
            {
                if (!unique.Add(Path.TrimEndingDirectorySeparator(Path.GetFullPath(folder)))) return false;
            }
            catch (Exception ex) when (ex is ArgumentException or IOException or NotSupportedException) { return false; }
        }
        return true;
    }

    internal static bool IsChoice(string? value) => value is { Length: 64 } && value.All(char.IsAsciiHexDigitUpper);

    internal static string Choice(uint appId, int source, int target, IReadOnlyList<string> folders)
    {
        var identity = FormattableString.Invariant($"{appId}:{source}:{target}\0{folders[source]}\0{folders[target]}");
        return Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(identity)));
    }

    internal static int Submit(uint appId, string choice, Func<bool> moving,
        Func<(int Source, IReadOnlyList<string> Folders)> read, Func<int, bool> submit)
    {
        if (moving()) return AlreadyMoving;
        var (source, folders) = read();
        var target = -1;
        if (ValidFolders(source, folders) && IsChoice(choice))
        {
            for (var i = 0; i < folders.Count; i++)
            {
                if (i == source || Choice(appId, source, i, folders) != choice) continue;
                target = i;
                break;
            }
        }
        if (moving()) return AlreadyMoving;
        if (target < 0) return LibraryChanged;
        var (latestSource, latestFolders) = read();
        if (source != latestSource || target >= latestFolders.Count || !ValidFolders(latestSource, latestFolders) ||
            Choice(appId, latestSource, target, latestFolders) != choice)
            return moving() ? AlreadyMoving : LibraryChanged;
        if (submit(target)) return 0;
        return moving() ? AlreadyMoving : 1;
    }
}
