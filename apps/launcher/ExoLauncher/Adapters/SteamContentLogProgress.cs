using System.Buffers;
using System.Text.RegularExpressions;
using ExoLauncher.Adapters.Cli;

namespace ExoLauncher.Adapters;

/// <summary>
/// Steam's content_log records a job snapshot when an update starts:
/// download done/total and stage done/total. That line is not a live ticker —
/// Steam does not rewrite it as bytes move. Use it for the job size, then
/// prefer ACF counters or the downloading folder for how far the job has got.
/// </summary>
internal static partial class SteamContentLogProgress
{
    private const int ContentTailBytes = 96 * 1024;

    internal readonly record struct Job(
        long BytesDownloaded,
        long BytesToDownload,
        long BytesStaged,
        long BytesToStage);

    public static Job? TryReadLatest(string? steamRoot, string appId)
    {
        if (!SteamProtocol.IsValidAppId(appId) || ReadTailText(steamRoot) is not { } text) return null;
        try { return TryParseLatest(text, appId); }
        catch (RegexMatchTimeoutException) { return null; }
    }

    public static Job? TryParseLatest(string text, string appId)
    {
        if (string.IsNullOrEmpty(text) || !SteamProtocol.IsValidAppId(appId))
            return null;

        var pattern = @"AppID " + Regex.Escape(appId) +
                      @" update started : download (\d+)/(\d+), store \d+/\d+, reuse \d+/\d+, delta \d+/\d+, stage (\d+)/(\d+)";
        Job? latest = null;
        foreach (Match m in Regex.Matches(text, pattern, RegexOptions.CultureInvariant))
        {
            if (!long.TryParse(m.Groups[1].ValueSpan, out var downloaded) ||
                !long.TryParse(m.Groups[2].ValueSpan, out var toDownload) ||
                !long.TryParse(m.Groups[3].ValueSpan, out var staged) ||
                !long.TryParse(m.Groups[4].ValueSpan, out var toStage) ||
                toDownload <= 0)
                continue;
            latest = new Job(downloaded, toDownload, staged, toStage);
        }

        return latest;
    }

    /// <summary>
    /// True when any Steam library has a non-empty <c>steamapps/downloading</c>
    /// folder. Used to refuse closing Steam mid-transfer. Does not walk file
    /// sizes.
    /// </summary>
    public static bool AnyDownloadingFolder(string? steamRoot = null)
    {
        steamRoot ??= TrySteamRoot();
        if (string.IsNullOrWhiteSpace(steamRoot)) return false;
        foreach (var lib in LibraryFolders(steamRoot))
        {
            var dir = Path.Combine(lib, "steamapps", "downloading");
            try
            {
                if (Directory.Exists(dir) && Directory.EnumerateFileSystemEntries(dir).Any())
                    return true;
            }
            catch
            {
                /* one library failed */
            }
        }

        return false;
    }

