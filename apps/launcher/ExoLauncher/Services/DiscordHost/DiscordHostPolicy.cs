namespace ExoLauncher.Services.DiscordHost;

internal enum DiscordEmbedMode
{
    Child,
    Overlay,
}

internal enum GuestOrigin
{
    UserStarted,
    ExoStarted,
}

internal enum DiscordHostPhase
{
    Off,
    Finding,
    Starting,
    Ready,
    NotInstalled,
    GuestQuit,
    Failed,
}

internal readonly record struct GuestPlacement(int X, int Y, int W, int H, int CaptionRows)
{
    internal static GuestPlacement For(int x, int y, int w, int h, int captionRows) =>
        new(x, y, w, h, captionRows);

    internal int GuestX => X;
    internal int GuestY => Y - CaptionRows;
    internal int GuestW => W;
    internal int GuestH => H + CaptionRows;
}

internal sealed class DiscordHostPolicy
{
    internal const double HiddenGraceSeconds = 60;

    private double? _hiddenSince;
    private bool _throttled;

    internal bool Throttled => _throttled;

    internal string Reason { get; private set; } = "normal";

    internal bool Step(bool shown, bool busy, bool gameRunning, double nowSeconds)
    {
        if (busy)
        {
            _hiddenSince = null;
            return Set(false, "in a call");
        }
        if (gameRunning)
            return Set(true, "a game is running");
        if (shown)
        {
            _hiddenSince = null;
            return Set(false, "on screen");
        }
        _hiddenSince ??= nowSeconds;
        var hiddenFor = nowSeconds - _hiddenSince.Value;
        if (hiddenFor >= HiddenGraceSeconds)
            return Set(true, $"hidden {hiddenFor:F0}s");
        return Set(false, $"hidden {hiddenFor:F0}s, waiting");
    }

    internal void Reset()
    {
        _hiddenSince = null;
        _throttled = false;
        Reason = "no guest";
    }

    private bool Set(bool on, string why)
    {
        Reason = why;
        if (_throttled == on)
            return false;
        _throttled = on;
        return true;
    }
}