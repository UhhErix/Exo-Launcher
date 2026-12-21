using System.Globalization;
using System.Text.RegularExpressions;

namespace ExoLauncher.Adapters.Riot;

internal sealed partial class RiotClientSessionLog
{
    internal sealed record Session(string Product, DateTimeOffset StartUtc, DateTimeOffset EndUtc);

    internal static readonly TimeSpan LongestSession = TimeSpan.FromDays(7);
    private const int MaxFiles = 64;
    private const long MaxFileBytes = 16 * 1024 * 1024;

    private static readonly HashSet<string> KnownProducts = new(StringComparer.OrdinalIgnoreCase)
    {
        "valorant",
        "league_of_legends",
        "teamfighttactics",
        "bacon",
        "lion",
    };

    [GeneratedRegex(@"Logging started at (?<start>\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:\.\d{1,7})?)", RegexOptions.CultureInvariant, 1000)]
    private static partial Regex LogStartPattern();

    [GeneratedRegex(@"^(?<offset>\d+(?:\.\d+)?)\|\s*[A-Z]+\|\s*product-launcher:\s+Session for (?<product>[a-zA-Z0-9_-]+) on patchline (?<patchline>[a-zA-Z0-9_-]+) has ended after (?<ms>\d+)ms\s*$", RegexOptions.CultureInvariant, 1000)]
    private static partial Regex SessionEndPattern();

    internal static string DefaultLogsDir => Path.Combine(
        HostMode.LocalApplicationData,
        "Riot Games", "Riot Client", "Logs", "Riot Client Logs");

    internal static string? NormalizeProduct(string? raw)
    {
        if (string.IsNullOrWhiteSpace(raw)) return null;
        var key = raw.Trim().ToLowerInvariant();
        if (key is "leagueoflegends" or "lol") key = "league_of_legends";
        else if (key is "tft") key = "teamfighttactics";
        return KnownProducts.Contains(key) ? key : null;
    }

    internal static (IReadOnlyList<Session> Sessions, DateTimeOffset? ReadTo) ParseLog(string text, TimeZoneInfo zone)
    {
        if (string.IsNullOrEmpty(text)) return ([], null);
        DateTime? logStartLocal = null;
        var sessions = new List<Session>();
        DateTimeOffset? readTo = null;

        foreach (var rawLine in text.Split('\n'))
        {
            var line = rawLine.TrimEnd('\r');
            if (logStartLocal is null)
            {
                var startMatch = LogStartPattern().Match(line);
                if (startMatch.Success &&
                    DateTime.TryParse(startMatch.Groups["start"].Value, CultureInfo.InvariantCulture,
                        DateTimeStyles.None, out var parsedStart))
                {
                    logStartLocal = DateTime.SpecifyKind(parsedStart, DateTimeKind.Unspecified);
                    continue;
                }
            }
            if (logStartLocal is null) continue;
            if (!line.Contains("has ended after ", StringComparison.Ordinal)) continue;

            var endMatch = SessionEndPattern().Match(line);
            if (!endMatch.Success) continue;
            var product = NormalizeProduct(endMatch.Groups["product"].Value);
            if (product is null) continue;
            if (!double.TryParse(endMatch.Groups["offset"].Value, NumberStyles.AllowDecimalPoint,
                    CultureInfo.InvariantCulture, out var offsetSeconds) || offsetSeconds < 0)
                continue;
            if (!long.TryParse(endMatch.Groups["ms"].Value, NumberStyles.None,
                    CultureInfo.InvariantCulture, out var durationMs) || durationMs <= 0)
                continue;

            var duration = TimeSpan.FromMilliseconds(durationMs);
            if (duration > LongestSession) continue;

            var endLocal = logStartLocal.Value.AddSeconds(offsetSeconds);
            DateTimeOffset endUtc;
            try
            {
                endUtc = new DateTimeOffset(TimeZoneInfo.ConvertTimeToUtc(endLocal, zone), TimeSpan.Zero);
            }
            catch (ArgumentException)
            {
                continue;
            }
            var startUtc = endUtc - duration;
            if (startUtc >= endUtc) continue;

            sessions.Add(new Session(product, startUtc, endUtc));
            if (readTo is null || endUtc > readTo) readTo = endUtc;
        }

        return (sessions, readTo);
    }

    internal static (IReadOnlyList<Session> Sessions, DateTimeOffset? ReadTo) ReadAllFromDir(string dir, TimeZoneInfo zone)
    {
        if (string.IsNullOrWhiteSpace(dir) || !Directory.Exists(dir))
            return ([], null);

        FileInfo[] files;
        try
        {
            files = new DirectoryInfo(dir)
                .EnumerateFiles("*.log", SearchOption.TopDirectoryOnly)
                .OrderByDescending(f => f.LastWriteTimeUtc)
                .Take(MaxFiles)
                .ToArray();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return ([], null);
        }

        var all = new List<Session>();
        var seen = new HashSet<(string Product, long StartMs, long EndMs)>();
        DateTimeOffset? readTo = null;

        foreach (var file in files)
        {
            try
            {
                using var stream = new FileStream(file.FullName,
                    FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
                if (stream.Length <= 0 || stream.Length > MaxFileBytes) continue;
                using var reader = new StreamReader(stream);
                var text = reader.ReadToEnd();
                var (parsed, fileReadTo) = ParseLog(text, zone);
                if (fileReadTo is { } r && (readTo is null || r > readTo)) readTo = r;
                foreach (var session in parsed)
                {
                    var key = (session.Product, session.StartUtc.ToUnixTimeMilliseconds(), session.EndUtc.ToUnixTimeMilliseconds());
                    if (seen.Add(key)) all.Add(session);
                }
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
            }
        }

        all.Sort((a, b) => a.EndUtc.CompareTo(b.EndUtc));
        return (all, readTo);
    }
}
