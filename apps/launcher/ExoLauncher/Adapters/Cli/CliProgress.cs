using ExoLauncher.Models;
using System.Globalization;
using System.Text.RegularExpressions;

namespace ExoLauncher.Adapters.Cli;

/// <summary>
/// Reads the progress lines Legendary, gogdl and Nile share (one DLManager
/// lineage):
/// <code>
/// = Progress: 45.23% (8/1693), Running for 00:00:03, ETA: 00:11:50   (Legendary)
/// = Progress: 45.23 8/1693, Running for: 00:00:03, ETA: 00:11:50     (gogdl, Nile: no '%')
///  + Download - 1.51 MiB/s (raw) / 5.14 MiB/s (decompressed)
///  + Disk - 5.14 MiB/s (write) / 0.00 MiB/s (read)
/// </code>
/// The speed is the raw network figure on the Download line; the Disk line is
/// write speed and is ignored. The lines themselves (which name the install
/// path) never reach the UI.
/// </summary>
internal static partial class CliProgress
{
    internal static InstallProgress ToProgress(string gameId, string line, string status, InstallPhase phase)
    {
        TryParseBytePair(line, out var done, out var total);
        var speed = DownloadBytesPerSecond(line);
        var stage = StageRegex().Match(line);
        phase = phase == InstallPhase.Verifying || status.StartsWith("Verifying", StringComparison.OrdinalIgnoreCase)
            ? InstallPhase.Verifying
            : stage.Groups[1].Value.ToLowerInvariant() switch
            {
                "verifying" or "validating" => InstallPhase.Verifying,
                "patching" or "applying patch" => InstallPhase.Patching,
                "allocating" or "preallocating" => InstallPhase.Allocating,
                "installing" => InstallPhase.Installing,
                "downloading" => InstallPhase.Downloading,
                _ when total is not null || speed is not null => InstallPhase.Downloading,
                _ => phase,
            };
        return new InstallProgress
        {
            GameId = gameId,
            Phase = phase,
            Percent = Percent(line),
            BytesDownloaded = done,
            BytesToDownload = total,
            BytesPerSecond = speed,
            Status = phase switch
            {
                InstallPhase.Verifying => "Verifying files…",
                InstallPhase.Patching => "Patching…",
                InstallPhase.Allocating => "Preparing…",
                InstallPhase.Downloading when status == "Installing…" => "Downloading…",
                _ => status,
            },
            CanCancel = true,
        };
    }

    [GeneratedRegex(@"^\s*(?:\[[^\]]+\]\s*)?(?:INFO:\s*)?[=+-]?\s*(Verifying|Validating|Patching|Applying patch|Allocating|Preallocating|Downloading|Installing)\b", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
    private static partial Regex StageRegex();

    internal static double? Percent(string line)
    {
        var match = PercentRegex().Match(line);
        return match.Success &&
               double.TryParse(match.Groups[1].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out var value)
            ? Math.Clamp(value, 0, 100)
            : null;
    }

    internal static double? DownloadBytesPerSecond(string line)
    {
        var download = DownloadLineRegex().Match(line);
        if (!download.Success) return null;
        var speed = SpeedRegex().Match(line, download.Index + download.Length);
        if (!speed.Success ||
            !double.TryParse(speed.Groups[1].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out var value))
            return null;
        return value * ByteUnitScale(speed.Groups[2].Value);
    }

    internal static bool TryParseBytePair(string line, out long? downloaded, out long? toDownload)
    {
        downloaded = null;
        toDownload = null;
        var match = BytePairRegex().Match(line);
        if (!match.Success) return false;
        if (!double.TryParse(match.Groups[1].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out var done))
            return false;
        if (!double.TryParse(match.Groups[3].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out var total))
            return false;
        var scale = ByteUnitScale(match.Groups[4].Value);
        var doneScale = match.Groups[2].Success ? ByteUnitScale(match.Groups[2].Value) : scale;
        var down = (long)Math.Round(done * doneScale);
        var to = (long)Math.Round(total * scale);
        if (down < 0 || to <= 0 || down > to) return false;
        downloaded = down;
        toDownload = to;
        return true;
    }

    internal static double ByteUnitScale(string unit) => unit.ToLowerInvariant() switch
    {
        "kib" or "kb" => 1024d,
        "mib" or "mb" => 1024d * 1024,
        "gib" or "gb" => 1024d * 1024 * 1024,
        _ => 1d,
    };

    [GeneratedRegex(@"([0-9]+(?:\.[0-9]+)?)\s*(?:([KMG]i?B)\s*)?/\s*([0-9]+(?:\.[0-9]+)?)\s*(KiB|MiB|GiB|KB|MB|GB|B)\b(?!/s)", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
    private static partial Regex BytePairRegex();

    [GeneratedRegex(@"Progress:\s*([0-9]+(?:\.[0-9]+)?)", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
    private static partial Regex PercentRegex();

    // " + Download\t- 1.51 MiB/s", never " - Downloaded: 4.53 MiB".
    [GeneratedRegex(@"[+-]\s*Download\b",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
    private static partial Regex DownloadLineRegex();

    [GeneratedRegex(@"([0-9]+(?:\.[0-9]+)?)\s*(KiB|MiB|GiB|KB|MB|GB|B)/s", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
    private static partial Regex SpeedRegex();
}
