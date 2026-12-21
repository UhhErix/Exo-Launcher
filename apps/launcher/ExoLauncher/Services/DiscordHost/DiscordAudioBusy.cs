namespace ExoLauncher.Services.DiscordHost;

internal enum AudioBusyState
{
    Idle,
    Active,
    Unknown,
}

internal readonly record struct DiscordAudioSample(AudioBusyState Busy, bool Capture, bool Render);

internal sealed class DiscordCallTracker
{
    private long _candidate;
    private bool _missed;
    internal long StartedMs { get; private set; }

    internal void Observe(DiscordAudioSample sample, long nowMs)
    {
        if (StartedMs == 0)
        {
            if (!sample.Capture || !sample.Render)
                _candidate = 0;
            else if (_candidate == 0)
                _candidate = nowMs;
            else
                StartedMs = _candidate;
            return;
        }
        if (sample.Capture)
            _missed = false;
        else if (_missed)
            Reset();
        else
            _missed = true;
    }

    internal void Reset()
    {
        _candidate = StartedMs = 0;
        _missed = false;
    }
}

internal static class DiscordAudioBusy
{
    private const int ActiveState = 1;

    internal static DiscordAudioSample Probe(IReadOnlyCollection<int> pids, Action<string>? log = null)
    {
        if (pids.Count == 0)
            return new(AudioBusyState.Idle, false, false);
        var failed = false;
        var capture = Sessions(CoreAudioInterop.EDataFlow.ECapture, pids, ref failed, log);
        var render = Sessions(CoreAudioInterop.EDataFlow.ERender, pids, ref failed, log);
        var state = capture || render ? AudioBusyState.Active : failed ? AudioBusyState.Unknown : AudioBusyState.Idle;
        return new(state, capture, render);
    }

    private static bool Sessions(CoreAudioInterop.EDataFlow flow, IReadOnlyCollection<int> pids, ref bool failed, Action<string>? log)
    {
        var managers = CoreAudioInterop.ActivateSessionManagers(flow, out var listingFailed, log);
        if (listingFailed)
            failed = true;
        if (managers.Count == 0)
            return false;
        var sessionReadFailed = false;
        try
        {
            List<CoreAudioInterop.AudioSessionEntry> sessions;
            try
            {
                sessions = CoreAudioInterop.EnumerateSessions(managers, ex =>
                {
                    sessionReadFailed = true;
                    log?.Invoke($"audio {flow} enumeration: {ex.Message}");
                });
            }
            catch
            {
                failed = true;
                return false;
            }
            try
            {
                foreach (var session in sessions)
                {
                    var result = session.Control.GetProcessId(out var pid);
                    if (result < 0)
                    {
                        sessionReadFailed = true;
                        log?.Invoke($"audio {flow} session owner: 0x{result:X8}");
                        continue;
                    }
                    if (!pids.Contains(unchecked((int)pid)))
                        continue;
                    result = session.Base.GetState(out var state);
                    if (result < 0)
                    {
                        sessionReadFailed = true;
                        log?.Invoke($"audio {flow} session state: 0x{result:X8}");
                        continue;
                    }
                    if (state == ActiveState)
                        return true;
                }
                return false;
            }
            finally
            {
                foreach (var session in sessions)
                    CoreAudioInterop.ReleaseCom(session.Base);
            }
        }
        finally
        {
            failed |= sessionReadFailed;
            foreach (var manager in managers)
                CoreAudioInterop.ReleaseCom(manager);
        }
    }
}