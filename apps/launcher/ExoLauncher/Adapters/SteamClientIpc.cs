using System.Diagnostics;
using System.Text.Json;
using ExoLauncher.Models;

namespace ExoLauncher.Adapters;

internal enum SteamIpcStatus
{
    Ok,
    CommandFailed,
    Unavailable,
    AlreadyMoving,
    LibraryChanged,

    /// <summary>
    /// The helper is not deployed next to Exo. Retrying cannot change that, so
    /// callers must fall straight through to the protocol request.
    /// </summary>
    HostMissing,
}

/// <summary>
/// Runs ExoLauncher.SteamIpc.exe against the live Steam client. Steam stays
/// the official backend; Exo does not copy Steam files into its own tree.
/// </summary>
internal static class SteamClientIpc
{
    internal const string HostExeName = "ExoLauncher.SteamIpc.exe";

    /// <summary>
    /// The helper takes the verb and the app id only. Steam owns its library
    /// folders — IClientAppManager::InstallApp selects one by index, never by
    /// path — so an install directory is not part of this contract.
    /// </summary>
    public static async Task<SteamIpcStatus> CommandAsync(string action, string appId, CancellationToken ct = default)
    {
        var exe = ResolveHost();
        if (exe is null)
        {
            AppLog.Info("Steam IPC host is not installed next to Exo.");
            return SteamIpcStatus.HostMissing;
        }

        try
        {
            var start = new ProcessStartInfo
            {
                FileName = exe,
                UseShellExecute = false,
                CreateNoWindow = true,
                WorkingDirectory = Path.GetDirectoryName(exe),
            };
            start.ArgumentList.Add(action);
            start.ArgumentList.Add(appId);

            return await RunCommandAsync(start, ct).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested) { throw; }
        catch (Exception ex)
        {
            AppLog.Info($"Steam IPC host spawn failed: {ex.GetType().Name}: {ex.Message}");
            return SteamIpcStatus.Unavailable;
        }
    }

    internal static async Task<SteamIpcStatus> RunCommandAsync(ProcessStartInfo start, CancellationToken ct,
        TimeSpan? timeout = null)
    {
        ct.ThrowIfCancellationRequested();
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(ct);
        deadline.CancelAfter(timeout ?? TimeSpan.FromSeconds(20));
        using var process = Process.Start(start);
        if (process is null) return SteamIpcStatus.Unavailable;
        try
        {
            await process.WaitForExitAsync(deadline.Token).ConfigureAwait(false);
            return process.ExitCode switch { 0 => SteamIpcStatus.Ok, 1 => SteamIpcStatus.CommandFailed, _ => SteamIpcStatus.Unavailable };
        }
        catch (OperationCanceledException)
        {
            try { ProcessTermination.Kill(process, entireProcessTree: true); } catch { }
            using var reap = new CancellationTokenSource(TimeSpan.FromSeconds(1));
            try { await process.WaitForExitAsync(reap.Token).ConfigureAwait(false); } catch { }
            ct.ThrowIfCancellationRequested();
            AppLog.Info("Steam IPC host timed out.");
            return SteamIpcStatus.Unavailable;
        }
    }

    /// <summary>
    /// The owned ids among the candidates, and the candidates Steam did not
    /// answer for (a later batch timed out). Unchecked ids are unknown, not
    /// unowned.
    /// </summary>
    internal sealed record OwnedAnswer(IReadOnlySet<string> Owned, IReadOnlyList<string> Unchecked,
        IReadOnlySet<string> SubscribedWithoutPurchase, IReadOnlySet<string> Unsubscribed, bool Online);

    internal sealed record OwnedBatch(IReadOnlySet<string> Owned, IReadOnlySet<string> SubscribedWithoutPurchase, bool Online);

    // The helper answers about 20,000 ids in half a second; a batch keeps
    // one slow answer from costing the whole list.
    internal const int OwnedBatchSize = 10_000;

