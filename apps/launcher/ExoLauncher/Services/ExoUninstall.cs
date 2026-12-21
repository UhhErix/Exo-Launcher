using System.Text.Json;

namespace ExoLauncher.Services;

/// <summary>
/// What Exo's uninstaller asks of Exo before it deletes it (ExoLauncher.exe --uninstall-cleanup, tools/ExoLauncher.nsi):
/// what Exo changed for this user goes back, and Windows' records of Exo go, as Exo's own deep clean leaves another app.
/// Back: the store launchers and apps Exo kept from starting with Windows start with it again (StartupApps), and
/// Graphics for games' choices return to what each program held (GpuPreference, with the windowed-games value), Game Mode to what Exo's keeping replaced (WindowsGameMode), Game Bar's values and link handlers to what they were (WindowsGameBar), Epic's notifications, performance preset and logging to what they were (EpicQuietSettings), and Steam's notifications, overlay and Steam Input wherever they still hold what Exo set (StoreQuietPass, SteamPutBack). Gone: shortcuts pointing at Exo (a taskbar
/// pin included), Windows' name cache, compatibility, recent apps and UserAssist records of Exo.exe, its notification
/// settings (<see cref="Program.AppUserModelId"/>), its crash dumps, and the parts it fetched beside itself (the store tools
/// and models, <see cref="ExoComponents"/>: a reinstall fetches them again). Exo's own folder is the uninstaller's, its data
/// stays (a reinstall keeps settings); nothing machine-wide is touched without Windows' permission, so nothing is. Exo's power
/// plan is put back by the uninstaller itself first.
/// </summary>
internal static class ExoUninstall
{
    private static bool SteamOpen() => ProcessSnapshot.IsRunning("steam");

    /// <summary>Asks Steam to close as its own Exit does and waits up to half a minute; never a kill.</summary>
    private static void CloseSteam(string steamRoot)
    {
        var exe = Path.Combine(steamRoot, "steam.exe");
        if (!File.Exists(exe)) return;
        try
        {
            using var _ = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(exe, "-shutdown") { UseShellExecute = false });
            for (var waited = 0; waited < 30_000 && SteamOpen(); waited += 500) Thread.Sleep(500);
        }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException) { AppLog.Warn("Uninstall: Steam not asked to close: " + ex.GetType().Name); }
    }

    internal static bool QuietChangesPending(string steam)
    {
        for (var attempt = 0; attempt < 4; attempt++)
        {
            if (Adapters.StoreQuietPass.Pending(steam, wanted: false) is { } count) return count > 0;
            if (attempt < 3) Thread.Sleep(100);
        }
        AppLog.WriteImmediate("WARN", "Uninstall: could not read the Steam settings journal. Quiet settings may still need to be restored.");
        return false;
    }

    internal static void Run()
    {
        AppLog.Info("Uninstall: putting back what Exo changed.");
        try
        {
            var handed = Handed();
            var started = StartupApps.GiveBack(handed);
            if (started.Count > 0) AppLog.Info("Uninstall: " + string.Join(", ", started) + " start with Windows again.");
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException or JsonException)
        {
            AppLog.Warn("Uninstall: startup apps not given back: " + ex.GetType().Name);
        }
        Adapters.EpicQuietSettings.PutBack();
        var storeWindows = Adapters.StoreWindowHider.PutBackAfterCrash();
        if (storeWindows > 0) AppLog.Info($"Uninstall: {storeWindows} store window(s) back on the taskbar.");
        try
        {
            // Steam put offline by Exo, and its notifications, overlay and Steam Input as Exo set them, go back as they were. Steam
            // rewrites its files as it closes, so they're written only while Steam is closed; a Steam that's open is asked to close
            // first (its own -shutdown), since once Exo is gone nothing is left to put them back.
            var settings = SettingsNode();
            var offline = Adapters.SteamLoginUsers.LoadOfflineSwitch() is not null;
            if (Adapters.SteamInstallation.ResolveRoot() is { } steam
                && (QuietChangesPending(steam) || offline || Adapters.SteamPutBack.Pending(settings)))
            {
                if (SteamOpen()) CloseSteam(steam);
                if (SteamOpen()) AppLog.Info("Uninstall: Steam didn't close; its offline mode, notifications and per-game settings stay as Exo left them.");
                else
                {
                    if (offline)
                        AppLog.Info(Adapters.SteamLoginUsers.WriteOnline(steam) ? "Uninstall: Steam starts online again." : "Uninstall: Steam's offline mode couldn't be put back.");
                    var (quiet, notBack) = Adapters.StoreQuietPass.Run(steam, wanted: false);
                    var (games, forgotten) = Adapters.SteamPutBack.Run(steam, settings, static () => !SteamOpen());
                    var (shortcuts, shortcutsSettled) = Adapters.SteamPutBack.TakeOutShortcuts(steam, settings, static () => !SteamOpen());
                    if (settings is not null && (forgotten > 0 || shortcutsSettled)) SaveSettings(settings);
                    AppLog.Info($"Uninstall: Steam's notifications back in {quiet} file(s){(notBack.Count > 0 ? $" ({notBack.Count} value(s) not)" : "")}, its overlay and Steam Input in {games}, Exo's shortcuts out of {shortcuts}.");
                }
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException or JsonException)
        {
            AppLog.Warn("Uninstall: Steam not put back: " + ex.GetType().Name);
        }
        WindowsToasts.Unregister(Program.AppUserModelId);
        ExoComponents.RemoveAll();
    }

    private static System.Text.Json.Nodes.JsonNode? SettingsNode() =>
        File.Exists(PathHelper.SettingsPath) ? System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(PathHelper.SettingsPath)) : null;

    private static void SaveSettings(System.Text.Json.Nodes.JsonNode settings) =>
        AtomicFile.WriteAllText(PathHelper.SettingsPath, settings.ToJsonString(new JsonSerializerOptions { WriteIndented = true }), flushToDisk: true);

    // The ids Exo turned off (settings.json’s startupHandedToExo), read without starting Exo's services.
    private static HashSet<string> Handed()
    {
        if (!File.Exists(PathHelper.SettingsPath)) return [];
        using var settings = JsonDocument.Parse(File.ReadAllText(PathHelper.SettingsPath));
        return settings.RootElement.TryGetProperty("startupHandedToExo", out var ids) && ids.ValueKind == JsonValueKind.Array
            ? ids.EnumerateArray().Where(id => id.ValueKind == JsonValueKind.String).Select(id => id.GetString()!).ToHashSet(StringComparer.Ordinal) : [];
    }
}
