using System.Text.Json;

namespace ExoLauncher.Helpers;

internal static class UpdateHealthLedger
{
    internal const string FileName = "startup-health.json";
    internal const string HealthFileName = "update-health.json";
    internal const int HealthyLaunchesBeforeRetire = 3;
    private const string PreviousPrefix = "app.previous-";

    internal static int Recorded { get; private set; }

    private static string? RecordedVersion;

    internal static int RecordHealthyLaunch(string root, string version)
    {
        if (HostMode.IsDisposable) return 0;
        try
        {
            root = Path.TrimEndingDirectorySeparator(Path.GetFullPath(root));
            var path = Path.Combine(root, FileName);
            var normalized = Services.AppUpdateService.Normalize(version);
            var count = ReadCount(path, normalized) + 1;
            AtomicFile.WriteJson(path, new { schema = 1, healthyLaunches = count, version = normalized });
            Recorded = count;
            RecordedVersion = normalized;
            if (count >= HealthyLaunchesBeforeRetire) RetirePrevious(root, normalized);
            return count;
        }
        catch (Exception ex)
        {
            AppLog.Warn("Startup health: the healthy-launch count was not written (" + ex.GetType().Name + "); the previous payload stays.");
            return 0;
        }
    }

    private static int ReadCount(string path, string version)
    {
        try
        {
            if (!File.Exists(path) || new FileInfo(path).Length > 4096) return 0;
            using var document = JsonDocument.Parse(File.ReadAllText(path));
            var root = document.RootElement;
            var stored = root.TryGetProperty("version", out var storedVersion) && storedVersion.ValueKind == JsonValueKind.String
                ? storedVersion.GetString()
                : null;
            if (stored is null || Services.AppUpdateService.Normalize(stored) != version) return 0;
            return root.TryGetProperty("healthyLaunches", out var value) &&
                value.ValueKind == JsonValueKind.Number && value.TryGetInt32(out var count) && count is >= 0 and < 1000
                ? count
                : 0;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException) { return 0; }
    }

    internal static int RetirePrevious(string root, string? version = null)
    {
        version ??= RecordedVersion;
        if (version is null) return 0;
        var name = RecordedPrevious(root);
        if (name is null) return 0;
        root = Path.TrimEndingDirectorySeparator(Path.GetFullPath(root));
        var dir = Path.Combine(root, name);
        try
        {
            if (!PreviousName.IsMatch(name)) return 0;
            if (!string.Equals(Path.GetDirectoryName(dir), root, StringComparison.OrdinalIgnoreCase)) return 0;
            if (!Directory.Exists(dir)) return 0;
            if ((File.GetAttributes(dir) & FileAttributes.ReparsePoint) != 0) return 0;
            if (!File.Exists(Path.Combine(root, "app", "ExoLauncher.exe"))) return 0;
            if (Services.AppUpdateService.Normalize(InstalledVersion(root)) != Services.AppUpdateService.Normalize(version)) return 0;
            DeletionGate.DeleteDirectory(dir, true);
            return 1;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { return 0; }
    }

    private static readonly System.Text.RegularExpressions.Regex PreviousName = new(@"^app\.previous-[0-9a-f-]+$");

    private static string InstalledVersion(string root)
    {
        try
        {
            foreach (var path in new[] { Path.Combine(root, "app", "VERSION"), Path.Combine(root, "VERSION") })
            {
                if (!File.Exists(path) || new FileInfo(path).Length is 0 or > 64) continue;
                var text = File.ReadAllText(path).Trim();
                if (text.Length is > 0 and <= 32) return text;
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        return "";
    }

    private static string? RecordedPrevious(string root)
    {
        try
        {
            var path = Path.Combine(root, HealthFileName);
            if (!File.Exists(path) || new FileInfo(path).Length > 4096) return null;
            using var document = JsonDocument.Parse(File.ReadAllText(path));
            if (!document.RootElement.TryGetProperty("previous_dir", out var value) || value.ValueKind != JsonValueKind.String) return null;
            var name = value.GetString();
            if (name is not { Length: > 7 and <= 200 }) return null;
            if (!name.StartsWith(PreviousPrefix, StringComparison.Ordinal)) return null;
            if (name.Contains('\\') || name.Contains('/') || name.Contains(':')) return null;
            return name;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException) { return null; }
    }
}
