using Windows.Media.Control;

namespace ExoLauncher.Services;

internal sealed class HeadlessMusicService : IDisposable
{
    private const int PushDebounceMs = 150;
    private readonly Lock _gate = new();
    private sealed record ManagerHandle(GlobalSystemMediaTransportControlsSessionManager? Manager);

    private Task<ManagerHandle?>? _managerTask;
    private GlobalSystemMediaTransportControlsSessionManager? _manager;
    private sealed record SessionHook(GlobalSystemMediaTransportControlsSession? Session);
    private SessionHook? _hookedSession;
    internal void HookSessionForTests() { lock (_gate) _hookedSession = new SessionHook(null); }
    private Action<string, object?>? _publishEvent;
    private Func<bool>? _suppressed;
    private Timer? _debounceTimer;
    private int _pushRunning;
    private int _pushPending;
    private bool _lastHadPlayback;
    private bool _attached;
    private double _lastVolume = 0.75;
    private bool _lastMuted;
    private GlobalSystemMediaTransportControlsSession? _cachedMediaSession;
    private (string Title, string Artist, string Album)? _cachedMedia;
    private int _mediaDirty = 1;
    private PlaybackFingerprint? _lastPushed;
    private long _lastPushedTickMs;
    private int _forcePushAfterBootstrap;
    private readonly Func<bool, Task<(object? Dto, PlaybackFingerprint? Fingerprint)>>? _snapshotOverride;
    private readonly Func<Task<bool>>? _managerReadyOverride;

    internal HeadlessMusicService() { }

    internal HeadlessMusicService(
        Func<Task<bool>>? managerReadyOverride,
        Func<bool, Task<(object? Dto, PlaybackFingerprint? Fingerprint)>>? snapshotOverride)
    {
        _managerReadyOverride = managerReadyOverride;
        _snapshotOverride = snapshotOverride;
    }

    internal sealed record PlaybackFingerprint(
        string Provider,
        string Status,
        string Title,
        string Artist,
        string Album,
        long? PositionMs,
        long? DurationMs,
        bool CanPlay,
        bool CanPause,
        bool CanPrev,
        bool CanNext,
        bool CanSeek);

    internal void Attach(Action<string, object?> publishEvent, Func<bool> suppressed)
    {
        lock (_gate)
        {
            _publishEvent = publishEvent;
            _suppressed = suppressed;
            if (_attached) return;
            _attached = true;
            _debounceTimer ??= new Timer(_ => BackgroundGuard.Detach(FlushPushAsync), null, Timeout.Infinite, Timeout.Infinite);
        }
        BackgroundGuard.Detach(WireGsmtcAsync);
    }

    internal void Detach()
    {
        GlobalSystemMediaTransportControlsSessionManager? mgr;
        GlobalSystemMediaTransportControlsSession? session;
        Timer? timer;
        lock (_gate)
        {
            _attached = false;
            _publishEvent = null;
            _suppressed = null;
            mgr = _manager;
            _manager = null;
            _wired = null;
            session = _hookedSession?.Session;
            _hookedSession = null;
            _cachedMediaSession = null;
            _cachedMedia = null;
            _lastPushed = null;
            timer = _debounceTimer;
            _debounceTimer = null;
        }
        if (session is not null) UnhookSession(session);
        if (mgr is not null)
        {
            try { mgr.CurrentSessionChanged -= OnCurrentSessionChanged; } catch { }
        }
        try { timer?.Dispose(); } catch { }
    }

    internal void ResetPushState()
    {
        lock (_gate)
        {
            _lastPushed = null;
            _lastPushedTickMs = 0;
            _lastHadPlayback = false;
        }
    }

    private ManagerHandle? _wired;
    internal Action<Action>? SubscribeForTests { get; set; }

    private async Task WireGsmtcAsync()
    {
        if (await GetManagerAsync().ConfigureAwait(false) is not null) SchedulePush();
    }

    private async Task<ManagerHandle?> GetManagerAsync()
    {
        var handle = await ManagerTask().ConfigureAwait(false);
        if (handle is null) return null;
        lock (_gate)
        {
            if (!_attached || ReferenceEquals(handle, _wired)) return handle;
            if (handle.Manager is { } manager)
            {
                manager.CurrentSessionChanged += OnCurrentSessionChanged;
                _manager = manager;
            }
            else SubscribeForTests?.Invoke(NotifyCurrentSessionChangedForTests);
            _wired = handle;
            if (handle.Manager is { } initial) ReplaceHookedSessionLocked(SelectSession(initial));
        }
        return handle;
    }

    private void OnCurrentSessionChanged(GlobalSystemMediaTransportControlsSessionManager sender, CurrentSessionChangedEventArgs args)
    {
        BackgroundGuard.Run(() =>
        {
            lock (_gate)
            {
                if (!_attached) return;
                if (sender is not null || SessionSelectionForTests is not null) ReplaceHookedSessionLocked(SelectSession(sender!));
            }
            SchedulePush();
        });
    }

