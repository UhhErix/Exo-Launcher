using ExoLauncher.Models;

namespace ExoLauncher.Services;

/// <summary>
/// Walking a game's install for anti-cheat: the install root, the folder walk and the ancestors beside it, and the one
/// consent rule a change to a game's own files follows. Detection's tables are <see cref="AntiCheatCheck"/>'s, and an
/// install that cannot be read counts as protected.
/// </summary>
internal static class AntiCheatTree
{
    internal const string RiotVanguard = "Riot Vanguard";

    /// <summary>The consent Settings' one-time allow gives every game.</summary>
    internal const string AnyAntiCheat = "*";

    /// <summary>The install could not be read, so it cannot be cleared of anti-cheat.</summary>
    internal const string UnreadableInstall = "unreadable";

    /// <summary>Riot games, Riot Vanguard and installs Exo cannot read: no consent lifts these.</summary>
    internal static bool NeverAllowed(GameEntry game, string antiCheat) =>
        AntiCheatCheck.IsRiot(game) || AntiCheatCheck.IsUnknownLabel(antiCheat) ||
        AntiCheatCheck.Split(antiCheat).Any(name => name is RiotVanguard || AntiCheatCheck.IsUnknownLabel(name));

    /// <summary>
    /// The user's consent counts only for the anti-cheats it was given for: the full set, so consent for one does not
    /// carry to the game once it gains another.
    /// </summary>
    internal static bool Accepted(GameEntry game, string antiCheat, string? consented) =>
        !NeverAllowed(game, antiCheat) && consented is not null &&
        (consented == AnyAntiCheat || string.Equals(antiCheat, consented, StringComparison.OrdinalIgnoreCase));

    internal static string? AntiCheatInFolders(GameEntry game, CancellationToken ct) =>
        ResolveInstallRoot(game.Path) is { } root ? WalkInstall(game, root, ct) : null;

    private static string? WalkInstall(GameEntry game, string root, CancellationToken ct)
    {
        var program = game.LaunchTarget is { } target && Path.IsPathFullyQualified(target) && File.Exists(target) ? target
            : File.Exists(game.Path) ? game.Path : null;
        var ac = new AntiCheatCheck.Walker(root, program is null ? null : Path.GetDirectoryName(program));
        try
        {
            Walk(root, ac, 0, ct);
            AncestorAntiCheat(game.Path, root, ac);
            if (ac.Why is { } why) AppLog.Debug($"Anti-cheat walk unknown: gameId={game.Id}; {why}.");
            return ac.Result;
        }
        catch (OperationCanceledException) { throw; }
        catch { return UnreadableInstall; }
    }

    /// <summary>
    /// The install below <paramref name="dir"/>: every anti-cheat marker into <paramref name="ac"/>, which also learns
    /// whether the tree could be read whole (<see cref="AntiCheatCheck.Walker"/>).
    /// </summary>
    internal static void Walk(string dir, AntiCheatCheck.Walker ac, int depth, CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        if (depth > AntiCheatCheck.MaxDepth)
        {
            ac.Unknown("deeper than " + AntiCheatCheck.MaxDepth + " folders: " + dir);
            return;
        }
        List<string> entries;
        try { entries = Directory.EnumerateFiles(dir).ToList(); }
        catch (Exception ex) when (depth > 0 && ex is not OperationCanceledException)
        {
            ac.Unknown("unreadable: " + dir);
            return;
        }
        var rootOrExe = ac.AtRootOrExe(dir);
        foreach (var file in entries)
        {
            if (ac.Spent()) return;
            ac.Add(AntiCheatCheck.ForEntry(dir, Path.GetFileName(file), rootOrExe));
        }
        if (rootOrExe) foreach (var hit in AntiCheatCheck.PathMarkersIn(dir)) ac.Add(hit);

        List<string> children;
        try { children = Directory.EnumerateDirectories(dir).ToList(); }
        catch (Exception ex) when (depth > 0 && ex is not OperationCanceledException)
        {
            ac.Unknown("unreadable: " + dir);
            return;
        }
        foreach (var child in children)
        {
            ct.ThrowIfCancellationRequested();
            if (ac.Spent()) return;
            try
            {
                var info = new DirectoryInfo(child);
                // By name first: a junction or link called EasyAntiCheat is still that game's anti-cheat. Only its contents are never walked.
                if (AntiCheatCheck.ForEntry(dir, info.Name, rootOrExe) is { } found)
                {
                    ac.Add(found);
                    continue;
                }
                // Packed assets, videos, caches and logs: never an anti-cheat, sometimes most of the install.
                if (AntiCheatCheck.NoMarkerFolders.Contains(info.Name)) continue;
                if ((info.Attributes & FileAttributes.ReparsePoint) != 0)
                {
                    // A link is walked where it points, once and within the same budget.
                    if (ac.Link(info) is { } target) Walk(target, ac, depth + 1, ct);
                    continue;
                }
                Walk(child, ac, depth + 1, ct);
            }
            catch (OperationCanceledException) { throw; }
            catch (Exception) { ac.Unknown("unreadable: " + child); }
        }
    }

