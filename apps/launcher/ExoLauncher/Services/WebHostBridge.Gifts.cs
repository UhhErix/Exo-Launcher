using System.Text.Json;
using ExoLauncher.Helpers;

namespace ExoLauncher.Services;

public sealed partial class WebHostBridge
{
    internal static readonly TimeSpan GiftsFresh = TimeSpan.FromMinutes(30);
    internal static readonly TimeSpan GiftsFailureRetry = TimeSpan.FromMinutes(3);

    internal sealed class GiftsReadSchedule
    {
        private long _nextReadUtcTicks = DateTimeOffset.MinValue.UtcTicks;

        internal bool ShouldRead(DateTimeOffset now, bool force) =>
            force || now.UtcTicks >= Interlocked.Read(ref _nextReadUtcTicks);

        internal void RecordSuccess(DateTimeOffset now) =>
            Interlocked.Exchange(ref _nextReadUtcTicks, (now + GiftsFresh).UtcTicks);

        internal void RecordFailure(DateTimeOffset now) =>
            Interlocked.Exchange(ref _nextReadUtcTicks, (now + GiftsFailureRetry).UtcTicks);
    }

    internal sealed class GiftsTimerGate<TTimer> where TTimer : class
    {
        private readonly Lock _gate = new();
        private TTimer? _timer;
        private bool _stopped;

        internal TTimer? EnsureStarted(Func<TTimer> create, Action<TTimer> start)
        {
            lock (_gate)
            {
                if (_stopped) return null;
                if (_timer is not null) return _timer;
                var timer = create();
                start(timer);
                _timer = timer;
                return timer;
            }
        }

        internal void Stop(Action<TTimer> stop)
        {
            TTimer? timer;
            lock (_gate)
            {
                _stopped = true;
                timer = _timer;
                _timer = null;
            }
            if (timer is null) return;
            try { stop(timer); }
            catch { }
        }
    }

    private readonly StoreGifts _gifts = new();
    private readonly GiftsTimerGate<Microsoft.UI.Dispatching.DispatcherQueueTimer> _giftsTimer = new();
    private readonly GiftsReadSchedule _giftsSchedule = new();
    private bool _giftsReading;

    /// <summary>
    /// gifts.list: the gifts Exo last read, at once. A read older than half an hour (or <paramref name="force"/>)
    /// runs again behind it and arrives as gifts.changed; after that it runs every half hour while Exo is in front
    /// and no game plays.
    /// </summary>
    private object GiftsList(bool force)
    {
        _giftsTimer.EnsureStarted(
            () =>
            {
                var timer = _queue.CreateTimer();
                timer.Interval = GiftsFresh;
                timer.Tick += OnGiftsTimerTick;
                return timer;
            },
            timer => timer.Start());
        if (_giftsSchedule.ShouldRead(DateTimeOffset.UtcNow, force)) _ = ReadGiftsAsync();
        return GiftsDto(_gifts.Last);
    }

    private void OnGiftsTimerTick(Microsoft.UI.Dispatching.DispatcherQueueTimer sender, object args) =>
        UiGuard.Run(() =>
        {
            if (HostWindow.IsActive && !_services.Launcher.AnyGameRunning) _ = ReadGiftsAsync();
        });

    private void StopGiftsTimer() =>
        _giftsTimer.Stop(timer =>
        {
            timer.Tick -= OnGiftsTimerTick;
            timer.Stop();
        });

    private void CloseGifts()
    {
        if (_queue.HasThreadAccess) _gifts.Close();
        else _queue.Enqueue(_gifts.Close);
    }

    /// <summary>Reads both stores again and tells the page. UI thread only.</summary>
    private async Task ReadGiftsAsync()
    {
        if (!_queue.HasThreadAccess)
        {
            _queue.TryEnqueue(() => UiGuard.Run(() => _ = ReadGiftsAsync()));
            return;
        }
        EnsureUiSyncContext(_queue);
        if (_giftsReading || _detached || GiftsOwner() is not { } owner) return;
        _giftsReading = true;
        try
        {
            var snapshot = await _gifts.ReadAsync(owner, _bridgeLifetime.Token).ConfigureAwait(true);
            _giftsSchedule.RecordSuccess(DateTimeOffset.UtcNow);
            PostEvent("gifts.changed", GiftsDto(snapshot));
        }
        catch (Exception ex) when (ex is not OperationCanceledException)
        {
            _giftsSchedule.RecordFailure(DateTimeOffset.UtcNow);
            AppLog.Warn($"Gifts: read failed: {ex.GetType().Name} 0x{ex.HResult:X8}");
        }
        catch (OperationCanceledException) { }
        finally
        {
            _giftsReading = false;
        }
    }

