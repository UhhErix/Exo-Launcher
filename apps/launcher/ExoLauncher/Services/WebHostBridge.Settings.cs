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
        {
            var next = Math.Clamp(level, 0, 100);
            if (_services.Settings.Shared.AchievementVolume != next)
            {
                _services.Settings.UpdateProfile(s => s.AchievementVolume = next);
                Achievements.AchievementPopup.PreviewVolume(next);
            }
        }
        if (p.TryGetProperty("achievementInClips", out var clips) && clips.ValueKind is JsonValueKind.True or JsonValueKind.False)
            _services.Settings.UpdateProfile(s => s.AchievementInClips = clips.GetBoolean());
    }

    private static object AchievementsPreview(JsonElement p, bool hasParams)
    {
        var tier = ReadString(p, hasParams, "tier") is "rare" or "epic" or "legendary" or "completion" ? ReadString(p, hasParams, "tier")! : "common";
        Achievements.AchievementWatch.Preview(tier);
        return new { ok = true };
    }
}
