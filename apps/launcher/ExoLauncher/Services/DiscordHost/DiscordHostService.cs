using ExoLauncher.Models;

namespace ExoLauncher.Services.DiscordHost;

internal sealed class DiscordHostService : IDisposable
{
    private readonly Func<AppSettings> _readSettings;
    private readonly Action<string> _log = message => AppLog.Info(message);
    private readonly DiscordHostEngine _engine;
    private int _uiQuitting;

    internal DiscordHostService(Func<AppSettings> readSettings)
    {
        _readSettings = readSettings;
        _engine = new DiscordHostEngine(_log, () => GameRunningSignal.Running,
            ownedMarker: Path.Combine(Helpers.PathHelper.AppDataDir, "discord-host-started.txt"));
    }

    internal void Start()
    {
        _engine.Start();
        _engine.Configure(SettingsFrom(_readSettings()));
        if (!_readSettings().DiscordHostEnabled)
            _log("discord-host: the feature is off");
    }

    internal void Refresh()
    {
        _engine.Start();
        _engine.Configure(SettingsFrom(_readSettings()));
    }

    internal void UiQuitting()
    {
        Volatile.Write(ref _uiQuitting, 1);
        _engine.UiQuitting();
    }

    internal bool UiQuittingRequested => Volatile.Read(ref _uiQuitting) != 0;

    internal void UiRestarting()
    {
        Volatile.Write(ref _uiQuitting, 0);
        _engine.UiRestarting();
    }

    internal static bool CleanUiQuit(bool announced, int? exitCode) => announced && exitCode == 0;

    internal DiscordHostSettings SettingsFrom(AppSettings settings) =>
        new(settings.DiscordHostEnabled, ModeOf(settings.DiscordHostMode), settings.DiscordHostAppPath);

    internal event Action<long, long> CallChanged
    {
        add => _engine.CallChanged += value;
        remove => _engine.CallChanged -= value;
    }

    internal DiscordHostStatus Status => _engine.Status;

    internal void DiscoverOnEntry() => _engine.DiscoverOnEntry();

    internal void Present(int x, int y, int w, int h, nint uiHwnd) => _engine.Present(x, y, w, h, uiHwnd);

    internal void Hide() => _engine.Hide();

    internal void Open() => _engine.Open();

    internal void ExoEnding(bool normal)
    {
        if (normal)
            _engine.ExoExit();
        else
            _engine.UiGone();
    }

    internal static DiscordEmbedMode ModeOf(string? mode) =>
        string.Equals(mode, "child", StringComparison.OrdinalIgnoreCase) ? DiscordEmbedMode.Child : DiscordEmbedMode.Overlay;

    public void Dispose() => _engine.Dispose();
}