    /// <summary>
    /// Asks the running, signed-in Steam client (via the helper's <c>owned</c>
    /// action) which candidate app ids the active account holds a license for,
    /// every candidate, in batches. Returns null when the first batch has no
    /// answer (helper missing, Steam not running or signed out, timeout,
    /// malformed output) — never an empty set in place of "unknown".
    /// </summary>
    public static async Task<OwnedAnswer?> QueryOwnedAsync(
        IEnumerable<string> candidates,
        CancellationToken ct = default,
        TimeSpan? batchTimeout = null,
        Func<bool>? accountIsCurrent = null)
    {
        ArgumentNullException.ThrowIfNull(candidates);
        var ids = candidates
            .Where(IsQueryableAppId)
            .Distinct(StringComparer.Ordinal)
            .ToList();
        if (ids.Count == 0) return null;
        var exe = ResolveHost();
        if (exe is null) return null;
        return await QueryOwnedInBatchesAsync(
            ids, batch => QueryOwnedBatchAsync(exe, batch, batchTimeout ?? TimeSpan.FromSeconds(8), ct),
            accountIsCurrent).ConfigureAwait(false);
    }

    /// <summary>
    /// Candidates come most-likely-owned first (installed, played, then the
    /// rest of appinfo), so the first batch decides whether Steam answered at
    /// all. After that a failed batch stops the walk and its ids and the rest
    /// come back unchecked; the answered batches stand.
    /// </summary>
    internal static async Task<OwnedAnswer?> QueryOwnedInBatchesAsync(
        List<string> ids,
        Func<List<string>, Task<OwnedBatch?>> queryBatch,
        Func<bool>? accountIsCurrent = null)
    {
        var owned = new HashSet<string>(StringComparer.Ordinal);
        var unconfirmed = new HashSet<string>(StringComparer.Ordinal);
        var unsubscribed = new HashSet<string>(StringComparer.Ordinal);
        bool? online = null;
        for (var start = 0; start < ids.Count; start += OwnedBatchSize)
        {
            var batch = ids.GetRange(start, Math.Min(OwnedBatchSize, ids.Count - start));
            if (accountIsCurrent?.Invoke() == false) return null;
            var answer = await queryBatch(batch).ConfigureAwait(false);
            if (accountIsCurrent?.Invoke() == false) return null;
            if (answer is null)
            {
                if (start == 0) return null;
                AppLog.Info($"Steam IPC owned query stopped after {start} of {ids.Count} ids; the rest stay unchecked.");
                return new OwnedAnswer(owned, ids.GetRange(start, ids.Count - start), unconfirmed, unsubscribed, online == true);
            }
            if (online is not null && online != answer.Online) return null;
            online = answer.Online;
            owned.UnionWith(answer.Owned);
            unconfirmed.UnionWith(answer.SubscribedWithoutPurchase);
            if (!answer.Online) continue;
            foreach (var id in batch)
                if (!answer.Owned.Contains(id) && !answer.SubscribedWithoutPurchase.Contains(id))
                    unsubscribed.Add(id);
        }
        return new OwnedAnswer(owned, [], unconfirmed, unsubscribed, online == true);
    }

    private static async Task<OwnedBatch?> QueryOwnedBatchAsync(
        string exe,
        List<string> ids,
        TimeSpan timeout,
        CancellationToken ct)
    {
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(ct);
        deadline.CancelAfter(timeout);
        Process? process = null;
        try
        {
            var start = new ProcessStartInfo
            {
                FileName = exe,
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardInput = true,
                RedirectStandardOutput = true,
                WorkingDirectory = Path.GetDirectoryName(exe),
            };
            start.ArgumentList.Add("owned");
            start.ArgumentList.Add("-");
            process = Process.Start(start);
            if (process is null) return null;
            // stdin, not argv: a full appinfo candidate list exceeds the
            // 32K command-line limit.
            await process.StandardInput.WriteAsync(string.Join(',', ids).AsMemory(), deadline.Token).ConfigureAwait(false);
            process.StandardInput.Close();
            var output = await process.StandardOutput.ReadToEndAsync(deadline.Token).ConfigureAwait(false);
            await process.WaitForExitAsync(deadline.Token).ConfigureAwait(false);
            return process.ExitCode == 0 ? ParseOwnedOutput(output, ids) : null;
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            AppLog.Info("Steam IPC owned query timed out.");
            return null;
        }
        catch (OperationCanceledException) { throw; }
        catch (Exception ex)
        {
            AppLog.Debug($"Steam IPC owned query failed: {ex.GetType().Name}: {ex.Message}");
            return null;
        }
        finally
        {
            if (process is not null)
            {
                try { if (!process.HasExited) ProcessTermination.Kill(process, entireProcessTree: true); } catch { }
                process.Dispose();
            }
        }
    }

