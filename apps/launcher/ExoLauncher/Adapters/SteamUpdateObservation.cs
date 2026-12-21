namespace ExoLauncher.Adapters;

/// <summary>One requested update: its baseline, target build and the stop Steam reported.</summary>
internal sealed class SteamUpdateObservation(SteamUpdateObservation.Snapshot initial, SteamManifestRevision baseline,
    bool requiredAtStart, Func<bool>? stoppingReported)
{
    internal readonly record struct Snapshot(bool Readable, string? Flags, long? Downloaded, long? ToDownload,
        long? Staged, long? ToStage, string? BuildId, string? TargetBuildId, int? UpdateResult)
    {
        internal bool Complete => Readable && SteamStateFlags.IsTransferComplete(Flags,
            Downloaded, ToDownload, Staged, ToStage, BuildId, targetBuildId: null) && PendingTarget(this) is null;

        internal bool Terminal => UpdateResult is not null and not 0;
    }

    internal readonly record struct Decision(bool Queued, bool Finalizing, bool Completed, int? StoppedResult);
    private string? _targetBuildId = PendingTarget(initial);
    private bool _sawCurrentWork;
    private bool _sawCurrentChange;
    private bool _sawStopping;
    private int _readyStreak;

    internal Decision Observe(Snapshot current, SteamManifestRevision revision, bool liveIpc, bool liveFolder)
    {
        if (!current.Readable)
        {
            _readyStreak = 0;
            return default;
        }
        RememberTarget(current);
        // A failed ACF read is not a transition, and state flags alone are not
        // evidence that the requested build or its patch counters changed.
        _sawCurrentChange |= !initial.Complete && current.Complete ||
            current.BuildId is not null && current.BuildId != initial.BuildId ||
            Changed(current.Downloaded, initial.Downloaded) || Changed(current.ToDownload, initial.ToDownload) ||
            Changed(current.Staged, initial.Staged) || Changed(current.ToStage, initial.ToStage);
        SteamStateFlags.TryParse(current.Flags, out var flags);
        var queued = SteamStateFlags.IsQueuedForTargetedPromotion(current.Flags,
            current.ToDownload, current.Downloaded, current.BuildId, current.TargetBuildId) &&
            (flags & (SteamStateFlags.UpdateRunning | SteamStateFlags.Downloading | SteamStateFlags.Staging |
                      SteamStateFlags.Validating | SteamStateFlags.Preallocating | SteamStateFlags.Committing)) == 0;
        var busy = SteamStateFlags.IsBusy(current.Flags, current.ToDownload, current.Downloaded);
        var manifestChanged = revision != baseline;
        _sawStopping |= manifestChanged && (flags & SteamStateFlags.UpdateStopping) != 0;
        _sawCurrentWork |= !current.Complete && !queued && (requiredAtStart || current != initial) && busy;
        var evidence = _sawCurrentWork || _sawCurrentChange || !requiredAtStart && !liveFolder;
        var rolledBack = current.Terminal && current.Complete && !TargetLanded(current);
        var stopped = !liveIpc && !liveFolder && !busy && (current.UpdateResult switch
        {
            2 or 3 => manifestChanged || _sawStopping || stoppingReported?.Invoke() == true,
            _ => current.Terminal && (_sawCurrentWork || _sawCurrentChange || rolledBack),
        });
        var finalizing = !current.Terminal && current.Complete && TargetLanded(current) && !liveIpc && evidence;
        _readyStreak = finalizing ? _readyStreak + 1 : 0;
        return new(queued, finalizing, finalizing && _readyStreak >= 15, stopped ? current.UpdateResult : null);
    }

    private void RememberTarget(Snapshot current)
    {
        if (PendingTarget(current) is { } target && (_targetBuildId is not { } known || IsNewer(target, known)))
            _targetBuildId = target;
    }

    private static string? PendingTarget(Snapshot snapshot) =>
        snapshot.TargetBuildId?.Trim() is { } target &&
        SteamStateFlags.HasPendingTargetBuild(snapshot.BuildId, target) &&
        !SteamAdapter.BuildLanded(snapshot.BuildId, target) ? target : null;

    private static bool IsNewer(string target, string known) =>
        long.TryParse(target, System.Globalization.NumberStyles.None,
            System.Globalization.CultureInfo.InvariantCulture, out var wanted) &&
        long.TryParse(known, System.Globalization.NumberStyles.None,
            System.Globalization.CultureInfo.InvariantCulture, out var seen)
            ? wanted >= seen
            : true;

    private bool TargetLanded(Snapshot current) =>
        _targetBuildId is not { } target || SteamAdapter.BuildLanded(current.BuildId, target);

    private static bool Changed(long? current, long? initial) => current is not null && initial is not null && current != initial;
}
