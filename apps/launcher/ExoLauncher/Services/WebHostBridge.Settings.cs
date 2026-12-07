using System.Text.Json;

namespace ExoLauncher.Services;

public sealed partial class WebHostBridge
{
    private static void PrivacyFlag(JsonElement p, string name, ref bool? target)
    {
        if (p.TryGetProperty(name, out var value) && value.ValueKind is JsonValueKind.True or JsonValueKind.False) target = value.GetBoolean();
    }

    private void ApplyAchievementSettings(JsonElement p)
    {
        if (p.TryGetProperty("achievementBanners", out var on) && on.ValueKind is JsonValueKind.True or JsonValueKind.False)
            _services.Settings.UpdateProfile(s => s.AchievementBanners = on.GetBoolean());
        if (p.TryGetProperty("achievementVolume", out var volume) && volume.ValueKind == JsonValueKind.Number && volume.TryGetInt32(out var level))
            _services.Settings.UpdateProfile(s => s.AchievementVolume = Math.Clamp(level, 0, 100));
    }

    private static object AchievementsPreview(JsonElement p, bool hasParams)
    {
        var tier = ReadString(p, hasParams, "tier") is "rare" or "epic" or "legendary" or "completion" ? ReadString(p, hasParams, "tier")! : "common";
        Achievements.AchievementWatch.Preview(tier);
        return new { ok = true };
    }
}

public sealed partial class WebHostBridge
{
    internal static bool UninstallerThere(string command)
    {
        var text = command.TrimStart().TrimStart('"');
        return text.StartsWith("msiexec", StringComparison.OrdinalIgnoreCase) || text.Contains(@"\msiexec", StringComparison.OrdinalIgnoreCase) || Rooted(command) is not null;
    }

    private static string? Rooted(string command)
    {
        var (file, arguments) = Adapters.OfficialInstalledLibraries.SplitCommand(command);
        file = Environment.ExpandEnvironmentVariables(file);
        if (Path.IsPathFullyQualified(file)) return File.Exists(file) ? command : null;
        if (file.Length == 0 || file.IndexOfAny(['\\', '/']) >= 0) return null;
        foreach (var folder in new[] { Environment.SystemDirectory, Environment.GetFolderPath(Environment.SpecialFolder.Windows) })
        {
            var full = Path.Combine(folder, file);
            if (!File.Exists(full) && File.Exists(full + ".exe")) full += ".exe";
            if (File.Exists(full)) return $"\"{full}\" {arguments}".TrimEnd();
        }
        return null;
    }

    internal static string BareName(string name)
    {
        var bare = System.Text.RegularExpressions.Regex.Replace(name, @"\s*\((x64|x86|64-bit|32-bit|User|Machine)\)\s*", " ", System.Text.RegularExpressions.RegexOptions.IgnoreCase);
        bare = System.Text.RegularExpressions.Regex.Replace(bare, @"\s+(version\s+)?v?\d+(\.\d+)+.*$", "", System.Text.RegularExpressions.RegexOptions.IgnoreCase);
        return bare.Trim();
    }
}
