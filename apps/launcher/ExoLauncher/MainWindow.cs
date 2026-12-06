using System.Text.Json.Nodes;
using ExoLauncher.Helpers;
using ExoLauncher.Services;

namespace ExoLauncher;

public static partial class MainWindow
{
    internal const string CaptureMediaHost = "captures.exo-launcher.local";
    internal const string CaptureThumbHost = "capture-thumbs.exo-launcher.local";

    internal static string CaptureData => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "ExoLauncher", "capture");
    internal static string CaptureThumbs => Path.Combine(CaptureData, "thumbs");
    internal static string CaptureSettingsPath => Path.Combine(CaptureData, "settings.json");
    internal static string CaptureIndexPath => Path.Combine(CaptureData, "index.json");
    internal static string DefaultCaptureFolder => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.MyVideos), "Exo Captures");

    internal sealed class CaptureSettings
    {
        public int ReplaySeconds { get; set; } = 60;
        public string ReplayMode { get; set; } = "games";
        public bool Cursor { get; set; } = true;
        public string SaveReplayKeys { get; set; } = "Ctrl+Alt+F10";
        public string RecordKeys { get; set; } = "Ctrl+Alt+F9";
        public string SnipKeys { get; set; } = "Ctrl+Alt+F8";
        public bool PrintScreen { get; set; }
        public string AfterSnip { get; set; } = "edit";
        public string? Folder { get; set; }
        public int KeepGb { get; set; }
        public int KeepDays { get; set; }
        public bool AutoShrink { get; set; } = true;
        public bool CallVoices { get; set; }
        public List<string> Favourites { get; set; } = new();
    }

    internal sealed class CaptureMeta
    {
        public string? GameId { get; set; }
        public double DurationMs { get; set; }
        public string? Shrink { get; set; }
        [System.Text.Json.Serialization.JsonIgnore(Condition = System.Text.Json.Serialization.JsonIgnoreCondition.WhenWritingDefault)]
        public bool Derived { get; set; }
    }

    internal sealed record CaptureItem(
        string Id,
        string Kind,
        string Game,
        string? GameId,
        string Name,
        string Created,
        long Size,
        double? DurationMs,
        bool Favourite,
        string Url,
        string? Thumb,
        bool Derived);

    internal sealed record CaptureUpload(
        Services.DiscordClient.DiscordRest.Upload? File,
        string? Error,
        CaptureItem? Made);

    internal sealed class AddonReelEngine(CaptureAddon addon) : CaptureReel.IReelEngine
    {
        public async Task<IReadOnlyList<CaptureReel.Facts?>> FactsAsync(IReadOnlyList<string> paths, CancellationToken ct)
        {
            var reply = await addon.CallAsync("concat.facts", new JsonObject { ["paths"] = Paths(paths) }, ct).ConfigureAwait(false);
            var facts = new List<CaptureReel.Facts?>();
            foreach (var node in reply as JsonArray ?? [])
                facts.Add(node?["ok"]?.GetValue<bool>() == true
                    ? new CaptureReel.Facts(
                        node["signature"]?.GetValue<string>() ?? "",
                        (int)(node["width"]?.GetValue<double>() ?? 0),
                        (int)(node["height"]?.GetValue<double>() ?? 0),
                        node["fps"]?.GetValue<double>() ?? 0,
                        (int)(node["soundTracks"]?.GetValue<double>() ?? 0),
                        node["hdr"]?.GetValue<bool>() ?? false,
                        node["durationMs"]?.GetValue<double>() ?? 0)
                    : null);
            return facts;
        }

        public async Task<CaptureReel.JoinResult> JoinAsync(CaptureReel.JoinJob job, CancellationToken ct)
        {
            using var stop = ct.Register(() => _ = addon.CallAsync("concat.cancel", new JsonObject(), CancellationToken.None)
                .ContinueWith(t => { _ = t.Exception; }, TaskContinuationOptions.OnlyOnFaulted));
            var reply = await addon.CallAsync("concat", new JsonObject
            {
                ["paths"] = Paths(job.Paths),
                ["output"] = job.Output,
                ["mode"] = job.Mode == CaptureReel.JoinMode.Copy ? "copy" : "reencode",
                ["width"] = job.Width,
                ["height"] = job.Height,
                ["game"] = job.GameId ?? "",
            }, CancellationToken.None).ConfigureAwait(false);
            return reply?["ok"]?.GetValue<bool>() == true
                ? new CaptureReel.JoinResult(reply["path"]?.GetValue<string>(), null, null)
                : new CaptureReel.JoinResult(null, reply?["skipped"]?.GetValue<string>() ?? "failed", reply?["detail"]?.GetValue<string>());
        }

        private static JsonArray Paths(IReadOnlyList<string> paths) =>
            new(paths.Select(p => (JsonNode?)JsonValue.Create(p)).ToArray());
    }

    internal static Dictionary<string, GameRunState> RunningLibraryGames()
    {
        var installed = App.Services.Library.PeekCachedLibrary()
            .Where(g => g.Installed && !string.IsNullOrWhiteSpace(g.Path))
            .ToArray();
        return installed.Length == 0
            ? new Dictionary<string, GameRunState>()
            : App.Services.Launcher.GetGameRunStates(installed, underRootOnly: true)
                .Where(row => row.Value.IsRunning)
                .ToDictionary(row => row.Key, row => row.Value, StringComparer.OrdinalIgnoreCase);
    }

    internal static string CaptureFont()
    {
        var path = Path.Combine(AppContext.BaseDirectory, "Assets", "Fonts", "KatagamiSans-Variable.ttf");
        return File.Exists(path) ? path : "";
    }

    internal static bool CaptureHoldsCall(JsonNode? state) =>
        (state?["buffering"]?.GetValue<bool>() == true || state?["recording"]?.GetValue<bool>() == true)
        && state?["callVoices"]?.GetValue<bool>() != false;

    internal static string? CaptureHotkeyProblem(string keys)
    {
        if (keys.Length is 0 or > 40) return "Pick a key combination.";
        var parts = keys.Split('+', StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries);
        var key = parts.LastOrDefault() ?? "";
        bool ctrl = parts.Contains("Ctrl"), alt = parts.Contains("Alt"), shift = parts.Contains("Shift"), win = parts.Contains("Win");
        if (win) return "Windows keeps Win combinations for itself.";
        if (!ctrl && !alt && !(key.Length > 1 && key[0] == 'F')) return "Use Ctrl or Alt with a letter or number, or an F key.";
        var nvidia = new[] { "Alt+F10", "Alt+F9", "Alt+F1", "Alt+Z", "Alt+Shift+F10", "Alt+F2", "Alt+F3" };
        var normalized = string.Join('+', new[] { ctrl ? "Ctrl" : null, alt ? "Alt" : null, shift ? "Shift" : null, key }.Where(x => x is not null));
        if (nvidia.Contains(normalized, StringComparer.OrdinalIgnoreCase)) return normalized + " is NVIDIA's overlay key.";
        if (normalized is "F12") return "F12 is Steam's screenshot key.";
        return null;
    }

    internal static string? CaptureFolderProblem(string folder)
    {
        try
        {
            if (folder.StartsWith(@"\\", StringComparison.Ordinal) || folder.StartsWith("//", StringComparison.Ordinal))
                return "Pick a folder on this PC for captures.";
            var full = Path.TrimEndingDirectorySeparator(Path.GetFullPath(folder));
            if (!Path.IsPathFullyQualified(folder) || Path.GetPathRoot(full) is { } root && string.Equals(Path.TrimEndingDirectorySeparator(root), full, StringComparison.OrdinalIgnoreCase))
                return "Pick a folder, not a whole drive.";
            var guarded = new[]
            {
                Environment.GetFolderPath(Environment.SpecialFolder.Windows),
                Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
                Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86),
                Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
            };
            if (guarded.Any(g => !string.IsNullOrEmpty(g) && (string.Equals(full, g, StringComparison.OrdinalIgnoreCase) ||
                g != Environment.GetFolderPath(Environment.SpecialFolder.UserProfile) && full.StartsWith(g + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase))))
                return "Pick a folder of your own for captures.";
            Directory.CreateDirectory(full);
            return null;
        }
        catch { return "That folder can't be used."; }
    }

    internal static List<string> CapturesPastLimit(
        IEnumerable<(string Relative, DateTime CreatedUtc, long Length)> files,
        IReadOnlySet<string> indexed,
        IReadOnlySet<string> favourites,
        int keepDays,
        int keepGb,
        DateTime nowUtc)
    {
        var ours = files.Where(f => indexed.Contains(f.Relative)).OrderBy(f => f.CreatedUtc).ToList();
        long total = ours.Sum(f => f.Length);
        var cutoff = nowUtc.AddDays(-keepDays);
        long limit = (long)keepGb * 1024 * 1024 * 1024;
        var remove = new List<string>();
        foreach (var f in ours)
        {
            if (favourites.Contains(f.Relative)) continue;
            bool old = keepDays > 0 && f.CreatedUtc < cutoff;
            bool over = keepGb > 0 && total > limit;
            if (!old && !over) continue;
            remove.Add(f.Relative);
            total -= f.Length;
        }
        return remove;
    }

    internal static bool RecycleFile(string path) => DeletionNative.SendToRecycleBin(path);

    internal static List<string> PendingHdrLaunches(Dictionary<string, long> launching, IEnumerable<string> running, long now, long graceMs) =>
        HdrHostService.PendingLaunches(launching, running, now, graceMs);

    internal static bool WantsHdr(string mode, bool? supports) => HdrHostService.WantsHdr(mode, supports);

    internal static string? SdrGammaReplaced(SettingsService settings, string devicePath) =>
        HdrHostService.SdrGammaReplaced(settings, devicePath);

    internal static string CommitHolders(IEnumerable<(string Name, long Bytes)> processes, int top) =>
        string.Join(", ", processes
            .GroupBy(p => p.Name, StringComparer.OrdinalIgnoreCase)
            .Select(g => (Name: g.Key, Count: g.Count(), Bytes: g.Sum(p => p.Bytes)))
            .OrderByDescending(g => g.Bytes)
            .Take(top)
            .Select(g => FormattableString.Invariant($"{g.Name}{(g.Count > 1 ? " x" + g.Count : "")} {g.Bytes / 1e9:0.0} GB")));

    internal static void ReloadAfterDriverChange() { }

    internal static Task ReloadAfterDriverInstallAsync() => Task.CompletedTask;

    internal static void ClearPageCard(object? view) { }

    internal static void ShowPageError(object? view, string cause, Action retry) { }

    internal static Task<bool> AskOverPage(object? view, string question, string action) => Task.FromResult(false);
}