    private static string? TrySteamRoot()
    {
        try
        {
            using var key = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(@"Software\Valve\Steam");
            var path = key?.GetValue("SteamPath") as string;
            if (!string.IsNullOrWhiteSpace(path))
            {
                var root = path.Replace('/', Path.DirectorySeparatorChar);
                if (Directory.Exists(root)) return root;
            }
        }
        catch { /* */ }

        foreach (var root in new[]
                 {
                     Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), "Steam"),
                     Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "Steam"),
                 })
        {
            if (Directory.Exists(root)) return root;
        }

        return null;
    }

    /// <summary>
    /// True while Steam still has an in-flight staging folder for this app.
    /// <c>workshop/content</c> is the installed destination and stays after
    /// the job finishes, so it is not a live-transfer signal.
    /// </summary>
    public static bool HasLiveTransferFolder(string? steamRoot, string appId)
    {
        if (string.IsNullOrWhiteSpace(steamRoot) || !SteamProtocol.IsValidAppId(appId))
            return false;
        foreach (var lib in LibraryFolders(steamRoot))
        {
            foreach (var dir in new[]
                     {
                         Path.Combine(lib, "steamapps", "downloading", appId),
                         Path.Combine(lib, "steamapps", "workshop", "downloads", appId),
                     })
            {
                try
                {
                    if (Directory.Exists(dir) && Directory.EnumerateFileSystemEntries(dir).Any())
                        return true;
                }
                catch
                {
                    /* one library failed */
                }
            }
        }

        return false;
    }

    [GeneratedRegex(@"(?m)^(?:\[\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}\] )?AppID \d+ (?:App update changed|state changed|update canceled|scheduler finished) : [^\r\n]+", RegexOptions.CultureInvariant)]
    private static partial Regex PhaseEvent();

    public static SteamTransferLog TryReadPhase(string? steamRoot, string appId) =>
        SteamProtocol.IsValidAppId(appId)
            ? ReadPhases(steamRoot, appId).GetValueOrDefault(appId)
            : SteamTransferLog.Empty;

    internal static Dictionary<string, SteamTransferLog> ReadPhases(string? steamRoot, string? only = null) =>
        ReadContentLog(steamRoot, text => ParsePhases(text, only)) ?? new(StringComparer.Ordinal);

    public static SteamTransferLog TryParsePhase(string text, string appId)
    {
        if (string.IsNullOrEmpty(text) || !SteamProtocol.IsValidAppId(appId))
            return SteamTransferLog.Empty;
        return ParsePhases(text, appId).GetValueOrDefault(appId);
    }

    public static Dictionary<string, SteamTransferLog> ParsePhases(string text) => ParsePhases(text, null);

    private static Dictionary<string, SteamTransferLog> ParsePhases(ReadOnlySpan<char> text, string? only)
    {
        var phases = new Dictionary<string, SteamTransferLog>(StringComparer.Ordinal);
        if (text.IsEmpty) return phases;
        var byApp = phases.GetAlternateLookup<ReadOnlySpan<char>>();
        foreach (var match in PhaseEvent().EnumerateMatches(text))
        {
            var line = text.Slice(match.Index, match.Length);
            var prefix = line.IndexOf("AppID ", StringComparison.Ordinal);
            var fields = line[(prefix + "AppID ".Length)..];
            var app = fields[..fields.IndexOf(' ')];
            if (only is not null && !app.SequenceEqual(only)) continue;
            var at = prefix == 0 ? null : EventTime(line[1..(prefix - 2)]);
            var change = fields[(app.Length + 1)..];
            var separator = change.IndexOf(" : ", StringComparison.Ordinal);
            var body = change[(separator + 3)..];
            byApp.TryGetValue(app, out var log);
            switch (change[..separator])
            {
                case "App update changed":
                    byApp[app] = new SteamTransferLog(PhaseOf(body), false, at);
                    break;
                case "update canceled":
                    byApp[app] = new SteamTransferLog(SteamLogPhase.Idle, false, at);
                    break;
                case "scheduler finished":
                    byApp[app] = body.Contains("staying in schedule", StringComparison.Ordinal)
                        ? log with { Phase = SteamLogPhase.Queued, At = at }
                        : new SteamTransferLog(SteamLogPhase.Idle, false, at);
                    break;
                case "state changed":
                    var running = !body.Contains("Stopping", StringComparison.Ordinal) &&
                                  (body.Contains("Update Running", StringComparison.Ordinal) ||
                                   body.Contains("Update Started", StringComparison.Ordinal));
                    var queued = body.Contains("Update Queued", StringComparison.Ordinal) && !running;
                    var phase = queued ? SteamLogPhase.Queued : running ? RunningPhase(log.Phase) : SteamLogPhase.Idle;
                    byApp[app] = new SteamTransferLog(phase, body.Contains("(Suspended)", StringComparison.Ordinal), at);
                    break;
            }
        }
        return phases;
    }

    private static DateTimeOffset? EventTime(ReadOnlySpan<char> at) =>
        DateTimeOffset.TryParseExact(at, "yyyy-MM-dd HH:mm:ss", System.Globalization.CultureInfo.InvariantCulture,
            System.Globalization.DateTimeStyles.AssumeLocal | System.Globalization.DateTimeStyles.AdjustToUniversal,
            out var utc) ? utc : null;

    private static SteamLogPhase RunningPhase(SteamLogPhase previous) =>
        previous is SteamLogPhase.Downloading or SteamLogPhase.Staging or SteamLogPhase.Committing
            or SteamLogPhase.Verifying or SteamLogPhase.Allocating
            ? previous
            : SteamLogPhase.None;

    public static string? ReadTailText(string? steamRoot) =>
        ReadContentLog(steamRoot, static text => text.ToString());

    private static T? ReadContentLog<T>(string? steamRoot, Func<ReadOnlySpan<char>, T> parse) where T : class
    {
        if (string.IsNullOrWhiteSpace(steamRoot)) return null;
        var path = Path.Combine(steamRoot, "logs", "content_log.txt");
        if (!File.Exists(path)) return null;
        try { return ReadTail(path, ContentTailBytes, parse); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException
            or System.Security.SecurityException or RegexMatchTimeoutException)
        {
            return null;
        }
    }

    private static SteamLogPhase PhaseOf(ReadOnlySpan<char> body) =>
        body.Contains("Stopping", StringComparison.Ordinal) ? SteamLogPhase.Idle
        : body.Contains("Validating", StringComparison.Ordinal) ? SteamLogPhase.Verifying
        : body.Contains("Preallocating", StringComparison.Ordinal) ? SteamLogPhase.Allocating
        : body.Contains("Downloading", StringComparison.Ordinal) ? SteamLogPhase.Downloading
        : body.Contains("Staging", StringComparison.Ordinal) ? SteamLogPhase.Staging
        : body.Contains("Committing", StringComparison.Ordinal) ? SteamLogPhase.Committing
        : body.Contains("None", StringComparison.Ordinal) ? SteamLogPhase.Idle
        : body.Trim().TrimEnd(',').SequenceEqual("Running Update") ? SteamLogPhase.Running
        : SteamLogPhase.None;

    private static readonly Regex StampedLine = new(@"^\[(\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2})\] (.*)$",
        RegexOptions.Multiline | RegexOptions.CultureInvariant);
    private static readonly Regex MovingRate = new(@"(?:Current download rate: |, now )(\d+(?:\.\d+)?)",
        RegexOptions.CultureInvariant);
    private static readonly object OfflineGate = new();
    private static long _offlineCheckedAt;
    private static bool _offline;

    /// <summary>
    /// True when Steam's last two minutes of download log are connection
    /// failures ("No Connection", "Connection timeout") with no data moving
    /// since. Steam's own progress counters say nothing about why a download
    /// sits still; this does. Read at most every three seconds.
    /// </summary>
    public static bool CantReachServers(string? steamRoot)
    {
        if (string.IsNullOrWhiteSpace(steamRoot)) return false;
        lock (OfflineGate)
        {
            var now = Environment.TickCount64;
            if (now - _offlineCheckedAt < 3000) return _offline;
            _offlineCheckedAt = now;
            try
            {
                var path = Path.Combine(steamRoot, "logs", "content_log.txt");
                _offline = File.Exists(path) && LooksOffline(ReadTail(path, 32 * 1024), DateTime.Now);
            }
            catch { _offline = false; }
            return _offline;
        }
    }

    internal static bool LooksOffline(string text, DateTime localNow)
    {
        DateTime? failedAt = null, movedAt = null;
        foreach (Match m in StampedLine.Matches(text))
        {
            if (!DateTime.TryParseExact(m.Groups[1].Value, "yyyy-MM-dd HH:mm:ss",
                    System.Globalization.CultureInfo.InvariantCulture, System.Globalization.DateTimeStyles.None, out var at))
                continue;
            var line = m.Groups[2].Value;
            if (line.Contains("No Connection", StringComparison.Ordinal) ||
                line.Contains("Connection timeout", StringComparison.OrdinalIgnoreCase) ||
                line.Contains("Failed to issue HTTP request", StringComparison.Ordinal))
                failedAt = at;
            else if (MovingRate.Match(line) is { Success: true } rate &&
                     double.TryParse(rate.Groups[1].Value, System.Globalization.NumberStyles.Float,
                         System.Globalization.CultureInfo.InvariantCulture, out var mbps) && mbps > 0.5)
                movedAt = at;
        }
        return failedAt is { } failed && localNow - failed < TimeSpan.FromMinutes(2) &&
               (movedAt is null || movedAt < failed);
    }

    private static IEnumerable<string> LibraryFolders(string steamRoot) =>
        SteamTransferScan.LibraryFolders(steamRoot);

    internal static string ReadTail(string path, int maxBytes) =>
        ReadTail(path, maxBytes, static text => text.ToString());

    private static T ReadTail<T>(string path, int maxBytes, Func<ReadOnlySpan<char>, T> parse)
    {
        using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
        if (stream.Length > maxBytes) stream.Seek(-maxBytes, SeekOrigin.End);
        using var reader = new StreamReader(stream);
        var buffer = ArrayPool<char>.Shared.Rent(maxBytes);
        try
        {
            var count = reader.ReadBlock(buffer.AsSpan(0, maxBytes));
            var text = buffer.AsSpan(0, count);
            if (count == maxBytes && !reader.EndOfStream)
                return parse(string.Concat(text, reader.ReadToEnd()));
            return parse(text);
        }
        finally
        {
            ArrayPool<char>.Shared.Return(buffer, clearArray: true);
        }
    }
}
