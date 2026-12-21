using System.Runtime.InteropServices;

namespace ExoLauncher.Services.Achievements;

internal static class AchievementPopup
{
    internal const int ExclusiveFullScreen = 3, PresentationMode = 4;

    internal static bool Held(int? notificationState) => notificationState is ExclusiveFullScreen or PresentationMode;

    internal static bool Sounds(int? notificationState, int volumePercent) => volumePercent > 0 && notificationState != PresentationMode;

    internal static string SoundName(string tier) => tier is "rare" or "epic" or "legendary" or "completion" ? tier : "common";

    internal static int? NotificationState() => SHQueryUserNotificationState(out var state) == 0 ? state : null;

    private static int _previewRevision;

    internal static void PreviewVolume(int volumePercent)
    {
        var revision = Interlocked.Increment(ref _previewRevision);
        if (volumePercent <= 0) return;
        _ = PlayAfterAdjustmentAsync();

        async Task PlayAfterAdjustmentAsync()
        {
            await Task.Delay(180).ConfigureAwait(false);
            if (Volatile.Read(ref _previewRevision) == revision && Sounds(NotificationState(), volumePercent))
                PlaySound("common", volumePercent);
        }
    }

    internal static void PlaySound(string tier, int volumePercent)
    {
        var path = Path.Combine(AppContext.BaseDirectory, "Assets", "Overlay", "sounds", SoundName(tier) + ".wav");
        BackgroundGuard.Queue(() =>
        {
            try
            {
                if (File.Exists(path)) SoundPlayer.Play(path, null, Math.Clamp(volumePercent, 0, 100) / 100.0);
                else AppLog.Warn("Achievements: the pop-up sound is missing: " + Path.GetFileName(path));
            }
            catch (Exception ex) when (ex is not OutOfMemoryException)
            {
                AppLog.Warn("Achievements: the pop-up sound did not play: " + ex.GetType().Name);
            }
        });
    }

    [DllImport("shell32.dll")] private static extern int SHQueryUserNotificationState(out int state);
}
