using System.Text.Json;
using ExoLauncher.Helpers;

namespace ExoLauncher.Services;

/// <summary>
/// autopilot.state: PC › Autopilot. The switch and its choices, where Windows Game Mode stands, this processor's cache layout,
/// what Autopilot does for the game running now, the game being watched (its frames so far and the last second's numbers) and the
/// session reports kept on this PC, newest first. autopilot.set changes the switch or a choice (Game Mode follows the switch at
/// once; turning it off puts back what the running game's session changed). autopilot.report tells the page a new report was
/// kept; nothing is said during play.
/// </summary>
public sealed partial class WebHostBridge
{
    private static readonly Lazy<string> CcdText = new(() =>
    {
        try { return CcdLayout.Of(MouseCore.Sampler.ReadTopology()).Describe(); }
        catch (Exception ex) when (ex is not OutOfMemoryException) { return "The processor's layout couldn't be read"; }
    });

    private static readonly Lazy<string?> CpuSetsText = new(() =>
    {
        try { return AutopilotCpuSets.DescribePlan(AutopilotCpuSets.ReadSystemCpuSets(), Autopilot.CpuClass, Autopilot.Layout); }
        catch (Exception ex) when (ex is not OutOfMemoryException) { return null; }
    });

    private static bool GlobalTimerEnabled()
    {
        try
        {
            using var key = Microsoft.Win32.Registry.LocalMachine.OpenSubKey(SystemTuning.KernelSessionKey);
            return key?.GetValue(SystemTuning.GlobalTimerValue) is int v && v == 1;
        }
        catch (Exception ex) when (ex is System.Security.SecurityException or UnauthorizedAccessException or IOException) { return false; }
    }

    private static object AutopilotState()
    {
        var settings = Autopilot.Settings;
        var keptOn = AutopilotGameMode.KeptOnBecause(settings, Autopilot.CpuClass);
        var game = Autopilot.Engine.Game;
        var integrityItem = SystemTuning.Shared.ReadMemoryIntegrityOnly();
        var integrityBlocked = integrityItem is { On: true, Restart: false } ? SystemTuning.Shared.IntegrityBlocked() : null;
        var standbyPurge = StandbyPurger.Status();
        var win11_24H2 = Environment.OSVersion.Version.Build >= SystemTuning.Win11_24H2Build;
        var dlPause = GameSessionDownloadPause.Shared.Current();
        return new
        {
            on = settings.On,
            gamePriority = settings.GamePriority,
            keepGameMode = settings.KeepGameMode,
            coreParking = settings.CoreParking,
            alwaysDemote = settings.AlwaysDemote,
            suspend = settings.Suspend,
            gameMode = new { off = Autopilot.GameMode.Held is not null, keptOn = settings.On ? keptOn : null },
            mouseAccel = new { off = Autopilot.MouseAccel.IsOff(), managed = Autopilot.MouseAccel.Held is not null },
            memoryIntegrity = DescribeMemoryIntegrity(integrityItem, integrityBlocked),
            standbyPurge = new { available = standbyPurge.Available, reason = standbyPurge.Reason },
            cpu = CcdText.Value,
            cpuSets = CpuSetsText.Value,
            timerGlobal = new { enabled = GlobalTimerEnabled(), neededForWin11 = win11_24H2 },
            downloadsPaused = new { active = dlPause.Active, jobs = dlPause.PausedBitsJobs, services = dlPause.PausedServices },
            now = game is null ? null : new { game, did = Autopilot.Engine.Did(game) },
            live = AutopilotLive(),
            reports = AutopilotReports.Load(AutopilotReports.DefaultPath).Take(10).Select(AutopilotReportDto).ToList(),
        };
    }

    internal static object DescribeMemoryIntegrity(SystemTuning.State state, string? blocked) =>
        DescribeMemoryIntegrity(state.Items.FirstOrDefault(i => i.Key == SystemTuning.IntegrityKey), blocked);

    internal static object DescribeMemoryIntegrity(SystemTuning.Item? item, string? blocked)
    {
        if (item is null)
            return new { status = "off", reason = "Off on this PC for best gaming performance.", canUndo = false, needsRestart = false };
        if (item.On)
        {
            if (item.Restart)
                return new { status = "pending-off", reason = "Off after you restart Windows.", canUndo = item.CanUndo, needsRestart = true };
            if (blocked is not null)
                return new { status = "conflict", reason = blocked, canUndo = item.CanUndo, needsRestart = false };
            return new { status = "off", reason = "Off for +5–10% FPS. None of your installed games require it.", canUndo = item.CanUndo, needsRestart = false };
        }
        if (item.Restart)
            return new { status = "pending-on", reason = "Back on after you restart Windows.", canUndo = false, needsRestart = true };
        if (item.Blocked is not null)
        {
            var isLocked = item.Blocked.Contains("policy", StringComparison.OrdinalIgnoreCase)
                || item.Blocked.Contains("firmware", StringComparison.OrdinalIgnoreCase);
            return new { status = isLocked ? "locked" : "required", reason = item.Blocked, canUndo = false, needsRestart = false };
        }
        return new
        {
            status = "unlocked",
            reason = "None of your installed games require Memory Integrity. Turning it off can add 5–10% FPS (lowers kernel driver protection; takes a restart).",
            canUndo = false,
            needsRestart = true,
        };
    }

