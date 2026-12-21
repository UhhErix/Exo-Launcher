using System.Text.RegularExpressions;
using ExoLauncher.Adapters.Cli;

namespace ExoLauncher.Adapters;

internal sealed record SteamManifestFacts(
    string AppId,
    string? Name,
    int? StateFlags,
    long? BytesDownloaded,
    long? BytesToDownload,
    long? BytesStaged,
    long? BytesToStage,
    string? BuildId,
    string? TargetBuildId,
    int? UpdateResult,
    DateTimeOffset? WrittenAt = null)
{
    internal bool NeedsLog => !SteamStateFlags.IsTransferComplete(StateFlags?.ToString(),
        BytesDownloaded, BytesToDownload, BytesStaged, BytesToStage, BuildId, TargetBuildId);

    internal SteamTransferReading Classify(SteamTransferLog log) =>
        SteamTransferClassifier.Classify(manifestExists: true, StateFlags,
            BytesDownloaded, BytesToDownload, BytesStaged, BytesToStage,
            BuildId, TargetBuildId, UpdateResult, log, WrittenAt);
}

internal readonly record struct SteamTransferCandidate(SteamManifestFacts Facts, SteamTransferReading Reading)
{
    internal string AppId => Facts.AppId;
    internal string? Name => Facts.Name;
    internal bool Unreadable => Facts.StateFlags is null;
}

internal enum SteamManifestReadState { Missing, Unreadable, Readable }

internal readonly record struct SteamManifestReadResult(SteamManifestReadState State, SteamManifestFacts? Facts)
{
    internal bool Unreadable => State is SteamManifestReadState.Missing or SteamManifestReadState.Unreadable ||
                                Facts?.StateFlags is null;
}

internal sealed record SteamScanReport(IReadOnlyList<SteamTransferCandidate> Candidates, bool Complete);

internal static class SteamTransferScan
{
    internal static SteamScanReport Scan(string steamRoot)
    {
        var (libraries, complete) = Libraries(steamRoot);
        Dictionary<string, SteamTransferLog>? phases = null;
        var candidates = new List<SteamTransferCandidate>();
        foreach (var library in libraries)
        {
            if (!Manifests(library, out var found))
            {
                complete = false;
                continue;
            }
            foreach (var acf in found)
            {
                var appId = AppIdOf(acf);
                if (appId is null) continue;
                var file = SteamManifestFile.Read(acf);
                if (!file.Readable)
                {
                    candidates.Add(new SteamTransferCandidate(UnreadableFacts(appId), default));
                    continue;
                }
                var facts = ReadFacts(appId, file.Text!, file.WrittenAt);
                if (facts.StateFlags is null)
                {
                    candidates.Add(new SteamTransferCandidate(UnreadableFacts(appId), default));
                    continue;
                }
                var log = SteamTransferLog.Empty;
                if (facts.NeedsLog)
                {
                    phases ??= SteamContentLogProgress.ReadPhases(steamRoot);
                    log = phases.GetValueOrDefault(appId);
                }
                candidates.Add(new SteamTransferCandidate(facts, facts.Classify(log)));
            }
        }
        return new SteamScanReport(candidates, complete);
    }

    internal static SteamManifestReadResult Read(string steamRoot, string appId)
    {
        var (libraries, _) = Libraries(steamRoot);
        foreach (var library in libraries)
        {
            var acf = Path.Combine(library, "steamapps", $"appmanifest_{appId}.acf");
            if (!File.Exists(acf)) continue;
            var file = SteamManifestFile.Read(acf);
            if (!file.Readable) return new SteamManifestReadResult(SteamManifestReadState.Unreadable, null);
            var facts = ReadFacts(appId, file.Text!, file.WrittenAt);
            return facts.StateFlags is null
                ? new SteamManifestReadResult(SteamManifestReadState.Unreadable, null)
                : new SteamManifestReadResult(SteamManifestReadState.Readable, facts);
        }
        return new SteamManifestReadResult(SteamManifestReadState.Missing, null);
    }

    internal static SteamManifestFacts UnreadableFacts(string appId) =>
        new(appId, null, null, null, null, null, null, null, null, null);

    internal static SteamManifestFacts ReadFacts(string appId, string text, DateTimeOffset? writtenAt = null)
    {
        var fields = SteamProtocol.ParseAcfFields(text);
        return new SteamManifestFacts(
            appId,
            fields.GetValueOrDefault("name"),
            SteamStateFlags.TryParse(fields.GetValueOrDefault("StateFlags"), out var flags) ? flags : null,
            Number(fields, "BytesDownloaded"),
            Number(fields, "BytesToDownload"),
            Number(fields, "BytesStaged"),
            Number(fields, "BytesToStage"),
            fields.GetValueOrDefault("buildid"),
            fields.GetValueOrDefault("TargetBuildID"),
            Number(fields, "UpdateResult") is long result ? (int)result : null,
            writtenAt);
    }

