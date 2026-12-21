using Microsoft.Web.WebView2.Core;
using Windows.Foundation;

namespace ExoLauncher.Helpers;

internal sealed class HiddenWebView : IDisposable
{
    private CoreWebView2Controller? _controller;
    private TypedEventHandler<CoreWebView2, CoreWebView2NewWindowRequestedEventArgs>? _onNewWindow;

    private HiddenWebView(
        CoreWebView2Controller controller,
        TypedEventHandler<CoreWebView2, CoreWebView2NewWindowRequestedEventArgs> onNewWindow)
    {
        _controller = controller;
        _onNewWindow = onNewWindow;
    }

    internal CoreWebView2 Core => (_controller ?? throw new ObjectDisposedException(nameof(HiddenWebView))).CoreWebView2;

    internal static async Task<HiddenWebView> CreateAsync(
        CoreWebView2Environment environment,
        nint owner,
        string guardLabel,
        CoreWebView2ControllerOptions? options = null)
    {
        var windowRef = CoreWebView2ControllerWindowReference.CreateFromWindowHandle((ulong)owner);
        var controller = options is not null
            ? await environment.CreateCoreWebView2ControllerAsync(windowRef, options)
            : await environment.CreateCoreWebView2ControllerAsync(windowRef);
        try
        {
            controller.IsVisible = false;
            var core = controller.CoreWebView2;
            WebViewEnvironmentLifetime.ApplyLowMemoryTarget(core);
            core.Settings.AreHostObjectsAllowed = false;
            core.Settings.IsWebMessageEnabled = false;
            core.Settings.AreDevToolsEnabled = false;
            core.Settings.AreDefaultScriptDialogsEnabled = false;
            core.Settings.IsStatusBarEnabled = false;
            TypedEventHandler<CoreWebView2, CoreWebView2NewWindowRequestedEventArgs> onNewWindow =
                (_, e) => UiGuard.Run(() => e.Handled = true);
            core.NewWindowRequested += onNewWindow;
            WebPageGuard.Attach(core, guardLabel);
            return new HiddenWebView(controller, onNewWindow);
        }
        catch
        {
            WebViewEnvironmentLifetime.CloseAndRelease(controller);
            throw;
        }
    }

    public void Dispose()
    {
        var controller = _controller;
        var onNewWindow = _onNewWindow;
        _controller = null;
        _onNewWindow = null;
        if (controller is null) return;
        try
        {
            if (onNewWindow is not null) controller.CoreWebView2.NewWindowRequested -= onNewWindow;
        }
        catch { }
        WebViewEnvironmentLifetime.CloseAndRelease(controller);
    }
}