    /// <summary>
    /// A game known by its exe can keep anti-cheat beside the folder Exo walks
    /// (Game\Binaries\Win64\game.exe next to Game\EasyAntiCheat). Look up to
    /// three folders above, one level deep, stopping at a store library.
    /// </summary>
    private static void AncestorAntiCheat(string? gamePath, string root, AntiCheatCheck.Walker ac)
    {
        if (string.IsNullOrWhiteSpace(gamePath) || !File.Exists(gamePath)) return;
        var dir = Directory.GetParent(root);
        for (var level = 0; level < 3 && dir is not null && dir.Parent is not null; level++, dir = dir.Parent)
        {
            if (dir.Name is "common" or "steamapps" or "Epic Games" or "GOG Games" or "XboxGames" or "Program Files" or "Program Files (x86)")
                break;
            ac.Add(ShallowAntiCheat(dir.FullName));
        }
    }

    /// <summary>Every anti-cheat the folder's own entries name (one level), as one phrase; null for none or a folder that can't be read.</summary>
    private static string? ShallowAntiCheat(string dir)
    {
        var found = new SortedSet<string>(StringComparer.Ordinal);
        try
        {
            foreach (var entry in Directory.EnumerateFileSystemEntries(dir))
                if (AntiCheatCheck.ForEntry(dir, Path.GetFileName(entry), atRootOrExe: true) is { } hit) found.Add(hit);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException) { /* an unreadable redist folder says nothing either way */ }
        return found.Count == 0 ? null : AntiCheatCheck.Join(found);
    }

    internal static string? ResolveInstallRoot(string? path)
    {
        if (string.IsNullOrWhiteSpace(path)) return null;
        try
        {
            if (Directory.Exists(path))
                return Path.GetFullPath(path);
            if (File.Exists(path))
            {
                var dir = Path.GetDirectoryName(path);
                if (string.IsNullOrWhiteSpace(dir)) return null;
                var executableDir = new DirectoryInfo(Path.GetFullPath(dir));
                // Imported Unreal games often point to Project/Binaries/Win64
                // instead of the store's install directory. Require the actual
                // Unreal layout; never infer an ancestor or another game from
                // title words.
                if ((executableDir.Name.Equals("Win64", StringComparison.OrdinalIgnoreCase) ||
                     executableDir.Name.Equals("Win32", StringComparison.OrdinalIgnoreCase)) &&
                    executableDir.Parent is { Parent: { } project } binaries &&
                    binaries.Name.Equals("Binaries", StringComparison.OrdinalIgnoreCase) &&
                    Directory.Exists(Path.Combine(project.FullName, "Content")) &&
                    (project.Attributes & FileAttributes.ReparsePoint) == 0 &&
                    (binaries.Attributes & FileAttributes.ReparsePoint) == 0 &&
                    (executableDir.Attributes & FileAttributes.ReparsePoint) == 0)
                {
                    var install = project.Parent;
                    if (install is not null && Directory.Exists(Path.Combine(install.FullName, "Engine")))
                        return install.FullName;
                    return project.FullName;
                }
                return executableDir.FullName;
            }
        }
        catch
        {
            return null;
        }

        return null;
    }
}
