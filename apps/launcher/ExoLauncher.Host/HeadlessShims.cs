global using ExoLauncher.Helpers;

using System.Diagnostics;
using System.Text.Json;
using System.Text.Json.Nodes;
using ExoLauncher.Models;
using ExoLauncher.Services;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml.Controls;
using Microsoft.Web.WebView2.Core;

namespace ExoLauncher
{
    public static class App
    {
        public static AppServices Services { get; } = new();
    }

    public static partial class MainWindow
    {
        internal static void ClearPageCard(WebView2 view) { }
        internal static void ShowPageError(WebView2 view, string cause, Action retry) { }
        internal static Task<bool> AskOverPage(WebView2 view, string question, string action) => Task.FromResult(false);
    }

    internal sealed class FpsOverlay : IDisposable
    {
        internal readonly record struct Line(int Fps, string? Items);
        internal readonly record struct Look(Line? Line, uint NextMs, IntPtr Screen = default);

        internal FpsOverlay(Func<Look> read, Func<string> position) { }

        internal void Refresh() { }

        internal static string PositionOf(string? raw) => raw?.Trim().ToLowerInvariant() switch
        {
            "top-left" or "topleft" => "top-left",
            "bottom-left" or "bottomleft" => "bottom-left",
            "bottom-right" or "bottomright" => "bottom-right",
            _ => "top-right",
        };

        public void Dispose() { }
    }

    internal static class AchievementBanner
    {
        internal static void Start(DispatcherQueue queue) { }
        internal static void Show(object unlock) { }
        internal static void Preview() { }
        internal static void Close() { }
    }
}

namespace ExoLauncher.Helpers
{
    public static class HangWatchdog
    {
        internal static readonly TimeSpan Threshold = TimeSpan.FromSeconds(5);
        internal static bool IsArmed => false;
        internal static bool PageBeatSeen => false;
        internal static void PageAttached() { }
        internal static void PageBeat() { }
        internal static void PageBeat(bool visible) { }
        internal static void PageVisible(bool visible) { }
        internal static void Refresh() { }
    }

    internal static class ReportSmokeHooks
    {
        internal static bool Enabled => false;
        internal static bool AllowSends => false;
        internal static string? HangKindOverride() => null;
        internal static void OnCrashReport(string kind, string reason) { }
        internal static void OnSubmitted(string kind, string reason, string source) { }
        internal static bool InterceptSend(string kind, string reason, string source) => false;
    }

    internal static class ExoConnectedTheme
    {
        internal static (int Width, int Height) AskedSize(CoreWebView2WindowFeatures features)
        {
            var width = features.HasSize && features.Width > 200 ? (int)Math.Min(features.Width, 1600) : 540;
            var height = features.HasSize && features.Height > 200 ? (int)Math.Min(features.Height, 1000) : 720;
            return (width, height);
        }
    }
}

namespace ExoLauncher.Services.DiscordClient
{
    internal enum NotifyRoute { None, Sound, InApp, Windows }

    internal static class DiscordNotifier
    {
        internal static event Action<string?, string, string?, string?>? Opened;
        internal static event Action? AppOpened;

        internal static NotifyRoute Route(bool exoInFront, string? viewing, string channelId, bool gameQuiet, bool streamerQuiet, bool desktop) =>
            exoInFront && viewing == channelId ? NotifyRoute.None
            : gameQuiet ? NotifyRoute.None
            : streamerQuiet || !desktop ? NotifyRoute.Sound
            : exoInFront ? NotifyRoute.InApp
            : NotifyRoute.Windows;

        internal static string? Where(string? place, string? server) =>
            place is null ? server : server is null ? place : place + " · " + server;

        internal static void ShowApp(string title, string body)
        {
            _ = AppOpened;
            AppLog.Debug($"Headless notice: {title} — {body}");
        }

        internal static void ShowCall(string title, string body, string channelId)
        {
            _ = Opened;
            AppLog.Debug($"Headless call notice ({channelId}): {title}");
        }

        internal static void Show(DiscordCache.Notification n) =>
            AppLog.Debug($"Headless Discord notice ({n.ChannelId}): {n.Author}");

        internal static void Clear(string channelId, string? messageId) { }
    }
}

namespace ExoLauncher.Services
{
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
            Func<WebView2, Task>? PageLoaded = null);

        private readonly Options _options;

        internal StoreAuthWindow(Options options) => _options = options;

        internal event Action? Closed;

        internal Task StartAsync()
        {
            AppLog.Warn($"{_options.LogName}: interactive WebView2 StoreAuthWindow is unavailable in headless host; use OS-native OAuth.");
            Closed?.Invoke();
            return Task.CompletedTask;
        }

        internal void Close() { }

        internal static bool HostIs(Uri uri, string suffix) =>
            uri.Host.Equals(suffix, StringComparison.OrdinalIgnoreCase) ||
            uri.Host.EndsWith("." + suffix, StringComparison.OrdinalIgnoreCase);

        internal static bool IsIdentityProvider(Uri uri) =>
            HostIs(uri, "google.com") || HostIs(uri, "accounts.google.com") ||
            HostIs(uri, "apple.com") || HostIs(uri, "appleid.apple.com") ||
            HostIs(uri, "microsoftonline.com") || HostIs(uri, "live.com") ||
            HostIs(uri, "xboxlive.com") || HostIs(uri, "steamcommunity.com") ||
            HostIs(uri, "playstation.com") || HostIs(uri, "nintendo.com") ||
            HostIs(uri, "facebook.com") || HostIs(uri, "hcaptcha.com") ||
            HostIs(uri, "arkoselabs.com") || HostIs(uri, "cloudflare.com");

        internal static string CleanUserAgent(string ua) => ua;

        internal static string Describe(string? url) =>
            Uri.TryCreate(url, UriKind.Absolute, out var uri) ? uri.Host : "(unknown)";
    }
}

namespace Microsoft.UI.Xaml
{
    public sealed class Application
    {
        public static Application Current { get; } = new();
        public void Exit() { }
    }
}

namespace Microsoft.UI.Xaml.Controls
{
    public sealed class WebView2
    {
        public CoreWebView2? CoreWebView2 => null;
        public Uri? Source { get; set; }
        public Task<string> ExecuteScriptAsync(string script) => Task.FromResult("null");
    }
}

namespace Microsoft.Windows.AppLifecycle
{
    public enum AppRestartFailureReason
    {
        RestartPending,
        NotInForeground,
        InvalidUser,
        Other,
    }

    public static class AppInstance
    {
        public static AppRestartFailureReason Restart(string arguments)
        {
            try
            {
                var exe = Environment.ProcessPath;
                if (string.IsNullOrWhiteSpace(exe)) return AppRestartFailureReason.Other;
                Process.Start(new ProcessStartInfo(exe, arguments) { UseShellExecute = false });
                return AppRestartFailureReason.RestartPending;
            }
            catch
            {
                return AppRestartFailureReason.Other;
            }
        }
    }
}
