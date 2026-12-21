using System.Collections.Concurrent;
using System.Runtime.InteropServices;
using ExoLauncher.Adapters;
using ExoLauncher.Models;
using IAudioSessionControl = ExoLauncher.Helpers.CoreAudioInterop.IAudioSessionControl;
using IAudioSessionControl2 = ExoLauncher.Helpers.CoreAudioInterop.IAudioSessionControl2;
using IAudioSessionEnumerator = ExoLauncher.Helpers.CoreAudioInterop.IAudioSessionEnumerator;
using IAudioSessionManager2 = ExoLauncher.Helpers.CoreAudioInterop.IAudioSessionManager2;
using IAudioSessionNotification = ExoLauncher.Helpers.CoreAudioInterop.IAudioSessionNotification;
using ISimpleAudioVolume = ExoLauncher.Helpers.CoreAudioInterop.ISimpleAudioVolume;

namespace ExoLauncher.Tests;

public sealed class StoreAudioSilencerTests
{
    private const int ElementNotFoundHr = unchecked((int)0x80070490);

    [Fact]
    public async Task FailingEndpointWith0x80070490IsSkippedOtherEndpointMutedLoggedOnceAndThreadSurvives()
    {
        var logs = new ConcurrentQueue<string>();
        var mutedTcs = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var restoredTcs = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var failingEndpoint = new FailingSessionManager(ElementNotFoundHr);
        var healthySession = new FakeAudioSession("epic-session-1", "EpicGamesLauncher", mutedTcs, restoredTcs);
        var healthyEndpoint = new HealthySessionManager(healthySession);
        var sweepCalls = 0;
        var secondSweepTcs = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);

        using var silencer = new StoreAudioSilencer(
            store => store == StoreKind.Epic,
            getActiveManagers: () =>
            {
                if (Interlocked.Increment(ref sweepCalls) >= 3)
                    secondSweepTcs.TrySetResult();
                return [failingEndpoint, healthyEndpoint];
            },
            readProcessName: control => control is FakeAudioSession s ? s.Name : string.Empty,
            logWarn: msg => logs.Enqueue(msg));

        silencer.Start();
        silencer.Refresh();

        await mutedTcs.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        Assert.True(healthySession.Muted);