    /// <summary>gifts.answer: accept (to the library) or decline one gift; an accepted game's store is read again so it shows.</summary>
    private async Task<object> GiftsAnswerAsync(JsonElement p, bool hasParams, CancellationToken ct)
    {
        var store = ReadString(p, hasParams, "store");
        var id = ReadString(p, hasParams, "id");
        var accept = ReadBool(p, hasParams, "accept") == true;
        if (store is not ("steam" or "epic") || id is null)
            return new { ok = false, message = "That gift is no longer here." };
        var (ok, message) = await RunOnUiAsync(
            () => _detached || GiftsOwner() is not { } owner
                ? Task.FromResult((false, "That gift is no longer here."))
                : _gifts.AnswerAsync(owner, store, id, accept, ct),
            whenUnavailable: (false, "The app window is unavailable."),
            ct).ConfigureAwait(false);
        // The page keeps the answered gift a moment with its result line; the next read leaves it out.
        if (ok && accept) _ = Task.Run(() => RefreshLibraryForGiftAsync(_bridgeLifetime.Token));
        return new { ok, message };
    }

    /// <summary>The store hands over the game within seconds: the library is read now and once more a little later.</summary>
    private async Task RefreshLibraryForGiftAsync(CancellationToken ct)
    {
        try
        {
            foreach (var wait in new[] { TimeSpan.FromSeconds(3), TimeSpan.FromSeconds(30) })
            {
                await Task.Delay(wait, ct).ConfigureAwait(false);
                await _services.Library.GetLibraryAsync(force: true, fullScan: true, ct).ConfigureAwait(false);
                OnLibraryUpdated();
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception ex)
        {
            AppLog.Warn("Gifts: library refresh after accepting failed: " + ex.GetType().Name);
        }
    }

    /// <summary>gifts.steamSignIn: Steam's own sign-in page, once, so its gifts can be read; then a read, and Steam's family list again.</summary>
    private async Task<object> GiftsSteamSignInAsync(CancellationToken ct)
    {
        var (ok, message) = await RunOnUiAsync(
            () => _detached
                ? Task.FromResult((false, "The app window is unavailable."))
                : _gifts.SignInSteamAsync(ct),
            whenUnavailable: (false, "The app window is unavailable."),
            ct).ConfigureAwait(false);
        if (ok)
        {
            _ = ReadGiftsAsync();
            _ = Task.Run(() => _services.Library.RefreshStoreAsync(Models.StoreKind.Steam, _bridgeLifetime.Token));
        }
        return new { ok, message };
    }

    /// <summary>
    /// The Steam library reads its family with the website sign-in's token when Exo's own Steam sign-in is not used
    /// (<see cref="SteamSignIn.SteamWebsiteToken"/>): it asks from any thread, and the hidden gifts page runs here.
    /// </summary>
    private Task<string?> SteamWebsiteTokenAsync(CancellationToken ct) =>
        RunOnUiAsync(
            () => _detached || GiftsOwner() is not { } owner
                ? Task.FromResult<string?>(null)
                : _gifts.SteamWebApiTokenAsync(owner, ct),
            whenUnavailable: (string?)null,
            ct);

    /// <summary>gifts.steamSignOut: Exo forgets its Steam website sign-in; Steam itself stays signed in.</summary>
    private async Task<object> GiftsSteamSignOutAsync(CancellationToken ct)
    {
        var signedOut = await RunOnUiAsync(async () =>
        {
            if (_detached || GiftsOwner() is not { } owner) return false;
            await _gifts.SignOutSteamAsync(owner, ct).ConfigureAwait(true);
            return true;
        }, whenUnavailable: false, ct).ConfigureAwait(false);
        if (!signedOut) return new { ok = false, message = "The app window is unavailable." };
        PostEvent("gifts.changed", GiftsDto(_gifts.Last));
        return new { ok = true, message = "Signed out of Steam's website." };
    }

    private static nint? GiftsOwner() =>
        HostWindow.OwnerHwnd is var hwnd && hwnd != 0 ? hwnd : null;

    private static object GiftsDto(StoreGifts.Snapshot snapshot) => new
    {
        ok = true,
        steamSignedIn = snapshot.SteamSignedIn,
        gifts = snapshot.Gifts.Select(g => new { store = g.Store, id = g.Id, title = g.Title, image = g.Image, sender = g.Sender, message = g.Message }),
    };
}
