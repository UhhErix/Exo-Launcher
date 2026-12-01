using System.Globalization;
using ExoLauncher.Helpers;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

internal enum SyncClass { Unclassified, Synced, Uncapped }

internal enum FrameGenKind { None, Fsr, Other, DynamicMfg }

internal static class SyncPolicy
{
    internal const string OverrideUncapped = "uncapped", OverrideSynced = "synced", OverrideLeaveAlone = "leave alone";
    internal const uint VSyncOn = 0x47814940, VSyncOff = 0x08416747;
    internal const int LowestSyncedRefresh = 50;
    internal const uint DynamicMfgSyncDriver = 61664;

    internal static readonly uint[] NvidiaIds =
    [
        GpuProfile.VSync, GpuProfile.FrameRateLimit, GraphicsCatalog.LowLatencyState, GraphicsCatalog.UltraLowLatency, GraphicsCatalog.PreRenderedFrames,
    ];

    internal sealed record Facts(string? GameId, string Title, IReadOnlyList<int> SteamTags, GameAntiCheatClass AntiCheat, bool HasProfile, string? Override = null);

    internal static SyncClass Decide(Facts facts) => facts.Override switch
    {
        OverrideUncapped => SyncClass.Uncapped,
        OverrideSynced => SyncClass.Synced,
        OverrideLeaveAlone => SyncClass.Unclassified,
        _ when UncappedGames.Lists(facts.GameId, facts.Title, facts.SteamTags) => SyncClass.Uncapped,
        _ when facts.AntiCheat == GameAntiCheatClass.CompetitivePvpOnline => SyncClass.Uncapped,
        _ when facts.HasProfile => SyncClass.Synced,
        _ => SyncClass.Unclassified,
    };

    internal static Facts FactsFor(GameEntry game, AntiCheatCheck.Answer antiCheat, bool hasProfile)
    {
        var metadata = AntiCheatClass.ReadLocalMetadata(game);
        return new(game.Id, game.Title ?? "", metadata.SteamTagIds, AntiCheatClass.Classify(game, antiCheat, metadata), hasProfile);
    }

    internal static FrameGenKind ForDriver(FrameGenKind frameGen, uint? nvidiaDriver) =>
        frameGen != FrameGenKind.DynamicMfg ? frameGen : nvidiaDriver >= DynamicMfgSyncDriver ? FrameGenKind.None : FrameGenKind.Other;

    internal static uint? SyncedCap(double refreshHz)
    {
        var hz = Math.Floor(refreshHz);
        if (hz < LowestSyncedRefresh) return null;
        return (uint)Math.Min(Math.Floor(hz * 3600 / (hz + 3600)), hz - 3);
    }

    internal static IReadOnlyList<GameSettings.NvidiaValue> NvidiaValues(SyncClass syncClass, bool vrr, double refreshHz, FrameGenKind frameGen = FrameGenKind.None)
    {
        if (!vrr || syncClass == SyncClass.Unclassified) return [];
        uint? vsync, cap;
        if (syncClass == SyncClass.Uncapped || frameGen == FrameGenKind.Fsr) (vsync, cap) = (VSyncOff, 0u);
        else if (frameGen != FrameGenKind.None) (vsync, cap) = (null, null);
        else if (SyncedCap(refreshHz) is { } synced) (vsync, cap) = (VSyncOn, synced);
        else return [];
        List<GameSettings.NvidiaValue> values = [];
        if (vsync is { } mode) values.Add(new(GpuProfile.VSync, mode, "V-Sync", mode == VSyncOn ? "On" : "Off"));
        if (cap is { } fps) values.Add(new(GpuProfile.FrameRateLimit, fps, "Max frame rate", fps == 0 ? "Off" : fps.ToString(CultureInfo.InvariantCulture) + " fps"));
        values.Add(new(GraphicsCatalog.LowLatencyState, 1u, "Low latency mode", "On"));
        values.Add(new(GraphicsCatalog.UltraLowLatency, 0u, "Ultra low latency", "Off"));
        values.Add(new(GraphicsCatalog.PreRenderedFrames, 1u, "Maximum pre-rendered frames", "1"));
        return values;
    }
}