        silencer.Refresh();
        await secondSweepTcs.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);

        silencer.Dispose();
        await restoredTcs.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);

        Assert.False(healthySession.Muted);
        var warning = Assert.Single(logs);
        Assert.Contains("80070490", warning, StringComparison.OrdinalIgnoreCase);
        Assert.True(failingEndpoint.EnumeratorCalls >= 2);
    }

    [Fact]
    public async Task AllEndpointsFailingNeverEscapesWorkerThread()
    {
        var logs = new ConcurrentQueue<string>();
        var called = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var failingEndpoint = new FailingSessionManager(ElementNotFoundHr, () => called.TrySetResult());

        using var silencer = new StoreAudioSilencer(
            store => store == StoreKind.Epic,
            getActiveManagers: () => [failingEndpoint],
            readProcessName: _ => string.Empty,
            logWarn: msg => logs.Enqueue(msg));

        silencer.Start();
        silencer.Refresh();
        await called.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        silencer.Refresh();
        await Task.Delay(50, TestContext.Current.CancellationToken);
        silencer.Dispose();

        var warning = Assert.Single(logs);
        Assert.Contains("80070490", warning, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void CoreAudioEnumerateSessionsSkipsFailingManagerWhenErrorCallbackProvided()
    {
        const int accessDenied = unchecked((int)0x80070005);
        var errors = new List<Exception>();
        var healthySession = new FakeAudioSession("s-1", "EpicGamesLauncher");
        var managers = new IAudioSessionManager2[]
        {
            new FailingSessionManager(accessDenied),
            new HealthySessionManager(healthySession),
        };

        var sessions = CoreAudioInterop.EnumerateSessions(managers, ex => errors.Add(ex));

        var only = Assert.Single(sessions);
        Assert.Same(healthySession, only.Control);
        var err = Assert.Single(errors);
        var comEx = Assert.IsType<COMException>(err);
        Assert.Equal(accessDenied, comEx.HResult);
    }

    private sealed class FailingSessionManager(int hr, Action? onCall = null) : IAudioSessionManager2
    {
        private int _enumeratorCalls;
        public int EnumeratorCalls => Volatile.Read(ref _enumeratorCalls);

        public int GetAudioSessionControl(IntPtr groupingParam, uint streamFlags, out IAudioSessionControl sessionControl)
        {
            sessionControl = null!;
            return hr;
        }

        public int GetSimpleAudioVolume(IntPtr groupingParam, uint streamFlags, out ISimpleAudioVolume audioVolume)
        {
            audioVolume = null!;
            return hr;
        }

        public int GetSessionEnumerator(out IAudioSessionEnumerator sessionEnumerator)
        {
            Interlocked.Increment(ref _enumeratorCalls);
            onCall?.Invoke();
            sessionEnumerator = null!;
            return hr;
        }

        public int RegisterSessionNotification(IAudioSessionNotification sessionNotification) => hr;
        public int UnregisterSessionNotification(IAudioSessionNotification sessionNotification) => hr;
        public int RegisterDuckNotification(string sessionId, IntPtr duckNotification) => hr;
        public int UnregisterDuckNotification(IntPtr duckNotification) => hr;
    }

    private sealed class HealthySessionManager(params FakeAudioSession[] sessions) : IAudioSessionManager2
    {
        public int GetAudioSessionControl(IntPtr groupingParam, uint streamFlags, out IAudioSessionControl sessionControl)
        {
            sessionControl = sessions[0];
            return 0;
        }

        public int GetSimpleAudioVolume(IntPtr groupingParam, uint streamFlags, out ISimpleAudioVolume audioVolume)
        {
            audioVolume = sessions[0];
            return 0;
        }

        public int GetSessionEnumerator(out IAudioSessionEnumerator sessionEnumerator)
        {
            sessionEnumerator = new FakeEnumerator(sessions);
            return 0;
        }

        public int RegisterSessionNotification(IAudioSessionNotification sessionNotification) => 0;
        public int UnregisterSessionNotification(IAudioSessionNotification sessionNotification) => 0;
        public int RegisterDuckNotification(string sessionId, IntPtr duckNotification) => 0;
        public int UnregisterDuckNotification(IntPtr duckNotification) => 0;
    }

    private sealed class FakeEnumerator(FakeAudioSession[] sessions) : IAudioSessionEnumerator
    {
        public int GetCount(out int sessionCount)
        {
            sessionCount = sessions.Length;
            return 0;
        }

        public int GetSession(int sessionCount, out IAudioSessionControl session)
        {
            session = sessions[sessionCount];
            return 0;
        }
    }

    private sealed class FakeAudioSession(
        string id,
        string name,
        TaskCompletionSource? onMuted = null,
        TaskCompletionSource? onRestored = null) : IAudioSessionControl2, ISimpleAudioVolume
    {
        private bool _muted;
        public string Name => name;
        public bool Muted => Volatile.Read(ref _muted);

        public int GetState(out int state) { state = 1; return 0; }
        public int GetDisplayName(out string displayName) { displayName = name; return 0; }
        public int SetDisplayName(string value, ref Guid eventContext) => 0;
        public int GetIconPath(out string iconPath) { iconPath = string.Empty; return 0; }
        public int SetIconPath(string value, ref Guid eventContext) => 0;
        public int GetGroupingParam(out Guid groupingParam) { groupingParam = Guid.Empty; return 0; }
        public int SetGroupingParam(ref Guid groupingParam, ref Guid eventContext) => 0;
        public int RegisterAudioSessionNotification(IntPtr client) => 0;
        public int UnregisterAudioSessionNotification(IntPtr client) => 0;
        public int GetSessionIdentifier(out string identifier) { identifier = id; return 0; }
        public int GetSessionInstanceIdentifier(out string identifier) { identifier = id; return 0; }
        public int GetProcessId(out uint processId) { processId = 1234; return 0; }
        public int IsSystemSoundsSession() => 1;
        public int SetDuckingPreference(bool optOut) => 0;
        public int SetMasterVolume(float levelNorm, ref Guid eventContext) => 0;
        public int GetMasterVolume(out float levelNorm) { levelNorm = 1f; return 0; }

        public int SetMute(bool isMuted, ref Guid eventContext)
        {
            Volatile.Write(ref _muted, isMuted);
            if (isMuted) onMuted?.TrySetResult();
            else onRestored?.TrySetResult();
            return 0;
        }

        public int GetMute(out bool isMuted)
        {
            isMuted = Volatile.Read(ref _muted);
            return 0;
        }
    }
}
