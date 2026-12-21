using System.Text;
using System.Text.Json;

namespace ExoLauncher.Services;

internal sealed record UiHandoverResult(bool Ok, string Outcome, string? Reason = null)
{
    internal static UiHandoverResult Completed() => new(true, "completed");
    internal static UiHandoverResult Refused(string reason) => new(false, "refused", reason);
    internal static UiHandoverResult Busy() => new(false, "busy", "The interface is already being reloaded.");
    internal static UiHandoverResult Cancelled() => new(false, "cancelled", "The host stopped during the handover.");
    internal static UiHandoverResult Failed(string outcome, string? reason = null) => new(false, outcome, reason);
}

internal interface IUiHandoverClock
{
    DateTime UtcNow { get; }
    Task Delay(TimeSpan duration, CancellationToken ct);
}

internal sealed class SystemUiHandoverClock : IUiHandoverClock
{
    internal static readonly SystemUiHandoverClock Instance = new();
    public DateTime UtcNow => RuneHostSession.UtcNow();
    public Task Delay(TimeSpan duration, CancellationToken ct) => Task.Delay(duration, ct);
}

internal static class UiSnapshot
{
    internal const int MaxBytes = 512 * 1024;
    internal static bool IsValid(string? snapshot)
    {
        if (string.IsNullOrWhiteSpace(snapshot)) return false;
        if (Encoding.UTF8.GetByteCount(snapshot) > MaxBytes) return false;
        try
        {
            using var doc = JsonDocument.Parse(snapshot);
            if (doc.RootElement.ValueKind != JsonValueKind.Object) return false;
            if (!doc.RootElement.TryGetProperty("version", out var version)) return false;
            return version.ValueKind == JsonValueKind.Number && version.TryGetInt32(out _);
        }
        catch (JsonException)
        {
            return false;
        }
    }
}

internal sealed class UiSnapshotFile
{
    internal const string FileName = "ui-handover-snapshot.json";
    private readonly object _gate = new();
    private readonly string _dir;
    private readonly IUiProcessSeam _seam;

    internal UiSnapshotFile(string dir, IUiProcessSeam? seam = null)
    {
        _dir = dir;
        _seam = seam ?? RealUiProcessSeam.Instance;
    }

    internal string FilePath => System.IO.Path.Combine(_dir, FileName);

    internal void CleanupLeftover()
    {
        lock (_gate)
        {
            try { if (File.Exists(FilePath)) _seam.DeleteFile(FilePath); } catch { }
        }
    }

    internal string Write(string snapshotJson)
    {
        lock (_gate)
        {
            Directory.CreateDirectory(_dir);
            File.WriteAllText(FilePath, snapshotJson, new UTF8Encoding(false));
            return FilePath;
        }
    }

    internal void Delete()
    {
        lock (_gate)
        {
            try { if (File.Exists(FilePath)) _seam.DeleteFile(FilePath); } catch { }
        }
    }
}

internal sealed class UiSnapshotRestartTracker
{
    private readonly object _gate = new();
    private bool _active;
    private int _pid;
    private bool _healthy;

    internal void Started(int pid, bool usedSnapshot)
    {
        lock (_gate)
        {
            _active = true;
            _pid = pid;
            _healthy = !usedSnapshot;
        }
    }

    internal void Healthy(int pid)
    {
        lock (_gate)
        {
            if (_active && _pid == pid) _healthy = true;
        }
    }

    internal bool UsedSnapshot(int pid)
    {
        lock (_gate) return _active && _pid == pid && !_healthy;
    }

    internal bool NoteExit(int pid, int? exitCode)
    {
        lock (_gate)
        {
            if (!_active || _pid != pid) return false;
            var poison = !_healthy && exitCode is int code && code != 0;
            _active = false;
            _pid = 0;
            _healthy = false;
            return poison;
        }
    }
}

