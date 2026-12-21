using System.Globalization;
using System.Text.RegularExpressions;

namespace ExoLauncher.Adapters;

internal readonly record struct SteamManifestRevision(
    int? UpdateResult, long? LastUpdated, long? Size, DateTimeOffset? WrittenAt, long? TargetBuild);

internal readonly record struct SteamRequestedUpdateBaseline(SteamManifestRevision Manifest, long? StoppingLogOffset);

internal sealed record SteamWatchSnapshot(
    bool ManifestExists,
    long? StateFlags,
    long? BytesDownloaded,
    long? BytesToDownload,
    long? BytesStaged,
    long? BytesToStage,
    long? IpcDownloaded,
    long? IpcToDownload,
    long? IpcProcessed,
    long? IpcToProcess,
    bool PendingTargetBuild,
    string? BuildId,
    string? TargetBuildId,
    int? UpdateResult,
    SteamManifestRevision Revision = default)
{
    internal static readonly SteamWatchSnapshot Missing = new(
        false, null, null, null, null, null, null, null, null, null, false, null, null, null);
}

internal readonly record struct SteamWatchTick(
    string Phase,
    double? Percent,
    long? BytesDownloaded,
    long? BytesToDownload,
    string Status,
    bool HasTelemetry,
    bool Completed);

