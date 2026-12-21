using System.Text.Json;

namespace ExoLauncher.Services;

public sealed partial class WebHostBridge
{
    /// <summary>Settings > Downloads: pauseDownloadsWhilePlaying, downloadHoursStart/End (null for any time), autoUpdateGames, autoUpdateChipset.</summary>
    private void ApplyDownloadSettings(JsonElement p)
    {
        bool? pause = p.TryGetProperty("pauseDownloadsWhilePlaying", out var pw) && pw.ValueKind is JsonValueKind.True or JsonValueKind.False ? pw.GetBoolean() : null;
        bool? auto = p.TryGetProperty("autoUpdateGames", out var au) && au.ValueKind is JsonValueKind.True or JsonValueKind.False ? au.GetBoolean() : null;
        bool? keepAwake = p.TryGetProperty("keepAwakeDownloads", out var ka) && ka.ValueKind is JsonValueKind.True or JsonValueKind.False ? ka.GetBoolean() : null;
        int? start = null, end = null;
        var anyTime = false;
        var hasStart = p.TryGetProperty("downloadHoursStart", out var hs);
        var hasEnd = p.TryGetProperty("downloadHoursEnd", out var he);
        if (hasStart && hs.ValueKind == JsonValueKind.Null) anyTime = true;
        else if (hasStart && hasEnd && hs.ValueKind == JsonValueKind.Number && he.ValueKind == JsonValueKind.Number &&
                 hs.TryGetInt32(out var s) && he.TryGetInt32(out var e)) (start, end) = (s, e);
        // Each field on its own is a change.
        if (pause is null && auto is null && keepAwake is null && start is null && !anyTime) return;
        _services.Settings.ApplyDownloadPatch(pause, start, end, anyTime, auto, keepAwake);
        _services.Downloads.Start();
        _services.Downloads.Apply();
    }


    /// <summary>The download manager's list (LaunchOrchestrator.Queue.cs), each game named from the library where the job has no title.</summary>
    private async Task<object> DownloadsListAsync(CancellationToken ct)
    {
        EnsureCoreServicesWired();
        _services.Downloads.Start();
        var cached = _services.Library.PeekCachedLibrary();
        if (cached.Count == 0)
        {
            await _services.Library.WarmFromDiskAsync().WaitAsync(ct).ConfigureAwait(false);
            cached = _services.Library.PeekCachedLibrary();
        }
        var sources = _services.Library.AllSourceEntries();
        _services.Launcher.ObserveExternalTransfers(sources);
        var (lines, held, pausedByPlayer) = _services.Launcher.DownloadsSnapshot();
        if (sources.Count == 0 && lines.Any(line => line.Title is null))
        {
            await _services.Library.WarmFromDiskAsync().WaitAsync(ct).ConfigureAwait(false);
            sources = _services.Library.AllSourceEntries();
        }
        var library = new Dictionary<string, string>(sources.Count, StringComparer.OrdinalIgnoreCase);
        foreach (var game in sources)
            library.TryAdd(game.Id, game.Title);
        return DownloadsReply(lines, held, pausedByPlayer, library,
            _services.Settings.Shared.AutoUpdateGames, _services.Settings.AutoUpdateOff);
    }

    internal static object DownloadsReply(
        IReadOnlyList<LaunchOrchestrator.DownloadLine> lines,
        string? held,
        bool pausedByPlayer,
        IReadOnlyDictionary<string, string> library,
        bool autoUpdateGames,
        Func<string, bool> autoUpdateOff) => new
    {
        ok = true,
        held,
        pausedByPlayer,
        autoUpdateGames,
        lines = DownloadsReplyLines(lines, library, autoUpdateOff),
    };

    internal static object[] DownloadsReplyLines(
        IEnumerable<LaunchOrchestrator.DownloadLine> lines,
        IReadOnlyDictionary<string, string> library,
        Func<string, bool> autoUpdateOff) =>
        lines.Select(line =>
        {
            var row = new Dictionary<string, object?>
            {
                ["gameId"] = line.GameId,
                ["title"] = line.Title ?? library.GetValueOrDefault(line.GameId) ?? line.GameId,
                ["store"] = line.Store,
                ["state"] = line.State,
                ["canPause"] = line.CanPause,
                ["external"] = line.External,
                ["phase"] = line.Phase,
                ["percent"] = line.Percent,
                ["bytesDownloaded"] = line.BytesDownloaded,
                ["bytesToDownload"] = line.BytesToDownload,
                ["autoUpdate"] = !autoUpdateOff(line.GameId),
            };
            if (line.State == "paused")
            {
                row["pauseReason"] = line.PauseReason;
                row["canResume"] = line.CanResume;
                row["needsAccount"] = line.NeedsAccount;
                row["pauseSetting"] = line.PauseSetting;
            }
            return (object)row;
        }).ToArray();

    /// <summary>A game's Update automatically switch: read without <c>on</c>; set with it.</summary>
    private object GameAutoUpdate(JsonElement p, bool hasParams)
    {
        var id = ReadString(p, hasParams, "id");
        if (string.IsNullOrWhiteSpace(id)) return new { ok = false, message = "Game not found." };
        if (hasParams && p.TryGetProperty("on", out var on) && on.ValueKind is JsonValueKind.True or JsonValueKind.False)
            _services.Settings.SetAutoUpdateOff(id, !on.GetBoolean());
        return new { ok = true, on = !_services.Settings.AutoUpdateOff(id) };
    }
}