internal interface IUiHandoverHost
{
    bool OldUiAlive { get; }
    int OldUiProcessId { get; }
    bool CanHandOver(out string reason);
    bool StartNewUi(string exePath, string pipeName, string snapshotJson, out int processId);
    bool IsNewUiAlive(int processId);
    void EndNewUi(string pipeName, int processId);
    bool TryPromoteNewUi(string pipeName, int processId);
    bool IsOldUiAlive(int processId);
    void EndOldUi(string reason);
    void ExistingExitHandlingForOld(string outcome);
    void ExistingExitHandlingForNew(int processId, string pipeName);
    void BridgeBeginHandover();
    bool BridgeCandidateReady(string pipeName, int processId);
    void BridgeAbortCandidate(string pipeName);
    void BridgePromoteCandidate(string pipeName);
    void ClearNativeStateAfterFailedCandidate();
    void OnHandoverFinished();
    void SendToOld(string eventName, object? data);
    void SendToNew(string pipeName, string eventName, object? data);
    void Log(string message);
}

internal delegate bool StartNewUiDelegate(string exePath, string pipeName, string snapshotJson, out int processId);

internal sealed class DelegateUiHandoverHost : IUiHandoverHost
{
    internal Func<bool> OldUiAliveCallback { get; set; } = static () => false;
    internal Func<int> OldUiProcessIdCallback { get; set; } = static () => 0;
    internal Func<string?, bool> CanHandOverCallback { get; set; } = static _ => true;
    internal StartNewUiDelegate StartNewUiCallback { get; set; } = static (string _, string _, string _, out int processId) => { processId = 0; return false; };
    internal Func<int, bool> IsNewUiAliveCallback { get; set; } = static _ => false;
    internal Action<string, int> EndNewUiCallback { get; set; } = static (_, _) => { };
    internal Func<string, int, bool> TryPromoteNewUiCallback { get; set; } = static (_, _) => false;
    internal Func<int, bool> IsOldUiAliveCallback { get; set; } = static _ => false;
    internal Action<string> EndOldUiCallback { get; set; } = static _ => { };
    internal Action<string> ExistingExitHandlingForOldCallback { get; set; } = static _ => { };
    internal Action<int, string> ExistingExitHandlingForNewCallback { get; set; } = static (_, _) => { };
    internal Action BridgeBeginHandoverCallback { get; set; } = static () => { };
    internal Func<string, int, bool> BridgeCandidateReadyCallback { get; set; } = static (_, _) => true;
    internal Action<string> BridgeAbortCandidateCallback { get; set; } = static _ => { };
    internal Action<string> BridgePromoteCandidateCallback { get; set; } = static _ => { };
    internal Action ClearNativeStateCallback { get; set; } = static () => { };
    internal Action OnHandoverFinishedCallback { get; set; } = static () => { };
    internal Action<string, object?> SendToOldCallback { get; set; } = static (_, _) => { };
    internal Action<string, string, object?> SendToNewCallback { get; set; } = static (_, _, _) => { };
    internal Action<string> LogCallback { get; set; } = static _ => { };
    public bool OldUiAlive => OldUiAliveCallback();
    public int OldUiProcessId => OldUiProcessIdCallback();
    public bool CanHandOver(out string reason)
    {
        string? why = null;
        var ok = CanHandOverCallback(why);
        reason = why ?? string.Empty;
        return ok;
    }
    public bool StartNewUi(string exePath, string pipeName, string snapshotJson, out int processId) => StartNewUiCallback(exePath, pipeName, snapshotJson, out processId);
    public bool IsNewUiAlive(int processId) => IsNewUiAliveCallback(processId);
    public void EndNewUi(string pipeName, int processId) => EndNewUiCallback(pipeName, processId);
    public bool TryPromoteNewUi(string pipeName, int processId) => TryPromoteNewUiCallback(pipeName, processId);
    public bool IsOldUiAlive(int processId) => IsOldUiAliveCallback(processId);
    public void EndOldUi(string reason) => EndOldUiCallback(reason);
    public void ExistingExitHandlingForOld(string outcome) => ExistingExitHandlingForOldCallback(outcome);
    public void ExistingExitHandlingForNew(int processId, string pipeName) => ExistingExitHandlingForNewCallback(processId, pipeName);
    public void BridgeBeginHandover() => BridgeBeginHandoverCallback();
    public bool BridgeCandidateReady(string pipeName, int processId) => BridgeCandidateReadyCallback(pipeName, processId);
    public void BridgeAbortCandidate(string pipeName) => BridgeAbortCandidateCallback(pipeName);
    public void BridgePromoteCandidate(string pipeName) => BridgePromoteCandidateCallback(pipeName);
    public void ClearNativeStateAfterFailedCandidate() => ClearNativeStateCallback();
    public void OnHandoverFinished() => OnHandoverFinishedCallback();
    public void SendToOld(string eventName, object? data) => SendToOldCallback(eventName, data);
    public void SendToNew(string pipeName, string eventName, object? data) => SendToNewCallback(pipeName, eventName, data);
    public void Log(string message) => LogCallback(message);
}

