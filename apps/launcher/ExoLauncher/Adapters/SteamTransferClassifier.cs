namespace ExoLauncher.Adapters;

internal enum SteamLogPhase { None, Downloading, Staging, Committing, Idle, Queued, Running, Verifying, Allocating }

internal readonly record struct SteamTransferLog(SteamLogPhase Phase, bool Suspended, DateTimeOffset? At = null)
{
    internal static readonly SteamTransferLog Empty = new(SteamLogPhase.None, false);
}

internal enum SteamTransferState { None, Downloading, Staging, Paused, Queued, Verifying, Allocating }

internal readonly record struct SteamTransferReading(SteamTransferState State, long? Done, long? Total)
{
    internal double? Percent => SteamProgressCounters.Ratio(Done, Total);
    internal string Phase => State switch
    {
        SteamTransferState.Downloading => "downloading",
        SteamTransferState.Staging => "installing",
        SteamTransferState.Verifying => "verifying",
        SteamTransferState.Allocating => "allocating",
        _ => "preparing",
    };
    internal string Status => State switch
    {
        SteamTransferState.Verifying => "Verifying.",
        SteamTransferState.Allocating => "Preparing.",
        SteamTransferState.Staging => "Installing.",
        _ => "Downloading.",
    };
    internal bool IsActive => State is SteamTransferState.Downloading or SteamTransferState.Staging
        or SteamTransferState.Verifying or SteamTransferState.Allocating;
    internal bool IsListed => State != SteamTransferState.None;
}

internal static class SteamTransferClassifier
{
    private const int StagingMask =
        SteamStateFlags.Staging | SteamStateFlags.Committing | SteamStateFlags.Validating | SteamStateFlags.Preallocating;

    private const int MovingMask =
        SteamStateFlags.UpdateRunning | SteamStateFlags.Downloading | SteamStateFlags.Staging | SteamStateFlags.Committing |
        SteamStateFlags.Validating | SteamStateFlags.Preallocating | SteamStateFlags.Reconfiguring | SteamStateFlags.AddingFiles |
        SteamStateFlags.UpdateStopping;

    internal static SteamTransferReading Classify(
        bool manifestExists,
        int? stateFlags,
        long? bytesDownloaded,
        long? bytesToDownload,
        long? bytesStaged,
        long? bytesToStage,
        string? buildId,
        string? targetBuildId,
        int? updateResult,
        SteamTransferLog log,
        DateTimeOffset? manifestWrittenAt = null)
    {
        if (!manifestExists || stateFlags is not { } flags) return default;
        if ((flags & (SteamStateFlags.Uninstalled | SteamStateFlags.Uninstalling)) != 0) return default;

        var downloadOpen = bytesToDownload is > 0 && (bytesDownloaded is null || bytesDownloaded < bytesToDownload);
        var stageOpen = bytesToStage is > 0 && (bytesStaged is null || bytesStaged < bytesToStage);
        var pendingBuild = SteamStateFlags.HasPendingTargetBuild(buildId, targetBuildId);
        if (!downloadOpen && !stageOpen && !pendingBuild &&
            SteamStateFlags.IsTransferComplete(flags.ToString(), bytesDownloaded, bytesToDownload,
                bytesStaged, bytesToStage, buildId, targetBuildId))
            return default;

        var moving = (flags & MovingMask) != 0;
        var started = (flags & SteamStateFlags.UpdateStarted) != 0;
        var stagingFlag = (flags & StagingMask) != 0;
        var logStaging = log.Phase is SteamLogPhase.Staging or SteamLogPhase.Committing;
        var logDownloading = log.Phase == SteamLogPhase.Downloading;
        var logPreparing = log.Phase is SteamLogPhase.Verifying or SteamLogPhase.Allocating;
        var running = moving || logStaging || logDownloading || logPreparing;
        var manifestQueued = (flags & SteamStateFlags.UpdateQueued) != 0;
        var queuedBySteam = log.Phase == SteamLogPhase.Queued || manifestQueued;
        var retryEvidence = log.Phase is SteamLogPhase.Downloading or SteamLogPhase.Staging or SteamLogPhase.Running &&
                            log.At is { } at && manifestWrittenAt is { } written && at > written;
        var stopped = updateResult is not null and not 0 and not 2;
        if (stopped && !moving && !retryEvidence) return default;
        if (stopped && retryEvidence) return Retried(log.Phase, downloadOpen, stageOpen,
            bytesDownloaded, bytesToDownload, bytesStaged, bytesToStage);
        var paused = (flags & SteamStateFlags.UpdatePaused) != 0 || updateResult == 2 ||
                     (log.Suspended && !queuedBySteam);

        if (paused && !(moving && (logStaging || logDownloading)))
        {
            if (downloadOpen) return Read(SteamTransferState.Paused, bytesDownloaded, bytesToDownload);
            if (stageOpen) return Read(SteamTransferState.Paused, bytesStaged, bytesToStage);
            return pendingBuild || started ? new(SteamTransferState.Paused, null, null) : default;
        }

        if (!running && queuedBySteam && (downloadOpen || stageOpen || pendingBuild))
        {
            if (downloadOpen) return Read(SteamTransferState.Queued, bytesDownloaded ?? 0, bytesToDownload);
            if (stageOpen) return Read(SteamTransferState.Queued, bytesStaged, bytesToStage);
            return new(SteamTransferState.Queued, null, null);
        }

        if ((flags & SteamStateFlags.Validating) != 0) return new(SteamTransferState.Verifying, null, null);
        if ((flags & SteamStateFlags.Preallocating) != 0) return new(SteamTransferState.Allocating, null, null);
        if (!moving && logPreparing)
            return new(log.Phase == SteamLogPhase.Verifying ? SteamTransferState.Verifying : SteamTransferState.Allocating, null, null);

        if (downloadOpen)
        {
            if (!moving && !started && !logDownloading) return default;
            if (started && !moving && !logDownloading && bytesDownloaded is null or 0)
                return Read(SteamTransferState.Queued, 0, bytesToDownload);
            return Read(SteamTransferState.Downloading, bytesDownloaded ?? 0, bytesToDownload);
        }

        if (stageOpen || stagingFlag || logStaging || moving)
            return Read(SteamTransferState.Staging, bytesToStage is > 0 ? bytesStaged : null, bytesToStage is > 0 ? bytesToStage : null);
        if (started && pendingBuild) return Read(SteamTransferState.Queued, null, null);
        return default;
    }

    private static SteamTransferReading Retried(SteamLogPhase phase, bool downloadOpen, bool stageOpen,
        long? bytesDownloaded, long? bytesToDownload, long? bytesStaged, long? bytesToStage) => phase switch
    {
        SteamLogPhase.Downloading => Read(SteamTransferState.Downloading, bytesDownloaded ?? 0, bytesToDownload),
        SteamLogPhase.Staging or SteamLogPhase.Committing =>
            Read(SteamTransferState.Staging, bytesToStage is > 0 ? bytesStaged : null, bytesToStage is > 0 ? bytesToStage : null),
        _ when stageOpen => Read(SteamTransferState.Staging, bytesStaged, bytesToStage),
        _ when downloadOpen => Read(SteamTransferState.Downloading, bytesDownloaded ?? 0, bytesToDownload),
        _ => new SteamTransferReading(SteamTransferState.Staging, null, null),
    };

    private static SteamTransferReading Read(SteamTransferState state, long? done, long? total) =>
        new(state, done is long d && total is > 0 && d > total ? null : done, total is > 0 ? total : null);
}