    private void OnMediaPropertiesChanged(GlobalSystemMediaTransportControlsSession sender, MediaPropertiesChangedEventArgs args)
    {
        BackgroundGuard.Run(() =>
        {
            Volatile.Write(ref _mediaDirty, 1);
            SchedulePush();
        });
    }

    private void OnSessionChanged(GlobalSystemMediaTransportControlsSession sender, object args) => BackgroundGuard.Run(SchedulePush);

    private void ReplaceHookedSessionLocked(GlobalSystemMediaTransportControlsSession? next)
    {
        if (next is not null && ReferenceEquals(_hookedSession?.Session, next)) return;
        if (_hookedSession?.Session is { } prev) UnhookSession(prev);
        _hookedSession = next is null ? null : new SessionHook(next);
        _cachedMediaSession = null;
        _cachedMedia = null;
        Volatile.Write(ref _mediaDirty, 1);
        if (next is not null)
        {
            try
            {
                next.MediaPropertiesChanged += OnMediaPropertiesChanged;
                next.PlaybackInfoChanged += OnSessionChanged;
                next.TimelinePropertiesChanged += OnSessionChanged;
            }
            catch { }
        }
    }

    private void UnhookSession(GlobalSystemMediaTransportControlsSession session)
    {
        try
        {
            session.MediaPropertiesChanged -= OnMediaPropertiesChanged;
            session.PlaybackInfoChanged -= OnSessionChanged;
            session.TimelinePropertiesChanged -= OnSessionChanged;
        }
        catch { }
    }

    private void SchedulePush()
    {
        lock (_gate)
        {
            if (!_attached || _debounceTimer is null) return;
            try { _debounceTimer.Change(PushDebounceMs, Timeout.Infinite); } catch { }
        }
    }

    private async Task FlushPushAsync()
    {
        HostIdleDiagnostics.RecordTick("HeadlessMusicService.FlushPush");
        Volatile.Write(ref _pushPending, 1);
        if (Interlocked.Exchange(ref _pushRunning, 1) != 0) return;
        try
        {
            while (Interlocked.Exchange(ref _pushPending, 0) != 0)
            {
                Action<string, object?>? publish;
                Func<bool>? suppressed;
                lock (_gate)
                {
                    if (!_attached) return;
                    publish = _publishEvent;
                    suppressed = _suppressed;
                }
                if (publish is null || suppressed?.Invoke() == true) continue;
                var forced = Interlocked.Exchange(ref _forcePushAfterBootstrap, 0) != 0;
                if (forced)
                {
                    lock (_gate)
                    {
                        _lastPushed = null;
                        _lastPushedTickMs = 0;
                        _lastHadPlayback = false;
                    }
                }
                var (dto, fp) = await BuildPlaybackSnapshotAsync(forceMediaRefresh: false).ConfigureAwait(false);
                var hasPlayback = dto is not null;
                if (!ShouldPublishPlaybackTransition(hasPlayback, ref _lastHadPlayback)) continue;
                var nowMs = Environment.TickCount64;
                if (fp is not null && !ShouldPublishSnapshot(_lastPushed, _lastPushedTickMs, fp, nowMs)) continue;
                _lastPushed = fp;
                _lastPushedTickMs = nowMs;
                try { publish("music.playback", dto); } catch { }
            }
        }
        catch { }
        finally
        {
            Interlocked.Exchange(ref _pushRunning, 0);
            if (Volatile.Read(ref _pushPending) != 0)
                BackgroundGuard.Detach(FlushPushAsync);
        }
    }

    internal bool HasHookedSessionForTests { get { lock (_gate) return _hookedSession is not null; } }

    internal static bool ShouldPublishPlaybackTransition(bool hasPlayback, ref bool lastHadPlayback)
    {
        if (!hasPlayback && !lastHadPlayback) return false;
        lastHadPlayback = hasPlayback;
        return true;
    }

    private Task<ManagerHandle?> ManagerTask()
    {
        lock (_gate)
        {
            if (_managerTask is null)
            {
                var task = LoadManagerAsync();
                _managerTask = task;
                _ = BackgroundGuard.Observe(task.ContinueWith(static (completed, state) =>
                {
                    var (self, started) = ((HeadlessMusicService, Task<ManagerHandle?>))state!;
                    if (!completed.IsCompletedSuccessfully || completed.Result is null)
                        lock (self._gate)
                        {
                            if (ReferenceEquals(self._managerTask, started)) self._managerTask = null;
                        }
                }, (this, task), CancellationToken.None, TaskContinuationOptions.ExecuteSynchronously, TaskScheduler.Default));
                return task;
            }
            return _managerTask;
        }
    }

