using Microsoft.Web.WebView2.Core;

namespace ExoLauncher.Services;

internal static class MusicEngineDiet
{
    internal static readonly TimeSpan SuspendDelay = TimeSpan.FromSeconds(15);
    internal static readonly TimeSpan AwayReleaseDelay = TimeSpan.FromSeconds(45);
    internal static readonly TimeSpan ReleaseDelay = TimeSpan.FromMinutes(15);
    internal static readonly TimeSpan DeferredRetryDelay = TimeSpan.FromSeconds(15);

    internal static bool SignInActive(bool hasWindow, bool requested, AppleSignInGate apple) =>
        hasWindow || requested || apple.InFlight;

    internal readonly record struct IdleWebView(bool Asleep, bool Audio, bool Popouts, bool SignIn);

    internal static async Task ReleaseWhenIdleAsync(Task roomLeft, MediaSessionService sessions,
        Func<IdleWebView?> probe, Action release, CancellationToken token,
        Func<TimeSpan, CancellationToken, Task>? delay = null)
    {
        delay ??= Task.Delay;
        var normal = delay(ReleaseDelay, token);
        if (!sessions.HasLoadedTrack && await Task.WhenAny(normal, roomLeft) == roomLeft)
            await Task.WhenAny(normal, delay(AwayReleaseDelay, token));
        else
            await normal;

        while (true)
        {
            if (!normal.IsCompleted && sessions.HasLoadedTrack) await normal;
            token.ThrowIfCancellationRequested();
            if (probe() is not { } view) return;
            var playing = sessions.Current is { Status: "playing" };
            if (CanRelease(true, view.Asleep, view.Audio, playing, view.Popouts, view.SignIn))
            {
                release();
                return;
            }
            if (!ShouldDeferIdleRetry(true, view.Audio, playing, view.Popouts, view.SignIn)) return;
            await delay(DeferredRetryDelay, token);
        }
    }

    internal static (int Width, int Height) HiddenWindowSize(string? service) =>
        service == "spotify" ? (1024, 720) : (320, 240);

    internal static bool ServiceMatchesSelection(string? selectedService, string? requestedService) =>
        MusicWebPolicy.IsService(requestedService)
        && (selectedService is null || string.Equals(selectedService, requestedService, StringComparison.Ordinal));

    internal static bool CanSuspend(
        bool hasHost,
        bool isPlayingAudio,
        bool isMediaSessionPlaying,
        bool hasPopouts,
        bool signInActive) =>
        hasHost && !isPlayingAudio && !isMediaSessionPlaying && !hasPopouts && !signInActive;

    internal static bool ShouldDeferIdleRetry(
        bool hasHost,
        bool isPlayingAudio,
        bool isMediaSessionPlaying,
        bool hasPopouts,
        bool signInActive) =>
        hasHost && !isPlayingAudio && (isMediaSessionPlaying || hasPopouts || signInActive);

    internal static bool CanRelease(
        bool hasHost,
        bool isAsleep,
        bool isPlayingAudio,
        bool isMediaSessionPlaying,
        bool hasPopouts,
        bool hasSignInWindow) =>
        hasHost && isAsleep && !isPlayingAudio && !isMediaSessionPlaying && !hasPopouts && !hasSignInWindow;

    internal static IReadOnlyList<(string Pattern, CoreWebView2WebResourceContext Context)> FilterPatternsForService(string service) =>
        MusicWebPolicy.ResourceDietFilterPatterns(service);

    internal static bool ShouldBlockResource(string service, string? uri, CoreWebView2WebResourceContext context, bool popup) =>
        MusicWebPolicy.ShouldBlockHiddenResource(service, uri, context, popup);
}
