using ExoLauncher.Services.Achievements;

namespace ExoLauncher.Services;

public sealed partial class WebHostBridge
{
    private void OnAchievementUnlocked(Unlock unlock)
    {
        if (_detached || PrimaryTransport is not NamedPipeHostTransport) return;
        var settings = _services.Settings.Shared;
        if (!settings.AchievementBanners && unlock.GameId != "preview") return;
        var tier = unlock.Completed ? "completion" : unlock.Rarity;
        var state = AchievementPopup.NotificationState();
        if (AchievementPopup.Sounds(state, settings.AchievementVolume)) AchievementPopup.PlaySound(tier, settings.AchievementVolume);
        PostEvent("achievement.unlocked", new
        {
            game = unlock.Game,
            name = unlock.Name,
            description = unlock.Description,
            icon = unlock.Icon?.StartsWith("data:image/", StringComparison.Ordinal) == true ? unlock.Icon : null,
            tier,
            percent = unlock.Percent,
            unlocked = unlock.Done,
            total = unlock.Total,
            held = AchievementPopup.Held(state),
        });
    }
}