    /// <summary>
    /// An older helper omitted subscriptions without purchase. Only the full,
    /// disjoint answer can establish which checked ids have no subscription.
    /// </summary>
    internal static OwnedBatch? ParseOwnedOutput(string? output, IReadOnlyCollection<string> candidates)
    {
        if (string.IsNullOrWhiteSpace(output)) return null;
        try
        {
            using var doc = JsonDocument.Parse(output);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object || root.EnumerateObject().Count() != 4 ||
                !root.TryGetProperty("online", out var online) || online.ValueKind is not (JsonValueKind.True or JsonValueKind.False) ||
                !root.TryGetProperty("owned", out var owned) || owned.ValueKind != JsonValueKind.Array ||
                !root.TryGetProperty("unconfirmed", out var unconfirmed) || unconfirmed.ValueKind != JsonValueKind.Array ||
                !root.TryGetProperty("checked", out var count) || count.ValueKind != JsonValueKind.Number ||
                !count.TryGetInt32(out var checkedCount) || checkedCount != candidates.Count)
                return null;
            var remaining = candidates.ToHashSet(StringComparer.Ordinal);
            if (remaining.Count != checkedCount) return null;
            bool Read(JsonElement array, HashSet<string> result)
            {
                foreach (var item in array.EnumerateArray())
                {
                    if (item.ValueKind != JsonValueKind.Number || !item.TryGetUInt32(out var id) || id == 0)
                        return false;
                    var text = id.ToString(System.Globalization.CultureInfo.InvariantCulture);
                    if (!remaining.Remove(text)) return false;
                    result.Add(text);
                }
                return true;
            }
            var purchased = new HashSet<string>(StringComparer.Ordinal);
            var other = new HashSet<string>(StringComparer.Ordinal);
            return Read(owned, purchased) && Read(unconfirmed, other) ? new OwnedBatch(purchased, other, online.GetBoolean()) : null;
        }
        catch (JsonException)
        {
            return null;
        }
    }
    // Must match the helper's uint parse, or the "checked" count cannot agree
    // and the answer is discarded.
    internal static bool IsQueryableAppId([System.Diagnostics.CodeAnalysis.NotNullWhen(true)] string? value) =>
        Cli.SteamProtocol.IsValidAppId(value) && value[0] != '0' && uint.TryParse(value, out _);

    private static string? ResolveHost()
    {
        var dir = Path.GetDirectoryName(Environment.ProcessPath);
        if (string.IsNullOrWhiteSpace(dir))
            return null;
        foreach (var candidate in new[]
                 {
                     Path.Combine(dir, "steam-ipc", HostExeName),
                     Path.Combine(dir, HostExeName),
                 })
        {
            if (File.Exists(candidate))
                return candidate;
        }

        return null;
    }

    /// <summary>
    /// The helper's <c>props</c> answer for a game and the given DLC ids, or null
    /// when Steam is not running, not signed in, or did not answer in time.
    /// </summary>
    internal static async Task<SteamLiveConfig?> QueryPropertiesAsync(string appId, IEnumerable<uint> dlcIds, CancellationToken ct)
    {
        var exe = ResolveHost();
        if (exe is null || !Cli.SteamProtocol.IsValidAppId(appId)) return null;
        var (code, output) = await RunHelperAsync(exe, ["props", appId, string.Join(',', dlcIds)], null, TimeSpan.FromSeconds(10), ct)
            .ConfigureAwait(false);
        return code == 0 ? SteamGameProperties.ParseLive(output) : null;
    }

    /// <summary>
    /// One Properties change through the helper's <c>set</c>; <paramref name="secret"/>
    /// (a beta access code) goes on stdin, never on the command line.
    /// </summary>
    internal static async Task<SteamIpcStatus> SetPropertyAsync(string appId, IReadOnlyList<string> change, string? secret, CancellationToken ct)
    {
        var exe = ResolveHost();
        if (exe is null) return SteamIpcStatus.HostMissing;
        if (!Cli.SteamProtocol.IsValidAppId(appId)) return SteamIpcStatus.CommandFailed;
        var (code, _) = await RunHelperAsync(exe, ["set", appId, .. change], secret, TimeSpan.FromSeconds(15), ct).ConfigureAwait(false);
        return PropertyStatus(code);
    }

    internal static SteamIpcStatus PropertyStatus(int exit) => exit switch
    {
        0 => SteamIpcStatus.Ok,
        1 or 2 or 3 or -2 => SteamIpcStatus.CommandFailed,
        SteamMoveSelection.AlreadyMoving => SteamIpcStatus.AlreadyMoving,
        SteamMoveSelection.LibraryChanged => SteamIpcStatus.LibraryChanged,
        _ => SteamIpcStatus.Unavailable,
    };

    private static async Task<(int Code, string Output)> RunHelperAsync(string exe, IReadOnlyList<string> args, string? stdin,
        TimeSpan timeout, CancellationToken ct)
    {
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(ct);
        deadline.CancelAfter(timeout);
        Process? process = null;
        try
        {
            var start = new ProcessStartInfo
            {
                FileName = exe,
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardInput = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                WorkingDirectory = Path.GetDirectoryName(exe),
            };
            foreach (var arg in args) start.ArgumentList.Add(arg);
            deadline.Token.ThrowIfCancellationRequested();
            process = Process.Start(start);
            if (process is null) return (-2, "");
            if (stdin is not null) await process.StandardInput.WriteLineAsync(stdin.AsMemory(), deadline.Token).ConfigureAwait(false);
            process.StandardInput.Close();
            var outputTask = process.StandardOutput.ReadToEndAsync(deadline.Token);
            var stderrTask = ReadBoundedAsync(process.StandardError, maxChars: 2048, deadline.Token);
            await Task.WhenAll(outputTask, stderrTask).ConfigureAwait(false);
            await process.WaitForExitAsync(deadline.Token).ConfigureAwait(false);
            var stderr = stderrTask.Result;
            if (process.ExitCode != 0 && !string.IsNullOrWhiteSpace(stderr))
                AppLog.Warn($"Steam IPC {args[0]} exited {process.ExitCode}: {stderr}");
            return (process.ExitCode, outputTask.Result);
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            AppLog.Info($"Steam IPC {args[0]} timed out.");
            return (process is null ? -2 : -1, "");
        }
        catch (OperationCanceledException) { throw; }
        catch (Exception ex)
        {
            AppLog.Info($"Steam IPC {args[0]} failed: {ex.GetType().Name}");
            return (process is null ? -2 : -1, "");
        }
        finally
        {
            if (process is not null)
            {
                try { if (!process.HasExited) ProcessTermination.Kill(process, entireProcessTree: true); } catch { }
                process.Dispose();
            }
        }
    }

    private static async Task<string> ReadBoundedAsync(StreamReader reader, int maxChars, CancellationToken ct)
    {
        var buffer = new char[512];
        var sb = new System.Text.StringBuilder();
        while (true)
        {
            var read = await reader.ReadAsync(buffer, ct).ConfigureAwait(false);
            if (read == 0) break;
            if (sb.Length < maxChars)
                sb.Append(buffer, 0, Math.Min(read, maxChars - sb.Length));
        }
        return sb.ToString().Trim();
    }

    internal static SteamProgressWatcher StartProgressWatcher(
        string appId,
        string gameId,
        IProgress<InstallProgress>? progress,
        bool install,
        SteamRequestedUpdateBaseline? baseline = null)
    {
        return new SteamProgressWatcher(ResolveHost(), appId, gameId, progress, install, baseline);
    }
}

