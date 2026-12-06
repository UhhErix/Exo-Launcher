using System.Runtime.InteropServices;
using ExoLauncher.Helpers;
using Microsoft.Web.WebView2.Core;

namespace ExoLauncher.Services;

internal sealed class StoreAuthWindow
{
    internal sealed record Options(
        string LogName,
        string Service,
        string Title,
        string UserDataFolder,
        string StartUrl,
        Func<Uri, bool> IsAllowedNavigation,
        Func<string, bool>? InterceptNavigation = null,
        Func<CoreWebView2, Task>? PageLoaded = null);

    private readonly Options _options;
    private readonly List<(MusicWebHostWindow Window, CoreWebView2Controller Controller)> _popups = [];
    private CoreWebView2Environment? _environment;
    private uint _browserPid;
    private MusicWebHostWindow? _window;
    private CoreWebView2Controller? _controller;
    private CoreWebView2? _core;
    private bool _closing;
    private bool _closed;
    private string? _lastLoggedHost;

    internal StoreAuthWindow(Options options) => _options = options;

    internal event Action? Closed;

    internal async Task StartAsync()
    {
        var window = MusicWebHostWindow.CreatePopup(_options.Title);
        window.Closed += OnMainClosed;
        _window = window;
        window.Show(activate: true);
        AppLog.Info($"{_options.LogName}: sign-in window shown.");

        CoreWebView2Environment? createdEnvironment = null;
        try
        {
            await WebViewEnvironmentLifetime.WaitForFolderExitAsync(_options.UserDataFolder);
            if (_closing) return;
            var environment = await CoreWebView2Environment.CreateWithOptionsAsync(
                WebViewRuntimeLocator.ResolveBrowserExecutableFolder(),
                _options.UserDataFolder,
                new CoreWebView2EnvironmentOptions { AreBrowserExtensionsEnabled = false });
            createdEnvironment = environment;
            if (_closing)
            {
                _ = WebViewEnvironmentLifetime.Release(environment, userDataFolder: _options.UserDataFolder);
                return;
            }
            _environment = environment;
            var controller = await environment.CreateCoreWebView2ControllerAsync(
                CoreWebView2ControllerWindowReference.CreateFromWindowHandle((ulong)window.Handle));
            if (_closing)
            {
                try { controller.Close(); } catch { }
                return;
            }
            _controller = controller;
            _core = controller.CoreWebView2;
            window.AttachController(controller, visible: true);
            var core = _core ?? throw new InvalidOperationException("The sign-in browser did not start.");
            _browserPid = core.BrowserProcessId;
            Configure(core, popup: false);
            AppLog.Info($"{_options.LogName}: browser ready (WebView2 {environment.BrowserVersionString}); UA \"{core.Settings.UserAgent}\".");
            core.Navigate(_options.StartUrl);
        }
        catch
        {
            uint pid = 0;
            try { pid = _core?.BrowserProcessId ?? 0; } catch { }
            Close();
            if (createdEnvironment is not null)
                _ = WebViewEnvironmentLifetime.Release(createdEnvironment, pid, _options.UserDataFolder);
            throw;
        }
    }

    internal void Close()
    {
        if (_closed) return;
        _closed = true;
        _closing = true;
        foreach (var (popupWindow, popupController) in _popups.ToArray())
        {
            try { WebViewEnvironmentLifetime.CloseAndRelease(popupController); } catch { }
            try { popupWindow.Close(); } catch { }
        }
        _popups.Clear();
        var controller = _controller;
        var window = _window;
        var environment = _environment;
        var browserPid = _browserPid;
        _controller = null;
        _core = null;
        _window = null;
        _environment = null;
        _browserPid = 0;
        if (controller is not null)
        {
            try { WebViewEnvironmentLifetime.CloseAndRelease(controller); } catch { }
        }
        if (window is not null)
        {
            window.Closed -= OnMainClosed;
            try { window.Close(); } catch { }
        }
        if (environment is not null)
            _ = WebViewEnvironmentLifetime.Release(environment, browserPid, _options.UserDataFolder);
    }

    private void OnMainClosed()
    {
        var userClosed = !_closing;
        Close();
        if (!userClosed) return;
        AppLog.Info($"{_options.LogName}: sign-in window closed by the user.");
        try { Closed?.Invoke(); } catch { }
    }

