using System.Text.Json;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// Ways coming back to a music page could fail, each silent until someone presses something:
/// - a read or press while the page is still loading gives up at once, so the room shows "not answering" over a player
///   that is two seconds from working (the idle release's first read);
/// - the wait for a page that can't come (another service chosen, the window closing) runs out its whole limit;
/// - a wait never ends, because the page never came or Exo is closing, and the call hangs;
/// - a page that doesn't answer holds the volume slider for seconds at a time, once per value it was dragged through;
/// - the write that never settles (Spotify's setVolume, while its player isn't up) comes back as a page that didn't answer.
/// </summary>
public sealed class MusicEngineReturnTests
{
    private static readonly CancellationToken None = CancellationToken.None;

    [Fact]
    public async Task APageStillLoadingIsWaitedFor()
    {
        var at = Environment.TickCount64;
        Assert.True(await MusicWebPolicy.WaitUntilAsync(() => Environment.TickCount64 - at > 250, () => false, TimeSpan.FromSeconds(5), None));
    }

    [Fact]
    public async Task APageThatCantComeEndsTheWaitAtOnce()
    {
        var at = Environment.TickCount64;
        Assert.False(await MusicWebPolicy.WaitUntilAsync(() => false, () => true, TimeSpan.FromMinutes(1), None));
        Assert.True(Environment.TickCount64 - at < 1000);
    }

    [Fact]
    public async Task TheWaitEndsAtItsLimitAndWhenExoCloses()
    {
        Assert.False(await MusicWebPolicy.WaitUntilAsync(() => false, () => false, TimeSpan.FromMilliseconds(250), None));
        using var closing = new CancellationTokenSource(TimeSpan.FromMilliseconds(250));
        Assert.False(await MusicWebPolicy.WaitUntilAsync(() => false, () => false, TimeSpan.FromMinutes(1), closing.Token));
    }