internal sealed class SteamProgressWatcher : IDisposable
{
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        PropertyNameCaseInsensitive = true,
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
    };

    private readonly Process? _process;
    private readonly CancellationTokenSource _stop = new();
    private readonly Task _reader;
    private readonly string _gameId;
    private readonly IProgress<InstallProgress>? _progress;
    private readonly bool _install;
    private readonly SteamProgressSource _source = new();
    private int _activeTransfer;
    private int _stoppedUpdateResult;
    internal bool HasActiveTransfer => Volatile.Read(ref _activeTransfer) != 0 && !_source.ShouldUseFallback;
    internal int? StoppedUpdateResult
    {
        get
        {
            var result = Volatile.Read(ref _stoppedUpdateResult);
            return result == 0 ? null : result;
        }
    }
    internal void ReportFallback(Action publish) => _source.ReportFallback(() =>
    {
        if (_install || StoppedUpdateResult is null) publish();
    });
    internal void EndPublication() => _source.End();

    public SteamProgressWatcher(
        string? helperPath,
        string appId,
        string gameId,
        IProgress<InstallProgress>? progress,
        bool install,
        SteamRequestedUpdateBaseline? baseline = null)
    {
        _gameId = gameId;
        _progress = progress;
        _install = install;
        if (string.IsNullOrWhiteSpace(helperPath) || progress is null)
        {
            _reader = Task.CompletedTask;
            return;
        }

        try
        {
            var start = new ProcessStartInfo
            {
                FileName = helperPath,
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                WorkingDirectory = Path.GetDirectoryName(helperPath) ?? string.Empty,
            };
            start.ArgumentList.Add("watch");
            start.ArgumentList.Add(appId);
            start.ArgumentList.Add("--game-id");
            start.ArgumentList.Add(gameId);
            start.ArgumentList.Add("--mode");
            start.ArgumentList.Add(install ? "install" : "update");
            start.ArgumentList.Add("--parent-pid");
            start.ArgumentList.Add(Environment.ProcessId.ToString());
            if (baseline is { } beforeRequest)
            {
                start.ArgumentList.Add("--update-baseline");
                start.ArgumentList.Add(JsonSerializer.Serialize(beforeRequest, JsonOptions));
            }
            _process = Process.Start(start);
            _reader = _process is null ? Task.CompletedTask : ReadAsync(_process, _stop.Token);
        }
        catch
        {
            _process = null;
            _reader = Task.CompletedTask;
        }
    }

    private Task ReadAsync(Process process, CancellationToken cancellationToken) =>
        PumpAsync(process.StandardOutput, cancellationToken);

    internal async Task PumpAsync(TextReader lines, CancellationToken cancellationToken)
    {
        try
        {
            while (!cancellationToken.IsCancellationRequested)
            {
                var line = await lines.ReadLineAsync(cancellationToken).ConfigureAwait(false);
                if (line is null) break;
                WatchMessage? message;
                try { message = JsonSerializer.Deserialize<WatchMessage>(line, JsonOptions); }
                catch { continue; }
                if (message is null || message.GameId != _gameId) continue;
                var phase = message.Phase?.ToLowerInvariant();
                var completed = phase == "completed";
                var stopped = phase is "cancelled" or "stopped" or "paused";
                var validPercent = message.Percent is >= 0 and <= 100;
                var valid = message.HasTelemetry &&
                            (validPercent || stopped || phase is "installing" or "verifying" or "allocating" or "finalizing" or "completed");
                _source.ReportHelper(message.Sequence, valid, () =>
                {
                    if (stopped) Volatile.Write(ref _stoppedUpdateResult, phase == "paused" ? 2 : 3);
                    Volatile.Write(ref _activeTransfer,
                        phase is "downloading" or "installing" or "verifying" or "allocating" && message.Percent is null or < 100 ? 1 : 0);
                    _progress?.Report(new InstallProgress
                    {
                        GameId = _gameId,
                        Phase = phase switch
                        {
                            "downloading" => InstallPhase.Downloading,
                            "installing" => InstallPhase.Installing,
                            "verifying" => InstallPhase.Verifying,
                            "allocating" => InstallPhase.Allocating,
                            "finalizing" or "completed" => InstallPhase.Finalizing,
                            _ => stopped ? InstallPhase.Cancelled : InstallPhase.Preparing,
                        },
                        Percent = completed || stopped || !validPercent ? null : message.Percent,
                        BytesDownloaded = stopped ? null : message.BytesDownloaded,
                        BytesToDownload = stopped ? null : message.BytesToDownload,
                        Status = completed
                            ? "Finishing…"
                            : message.Status ?? (_install ? "Installing…" : "Updating…"),
                        CanCancel = !stopped,
                    });
                }, $"{message.Phase}|{message.Percent}|{message.BytesDownloaded}|{message.BytesToDownload}|{message.Status}");
                if (completed || StoppedUpdateResult is not null) break;
            }
        }
        catch (OperationCanceledException) { }
        catch { }
        finally { Volatile.Write(ref _activeTransfer, 0); _source.End(); }
    }

    public void Dispose()
    {
        _source.End();
        _stop.Cancel();
        try
        {
            if (_process is { HasExited: false })
                ProcessTermination.Kill(_process, entireProcessTree: true);
        }
        catch { }
        try { _process?.WaitForExit(500); } catch { }
        try { _reader.Wait(500); } catch { }
        _process?.Dispose();
        _stop.Dispose();
    }

    private sealed class WatchMessage
    {
        public string? GameId { get; init; }
        public string? Phase { get; init; }
        public double? Percent { get; init; }
        public long? BytesDownloaded { get; init; }
        public long? BytesToDownload { get; init; }
        public string? Status { get; init; }
        public bool IsActive { get; init; }
        public bool HasTelemetry { get; init; }
        public long Sequence { get; init; }
    }
}