    internal static bool IsNotFound(Exception ex) => ex is System.Runtime.InteropServices.COMException && ex.HResult == unchecked((int)0x80070490);

    internal static Func<GlobalSystemMediaTransportControlsSessionManager, GlobalSystemMediaTransportControlsSession?>? SessionSelectionForTests { get; set; }

    private async Task<ManagerHandle?> LoadManagerAsync()
    {
        if (_managerReadyOverride is not null)
        {
            try { return await _managerReadyOverride().ConfigureAwait(false) ? new ManagerHandle(null) : null; }
            catch { return null; }
        }
        try
        {
            var manager = await GlobalSystemMediaTransportControlsSessionManager.RequestAsync();
            return manager is null ? null : new ManagerHandle(manager);
        }
        catch
        {
            return null;
        }
    }

    internal static GlobalSystemMediaTransportControlsSession? SelectSessionForTests() => SelectSession(null!);

    internal void NotifyCurrentSessionChangedForTests() => OnCurrentSessionChanged(null!, null!);

    private static GlobalSystemMediaTransportControlsSession? SelectSession(GlobalSystemMediaTransportControlsSessionManager mgr)
    {
        try
        {
            if (SessionSelectionForTests is { } selection) return selection(mgr);
            var current = mgr.GetCurrentSession();
            if (current is not null) return current;
            var sessions = mgr.GetSessions();
            return sessions.FirstOrDefault(s =>
                s.GetPlaybackInfo()?.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing)
                ?? sessions.FirstOrDefault();
        }
        catch (System.Runtime.InteropServices.COMException ex) when (IsNotFound(ex))
        {
            return null;
        }
    }

    private async Task<GlobalSystemMediaTransportControlsSession?> ActiveSessionAsync()
    {
        var handle = await GetManagerAsync().ConfigureAwait(false);
        return handle?.Manager is null ? null : SelectSession(handle.Manager);
    }

    internal static bool ShouldPublishSnapshot(PlaybackFingerprint? previous, long previousTickMs, PlaybackFingerprint next, long nowTickMs)
    {
        if (previous is null) return true;
        if (previous.Provider != next.Provider ||
            previous.Status != next.Status ||
            previous.Title != next.Title ||
            previous.Artist != next.Artist ||
            previous.Album != next.Album ||
            previous.DurationMs != next.DurationMs ||
            previous.CanPlay != next.CanPlay ||
            previous.CanPause != next.CanPause ||
            previous.CanPrev != next.CanPrev ||
            previous.CanNext != next.CanNext ||
            previous.CanSeek != next.CanSeek)
            return true;
        if (next.Status == "playing" && previous.PositionMs is { } prevPos && next.PositionMs is { } nextPos)
        {
            var elapsed = Math.Max(0, nowTickMs - previousTickMs);
            var expected = prevPos + elapsed;
            return Math.Abs(nextPos - expected) >= 1500;
        }
        return previous.PositionMs != next.PositionMs;
    }

    private Task<object?> BuildPlaybackDtoAsync() =>
        BuildPlaybackSnapshotAsync(forceMediaRefresh: true).ContinueWith(static t => t.Status == TaskStatus.RanToCompletion ? t.Result.Dto : null, TaskContinuationOptions.ExecuteSynchronously);

    private async Task<(object? Dto, PlaybackFingerprint? Fingerprint)> BuildPlaybackSnapshotAsync(bool forceMediaRefresh)
    {
        if (_snapshotOverride is not null)
        {
            if (await GetManagerAsync().ConfigureAwait(false) is null) return (null, null);
            try { return await _snapshotOverride(forceMediaRefresh).ConfigureAwait(false); }
            catch { return (null, null); }
        }
        try
        {
            var session = await ActiveSessionAsync().ConfigureAwait(false);
            if (session is null) return (null, null);
            (string Title, string Artist, string Album) media;
            var needMedia = forceMediaRefresh || Volatile.Read(ref _mediaDirty) != 0;
            lock (_gate)
            {
                if (!needMedia && ReferenceEquals(_cachedMediaSession, session) && _cachedMedia is { } cached)
                {
                    media = cached;
                    needMedia = false;
                }
                else
                {
                    media = ("", "", "");
                    needMedia = true;
                }
            }
            if (needMedia)
            {
                var props = await session.TryGetMediaPropertiesAsync();
                media = (props?.Title?.Trim() ?? "", props?.Artist?.Trim() ?? "", props?.AlbumTitle?.Trim() ?? "");
                lock (_gate)
                {
                    _cachedMediaSession = session;
                    _cachedMedia = media;
                    Volatile.Write(ref _mediaDirty, 0);
                }
            }
            var info = session.GetPlaybackInfo();
            var timeline = session.GetTimelineProperties();
            var status = info?.PlaybackStatus switch
            {
                GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing => "playing",
                GlobalSystemMediaTransportControlsSessionPlaybackStatus.Paused => "paused",
                _ => "stopped",
            };
            var title = media.Title;
            if (title.Length == 0) return (null, null);
            var controls = info?.Controls;
            var durationMs = timeline?.EndTime.TotalMilliseconds is > 0 ? (long)timeline.EndTime.TotalMilliseconds : (long?)null;
            var posMs = timeline?.Position.TotalMilliseconds is >= 0 ? (long)timeline.Position.TotalMilliseconds : (long?)null;
            var provider = DetectProvider(session.SourceAppUserModelId);
            var canPlay = controls?.IsPlayEnabled == true;
            var canPause = controls?.IsPauseEnabled == true;
            var canPrev = controls?.IsPreviousEnabled == true;
            var canNext = controls?.IsNextEnabled == true;
            var canSeek = controls?.IsPlaybackPositionEnabled == true;
            var fp = new PlaybackFingerprint(provider, status, title, media.Artist, media.Album, posMs, durationMs, canPlay, canPause, canPrev, canNext, canSeek);
            var dto = BuildPlaybackDto(provider, status, title, media.Artist, media.Album, posMs, durationMs, canPlay, canPause, canPrev, canNext, canSeek);
            return (dto, fp);
        }
        catch
        {
            return (null, null);
        }
    }

