namespace ExoLauncher.Services;

public sealed partial class WebHostBridge
{
    private static readonly Lock OpenGate = new();
    private static ExoLinks.Place? _pendingOpen;
    private static bool _pendingShow;
    private bool _openReady;

    private bool OpenHeld => !_openReady || PrimaryTransport is null or NamedPipeHostTransport { HasActiveWireSession: false };

    internal void OpenLink(ExoLinks.Place place)
    {
        lock (OpenGate)
        {
            if (OpenHeld)
            {
                _pendingOpen = place;
                return;
            }
            _pendingOpen = null;
        }
        PostEvent("app.open", new { room = place.Room, part = place.Part });
    }

    internal void ShowWindow()
    {
        lock (OpenGate)
        {
            if (OpenHeld)
            {
                _pendingShow = true;
                return;
            }
            _pendingShow = false;
        }
        PostEvent("app.open", new { room = (string?)null, part = (string?)null });
    }

    internal static void QueueOpen(ExoLinks.Place place)
    {
        lock (OpenGate) _pendingOpen = place;
    }

    internal static void QueueShow()
    {
        lock (OpenGate) _pendingShow = true;
    }

    internal static void ResetOpensForTests()
    {
        lock (OpenGate)
        {
            _pendingOpen = null;
            _pendingShow = false;
        }
    }

    private object AppPendingOpen()
    {
        ExoLinks.Place? place;
        bool show;
        lock (OpenGate)
        {
            place = _pendingOpen;
            show = _pendingShow;
            _pendingOpen = null;
            _pendingShow = false;
            _openReady = true;
        }
        return new { room = place?.Room, part = place?.Part, more = false, show };
    }

    private void HoldOpens()
    {
        lock (OpenGate) _openReady = false;
    }
}
