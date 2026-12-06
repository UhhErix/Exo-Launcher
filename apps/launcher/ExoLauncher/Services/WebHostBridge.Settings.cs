using System.Text.Json;

namespace ExoLauncher.Services;

/// <summary>achievements.preview: a sample in-game banner of a rarity and kind (Settings' Preview).</summary>
public sealed partial class WebHostBridge
{
    /// <summary>Settings › Achievements: banners on or off and their sound's volume (0 to 100), each saved as it changes.</summary>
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

/// <summary>Settings' FPS counter: its switch (which may show Windows' prompt) and state, its place, its preview (<see cref="FpsCounter"/>).</summary>
public sealed partial class WebHostBridge
{
    private void ApplyFpsCounterSettings(JsonElement p)
    {
        var changed = false;
        if (p.TryGetProperty("fpsCounterPosition", out var position) && position.ValueKind == JsonValueKind.String)
        {
            _services.Settings.UpdateProfile(s => s.FpsCounterPosition = NormalizePosition(position.GetString()));
            changed = true;
        }
        if (p.TryGetProperty("fpsCounterItems", out var items) && items.ValueKind == JsonValueKind.Array)
        {
            var chosen = FpsItems.Clean(items.EnumerateArray().Where(item => item.ValueKind == JsonValueKind.String).Select(item => item.GetString()!));
            _services.Settings.UpdateProfile(s => s.FpsCounterItems = chosen);
            changed = true;
        }
        if (p.TryGetProperty("fpsCounterHideOverBuiltIn", out var hideBuiltIn) && hideBuiltIn.ValueKind is JsonValueKind.True or JsonValueKind.False)
        {
            var value = hideBuiltIn.GetBoolean();
            _services.Settings.UpdateProfile(s => s.FpsCounterHideOverBuiltIn = value);
            changed = true;
        }
        if (changed) FpsCounter.SettingsChanged();
    }

    /// <summary>No "on": the state now. Off the window's thread: the state asks Windows, and the switch may wait on its prompt.</summary>
    private static async Task<object> FpsCounterRpcAsync(JsonElement p, bool hasParams)
    {
        bool? on = hasParams && p.TryGetProperty("on", out var wanted) && wanted.ValueKind is JsonValueKind.True or JsonValueKind.False ? wanted.GetBoolean() : null;
        var (now, state, message) = await Task.Run(() => on is { } value ? FpsCounter.Set(value) : FpsCounter.Status()).ConfigureAwait(true);
        return new { on = now, state, message };
    }

    private static string NormalizePosition(string? raw) => raw?.Trim().ToLowerInvariant() switch
    {
        "top-left" or "topleft" => "top-left",
        "bottom-left" or "bottomleft" => "bottom-left",
        "bottom-right" or "bottomright" => "bottom-right",
        _ => "right",
    };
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