internal sealed class SteamWatchLoop(bool install, SteamManifestRevision? baseline = null,
    Func<bool>? stoppingReported = null)
{
    private bool _sawWork;
    private bool _sawManifestPending;
    private bool _sawStopping;
    private int _readyStreak;
    private SteamManifestRevision? _baseline = baseline;
    private SteamWatchSnapshot? _initial;
    private SteamWatchSnapshot? _lastReadable;
    private string? _targetBuildId;

    internal SteamWatchTick Next(SteamWatchSnapshot current, bool liveFolder)
    {
        var readable = current.ManifestExists && current.StateFlags is not null;
        if (readable)
        {
            _baseline ??= current.Revision;
            _lastReadable = current;
            _sawStopping |= current.Revision != _baseline &&
                            (current.StateFlags.GetValueOrDefault() & SteamStateFlags.UpdateStopping) != 0;
        }
        var state = readable || _lastReadable is null ? current : Carry(_lastReadable, current);
        if (readable && SteamStateFlags.HasPendingTargetBuild(current.BuildId, current.TargetBuildId))
            _targetBuildId = current.TargetBuildId;
        var manifestReady = IsManifestReady(state) && TargetLanded(state);
        var changed = _initial is { } initial && !Same(initial, state);
        if (readable) _initial ??= current;
        _sawManifestPending |= readable && !manifestReady;
        var freshManifest = _sawManifestPending || changed;

        var busy = IsBusy(state, liveFolder);
        var ipcIncomplete = Incomplete(state.IpcDownloaded, state.IpcToDownload) ||
                            Incomplete(state.IpcProcessed, state.IpcToProcess);
        if (!busy && !freshManifest && ipcIncomplete) busy = true;

        var cancelled = readable && !busy && state.UpdateResult is 2 or 3 &&
                        (install ? _sawWork : state.Revision != _baseline || _sawStopping || stoppingReported?.Invoke() == true);
        var manifestConfirms = readable && manifestReady && freshManifest;
        var reading = LiveTransfer(state, manifestConfirms);
        if (busy || reading.Percent is > 0 and < 100) _sawWork = true;
        var hasCounters = reading.Percent is not null && (_sawWork || reading.Percent < 100);
        var hasTelemetry = hasCounters || busy;
        var transferPhase = reading.Phase;
        var dark = !readable && current.IpcDownloaded is null && current.IpcToDownload is null &&
                   current.IpcProcessed is null && current.IpcToProcess is null;
        var ready = _sawWork && !busy && manifestConfirms && state.UpdateResult is null or 0;
        _readyStreak = ready ? _readyStreak + 1 : dark ? _readyStreak : 0;
        if (_readyStreak >= 20)
            return new SteamWatchTick("completed", null, null, null, "Steam is up to date.", true, true);
        if (cancelled)
            return new SteamWatchTick(state.UpdateResult == 2 ? "paused" : "cancelled",
                null, null, null, CancelledStatus(state.UpdateResult), true, false);
        var phase = ready ? "finalizing" : transferPhase;
        var verb = phase switch
        {
            "installing" => install ? "Installing" : "Applying update",
            "verifying" => "Verifying",
            "allocating" or "preparing" => "Preparing",
            _ => "Downloading",
        };
        var status = ready ? "Finalizing in Steam…" : hasCounters
            ? $"{verb}… {FormatBytes(reading.Done!.Value)} / {FormatBytes(reading.Total!.Value)}"
            : busy ? $"{verb}…" : "Waiting for Steam…";
        var withBytes = phase is "downloading" or "installing";
        return new SteamWatchTick(phase, ready ? null : reading.Percent,
            withBytes ? reading.Done : null,
            withBytes ? reading.Total : null,
            status, hasTelemetry || ready, false);
    }

    private static SteamTransferReading LiveTransfer(SteamWatchSnapshot snap, bool manifestConfirms)
    {
        var reading = SteamTransferClassifier.Classify(snap.ManifestExists,
            snap.StateFlags is long state ? (int)state : null,
            snap.IpcDownloaded ?? snap.BytesDownloaded,
            snap.IpcToDownload ?? snap.BytesToDownload,
            snap.IpcProcessed ?? snap.BytesStaged,
            snap.IpcToProcess ?? snap.BytesToStage,
            snap.BuildId, snap.TargetBuildId, snap.UpdateResult, SteamTransferLog.Empty);
        var ipc = IpcProgress(snap);
        if (reading.State == SteamTransferState.Queued && ipc is { } live) return live;
        if (reading.State != SteamTransferState.None || manifestConfirms) return reading;
        return ipc ?? reading;
    }

    private bool TargetLanded(SteamWatchSnapshot snapshot)
    {
        if (_targetBuildId is not { } target) return true;
        if (snapshot.BuildId is not { } build) return false;
        return long.TryParse(build, NumberStyles.None, CultureInfo.InvariantCulture, out var landed) &&
               long.TryParse(target, NumberStyles.None, CultureInfo.InvariantCulture, out var wanted)
            ? landed >= wanted
            : string.Equals(build.Trim(), target.Trim(), StringComparison.Ordinal);
    }

    private static string CancelledStatus(int? updateResult) =>
        updateResult == 2 ? "Update paused." : "Update cancelled.";

    private static SteamTransferReading? IpcProgress(SteamWatchSnapshot snap)
    {
        var downloading = Incomplete(snap.IpcDownloaded, snap.IpcToDownload);
        var processing = Incomplete(snap.IpcProcessed, snap.IpcToProcess);
        if (!downloading && !processing) return null;
        var staging = snap.StateFlags is long flags &&
                      (flags & (SteamStateFlags.Staging | SteamStateFlags.Committing)) != 0;
        return staging || !downloading
            ? new SteamTransferReading(SteamTransferState.Staging, snap.IpcProcessed, snap.IpcToProcess)
            : new SteamTransferReading(SteamTransferState.Downloading, snap.IpcDownloaded, snap.IpcToDownload);
    }

    private static bool IsBusy(SteamWatchSnapshot snapshot, bool directoryMoved)
    {
        if (directoryMoved) return true;
        if (IsManifestReady(snapshot)) return false;
        return SteamStateFlags.IsBusy(snapshot.StateFlags?.ToString(), snapshot.BytesToDownload, snapshot.BytesDownloaded) ||
               Incomplete(snapshot.IpcDownloaded, snapshot.IpcToDownload) ||
               Incomplete(snapshot.IpcProcessed, snapshot.IpcToProcess) ||
               Incomplete(snapshot.BytesStaged, snapshot.BytesToStage);
    }

    internal static bool Incomplete(long? done, long? total) => total is > 0 && (done is null || done < total);

    internal static bool IsManifestReady(SteamWatchSnapshot snapshot) =>
        snapshot.ManifestExists && SteamStateFlags.IsReady(snapshot.StateFlags?.ToString()) &&
        !snapshot.PendingTargetBuild &&
        !Incomplete(snapshot.BytesDownloaded, snapshot.BytesToDownload) &&
        !Incomplete(snapshot.BytesStaged, snapshot.BytesToStage);

    private static SteamWatchSnapshot Carry(SteamWatchSnapshot last, SteamWatchSnapshot current) => last with
    {
        IpcDownloaded = current.IpcDownloaded,
        IpcToDownload = current.IpcToDownload,
        IpcProcessed = current.IpcProcessed,
        IpcToProcess = current.IpcToProcess,
    };

    private static bool Same(SteamWatchSnapshot left, SteamWatchSnapshot right) =>
        left.BytesDownloaded == right.BytesDownloaded &&
        left.BytesToDownload == right.BytesToDownload &&
        left.BytesStaged == right.BytesStaged &&
        left.BytesToStage == right.BytesToStage &&
        string.Equals(left.BuildId, right.BuildId, StringComparison.Ordinal) &&
        string.Equals(left.TargetBuildId, right.TargetBuildId, StringComparison.Ordinal) &&
        left.UpdateResult == right.UpdateResult;

    internal static string FormatBytes(long bytes)
    {
        if (bytes < 1024 * 1024) return $"{bytes / 1024.0:0.#} KB";
        if (bytes < 1024L * 1024 * 1024) return $"{bytes / (1024.0 * 1024):0.#} MB";
        return $"{bytes / (1024.0 * 1024 * 1024):0.##} GB";
    }
}