    [Fact]
    public async Task APageNoticedAsItGoesEndsTheWait()
    {
        var gone = false;
        var waiting = MusicWebPolicy.WaitUntilAsync(() => false, () => gone, TimeSpan.FromMinutes(1), None);
        await Task.Delay(150, TestContext.Current.CancellationToken);
        gone = true;
        Assert.False(await waiting.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));
    }

    [Fact]
    public async Task APageThatDoesntAnswerHoldsTheSliderASecondAtMost()
    {
        TimeSpan asked = default;
        using var volume = MusicAppVolume.ForWebPage("spotify", (_, timeout, _) =>
        {
            asked = timeout;
            return Task.FromException<JsonElement?>(new TimeoutException());
        }, () => true);

        Assert.Null(await volume.WriteAsync(0.5, TestContext.Current.CancellationToken));
        Assert.True(asked <= TimeSpan.FromSeconds(1), "A write may wait " + asked);
    }

    [Fact]
    public async Task AWriteAnswersWithTheLevelTheScriptGives()
    {
        string? sent = null;
        using var volume = MusicAppVolume.ForWebPage("spotify", (expression, _, _) =>
        {
            sent = expression;
            using var answer = JsonDocument.Parse("0.25");
            return Task.FromResult<JsonElement?>(answer.RootElement.Clone());
        }, () => true);

        Assert.Equal(0.25, await volume.WriteAsync(0.25, TestContext.Current.CancellationToken));
        Assert.EndsWith(".write(0.25)", sent);
    }

    /// The script runs in the page, so no test here can run it: what it must not wait on is pinned instead.
    [Fact]
    public void TheWriteDoesNotWaitOnTheApp()
    {
        Assert.DoesNotContain("await adapter.write", MusicAppVolume.Wrapper);
        Assert.Contains("Promise.resolve(adapter.write(h, c)).catch", MusicAppVolume.Wrapper);
    }

    [Fact]
    public void AppleMusicControlDoesNotAwaitMusicKitPromises()
    {
        var script = MusicNowPlaying.AppleMusicAdapterScript;
        Assert.DoesNotContain("return Promise.resolve(m.", script);
        Assert.Contains("Promise.resolve(m.play()).catch", script);
        Assert.Contains("Promise.resolve(m.pause()).catch", script);
        Assert.Contains("Promise.resolve(m.skipToNextItem()).catch", script);
        Assert.Contains("Promise.resolve(m.skipToPreviousItem()).catch", script);
        Assert.Contains("Promise.resolve(m.seekToTime(ms / 1000)).catch", script);
    }

    [Fact]
    public void AppleMusicNativeCachedExpressionsStaySmall()
    {
        var fullView = AppleMusicNative.View("player", null, null, 0, installed: false);
        var fastView = AppleMusicNative.View("player", null, null, 0, installed: true);
        var fullAct = AppleMusicNative.Act("shuffle", null, null, null, true, null, null, null, installed: false);
        var fastAct = AppleMusicNative.Act("shuffle", null, null, null, true, null, null, null, installed: true);

        Assert.True(fullView.Length > 45_000);
        Assert.True(fastView.Length < 200);
        Assert.Contains("window.__exoAppleMusic", fastView);
        Assert.Contains(AppleMusicNative.NeedInstallProperty, fastView);
        Assert.True(fullAct.Length > 45_000);
        Assert.True(fastAct.Length < 250);
        Assert.Contains("window.__exoAppleMusic", fastAct);
    }

    [Fact]
    public async Task AppleMusicNativeInvokeCachedUsesFastPathAndFallsBackOnMiss()
    {
        var calls = new List<string>();
        var installed = true;

        var okReply = await AppleMusicNative.InvokeCachedAsync(
            cached => AppleMusicNative.View("status", null, null, 0, cached),
            expr =>
            {
                calls.Add(expr);
                using var doc = JsonDocument.Parse("{\"ready\":true}");
                return Task.FromResult<JsonElement?>(doc.RootElement.Clone());
            },
            () => installed,
            v => installed = v);

        Assert.NotNull(okReply);
        Assert.Single(calls);
        Assert.True(calls[0].Length < 200);
        Assert.True(installed);

        calls.Clear();
        var fallbackReply = await AppleMusicNative.InvokeCachedAsync(
            cached => AppleMusicNative.View("player", null, null, 0, cached),
            expr =>
            {
                calls.Add(expr);
                var json = calls.Count == 1 ? "{\"" + AppleMusicNative.NeedInstallProperty + "\":true}" : "{\"shuffle\":false}";
                using var doc = JsonDocument.Parse(json);
                return Task.FromResult<JsonElement?>(doc.RootElement.Clone());
            },
            () => installed,
            v => installed = v);

        Assert.NotNull(fallbackReply);
        Assert.Equal(2, calls.Count);
        Assert.True(calls[0].Length < 200);
        Assert.True(calls[1].Length > 45_000);
        Assert.True(installed);

        calls.Clear();
        installed = false;
        var nullReply = await AppleMusicNative.InvokeCachedAsync(
            cached => AppleMusicNative.View("queue", null, null, 0, cached),
            expr =>
            {
                calls.Add(expr);
                return Task.FromResult<JsonElement?>(null);
            },
            () => installed,
            v => installed = v);

        Assert.Null(nullReply);
        Assert.Single(calls);
        Assert.True(calls[0].Length > 45_000);
        Assert.False(installed);
    }

    [Fact]
    public async Task MusicNowPlayingControlCachesPerNavigationAndFallsBackImmediately()
    {
        var sent = new List<string>();
        using var now = MusicNowPlaying.ForWebPage(
            "apple",
            (_, _, _) => Task.FromResult<JsonElement?>(null),
            () => true,
            control: (expr, _, _) =>
            {
                sent.Add(expr);
                using var doc = JsonDocument.Parse("true");
                return Task.FromResult<JsonElement?>(doc.RootElement.Clone());
            },
            preinstalled: false);

        Assert.True(await now.ControlAsync("pause", null));
        Assert.True(await now.ControlAsync("play", null));
        now.MarkNavigationStarting();
        Assert.True(await now.ControlAsync("next", null));
        Assert.True(await now.ControlAsync("seek", 12345));

        Assert.Equal(4, sent.Count);
        Assert.True(sent[0].Length > 5000);
        Assert.True(sent[1].Length < 200);
        Assert.True(sent[2].Length > 5000);
        Assert.True(sent[3].Length < 200);

        var fallbackSent = new List<string>();
        using var pre = MusicNowPlaying.ForWebPage(
            "apple",
            (_, _, _) => Task.FromResult<JsonElement?>(null),
            () => true,
            control: (expr, _, _) =>
            {
                fallbackSent.Add(expr);
                var json = fallbackSent.Count == 1 ? "\"" + MusicNowPlaying.NeedInstallSentinel + "\"" : "true";
                using var doc = JsonDocument.Parse(json);
                return Task.FromResult<JsonElement?>(doc.RootElement.Clone());
            },
            preinstalled: true);

        var sw = System.Diagnostics.Stopwatch.StartNew();
        Assert.True(await pre.ControlAsync("toggle", null));
        sw.Stop();
        Assert.Equal(2, fallbackSent.Count);
        Assert.True(fallbackSent[0].Length < 200);
        Assert.True(fallbackSent[1].Length > 5000);
        Assert.True(sw.ElapsedMilliseconds < 400);
    }

    [Fact]
    public async Task WaitAndPublishReadyWaitsUntilPlayerBootsAndPublishesOnce()
    {
        var probes = 0;
        var booted = false;
        var published = new List<(string Service, string State, string? Message)>();

        var result = await MusicEngineService.WaitAndPublishReadyAsync(
            "apple",
            () =>
            {
                probes++;
                var payload = probes < 3
                    ? "{\"signedIn\":false,\"ready\":false}"
                    : "{\"signedIn\":true,\"subscribed\":true,\"ready\":true}";
                using var doc = JsonDocument.Parse(payload);
                return Task.FromResult<JsonElement?>(doc.RootElement.Clone());
            },
            () => false,
            () => booted,
            _ => booted = true,
            (svc, state, msg) => published.Add((svc, state, msg)),
            TimeSpan.FromSeconds(5),
            TimeSpan.FromMilliseconds(15),
            TestContext.Current.CancellationToken);

        Assert.NotNull(result);
        Assert.True(booted);
        Assert.Equal(3, probes);
        Assert.Equal("running", result.Value.State);
        Assert.Single(published);
        Assert.Equal(("apple", "running", null), published[0]);

        var duplicate = await MusicEngineService.WaitAndPublishReadyAsync(
            "apple",
            () =>
            {
                probes++;
                using var doc = JsonDocument.Parse("{\"signedIn\":true,\"subscribed\":true,\"ready\":true}");
                return Task.FromResult<JsonElement?>(doc.RootElement.Clone());
            },
            () => false,
            () => booted,
            _ => booted = true,
            (svc, state, msg) => published.Add((svc, state, msg)),
            TimeSpan.FromSeconds(5),
            TimeSpan.FromMilliseconds(15),
            TestContext.Current.CancellationToken);

        Assert.Null(duplicate);
        Assert.Equal(3, probes);
        Assert.Single(published);
    }

    [Fact]
    public async Task WaitAndPublishReadyClassifiesSignedOutAndNotPremiumAndStopsWhenGone()
    {
        using var signedOutDoc = JsonDocument.Parse("{\"signedIn\":false,\"ready\":true}");
        var signedOut = MusicEngineService.ClassifyMusicStatus("apple", signedOutDoc.RootElement, null);
        Assert.NotNull(signedOut);
        Assert.Equal("signedOut", signedOut.Value.State);

        using var unsubDoc = JsonDocument.Parse("{\"signedIn\":true,\"subscribed\":false,\"ready\":true}");
        var notPremium = MusicEngineService.ClassifyMusicStatus("apple", unsubDoc.RootElement, null);
        Assert.NotNull(notPremium);
        Assert.Equal("notPremium", notPremium.Value.State);

        using var notReadyDoc = JsonDocument.Parse("{\"signedIn\":false,\"ready\":false}");
        Assert.Null(MusicEngineService.ClassifyMusicStatus("apple", notReadyDoc.RootElement, null));

        var published = 0;
        var gone = false;
        var probes = 0;
        var stopped = await MusicEngineService.WaitAndPublishReadyAsync(
            "apple",
            () =>
            {
                probes++;
                if (probes == 2) gone = true;
                using var doc = JsonDocument.Parse("{\"signedIn\":false,\"ready\":false}");
                return Task.FromResult<JsonElement?>(doc.RootElement.Clone());
            },
            () => gone,
            () => false,
            _ => { },
            (_, _, _) => published++,
            TimeSpan.FromSeconds(5),
            TimeSpan.FromMilliseconds(15),
            TestContext.Current.CancellationToken);

        Assert.Null(stopped);
        Assert.Equal(2, probes);
        Assert.Equal(0, published);
    }

    [Fact]
    public async Task SuspendedReadersSleepUntilThePlayerWakes()
    {
        var ct = TestContext.Current.CancellationToken;
        var asleep = true;
        var probes = 0;
        bool Paused()
        {
            Interlocked.Increment(ref probes);
            return Volatile.Read(ref asleep);
        }

        var song = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var slider = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var now = MusicNowPlaying.ForWebPage("spotify", (_, _, _) =>
        {
            song.TrySetResult();
            return Task.FromResult<JsonElement?>(null);
        }, Paused);
        using var volume = MusicAppVolume.ForWebPage("spotify", (_, _, _) =>
        {
            slider.TrySetResult();
            return Task.FromResult<JsonElement?>(null);
        }, Paused);

        now.Watch();
        volume.Watch();
        Assert.True(now.Frozen);
        Assert.Equal(2, probes);
        await Task.Delay(TimeSpan.FromMilliseconds(5500), ct);
        Assert.Equal(2, Volatile.Read(ref probes));
        Assert.False(song.Task.IsCompleted || slider.Task.IsCompleted);

        Volatile.Write(ref asleep, false);
        now.Wake();
        volume.Wake();
        await Task.WhenAll(song.Task, slider.Task).WaitAsync(TimeSpan.FromSeconds(2), ct);
        Assert.False(now.Frozen);
    }

    [Fact]
    public async Task MusicAppVolumeScriptInstallsSentinelAndReusesIt()
    {
        var sent = new List<string>();
        using var volume = MusicAppVolume.ForWebPage(
            "apple",
            (expr, _, _) =>
            {
                sent.Add(expr);
                using var doc = JsonDocument.Parse("0.5");
                return Task.FromResult<JsonElement?>(doc.RootElement.Clone());
            },
            () => false);

        var ct = TestContext.Current.CancellationToken;
        Assert.Equal(0.5, await volume.ReadAsync(ct));
        Assert.Equal(0.5, await volume.WriteAsync(0.5, ct));
        volume.MarkNavigationStarting();
        Assert.Equal(0.5, await volume.ReadAsync(ct));

        Assert.Equal(3, sent.Count);
        Assert.True(sent[0].Length > 1000);
        Assert.Contains("window.__exoVolume", sent[1]);
        Assert.True(sent[1].Length < 200);
        Assert.True(sent[2].Length > 1000);
    }

    [Fact]
    public void MusicInitRetryBackoffScalesAndCaps()
    {
        Assert.Equal(TimeSpan.Zero, MusicEngineService.InitRetryBackoff(0));
        Assert.Equal(TimeSpan.FromSeconds(2), MusicEngineService.InitRetryBackoff(1));
        Assert.Equal(TimeSpan.FromSeconds(5), MusicEngineService.InitRetryBackoff(2));
        Assert.Equal(TimeSpan.FromSeconds(15), MusicEngineService.InitRetryBackoff(3));
        Assert.Equal(TimeSpan.FromSeconds(60), MusicEngineService.InitRetryBackoff(4));
        Assert.Equal(TimeSpan.FromSeconds(60), MusicEngineService.InitRetryBackoff(20));
    }

    [Fact]
    public void AppleMusicNativeStartQueueEnsuresPlaybackAndPreservesStationIds()
    {
        var fullAct = AppleMusicNative.Act("play", "am:albums:1440935467", null, null, null, null, null, null, installed: false);
        Assert.Contains("function startQueue(m, q)", fullAct);
        Assert.Contains("Promise.resolve(m.setQueue(q)).catch", fullAct);
        Assert.Contains("return m.setQueue(loadOnly);", fullAct);
        Assert.Contains("Promise.resolve(m.play())", fullAct);
        Assert.Contains("if (p.type === 'stations') return startQueue(mk(), { station: p.id, startPlaying: true });", fullAct);
        Assert.True(AppleMusicNative.AdapterVersion >= 8);
    }
}