    /// <summary>Updates per-app demote/suspend lists while keeping Autopilot always active with Exo's best settings.</summary>
    private object AutopilotSet(JsonElement p, bool hasParams)
    {
        bool? ReadBool(string name) => hasParams && p.TryGetProperty(name, out var v) && v.ValueKind is JsonValueKind.True or JsonValueKind.False
            ? v.GetBoolean()
            : null;
        List<string>? Names(string name) => hasParams && p.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Array
            ? [.. v.EnumerateArray().Where(item => item.ValueKind == JsonValueKind.String).Select(item => AutopilotSafety.Bare(item.GetString())).Where(item => item.Length is > 0 and <= 128)]
            : null;
        var on = ReadBool("on");
        var gamePriority = ReadString(p, hasParams, "gamePriority");
        var keepGameMode = ReadBool("keepGameMode");
        var coreParking = ReadBool("coreParking");
        var demote = Names("alwaysDemote");
        var suspend = Names("suspend");
        _services.Settings.UpdateProfile(s =>
        {
            s.Autopilot = Autopilot.ApplyPatch(s.Autopilot, on, gamePriority, keepGameMode, coreParking, demote, suspend);
        });
        if (!Autopilot.Settings.On) Autopilot.Engine.Follow(null);
        Autopilot.HandGameMode();
        Autopilot.HandMouseAccel();
        ArmRunStatePoll(RunStateDebounce);
        AppLog.Info("Autopilot: settings updated.");
        return new { ok = true, message = (string?)null, state = AutopilotState() };
    }

    private static AutopilotLiveDto? AutopilotLive()
    {
        var freshFps = FpsCounter.LastReading is { } r && Environment.TickCount64 - r.TickMs <= 3_000 ? r : null;
        if (AutopilotWatch.Shared.Live is not { } live)
        {
            if (freshFps is null) return null;
            return new AutopilotLiveDto
            {
                Game = "",
                Title = "Game",
                Seconds = 1,
                Fps = freshFps.Fps,
                Low1 = freshFps.Low ?? 0,
                Low01 = 0,
                Stutters = 0,
            };
        }
        var s = live.Last;
        var fps = live.Frames.Seconds >= 1 ? Math.Round(live.Frames.AverageFps, 1) : (freshFps?.Fps ?? 0);
        var low1 = live.Frames.Seconds >= 1 ? Math.Round(live.Frames.Low1Fps, 1) : (freshFps?.Low ?? 0);
        return new AutopilotLiveDto
        {
            Game = live.Game,
            Title = live.Title,
            Seconds = Math.Round(live.Frames.Seconds),
            Fps = fps,
            Low1 = low1,
            Low01 = Math.Round(live.Frames.Low01Fps, 1),
            Stutters = live.Stutters,
            Cpu = s?.CpuPercent,
            Gpu = s?.GpuPercent,
            GpuTemp = s?.GpuTemperature,
            VramGb = Gb(s?.VramUsed),
            VramTotalGb = Gb(s?.VramTotal),
            RamGb = Gb(s?.RamUsed),
            RamTotalGb = Gb(s?.RamTotal),
            StandbyGb = Gb(s?.Standby),
            FreeGb = Gb(s?.Free),
            Dpc = s?.DpcPercent is { } dpc ? Math.Round(dpc, 1) : null,
            Clock = s?.CpuPerformance is { } perf ? Math.Round(perf) : null,
        };
    }

    private static double? Gb(long? bytes) => bytes is { } b ? Math.Round(b / (double)(1L << 30), 1) : null;

    private static object AutopilotReportDto(AutopilotReport r) => new
    {
        id = $"{r.Game}:{r.StartedUtc:O}",
        game = r.Game,
        title = r.Title,
        started = r.StartedUtc,
        minutes = Math.Round(r.Seconds / 60),
        fps = r.AverageFps,
        low1 = r.Low1Fps,
        low01 = r.Low01Fps,
        stutters = r.Stutters,
        findings = r.Findings.Select(f => new { kind = f.Kind, stutters = f.Stutters, app = f.App, detail = f.Detail, suggestion = f.Suggestion }).ToList(),
        did = r.Did,
        learned = r.Learned,
        peaks = r.Peaks is { } p ? new
        {
            cpu = Math.Round(p.CpuPercent),
            gpu = p.GpuPercent,
            gpuTemp = p.GpuTemperature,
            vramGb = Gb(p.VramUsed),
            vramTotalGb = Gb(p.VramTotal),
            ramGb = Gb(p.RamUsed),
            ramTotalGb = Gb(p.RamTotal),
        } : null,
        islcSeconds = r.IslcSeconds,
    };

    private void OnAutopilotReported(AutopilotReport report)
    {
        AutopilotReports.InvalidateCache(AutopilotReports.DefaultPath);
        PostEvent("autopilot.report", new { game = report.Game, title = report.Title });
    }

    private void OnAutopilotLiveChanged() => PostEvent("autopilot.live", AutopilotLive());
}