    private static long? Number(IReadOnlyDictionary<string, string> fields, string key) =>
        long.TryParse(fields.GetValueOrDefault(key), out var value) ? value : null;

    private static string? AppIdOf(string acf)
    {
        var name = Path.GetFileNameWithoutExtension(acf);
        const string prefix = "appmanifest_";
        if (!name.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) return null;
        var appId = name[prefix.Length..];
        return SteamProtocol.IsValidAppId(appId) ? appId : null;
    }

    private static bool Manifests(string library, out string[] found) =>
        ManifestsIn(Path.Combine(library, "steamapps"), out found);

    private static bool ManifestsIn(string steamApps, out string[] found)
    {
        found = [];
        try
        {
            found = Directory.GetFiles(steamApps, "appmanifest_*.acf");
            return true;
        }
        catch
        {
            return false;
        }
    }

    private static string? LocalSteamApps(string? path)
    {
        if (string.IsNullOrWhiteSpace(path) || !Path.IsPathFullyQualified(path) ||
            path.Length < 3 || !char.IsAsciiLetter(path[0]) || path[1] != ':') return null;
        try
        {
            var resolved = FinalPath.Of(Path.Combine(Path.GetFullPath(path), "steamapps"));
            return resolved is { Length: >= 3 } && char.IsAsciiLetter(resolved[0]) && resolved[1] == ':' ? resolved : null;
        }
        catch (Exception ex) when (ex is ArgumentException or NotSupportedException or IOException) { return null; }
    }

    internal static HashSet<string>? InstalledManifestIds(string steamRoot)
    {
        var path = Path.Combine(steamRoot, "steamapps", "libraryfolders.vdf");
        if (SteamPlaytime.ReadSharedText(path) is not { } text ||
            SteamKeyValues.ParseUniqueText(text) is not { Keys.Count: 1 } root) return null;
        var folders = root.Section("libraryfolders");
        if (folders.Section("0") == SteamKeyValues.Empty) return null;
        var libraries = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var ids = new HashSet<string>(StringComparer.Ordinal);
        foreach (var index in folders.Keys)
        {
            if (index.Length == 0 || !index.All(char.IsAsciiDigit) || index.Length > 1 && index[0] == '0') return null;
            var entry = folders.Section(index);
            if (LocalSteamApps(entry.Value("path")) is not { } folder || !libraries.Add(folder) ||
                entry.Keys.Any(k => k.All(char.IsAsciiDigit)) || entry.Value("apps") is not null ||
                entry.Sections.Any(child => !child.Key.Equals("apps", StringComparison.OrdinalIgnoreCase))) return null;
            var apps = entry.Section("apps");
            if (apps.Sections.Any()) return null;
            foreach (var appId in apps.Keys)
            {
                if (!SteamProtocol.IsValidAppId(appId) || apps.Value(appId) is not { Length: > 0 } bytes ||
                    !bytes.All(char.IsAsciiDigit) || !ulong.TryParse(bytes, out _)) return null;
                ids.Add(appId);
            }
        }
        if (LocalSteamApps(steamRoot) is not { } primary) return null;
        libraries.Add(primary);
        foreach (var library in libraries)
        {
            if (!ManifestsIn(library, out var found)) return null;
            foreach (var file in found)
                if (AppIdOf(file) is { } id) ids.Add(id);
        }
        return SteamPlaytime.ReadSharedText(path) == text ? ids : null;
    }

    internal static IReadOnlyList<string> LibraryFolders(string steamRoot) => Libraries(steamRoot).Libraries;

    private static (List<string> Libraries, bool Complete) Libraries(string steamRoot)
    {
        var list = new List<string> { steamRoot };
        var vdf = Path.Combine(steamRoot, "steamapps", "libraryfolders.vdf");
        string text;
        try
        {
            text = File.ReadAllText(vdf);
        }
        catch
        {
            return (Known(steamRoot, list), false);
        }
        foreach (Match m in Regex.Matches(text, "\"path\"\\s+\"([^\"]+)\""))
        {
            var p = m.Groups[1].Value.Replace("\\\\", "\\");
            if (!list.Contains(p, StringComparer.OrdinalIgnoreCase)) list.Add(p);
        }
        Remember(steamRoot, list);
        return (list, true);
    }

    private static readonly object LibraryCacheGate = new();
    private static readonly Dictionary<string, string[]> KnownLibraries = new(StringComparer.OrdinalIgnoreCase);

    private static List<string> Known(string steamRoot, List<string> fallback)
    {
        lock (LibraryCacheGate)
        {
            return KnownLibraries.TryGetValue(steamRoot, out var known) ? [.. known] : fallback;
        }
    }

    private static void Remember(string steamRoot, List<string> libraries)
    {
        lock (LibraryCacheGate) KnownLibraries[steamRoot] = [.. libraries];
    }
}