    private void Configure(CoreWebView2 core, bool popup)
    {
        WebViewEnvironmentLifetime.ApplyLowMemoryTarget(core);
        var settings = core.Settings;
        settings.AreDefaultContextMenusEnabled = false;
        settings.IsStatusBarEnabled = false;
        settings.AreHostObjectsAllowed = false;
        settings.AreDevToolsEnabled = false;
        settings.IsPasswordAutosaveEnabled = false;
        settings.IsGeneralAutofillEnabled = false;
        var userAgent = settings.UserAgent ?? "";
        var cleaned = CleanUserAgent(userAgent);
        if (!string.Equals(cleaned, userAgent, StringComparison.Ordinal))
            settings.UserAgent = cleaned;
        var guard = WebPageGuard.Attach(core, _options.LogName);

        var where = popup ? " (popup)" : "";
        core.NavigationStarting += (_, e) => UiGuard.Run(() =>
        {
            if (_options.InterceptNavigation?.Invoke(e.Uri) == true)
            {
                e.Cancel = true;
                return;
            }
            if (WebPageGuard.IsAppLink(e.Uri)) return;
            if (!Uri.TryCreate(e.Uri, UriKind.Absolute, out var uri) || !IsAllowed(uri))
            {
                e.Cancel = true;
                AppLog.Info($"{_options.LogName}: navigation blocked{where} to {Describe(e.Uri)}.");
                return;
            }
            if (!string.Equals(_lastLoggedHost, uri.Host + where, StringComparison.OrdinalIgnoreCase))
            {
                _lastLoggedHost = uri.Host + where;
                AppLog.Info($"{_options.LogName}: navigating{where} to {Describe(e.Uri)}.");
            }
        });
        core.NavigationCompleted += (sender, e) => UiGuard.Run(() =>
        {
            string title;
            try { title = core.DocumentTitle ?? ""; } catch { title = ""; }
            var source = Describe(SafeSource(core));
            if (!e.IsSuccess)
            {
                if (e.WebErrorStatus != CoreWebView2WebErrorStatus.OperationCanceled)
                    AppLog.Warn($"{_options.LogName}: page failed{where} ({e.WebErrorStatus}) at {source}.");
                return;
            }
            AppLog.Info($"{_options.LogName}: loaded{where} {source} (title \"{Shorten(title)}\").");
            if (!popup && _options.PageLoaded is { } loaded)
                _ = loaded(sender);
        });
        core.NewWindowRequested += (sender, e) => UiGuard.Run(() =>
        {
            if (!WebPageGuard.IsAppLink(e.Uri))
            {
                OnNewWindowRequested(sender, e);
                return;
            }
            e.Handled = true;
            guard.Offer(e.Uri);
        });
        core.ProcessFailed += (_, e) => UiGuard.Run(() =>
            AppLog.Warn($"{_options.LogName}: browser process failed{where} ({e.ProcessFailedKind})."));
        if (popup)
        {
            core.WindowCloseRequested += (_, _) => UiGuard.Run(() =>
            {
                AppLog.Info($"{_options.LogName}: provider popup finished.");
                foreach (var entry in _popups.ToArray())
                {
                    if (!ReferenceEquals(entry.Controller.CoreWebView2, core)) continue;
                    _popups.Remove(entry);
                    try { WebViewEnvironmentLifetime.CloseAndRelease(entry.Controller); } catch { }
                    try { entry.Window.Close(); } catch { }
                }
            });
        }
    }

    private void OnNewWindowRequested(object? sender, CoreWebView2NewWindowRequestedEventArgs e) =>
        _ = UiGuard.RunAsync(() => OnNewWindowRequestedAsync(e), "StoreAuthWindow.NewWindow");

    private async Task OnNewWindowRequestedAsync(CoreWebView2NewWindowRequestedEventArgs e)
    {
        var target = e.Uri;
        var blank = string.IsNullOrWhiteSpace(target) ||
                    target.Equals("about:blank", StringComparison.OrdinalIgnoreCase);
        if (!blank && (!Uri.TryCreate(target, UriKind.Absolute, out var uri) || !IsAllowed(uri)))
        {
            e.Handled = true;
            AppLog.Info($"{_options.LogName}: popup blocked to {Describe(target)}.");
            return;
        }

        var environment = _environment;
        if (environment is null || _closing)
        {
            e.Handled = true;
            return;
        }

        var deferral = e.GetDeferral();
        MusicWebHostWindow? popupWindow = null;
        CoreWebView2Controller? popupController = null;
        try
        {
            popupWindow = MusicWebHostWindow.CreatePopup(_options.Title, AskedSize(e.WindowFeatures));
            popupWindow.Show(activate: true);
            popupController = await environment.CreateCoreWebView2ControllerAsync(
                CoreWebView2ControllerWindowReference.CreateFromWindowHandle((ulong)popupWindow.Handle));
            if (_closing)
            {
                e.Handled = true;
                try { WebViewEnvironmentLifetime.CloseAndRelease(popupController); } catch { }
                popupController = null;
                try { popupWindow.Close(); } catch { }
                return;
            }
            popupWindow.AttachController(popupController, visible: true);
            var popupCore = popupController.CoreWebView2 ?? throw new InvalidOperationException("Popup browser did not start.");
            _popups.Add((popupWindow, popupController));
            Configure(popupCore, popup: true);
            e.NewWindow = popupCore;
            e.Handled = true;
            AppLog.Info($"{_options.LogName}: opened provider popup for {Describe(target)}.");
        }
        catch (Exception ex)
        {
            AppLog.Warn($"{_options.LogName}: provider popup failed: {ex.GetType().Name}: {ex.Message}");
            e.Handled = true;
            if (popupController is not null) try { WebViewEnvironmentLifetime.CloseAndRelease(popupController); } catch { }
            if (popupWindow is not null) try { popupWindow.Close(); } catch { }
        }
        finally
        {
            deferral.Complete();
        }
    }