internal sealed class UiHandover
{
    private readonly IUiHandoverHost _host;
    private readonly IUiHandoverClock _clock;
    private readonly string _basePipeName;
    private readonly object _gate = new();
    private bool _running;
    private string _phase = "idle";
    private string? _newPipe;
    private int _newPid;
    private int _oldPid;
    private bool _oldExited;
    private string? _lastSnapshot;
    private TaskCompletionSource<(bool Ok, string? Reason, string? Snapshot)>? _verdict;
    private TaskCompletionSource<bool>? _ready;
    private TaskCompletionSource<bool>? _yieldAck;
    private TaskCompletionSource<bool>? _showAck;
    private TaskCompletionSource<bool>? _oldExitedTcs;
    private TaskCompletionSource<bool>? _newExitedTcs;

    internal TimeSpan ReadyTimeout { get; set; } = TimeSpan.FromSeconds(5);
    internal TimeSpan VerdictTimeout { get; set; } = TimeSpan.FromSeconds(2);
    internal TimeSpan AckTimeout { get; set; } = TimeSpan.FromMilliseconds(250);
    internal TimeSpan ShowTimeout { get; set; } = TimeSpan.FromSeconds(2);
    internal TimeSpan OldExitGrace { get; set; } = TimeSpan.FromSeconds(2);
    internal const uint ExpectedWireVersion = (uint)ExoWireSchema.WireSchemaVersion;
    internal static readonly string ExpectedSchemaHash = "0x" + ExoWireSchema.SchemaHash.ToString("x16", System.Globalization.CultureInfo.InvariantCulture);

    internal UiHandover(IUiHandoverHost host, string basePipeName, IUiHandoverClock? clock = null)
    {
        _host = host;
        _basePipeName = basePipeName;
        _clock = clock ?? SystemUiHandoverClock.Instance;
    }

    internal bool IsRunning
    {
        get { lock (_gate) return _running; }
    }

    internal string Phase
    {
        get { lock (_gate) return _phase; }
    }

    internal string? LatestSnapshot
    {
        get { lock (_gate) return _lastSnapshot; }
    }

    internal void ClearSnapshot()
    {
        lock (_gate) _lastSnapshot = null;
    }

    internal bool StoreSnapshot(string snapshotJson)
    {
        if (!UiSnapshot.IsValid(snapshotJson)) return false;
        lock (_gate) _lastSnapshot = snapshotJson;
        return true;
    }

    internal bool OnVerdict(bool ok, string? reason, string? snapshot)
    {
        TaskCompletionSource<(bool Ok, string? Reason, string? Snapshot)>? waiter;
        lock (_gate)
        {
            if (_phase != "verdict") return false;
            waiter = _verdict;
            _phase = "verdict-done";
            if (!string.IsNullOrWhiteSpace(snapshot))
            {
                if (!UiSnapshot.IsValid(snapshot))
                {
                    waiter?.TrySetResult((false, "The interface sent an unreadable view state.", null));
                    return true;
                }
                _lastSnapshot = snapshot;
            }
        }
        waiter?.TrySetResult((ok, reason, snapshot));
        return true;
    }

