using ExoLauncher.Helpers;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

internal static class SyncMigration
{
    internal static async Task RunAsync(LibraryService library, CancellationToken ct)
    {
        Step("G-SYNC", () => GpuProfileService.MigrateSync());
        Step("Ultra low latency", () => GameGraphicsFeatures.RetireUltraOverrides());
        await library.WaitForFirstSnapshotAsync(TimeSpan.FromSeconds(60), ct).ConfigureAwait(false);
        ct.ThrowIfCancellationRequested();
        var games = library.PeekCachedLibrary().Where(game => game.Installed).ToList();
        Step("Wuthering Waves' 120 fps lines", () => GameGraphicsFeatures.RetireWutheringWavesCap(running: id => MainWindow.RunningLibraryGames().ContainsKey(id)));
        Step("old frame cap lines", () => RetireCapLines(games));
        Step("OptiScaler frame caps", () => new DlssSwapService().RetireDriverCaps(games, game => MainWindow.RunningLibraryGames().ContainsKey(game.Id)));
        Step("Intel frame limits", () => IntelProfileService.Shared.RetireFrameLimits(
            id => games.FirstOrDefault(game => game.Id.Equals(id, StringComparison.OrdinalIgnoreCase)) is { } game ? GameSyncProfiles.Program(game) : null,
            IntelIgcl.WritePerAppFrameLimit, IntelIgcl.ReadPerAppFrameLimit));
        Step("competitive games", () =>
        {
            if (GpuProfileService.SyncMigrated) GpuProfileService.SyncNewGames(games);
            return true;
        });
    }

    private static bool RetireCapLines(IReadOnlyList<GameEntry> games)
    {
        if (games.Count == 0) return true;
        var pc = GameSettings.ThisPc();
        var clean = true;
        foreach (var game in games)
            if (GameSettings.For(game, pc) is { } profile) clean &= GameSettings.RetireCapLines(profile);
        return clean;
    }

    private static void Step(string name, Func<bool> run)
    {
        try
        {
            if (!run()) AppLog.Info($"Sync migration: {name} not finished; Exo tries again at its next start.");
        }
        catch (Exception ex) { AppLog.Warn($"Sync migration: {name} failed: {ex.GetType().Name}"); }
    }
}