    private static (int Width, int Height)? AskedSize(CoreWebView2WindowFeatures? features) =>
        features is null ? null : features.HasSize
            ? ((int)Math.Clamp(features.Width, 420, 1600), (int)Math.Clamp(features.Height, 520, 1000))
            : null;

    private bool IsAllowed(Uri uri)
    {
        if (uri.Scheme.Equals("about", StringComparison.OrdinalIgnoreCase))
            return uri.AbsoluteUri.Equals("about:blank", StringComparison.OrdinalIgnoreCase);
        if (!uri.Scheme.Equals(Uri.UriSchemeHttps, StringComparison.OrdinalIgnoreCase)) return false;
        return _options.IsAllowedNavigation(uri);
    }

    private static string SafeSource(CoreWebView2 core)
    {
        try { return core.Source ?? ""; }
        catch { return ""; }
    }

    internal static string Describe(string? url)
    {
        if (string.IsNullOrWhiteSpace(url)) return "<blank>";
        if (!Uri.TryCreate(url, UriKind.Absolute, out var uri)) return "<invalid url>";
        if (uri.Scheme is not ("https" or "http")) return uri.Scheme + ":";
        var path = uri.AbsolutePath;
        if (path.Length > 80) path = path[..80] + "…";
        return uri.Scheme + "://" + uri.Host + path;
    }

    private static string Shorten(string text) =>
        text.Length <= 80 ? text : text[..80] + "…";

    internal static string CleanUserAgent(string userAgent)
    {
        if (string.IsNullOrWhiteSpace(userAgent)) return userAgent;
        var parts = userAgent.Split(' ', StringSplitOptions.RemoveEmptyEntries)
            .Where(part => !part.StartsWith("WebView2", StringComparison.OrdinalIgnoreCase) &&
                           !part.StartsWith("WebView/", StringComparison.OrdinalIgnoreCase) &&
                           !part.StartsWith("ExoLauncher", StringComparison.OrdinalIgnoreCase));
        return string.Join(' ', parts);
    }

    private static void Show(MusicWebHostWindow window)
    {
        ForegroundWatcher.Asked("a store's sign-in window");
        window.Activate();
    }

    internal static bool HostIs(Uri uri, string suffix) =>
        uri.Host.Equals(suffix, StringComparison.OrdinalIgnoreCase) ||
        uri.Host.EndsWith("." + suffix, StringComparison.OrdinalIgnoreCase);

    internal static bool IsIdentityProvider(Uri uri) =>
        uri.Host.Equals("accounts.google.com", StringComparison.OrdinalIgnoreCase) ||
        uri.Host.Equals("accounts.youtube.com", StringComparison.OrdinalIgnoreCase) ||
        uri.Host.Equals("gds.google.com", StringComparison.OrdinalIgnoreCase) ||
        uri.Host.Equals("appleid.apple.com", StringComparison.OrdinalIgnoreCase) ||
        uri.Host.Equals("idmsa.apple.com", StringComparison.OrdinalIgnoreCase) ||
        uri.Host.Equals("login.live.com", StringComparison.OrdinalIgnoreCase) ||
        uri.Host.Equals("account.live.com", StringComparison.OrdinalIgnoreCase) ||
        uri.Host.Equals("login.microsoftonline.com", StringComparison.OrdinalIgnoreCase) ||
        uri.Host.Equals("account.microsoft.com", StringComparison.OrdinalIgnoreCase) ||
        uri.Host.Equals("account.xbox.com", StringComparison.OrdinalIgnoreCase) ||
        HostIs(uri, "xboxlive.com") ||
        HostIs(uri, "account.sony.com") ||
        HostIs(uri, "sonyentertainmentnetwork.com") ||
        (uri.Host.Equals("steamcommunity.com", StringComparison.OrdinalIgnoreCase) &&
         (uri.AbsolutePath.StartsWith("/openid", StringComparison.OrdinalIgnoreCase) ||
          uri.AbsolutePath.StartsWith("/login", StringComparison.OrdinalIgnoreCase))) ||
        uri.Host.Equals("login.steampowered.com", StringComparison.OrdinalIgnoreCase) ||
        HostIs(uri, "accounts.nintendo.com") ||
        HostIs(uri, "facebook.com") ||
        HostIs(uri, "lego.com") ||
        uri.Host.Equals("registerdisney.go.com", StringComparison.OrdinalIgnoreCase) ||
        HostIs(uri, "disney.com") ||
        HostIs(uri, "disneyplus.com") ||
        (uri.Host.Equals("discord.com", StringComparison.OrdinalIgnoreCase) &&
         (uri.AbsolutePath.StartsWith("/oauth2", StringComparison.OrdinalIgnoreCase) ||
          uri.AbsolutePath.StartsWith("/login", StringComparison.OrdinalIgnoreCase))) ||
        HostIs(uri, "hcaptcha.com") ||
        HostIs(uri, "arkoselabs.com") ||
        HostIs(uri, "funcaptcha.com") ||
        HostIs(uri, "recaptcha.net") ||
        uri.Host.Equals("challenges.cloudflare.com", StringComparison.OrdinalIgnoreCase);
}