    internal static object BuildPlaybackDto(
        string provider,
        string status,
        string title,
        string artist,
        string album,
        long? positionMs,
        long? durationMs,
        bool canPlay,
        bool canPause,
        bool canPrev,
        bool canNext,
        bool canSeek) =>
        new
        {
            provider,
            source = "session",
            status,
            title,
            artist,
            album,
            positionMs,
            durationMs,
            canPlay,
            canPause,
            canPrev,
            canNext,
            canSeek,
        };

    internal static object BuildPlaybackResponse(object? playback) =>
        new { ok = true, playback };

    internal async Task<object> PlaybackAsync()
    {
        var playback = await BuildPlaybackDtoAsync().ConfigureAwait(false);
        return BuildPlaybackResponse(playback);
    }

    internal async Task<object> PlaybackBootstrapAsync(TimeSpan? waitBudget = null)
    {
        var budget = waitBudget ?? TimeSpan.FromMilliseconds(50);
        Task<ManagerHandle?>? existing;
        lock (_gate) existing = _managerTask;
        if (existing is null)
            BackgroundGuard.Detach(WireGsmtcAsync);
        try
        {
            var playbackTask = BuildPlaybackDtoAsync();
            var completed = await Task.WhenAny(playbackTask, Task.Delay(budget)).ConfigureAwait(false);
            if (completed == playbackTask)
                return BuildPlaybackResponse(await playbackTask.ConfigureAwait(false));
        }
        catch
        {
        }
        Volatile.Write(ref _forcePushAfterBootstrap, 1);
        ResetPushState();
        SchedulePush();
        return BuildPlaybackResponse(null);
    }

    internal async Task<object> ControlAsync(string? action, double? positionMs)
    {
        try
        {
            var session = await ActiveSessionAsync().ConfigureAwait(false);
            if (session is null)
                return new { ok = false, message = "No active music session found on this PC." };
            var ok = action switch
            {
                "play" => await session.TryPlayAsync(),
                "pause" => await session.TryPauseAsync(),
                "toggle" => await session.TryTogglePlayPauseAsync(),
                "next" => await session.TrySkipNextAsync(),
                "previous" or "prev" => await session.TrySkipPreviousAsync(),
                "seek" when positionMs is >= 0 => await session.TryChangePlaybackPositionAsync((long)(positionMs.Value * 10_000)),
                _ => false,
            };
            if (ok) SchedulePush();
            return new { ok, message = ok ? null : "The active media player declined that control." };
        }
        catch
        {
            return new { ok = false, message = "Could not control active music session." };
        }
    }

    internal Task<object> VolumeAsync(double? level, bool? muted)
    {
        if (level is { } l && double.IsFinite(l)) _lastVolume = Math.Clamp(l, 0.0, 1.0);
        if (muted is { } m) _lastMuted = m;
        return Task.FromResult<object>(new
        {
            ok = true,
            level = _lastVolume,
            muted = _lastMuted || _lastVolume <= 0.0,
            source = "session",
        });
    }

    internal static string DetectProvider(string? appId)
    {
        var lower = (appId ?? "").ToLowerInvariant();
        if (lower.Contains("spotify")) return "spotify";
        if (lower.Contains("apple")) return "apple";
        if (lower.Contains("youtube") || lower.Contains("ytmusic")) return "youtube";
        return "system";
    }

    public void Dispose() => Detach();
}