    internal bool OnNewReady(string? pipeName, int clientPid, uint wireVersion, string? schemaHash)
    {
        TaskCompletionSource<bool>? waiter;
        lock (_gate)
        {
            if (!_running || _phase != "ready") return false;
            if (!string.Equals(pipeName, _newPipe, StringComparison.Ordinal) || clientPid != _newPid || clientPid <= 0) return false;
            var agrees = wireVersion == ExpectedWireVersion
                && !string.IsNullOrWhiteSpace(schemaHash)
                && string.Equals(schemaHash, ExpectedSchemaHash, StringComparison.OrdinalIgnoreCase);
            if (!agrees)
            {
                waiter = _ready;
                waiter?.TrySetResult(false);
                return false;
            }
            waiter = _ready;
        }
        waiter?.TrySetResult(true);
        return true;
    }

    internal bool OnAck(string? pipeName, int clientPid, string? step)
    {
        TaskCompletionSource<bool>? waiter = null;
        var ok = step == "yield" || step == "show";
        lock (_gate)
        {
            if (!_running) return false;
            var yieldOk = step == "yield";
            var yieldRefused = step == "yield-refused";
            var showOk = step == "show";
            var showFailed = step == "show-failed";
            if ((yieldOk || yieldRefused) && _phase == "yielding" && clientPid == _oldPid)
            {
                waiter = _yieldAck;
            }
            else if ((showOk || showFailed) && _phase == "showing" && string.Equals(pipeName, _newPipe, StringComparison.Ordinal) && clientPid == _newPid)
            {
                waiter = _showAck;
            }
            else return false;
        }
        waiter?.TrySetResult(ok);
        return true;
    }

    internal bool OnNewExited(int processId)
    {
        lock (_gate)
        {
            if (!_running || processId != _newPid || _newPid == 0) return false;
            _newExitedTcs?.TrySetResult(true);
        }
        return true;
    }

    internal bool OnOldExited(int processId)
    {
        lock (_gate)
        {
            if (!_running || processId != _oldPid || _oldPid == 0) return false;
            _oldExited = true;
            _oldExitedTcs?.TrySetResult(true);
            _yieldAck?.TrySetResult(true);
        }
        return true;
    }

    private void ResetRun()
    {
        lock (_gate)
        {
            _running = false;
            _phase = "idle";
            _newPipe = null;
            _newPid = 0;
            _oldPid = 0;
            _oldExited = false;
            _verdict = null;
            _ready = null;
            _yieldAck = null;
            _showAck = null;
            _oldExitedTcs = null;
            _newExitedTcs = null;
        }
    }

    private static Task CancelTask(CancellationToken ct) => Task.Delay(Timeout.Infinite, ct);

    private bool OldIsGone()
    {
        lock (_gate) return _oldExited || _oldExitedTcs?.Task.IsCompleted == true;
    }