internal static class SteamWatchReader
{
    internal static SteamWatchSnapshot Read(
        SteamManifestText file,
        long? ipcDownloaded = null,
        long? ipcToDownload = null,
        long? ipcProcessed = null,
        long? ipcToProcess = null) =>
        Read(file.Text, file.Readable, ipcDownloaded, ipcToDownload, ipcProcessed, ipcToProcess,
            file.Length, file.WrittenAt);

    internal static SteamWatchSnapshot Read(
        string? acfText,
        bool manifestExists,
        long? ipcDownloaded = null,
        long? ipcToDownload = null,
        long? ipcProcessed = null,
        long? ipcToProcess = null,
        long? size = null,
        DateTimeOffset? writtenAt = null)
    {
        var buildId = ReadNumber(acfText, "buildid")?.ToString();
        var targetBuild = ReadNumber(acfText, "TargetBuildID");
        var targetBuildId = targetBuild?.ToString();
        var result = ReadNumber(acfText, "UpdateResult") is long rawResult ? (int?)rawResult : null;
        return new SteamWatchSnapshot(
            manifestExists && acfText is not null,
            ReadNumber(acfText, "StateFlags"),
            ReadNumber(acfText, "BytesDownloaded"),
            ReadNumber(acfText, "BytesToDownload"),
            ReadNumber(acfText, "BytesStaged"),
            ReadNumber(acfText, "BytesToStage"),
            ipcDownloaded,
            ipcToDownload,
            ipcProcessed,
            ipcToProcess,
            SteamStateFlags.HasPendingTargetBuild(buildId, targetBuildId),
            buildId,
            targetBuildId,
            result,
            new SteamManifestRevision(result, ReadNumber(acfText, "LastUpdated"), size, writtenAt, targetBuild));
    }

    internal static long? ReadNumber(string? text, string key)
    {
        if (string.IsNullOrWhiteSpace(text)) return null;
        var match = Regex.Match(text, "\"" + Regex.Escape(key) + "\"\\s+\"(?<value>\\d+)\"", RegexOptions.CultureInvariant);
        return match.Success && long.TryParse(match.Groups["value"].Value, out var value) ? value : null;
    }
}

internal static class SteamStoppingLog
{
    internal static long? Offset(string? steamRoot)
    {
        if (steamRoot is null) return null;
        try
        {
            using var log = Open(steamRoot);
            return log.Length;
        }
        catch (FileNotFoundException) { return 0; }
        catch (DirectoryNotFoundException) { return 0; }
        catch { return null; }
    }

    internal static bool ReportedSince(string? steamRoot, string appId, long? offset)
    {
        if (steamRoot is null || offset is not { } start) return false;
        try
        {
            using var log = Open(steamRoot);
            if (log.Length <= start) return false;
            log.Position = Math.Max(start, log.Length - 96 * 1024);
            using var reader = new StreamReader(log);
            while (reader.ReadLine() is { } line)
            {
                if (line.Contains("Stopping", StringComparison.Ordinal) &&
                    (line.Contains($"] AppID {appId} App update changed : ", StringComparison.Ordinal) ||
                     line.Contains($"] AppID {appId} state changed : ", StringComparison.Ordinal)))
                    return true;
            }
        }
        catch { }
        return false;
    }

    private static FileStream Open(string steamRoot) =>
        File.Open(Path.Combine(steamRoot, "logs", "content_log.txt"), FileMode.Open,
            FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
}