    internal async Task<UiHandoverResult> HandOverUi(string exePath, CancellationToken ct = default)
    {
        TaskCompletionSource<(bool Ok, string? Reason, string? Snapshot)> verdictTcs;
        lock (_gate)
        {
            if (_running) return UiHandoverResult.Busy();
            if (!_host.CanHandOver(out var why)) return UiHandoverResult.Failed("lifecycle-busy", why);
            if (!_host.OldUiAlive) return UiHandoverResult.Failed("no-interface", "There is no running interface to replace.");
            _oldPid = _host.OldUiProcessId;
            if (_oldPid == 0) return UiHandoverResult.Failed("no-interface", "There is no running interface to replace.");
            _running = true;
            _phase = "verdict";
            _oldExited = false;
            _newPipe = null;
            _newPid = 0;
            _verdict = verdictTcs = new TaskCompletionSource<(bool Ok, string? Reason, string? Snapshot)>(TaskCreationOptions.RunContinuationsAsynchronously);
            _ready = null;
            _yieldAck = null;
            _showAck = null;
            _oldExitedTcs = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            _newExitedTcs = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        }
        var startedCandidate = false;
        string? pipe = null;
        int pid = 0;
        var bridgeBegun = false;
        var promoted = false;
        var existingHandled = false;
        try
        {
            _host.BridgeBeginHandover();
            bridgeBegun = true;
            _host.SendToOld("ui.handoverAsk", new { });
            var cancel = CancelTask(ct);
            var timer = _clock.Delay(VerdictTimeout, ct);
            var winner = await Task.WhenAny(verdictTcs.Task, _oldExitedTcs!.Task, timer, cancel).ConfigureAwait(false);
            if (ct.IsCancellationRequested || winner == cancel) return UiHandoverResult.Cancelled();
            if (winner == _oldExitedTcs.Task || OldIsGone())
            {
                existingHandled = true;
                _host.ExistingExitHandlingForOld("verdict");
                return UiHandoverResult.Failed("old-exited", "The running interface exited during the handover.");
            }
            if (winner == timer)
            {
                _host.Log("UiHandover: the running interface did not answer; it carries on.");
                return UiHandoverResult.Failed("no-verdict", "The running interface did not answer.");
            }
            var verdict = await verdictTcs.Task.ConfigureAwait(false);
            if (!verdict.Ok)
            {
                _host.Log("UiHandover: refused by the running interface: " + (verdict.Reason ?? "not now"));
                return UiHandoverResult.Refused(verdict.Reason ?? "The interface can't reload right now.");
            }
            string? snapshot;
            lock (_gate) snapshot = verdict.Snapshot ?? _lastSnapshot;
            if (string.IsNullOrWhiteSpace(snapshot) || !UiSnapshot.IsValid(snapshot))
                return UiHandoverResult.Refused("The interface did not send its view state.");
            if (ct.IsCancellationRequested) return UiHandoverResult.Cancelled();
            if (OldIsGone() || !_host.OldUiAlive)
            {
                existingHandled = true;
                _host.ExistingExitHandlingForOld("verdict");
                return UiHandoverResult.Failed("old-exited", "The running interface exited during the handover.");
            }
            string pipeName;
            int processId;
            lock (_gate)
            {
                _phase = "starting";
                pipeName = $"{_basePipeName}-swap-{Guid.NewGuid():N}";
                _newPipe = pipeName;
                _ready = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            }
            if (!_host.StartNewUi(exePath, pipeName, snapshot, out processId))
            {
                _host.Log("UiHandover: the second interface did not start; the first carries on.");
                return UiHandoverResult.Failed("start-failed");
            }
            startedCandidate = true;
            pipe = pipeName;
            pid = processId;
            lock (_gate)
            {
                _newPid = processId;
                _phase = "ready";
            }
            _host.Log($"UiHandover: second interface pid={processId} pipe={pipeName} starting; waiting for ready.");
            timer = _clock.Delay(ReadyTimeout, ct);
            winner = await Task.WhenAny(_ready!.Task, _newExitedTcs.Task, timer, cancel).ConfigureAwait(false);
            if (ct.IsCancellationRequested || winner == cancel) return UiHandoverResult.Cancelled();
            if (winner == _newExitedTcs.Task || (winner == timer && _newExitedTcs.Task.IsCompleted))
            {
                _host.EndNewUi(pipe, pid);
                startedCandidate = false;
                if (OldIsGone())
                {
                    existingHandled = true;
                    _host.ExistingExitHandlingForOld("ready");
                }
                _host.Log("UiHandover: second interface exited before ready; the first carries on.");
                return UiHandoverResult.Failed(OldIsGone() ? "old-exited" : "new-exited");
            }
            if (winner == timer)
            {
                _host.EndNewUi(pipe, pid);
                startedCandidate = false;
                var oldGone = OldIsGone();
                if (oldGone)
                {
                    existingHandled = true;
                    _host.ExistingExitHandlingForOld("ready");
                }
                _host.Log("UiHandover: second interface did not report ready in time; ending it, the first carries on.");
                return UiHandoverResult.Failed(oldGone ? "old-exited" : "timeout");
            }
            if (!await _ready.Task.ConfigureAwait(false))
            {
                _host.EndNewUi(pipe, pid);
                startedCandidate = false;
                return UiHandoverResult.Failed("schema-mismatch", "The second interface uses a different wire schema.");
            }
            if (ct.IsCancellationRequested) return UiHandoverResult.Cancelled();
            if (!_host.IsNewUiAlive(pid) || _newExitedTcs.Task.IsCompleted)
            {
                _host.EndNewUi(pipe, pid);
                startedCandidate = false;
                _host.ClearNativeStateAfterFailedCandidate();
                if (OldIsGone())
                {
                    existingHandled = true;
                    _host.ExistingExitHandlingForOld("ready");
                }
                return UiHandoverResult.Failed("new-exited");
            }
            if (!_host.BridgeCandidateReady(pipe, pid)) return UiHandoverResult.Failed("replay-failed");
            if (OldIsGone())
            {
                if (!_host.IsNewUiAlive(pid) || _newExitedTcs.Task.IsCompleted)
                {
                    _host.BridgeAbortCandidate(pipe);
                    _host.EndNewUi(pipe, pid);
                    startedCandidate = false;
                    _host.ClearNativeStateAfterFailedCandidate();
                    return UiHandoverResult.Failed("new-exited");
                }
                lock (_gate) _phase = "promoting";
                if (!_host.TryPromoteNewUi(pipe, pid))
                {
                    _host.BridgeAbortCandidate(pipe);
                    _host.EndNewUi(pipe, pid);
                    startedCandidate = false;
                    _host.ClearNativeStateAfterFailedCandidate();
                    if (!ct.IsCancellationRequested)
                    {
                        existingHandled = true;
                        _host.ExistingExitHandlingForNew(pid, pipe);
                    }
                    return ct.IsCancellationRequested ? UiHandoverResult.Cancelled() : UiHandoverResult.Failed("new-exited");
                }
                promoted = true;
                startedCandidate = false;
                _host.BridgePromoteCandidate(pipe);
                return UiHandoverResult.Completed();
            }
            if (!_host.IsNewUiAlive(pid) || _newExitedTcs.Task.IsCompleted)
            {
                _host.BridgeAbortCandidate(pipe);
                _host.EndNewUi(pipe, pid);
                startedCandidate = false;
                _host.ClearNativeStateAfterFailedCandidate();
                return UiHandoverResult.Failed("new-exited");
            }
            lock (_gate)
            {
                _phase = "yielding";
                _yieldAck = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            }
            _host.SendToOld("ui.handoverYield", new { pid });
            timer = _clock.Delay(AckTimeout, ct);
            winner = await Task.WhenAny(_yieldAck!.Task, _oldExitedTcs.Task, _newExitedTcs.Task, timer, cancel).ConfigureAwait(false);
            if (ct.IsCancellationRequested || winner == cancel) return UiHandoverResult.Cancelled();
            if (winner == _newExitedTcs.Task)
            {
                existingHandled = true;
                _host.BridgeAbortCandidate(pipe);
                _host.EndNewUi(pipe, pid);
                startedCandidate = false;
                _host.ExistingExitHandlingForNew(pid, pipe);
                return UiHandoverResult.Failed("new-exited");
            }
            if (_yieldAck.Task.IsCompleted && !await _yieldAck.Task)
            {
                _host.BridgeAbortCandidate(pipe);
                _host.EndNewUi(pipe, pid);
                startedCandidate = false;
                _host.ClearNativeStateAfterFailedCandidate();
                _host.Log("UiHandover: the running interface refused at the last moment because something changed; ending the second interface.");
                return UiHandoverResult.Failed("yield-refused", "The interface can't reload right now because something changed.");
            }
            if (winner == timer && !_yieldAck.Task.IsCompleted)
                _host.Log("UiHandover: the running interface did not answer in time; showing the new one anyway.");
            if (ct.IsCancellationRequested) return UiHandoverResult.Cancelled();
            if (!_host.IsNewUiAlive(pid) || _newExitedTcs.Task.IsCompleted)
            {
                existingHandled = true;
                _host.BridgeAbortCandidate(pipe);
                _host.EndNewUi(pipe, pid);
                startedCandidate = false;
                _host.ExistingExitHandlingForNew(pid, pipe);
                return UiHandoverResult.Failed("new-exited");
            }
            lock (_gate)
            {
                _phase = "showing";
                _showAck = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            }
            _host.SendToNew(pipe, "ui.handoverShow", new { });
            timer = _clock.Delay(ShowTimeout, ct);
            winner = await Task.WhenAny(_showAck!.Task, _newExitedTcs.Task, timer, cancel).ConfigureAwait(false);
            if (ct.IsCancellationRequested || winner == cancel) return UiHandoverResult.Cancelled();
            if (winner == _newExitedTcs.Task)
            {
                existingHandled = true;
                _host.BridgeAbortCandidate(pipe);
                _host.EndNewUi(pipe, pid);
                startedCandidate = false;
                _host.ExistingExitHandlingForNew(pid, pipe);
                return UiHandoverResult.Failed("new-exited");
            }
            if (_showAck.Task.IsCompleted && !await _showAck.Task)
            {
                _host.BridgeAbortCandidate(pipe);
                _host.EndNewUi(pipe, pid);
                startedCandidate = false;
                _host.ClearNativeStateAfterFailedCandidate();
                _host.Log("UiHandover: the new interface could not show its window; the first carries on.");
                return UiHandoverResult.Failed("show-failed", "The new interface could not show its window.");
            }
            if (winner == timer)
            {
                _host.BridgeAbortCandidate(pipe);
                _host.EndNewUi(pipe, pid);
                startedCandidate = false;
                _host.ClearNativeStateAfterFailedCandidate();
                _host.Log("UiHandover: the new interface did not confirm it was shown in time; the first carries on.");
                return UiHandoverResult.Failed("show-ack-timeout", "The new interface did not confirm it was shown.");
            }
            lock (_gate) _phase = "promoting";
            if (ct.IsCancellationRequested) return UiHandoverResult.Cancelled();
            if (!_host.TryPromoteNewUi(pipe, pid))
            {
                if (ct.IsCancellationRequested) return UiHandoverResult.Cancelled();
                var exited = !_host.IsNewUiAlive(pid) || _newExitedTcs.Task.IsCompleted;
                _host.BridgeAbortCandidate(pipe);
                _host.EndNewUi(pipe, pid);
                startedCandidate = false;
                _host.ClearNativeStateAfterFailedCandidate();
                if (!exited)
                    return UiHandoverResult.Failed("promotion-failed", "The connection to the new interface was lost.");
                existingHandled = true;
                _host.ExistingExitHandlingForNew(pid, pipe);
                return UiHandoverResult.Failed("new-exited");
            }
            promoted = true;
            startedCandidate = false;
            _host.BridgePromoteCandidate(pipe);
            lock (_gate) _phase = "retiring";
            _host.SendToOld("ui.handoverSwap", new { });
            timer = _clock.Delay(OldExitGrace, CancellationToken.None);
            winner = await Task.WhenAny(_oldExitedTcs.Task, timer).ConfigureAwait(false);
            if (winner == timer && _host.IsOldUiAlive(_oldPid))
            {
                _host.Log($"UiHandover: old interface pid={_oldPid} did not exit after the swap; ending it.");
                _host.EndOldUi("swap");
            }
            return UiHandoverResult.Completed();
        }
        finally
        {
            if (startedCandidate && pipe is not null && pid != 0)
            {
                _host.ClearNativeStateAfterFailedCandidate();
                _host.EndNewUi(pipe, pid);
            }
            if (bridgeBegun && !promoted)
                _host.BridgeAbortCandidate(pipe ?? string.Empty);
            if (!existingHandled && !promoted && OldIsGone())
                _host.ExistingExitHandlingForOld("ended");
            lock (_gate) ResetRun();
            _host.OnHandoverFinished();
        }
    }
}
