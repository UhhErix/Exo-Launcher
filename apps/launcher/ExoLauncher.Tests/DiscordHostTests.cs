using System.Diagnostics;
using System.Runtime.InteropServices;
using ExoLauncher.Models;
using ExoLauncher.Services;
using ExoLauncher.Services.DiscordHost;

namespace ExoLauncher.Tests;

[CollectionDefinition(nameof(DiscordDesktopCollection), DisableParallelization = true)]
public sealed class DiscordDesktopCollection;

[Collection(nameof(DiscordDesktopCollection))]
public sealed class DiscordHostTests
{
    private static GuestWindowInfo Window(string exe, string cls = "Zed::Window", int pid = 42) =>
        new((nint)0x1234, pid, cls, exe);

    [Fact]
    public void ACallNeedsSustainedDuplexAudioAndSurvivesOneDeviceHandoff()
    {
        var tracker = new DiscordCallTracker();
        var audio = new DiscordAudioSample(AudioBusyState.Active, true, true);
        var music = audio with { Capture = false };
        var unknown = new DiscordAudioSample(AudioBusyState.Unknown, false, false);
        tracker.Observe(music, 1000);
        tracker.Observe(music, 3000);
        tracker.Observe(audio with { Render = false }, 5000);
        tracker.Observe(audio, 7000);
        Assert.Equal(0, tracker.StartedMs);
        tracker.Observe(audio, 9000);
        Assert.Equal(7000, tracker.StartedMs);
        tracker.Observe(unknown, 11000);
        tracker.Observe(audio, 13000);
        Assert.Equal(7000, tracker.StartedMs);
        tracker.Observe(music, 15000);
        tracker.Observe(music, 17000);
        Assert.Equal(0, tracker.StartedMs);
        tracker.Observe(audio, 19000);
        tracker.Reset();
        tracker.Observe(audio, 21000);
        Assert.Equal(0, tracker.StartedMs);
    }

    [Fact]
    public void DiscoveryHostsTheRunningAppFirst()
    {
        var pick = DiscordGuestDiscovery.Decide(
            [Window(@"C:\Users\me\AppData\Local\Discord\phoenix-2.0.101321\Discord.exe")],
            localAppData: @"C:\Users\me\AppData\Local",
            chosenPath: null,
            fileExists: _ => true);
        Assert.NotNull(pick);
        Assert.Equal("running", pick!.Source);
        Assert.True(pick.IsRunning);
        Assert.Equal(42, pick.Pid);
    }

    [Fact]
    public void DiscoveryIgnoresAZedWindowThatIsNotDiscord()
    {
        var pick = DiscordGuestDiscovery.Decide(
            [Window(@"C:\Program Files\Zed\zed.exe")],
            localAppData: @"C:\Users\me\AppData\Local",
            chosenPath: null,
            fileExists: _ => false);
        Assert.Null(pick);
    }

    [Fact]
    public void DiscoveryTakesTheNewestPhoenixInstall()
    {
        var root = TempDir();
        try
        {
            var local = Path.Combine(root, "Local");
            var product = Path.Combine(local, "Discord");
            Directory.CreateDirectory(Path.Combine(product, "phoenix-2.0.9999"));
            Directory.CreateDirectory(Path.Combine(product, "phoenix-2.0.101321"));
            Directory.CreateDirectory(Path.Combine(product, "app-1.0.9200"));
            var newest = Path.Combine(product, "phoenix-2.0.101321", "Discord.exe");
            File.WriteAllText(newest, "");
            File.WriteAllText(Path.Combine(product, "phoenix-2.0.9999", "Discord.exe"), "");
            File.WriteAllText(Path.Combine(product, "Discord.exe"), "");
            var pick = DiscordGuestDiscovery.Decide([], local, null);
            Assert.NotNull(pick);
            Assert.Equal(newest, pick!.ExePath);
            Assert.Equal("install", pick.Source);
        }
        finally
        {
            DeletionGate.DeleteDirectory(root, recursive: true);
        }
    }

    [Fact]
    public void DiscoveryFallsBackToTheOlderClientAndThenTheStub()
    {
        var root = TempDir();
        try
        {
            var product = Path.Combine(root, "Discord");
            Directory.CreateDirectory(Path.Combine(product, "app-1.0.9200"));
            File.WriteAllText(Path.Combine(product, "app-1.0.9200", "Discord.exe"), "");
            var app = DiscordGuestDiscovery.InstalledExe(product);
            Assert.Equal(Path.Combine(product, "app-1.0.9200", "Discord.exe"), app);

            DeletionGate.DeleteDirectory(Path.Combine(product, "app-1.0.9200"), recursive: true);
            File.WriteAllText(Path.Combine(product, "Discord.exe"), "");
            Assert.Equal(Path.Combine(product, "Discord.exe"), DiscordGuestDiscovery.InstalledExe(product));
        }
        finally
        {
            DeletionGate.DeleteDirectory(root, recursive: true);
        }
    }

    [Fact]
    public void DiscoveryUsesTheChosenPathLast()
    {
        var pick = DiscordGuestDiscovery.Decide([], localAppData: null, chosenPath: @"D:\Discord\Discord.exe",
            fileExists: path => path == @"D:\Discord\Discord.exe");
        Assert.NotNull(pick);
        Assert.Equal("chosen", pick!.Source);

        var missing = DiscordGuestDiscovery.Decide([], null, @"D:\gone\Discord.exe", _ => false);
        Assert.Null(missing);
    }

    [Theory]
    [InlineData("2.0.101321", "2.0.99999")]
    [InlineData("2.1.1000", "2.0.101321")]
    [InlineData("3.0.1000", "2.1.1000")]
    [InlineData("3.0.1000", "2.999999.999999.999999")]
    [InlineData("2.0.1.1", "2.0.1.0")]
    public void VersionRankOrdersDiscordVersions(string newer, string older)
    {
        Assert.True(DiscordGuestDiscovery.VersionRank(newer) > DiscordGuestDiscovery.VersionRank(older),
            $"{newer} must rank above {older}");
    }

    [Fact]
    public void VersionRankDoesNotOverflowIntoTheNextPart()
    {
        Assert.True(DiscordGuestDiscovery.VersionRank("2.1.1000") > DiscordGuestDiscovery.VersionRank("2.0.101321"));
        Assert.True(DiscordGuestDiscovery.VersionRank("3.0.1000") > DiscordGuestDiscovery.VersionRank("2.0.101321"));
    }

    [Fact]
    public void PolicyNeverThrottlesInACall()
    {
        var policy = new DiscordHostPolicy();
        var now = 1000.0;
        for (var step = 0; step < 400; step++)
        {
            now += 0.5;
            var busy = step % 2 == 0;
            var shown = step % 3 == 0;
            var game = step % 5 == 0;
            policy.Step(shown, busy, game, now);
            if (busy)
                Assert.False(policy.Throttled, $"throttled in a call at step {step} (shown={shown} game={game})");
        }
    }

    [Fact]
    public void PolicyThrottlesAHiddenQuietGuestAfterAMinuteAndRestoresItAtOnce()
    {
        var policy = new DiscordHostPolicy();
        Assert.False(policy.Step(shown: false, busy: false, gameRunning: false, 0));
        Assert.False(policy.Step(false, false, false, 30));
        Assert.False(policy.Throttled);
        Assert.True(policy.Step(false, false, false, 61));
        Assert.True(policy.Throttled);

        Assert.True(policy.Step(true, false, false, 62));
        Assert.False(policy.Throttled);
        Assert.False(policy.Step(false, false, false, 63));
        Assert.False(policy.Throttled);
        Assert.True(policy.Step(false, false, false, 124));
        Assert.True(policy.Throttled);
        Assert.True(policy.Step(false, true, false, 125));
        Assert.False(policy.Throttled);
    }

    [Fact]
    public void PolicyThrottlesBehindAGameEvenWithTheTabOnScreen()
    {
        var policy = new DiscordHostPolicy();
        Assert.True(policy.Step(shown: true, busy: false, gameRunning: true, nowSeconds: 10));
        Assert.True(policy.Throttled);
        Assert.True(policy.Step(shown: true, busy: true, gameRunning: true, nowSeconds: 11));
        Assert.False(policy.Throttled);
        Assert.True(policy.Step(shown: true, busy: false, gameRunning: true, nowSeconds: 12));
        Assert.True(policy.Throttled);
        Assert.True(policy.Step(shown: true, busy: false, gameRunning: false, nowSeconds: 13));
        Assert.False(policy.Throttled);
    }

    [Fact]
    public void TheHostingChoicesSurviveASaveAndAFreshLoad()
    {
        var prior = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
        var dir = TempDir();
        try
        {
            Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, dir);
            var service = new SettingsService();
            service.Load();
            service.SetDiscordHost(false, "child", @"D:\Discord\Discord.exe");

            var current = service.Current;
            Assert.False(current.DiscordHostEnabled);
            Assert.Equal("child", current.DiscordHostMode);
            Assert.Equal(@"D:\Discord\Discord.exe", current.DiscordHostAppPath);

            var reloaded = new SettingsService();
            reloaded.Load();
            Assert.False(reloaded.Current.DiscordHostEnabled);
            Assert.Equal("child", reloaded.Current.DiscordHostMode);
            Assert.Equal(@"D:\Discord\Discord.exe", reloaded.Current.DiscordHostAppPath);
            Assert.Contains("discordHostAppPath", File.ReadAllText(PathHelper.SettingsPath));
        }
        finally
        {
            Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, prior);
            try { DeletionGate.DeleteDirectory(dir, recursive: true); } catch {}
        }
    }

    [Fact]
    public void ADisabledHostingOptOutIsHonouredAtStart()
    {
        var enabled = false;
        using var service = new DiscordHostService(() => new AppSettings
        {
            DiscordHostEnabled = enabled,
            DiscordHostMode = "overlay",
        });
        service.Start();
        Assert.True(StandIn.WaitFor(() => service.Status.Phase == "off", 4000), $"phase was {service.Status.Phase}");
        Assert.False(service.Status.Enabled);
        Assert.False(service.Status.Running);

        enabled = true;
        service.Refresh();
        Assert.True(StandIn.WaitFor(() => service.Status.Phase is "notInstalled" or "finding", 6000),
            $"the engine never ran after the feature was turned on: {service.Status.Phase}");
        Assert.True(service.Status.Enabled);
    }

    [Fact]
    public void GuestWindowStateComesBackExactlyAfterBothModes()
    {
        var guest = GuestWindow.CreateContainer();
        Assert.NotEqual(0, guest);
        var container = GuestWindow.CreateContainer();
        try
        {
            GuestWindow.SetWindowPos(guest, 0, 200, 150, 800, 600, 0);
            var saved = GuestWindow.Capture(guest);
            Assert.NotNull(saved);
            Assert.Equal(200, saved!.Left);
            Assert.Equal(800, saved.Right - saved.Left);

            foreach (var mode in new[] { DiscordEmbedMode.Overlay, DiscordEmbedMode.Child })
            {
                var place = GuestPlacement.For(300, 200, 1000, 700, 44);
                Assert.True(GuestWindow.Apply(guest, saved, mode, container, place, visible: true));

                var embedded = GuestWindow.Capture(guest);
                Assert.NotNull(embedded);
                Assert.Equal(0, embedded!.Style & GuestWindow.WsCaption);
                Assert.Equal(0, embedded.Style & GuestWindow.WsSysMenu);
                Assert.Equal(0, embedded.Style & GuestWindow.WsMaximizeBox);
                Assert.Equal(0, embedded.Style & GuestWindow.WsMinimizeBox);
                Assert.Equal(GuestWindow.WsExToolWindow, embedded.ExStyle & GuestWindow.WsExToolWindow);
                Assert.Equal(0, embedded.ExStyle & GuestWindow.WsExAppWindow);
                if (mode == DiscordEmbedMode.Child)
                {
                    Assert.Equal(container, embedded.Parent);
                    Assert.Equal(-place.CaptionRows, embedded.Top);
                    Assert.Equal(place.H, embedded.Bottom);
                }
                else
                {
                    Assert.Equal(place.GuestY, embedded.Top);
                    var box = default(GuestWindow.Rect);
                    Assert.NotEqual(0, GuestWindow.GetWindowRgnBox(guest, ref box));
                    Assert.Equal(place.CaptionRows, box.Top);
                }

                Assert.True(GuestWindow.Restore(guest, saved));
                var restored = GuestWindow.Capture(guest);
                Assert.NotNull(restored);
                Assert.Equal(saved.Style, restored!.Style);
                Assert.Equal(saved.ExStyle, restored.ExStyle);
                Assert.Equal(saved.Parent, restored.Parent);
                Assert.Equal(saved.Left, restored.Left);
                Assert.Equal(saved.Top, restored.Top);
                Assert.Equal(saved.Right, restored.Right);
                Assert.Equal(saved.Bottom, restored.Bottom);
            }
        }
        finally
        {
            _ = GuestWindow.DestroyWindow(container);
            _ = GuestWindow.DestroyWindow(guest);
        }
    }

    [Fact]
    public void RestorePutsTheGuestOwnerBackAndLeavesItsExtraBytesAlone()
    {
        var owner = ExtraWindow.Create(0, 0, 300, 200);
        var hwnd = ExtraWindow.Create(400, 200, 900, 600);
        try
        {
            Assert.NotEqual(0, owner);
            Assert.NotEqual(0, hwnd);
            var sentinel = (nint)0x5A5A_5A5A;
            GuestWindow.SetWindowLongPtrW(hwnd, 4, sentinel);
            GuestWindow.SetWindowLongPtrW(hwnd, GuestWindow.GwlpHwndParent, owner);
            Assert.Equal(owner, GuestWindow.GetWindow(hwnd, GuestWindow.GwOwner));

            var saved = GuestWindow.Capture(hwnd);
            Assert.NotNull(saved);
            GuestWindow.SetWindowLongPtrW(hwnd, GuestWindow.GwlpHwndParent, 0);
            Assert.True(GuestWindow.Apply(hwnd, saved!, DiscordEmbedMode.Overlay, 0,
                GuestPlacement.For(500, 300, 800, 500, 40), visible: true));
            Assert.True(GuestWindow.Restore(hwnd, saved!));

            Assert.Equal(owner, GuestWindow.GetWindow(hwnd, GuestWindow.GwOwner));
            Assert.Equal(sentinel, GuestWindow.GetWindowLongPtrW(hwnd, 4));
        }
        finally
        {
            _ = GuestWindow.DestroyWindow(hwnd);
            _ = GuestWindow.DestroyWindow(owner);
        }
    }

    [Fact]
    public void CaptionRowIsMeasuredFromTheWindowItself()
    {
        using var guest = StandIn.Start(titleBar: 44);
        var probe = default(CaptionProbe);
        var measured = StandIn.WaitFor(() =>
        {
            probe = GuestWindow.MeasureCaptionRow(guest.Hwnd);
            return probe.Rows > 0;
        });
        if (!measured)
        {
            var hits = string.Join(",", new[] { 0, 4, 8, 12, 16, 20, 24, 32, 40, 48, 56, 64 }
                .Select(i => GuestWindow.HitTestForTest(guest.Hwnd, i)));
            Assert.Fail($"caption rows measured 0; hits from the top: {hits}");
        }
        var strip = (int)Math.Round(44 * probe.Dpi / 96.0);
        Assert.InRange(probe.Rows, strip - 3, strip + 3);
        Assert.Equal(2, probe.HitAtTop);
        Assert.Contains(probe.HitAtButtons, new[] { 8, 9, 20 });
    }

    [Fact]
    public void AReplacingInterfaceGivesTheGuestBackThenCanHostItAgain()
    {
        using var guest = StandIn.Start(titleBar: 44);
        using var firstUi = MockExo.At(300, 200, 1000, 680);
        using var nextUi = MockExo.At(350, 250, 1000, 680);
        var original = GuestWindow.Capture(guest.Hwnd);
        Assert.NotNull(original);

        using var engine = new DiscordHostEngine(_ => { }, () => false, isolatedWindows: () =>
            [new(guest.Hwnd, guest.Process.Id, "Zed::Window", @"C:\fixture\Discord\phoenix-2.0.101321\Discord.exe")]);
        engine.Start();
        engine.Configure(new(true, DiscordEmbedMode.Overlay, null));
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready", 5000));
        engine.Present(350, 270, 900, 550, firstUi.Hwnd);
        Assert.True(StandIn.WaitFor(() => engine.Status.Shown, 3000));

        engine.UiRestarting();
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "notInstalled", 3000));
        var restored = GuestWindow.Capture(guest.Hwnd);
        Assert.NotNull(restored);
        Assert.Equal(original.Style, restored.Style);
        Assert.True(restored.Visible);

        engine.DiscoverOnEntry();
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready", 5000));
        Assert.Equal(guest.Hwnd, (nint)engine.Status.Hwnd);
        Assert.False(engine.Status.Shown);
        engine.Present(400, 320, 900, 550, nextUi.Hwnd);
        Assert.True(StandIn.WaitFor(() => engine.Status.Shown && GuestWindow.IsWindowVisible(guest.Hwnd), 3000));
    }
    private sealed class UiProcess : Process
    {
        internal void NotifyExit() => OnExited();
    }

    [Fact]
    public void LostUiExitCodeStillReturnsTheGuest()
    {
        using var ui = new UiProcess();
        var messages = new System.Collections.Concurrent.ConcurrentQueue<string>();
        using var engine = new DiscordHostEngine(messages.Enqueue, () => false);
        engine.Start();
        engine.WatchUiProcess(ui);
        engine.UiQuitting();
        ui.NotifyExit();
        Assert.Contains(messages, line => line.Contains("giving the guest back", StringComparison.Ordinal));
    }

    [Fact]
    public void HostedStandInFollowsTheTabAndSurvivesTheInterfaceDying()
    {
        using var guest = StandIn.Start(titleBar: 44);
        var before = GuestWindow.Capture(guest.Hwnd);
        Assert.NotNull(before);

        using var ui = StartInterface();
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        engine.Start();
        engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, null));
        engine.WatchUiProcess(ui);
        engine.HostExistingWindow(guest.Hwnd, guest.Process.Id);

        var window = StandIn.WaitFor(() => engine.Status.Phase == "ready", 5000);
        Assert.True(window, $"the engine never hosted the guest: {engine.Status.Phase}");

        engine.Present(400, 300, 1280, 720, 0);
        Assert.True(StandIn.WaitFor(() =>
        {
            var state = GuestWindow.Capture(guest.Hwnd);
            return state is not null && state.Right - state.Left == 1280 &&
                   state.Top == 300 - engine.Status.CaptionRows;
        }, 3000), "the guest never took the tab's rectangle");

        var hosted = GuestWindow.Capture(guest.Hwnd);
        Assert.NotNull(hosted);
        Assert.Equal(0, hosted!.Style & GuestWindow.WsCaption);
        Assert.Equal(0, hosted.Style & GuestWindow.WsMaximizeBox);

        ProcessTermination.Kill(ui);
        Assert.True(ui.WaitForExit(5000));
        Assert.True(StandIn.WaitFor(() =>
        {
            var state = GuestWindow.Capture(guest.Hwnd);
            return state is not null && state.Style == before!.Style && state.ExStyle == before.ExStyle &&
                   state.Left == before.Left && state.Top == before.Top;
        }, 8000), "the guest was not restored after the interface died");

        Assert.False(guest.Process.HasExited);
        var restored = GuestWindow.Capture(guest.Hwnd);
        Assert.Equal(before.Parent, restored!.Parent);
        Assert.True(restored.Visible);
    }

    [Fact]
    public void AnExoStartedGuestQuitsByMessageWhenExoExits()
    {
        var exe = StandIn.ExePath();
        var log = Path.Combine(Path.GetTempPath(), "exo-standin-quit-" + Guid.NewGuid().ToString("n") + ".log");
        Environment.SetEnvironmentVariable("EXO_DISCORD_STANDIN_LOG", log);
        try
        {
            using var engine = new DiscordHostEngine(_ => { }, () => false);
            engine.Start();
            engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, exe));
            Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready"),
                $"the engine never hosted what it launched: {engine.Status.Phase} {engine.Status.Message}");
            Assert.Equal("exo", engine.Status.Origin);
            var pid = engine.Status.Pid;
            Assert.NotEqual(0, pid);
            using var guestProcess = Process.GetProcessById(pid);
            using var exitHandle = OpenExitHandle(pid);

            engine.Present(300, 200, 1100, 700, 0);
            Assert.True(StandIn.WaitFor(() => GuestWindow.IsWindowVisible((nint)engine.Status.Hwnd)));

            var watch = Stopwatch.StartNew();
            engine.ExoExit();
            Assert.True(StandIn.WaitFor(() => guestProcess.HasExited), "the guest Exo started never quit");
            Assert.True(watch.ElapsedMilliseconds < 3000, $"took {watch.ElapsedMilliseconds}ms");
            Assert.True(StandIn.WaitFor(() => LogContains(log, "\"event\":\"close-hidden-to-tray\"") &&
                LogContains(log, "\"event\":\"exit\"")), $"the stand-in did not record close-to-tray and exit: {log}");
            Assert.True(GetExitCodeProcess(exitHandle, out var exitCode));
            Assert.Equal(0u, exitCode);
        }
        finally
        {
            Environment.SetEnvironmentVariable("EXO_DISCORD_STANDIN_LOG", null);
        }
    }

    [Fact]
    public void ACleanInterfaceExitQuitsTheGuestItStarted()
    {
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        engine.Start();
        engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, StandIn.ExePath()));
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready", 25000),
            $"the engine never hosted what it launched: {engine.Status.Phase} {engine.Status.Message}");
        Assert.Equal("exo", engine.Status.Origin);
        var pid = engine.Status.Pid;
        Assert.NotEqual(0, pid);
        using var guestProcess = Process.GetProcessById(pid);
        using var exitHandle = OpenExitHandle(pid);
        engine.Present(300, 200, 1100, 700, 0);
        Assert.True(StandIn.WaitFor(() => GuestWindow.IsWindowVisible((nint)engine.Status.Hwnd), 3000));

        using var ui = Process.Start(new ProcessStartInfo("cmd.exe", "/c ping -n 2 127.0.0.1 > nul")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
        })!;
        engine.WatchUiProcess(ui);
        engine.UiQuitting();
        Assert.True(ui.WaitForExit(10000));
        Assert.Equal(0, ui.ExitCode);

        Assert.True(guestProcess.WaitForExit(10000),
            "a clean interface quit (announced, exit code 0) must quit the Discord Exo started");
        Assert.True(GetExitCodeProcess(exitHandle, out var exitCode));
        Assert.Equal(0u, exitCode);
    }

    [Fact]
    public void AHiddenGuestRevealedDuringLaunchIsNeverQuitAndGoesBackHidden()
    {
        var home = TempDir();
        var existingExe = Path.Combine(home, "DiscordPreExisting.exe");
        File.Copy(StandIn.ExePath(), existingExe);
        using var user = StandIn.Start(titleBar: 44, exePath: existingExe);
        GuestWindow.ShowWindow(user.Hwnd, GuestWindow.SwHide);
        Assert.False(GuestWindow.IsWindowVisible(user.Hwnd));
        Process? launched = null;
        var messages = new System.Collections.Concurrent.ConcurrentQueue<string>();
        var standIn = Path.GetFullPath(StandIn.ExePath());
        using var engine = new DiscordHostEngine(message =>
        {
            messages.Enqueue(message);
            var match = System.Text.RegularExpressions.Regex.Match(message, @"\(pid ([0-9]+)\)$");
            if (match.Success && message.StartsWith("discord-host: started ", StringComparison.Ordinal))
                launched = Process.GetProcessById(int.Parse(match.Groups[1].Value));
        }, () => false, () => GuestWindow.VisibleTopLevel().Where(window => window.Pid == user.Process.Id).ToArray());
        Environment.SetEnvironmentVariable("EXO_DISCORD_STANDIN_DELAY_MS", "10000");
        try
        {
            engine.Start();
            engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, standIn));
            Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "starting", 3500));
            GuestWindow.ShowWindow(user.Hwnd, GuestWindow.SwShowNormal);
            Assert.True(StandIn.WaitFor(() => engine.Status.Pid == user.Process.Id, 12000),
                $"status={engine.Status} visible={GuestWindow.IsWindowVisible(user.Hwnd)} log={string.Join("\n", messages)}");
            Assert.Equal("user", engine.Status.Origin);
            engine.Present(300, 200, 1100, 700, 0);
            Assert.True(StandIn.WaitFor(() => GuestWindow.IsWindowVisible(user.Hwnd), 3500));
            engine.ExoExit();
            Assert.False(user.Process.HasExited);
            Assert.False(GuestWindow.IsWindowVisible(user.Hwnd));
            Assert.NotEqual(0, GuestWindow.Capture(user.Hwnd)!.Style & GuestWindow.WsCaption);
        }
        finally
        {
            engine.UiGone();
            if (launched is not null && !launched.HasExited &&
                string.Equals(launched.MainModule?.FileName, standIn, StringComparison.OrdinalIgnoreCase))
                ProcessTermination.Kill(launched);
            launched?.Dispose();
            Environment.SetEnvironmentVariable("EXO_DISCORD_STANDIN_DELAY_MS", null);
        }
    }

    [Fact]
    public void AnExoStartedPhoenixStartsHiddenInItsTrayAndQuitsWithExo()
    {
        var phoenix = Path.Combine(TempDir(), "phoenix-9.9.9");
        Directory.CreateDirectory(phoenix);
        var exe = Path.Combine(phoenix, "Discord.exe");
        File.Copy(StandIn.ExePath(), exe);
        var log = Path.Combine(Path.GetTempPath(), "exo-standin-hidden-" + Guid.NewGuid().ToString("n") + ".log");
        Environment.SetEnvironmentVariable("EXO_DISCORD_STANDIN_LOG", log);
        Process? launched = null;
        var shownBeforeHosting = 0;
        using var engine = new DiscordHostEngine(message =>
        {
            var match = System.Text.RegularExpressions.Regex.Match(message, @"\(pid ([0-9]+)\)$");
            if (match.Success && message.StartsWith("discord-host: started ", StringComparison.Ordinal))
                Volatile.Write(ref launched, Process.GetProcessById(int.Parse(match.Groups[1].Value)));
        }, () => false);
        try
        {
            engine.Start();
            engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, exe));
            Assert.True(StandIn.WaitFor(() =>
            {
                if (Volatile.Read(ref launched) is { } process &&
                    GuestWindow.TopLevelForPid(process.Id).Any(window => GuestWindow.IsWindowVisible(window.Hwnd)))
                    shownBeforeHosting++;
                return engine.Status.Phase == "ready";
            }), $"the engine never hosted what it launched: {engine.Status.Phase} {engine.Status.Message}");
            Assert.Equal(0, shownBeforeHosting);
            Assert.Equal("exo", engine.Status.Origin);
            Assert.True(LogContains(log, "\"event\":\"start-hidden\""), $"the stand-in was not started hidden: {log}");
            var pid = engine.Status.Pid;
            using var guestProcess = Process.GetProcessById(pid);
            using var exitHandle = OpenExitHandle(pid);

            engine.Present(300, 200, 1100, 700, 0);
            Assert.True(StandIn.WaitFor(() => GuestWindow.IsWindowVisible((nint)engine.Status.Hwnd), 3000));

            engine.ExoExit();
            Assert.True(StandIn.WaitFor(() => guestProcess.HasExited, 5000), "the Discord Exo started never quit");
            Assert.True(LogContains(log, "\"event\":\"setup-quit\",\"asked\":1"), $"Discord's own quit was not used: {log}");
            Assert.True(GetExitCodeProcess(exitHandle, out var exitCode));
            Assert.Equal(0u, exitCode);
        }
        finally
        {
            Environment.SetEnvironmentVariable("EXO_DISCORD_STANDIN_LOG", null);
            if (Volatile.Read(ref launched) is { HasExited: false } left)
                ProcessTermination.Kill(left);
            launched?.Dispose();
        }
    }

    [Fact]
    public void ADiscordHiddenInItsTrayIsHostedWithoutStartingAnother()
    {
        var existingExe = Path.Combine(TempDir(), "DiscordPreExisting.exe");
        File.Copy(StandIn.ExePath(), existingExe);
        using var user = StandIn.Start(titleBar: 44, exePath: existingExe);
        GuestWindow.ShowWindow(user.Hwnd, GuestWindow.SwHide);
        Assert.False(GuestWindow.IsWindowVisible(user.Hwnd));
        var before = GuestWindow.Capture(user.Hwnd);
        var messages = new System.Collections.Concurrent.ConcurrentQueue<string>();
        using var engine = new DiscordHostEngine(messages.Enqueue, () => false,
            () => GuestWindow.TopLevelForPid(user.Process.Id));
        engine.Start();
        engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, StandIn.ExePath()));
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready", 5000),
            $"status={engine.Status} log={string.Join("\n", messages)}");
        Assert.Equal(user.Process.Id, engine.Status.Pid);
        Assert.Equal("user", engine.Status.Origin);
        Assert.DoesNotContain(messages, message => message.StartsWith("discord-host: started ", StringComparison.Ordinal));
        Assert.False(GuestWindow.IsWindowVisible(user.Hwnd));

        engine.Present(300, 200, 1100, 700, 0);
        Assert.True(StandIn.WaitFor(() => GuestWindow.IsWindowVisible(user.Hwnd), 3500));
        engine.ExoExit();
        Assert.False(user.Process.HasExited);
        Assert.False(GuestWindow.IsWindowVisible(user.Hwnd));
        var after = GuestWindow.Capture(user.Hwnd);
        Assert.NotNull(after);
        Assert.NotEqual(0, after!.Style & GuestWindow.WsCaption);
        Assert.Equal(before!.Parent, after.Parent);
    }

    [Fact]
    public void AHiddenGuestWaitsOffEveryScreenAndGoesBackToItsOwnPlace()
    {
        using var user = StandIn.Start(titleBar: 44);
        GuestWindow.ShowWindow(user.Hwnd, GuestWindow.SwHide);
        var before = GuestWindow.Capture(user.Hwnd);
        Assert.NotNull(before);
        Assert.False(OffEveryScreen(user.Hwnd));
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        engine.Start();
        engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, null));
        engine.HostExistingWindow(user.Hwnd, user.Process.Id);
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready", 5000));
        Assert.True(StandIn.WaitFor(() => OffEveryScreen(user.Hwnd), 3000), "the hidden guest waited on a screen");

        engine.Present(300, 200, 1100, 700, 0);
        Assert.True(StandIn.WaitFor(() => GuestWindow.IsWindowVisible(user.Hwnd) && !OffEveryScreen(user.Hwnd), 3500));
        engine.Hide();
        Assert.True(StandIn.WaitFor(() => !GuestWindow.IsWindowVisible(user.Hwnd) && OffEveryScreen(user.Hwnd), 3000),
            "the guest hidden again waited on a screen");

        engine.ExoExit();
        Assert.False(GuestWindow.IsWindowVisible(user.Hwnd));
        Assert.True(StandIn.WaitFor(() => GuestWindow.GetWindowRect(user.Hwnd, out var back) &&
            (back.Left, back.Top, back.Right, back.Bottom) == (before!.Left, before.Top, before.Right, before.Bottom), 3000),
            "the guest did not go back to its own place");
    }

    private static bool OffEveryScreen(nint hwnd) =>
        GuestWindow.GetWindowRect(hwnd, out var rect) && MonitorFromRect(ref rect, 0) == 0;

    [DllImport("user32.dll")]
    private static extern nint MonitorFromRect(ref GuestWindow.Rect rect, uint flags);

    [Fact]
    public void TheDiscordExoStartedIsStillExosAfterExoRestarts()
    {
        var home = TempDir();
        var phoenix = Path.Combine(home, "phoenix-9.9.9");
        Directory.CreateDirectory(phoenix);
        var exe = Path.Combine(phoenix, "Discord.exe");
        File.Copy(StandIn.ExePath(), exe);
        var marker = Path.Combine(home, "discord-host-started.txt");
        Process? guest = null;
        try
        {
            int pid;
            using (var first = new DiscordHostEngine(_ => { }, () => false, ownedMarker: marker))
            {
                first.Start();
                first.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, exe));
                Assert.True(StandIn.WaitFor(() => first.Status.Phase == "ready"),
                    $"the first Exo never hosted what it launched: {first.Status.Phase} {first.Status.Message}");
                Assert.Equal("exo", first.Status.Origin);
                pid = first.Status.Pid;
                guest = Process.GetProcessById(pid);
                Assert.True(File.Exists(marker));
                first.UiGone();
            }
            Assert.False(guest.HasExited);
            Assert.DoesNotContain(GuestWindow.TopLevelForPid(pid), window => GuestWindow.IsWindowVisible(window.Hwnd));

            using var second = new DiscordHostEngine(_ => { }, () => false,
                () => GuestWindow.TopLevelForPid(pid), ownedMarker: marker);
            second.Start();
            second.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, exe));
            Assert.True(StandIn.WaitFor(() => second.Status.Phase == "ready", 5000),
                $"the next Exo did not host the Discord left behind: {second.Status.Phase} {second.Status.Message}");
            Assert.Equal(pid, second.Status.Pid);
            Assert.Equal("exo", second.Status.Origin);

            second.ExoExit();
            Assert.True(StandIn.WaitFor(() => guest.HasExited, 5000),
                "the Discord the earlier Exo started did not quit with this one");
            Assert.False(File.Exists(marker));
        }
        finally
        {
            if (guest is { HasExited: false })
                ProcessTermination.Kill(guest);
            guest?.Dispose();
        }
    }

    [Fact]
    public void AUserStartedGuestSurvivesACleanQuit()
    {
        using var guest = StandIn.Start(titleBar: 44, closeToTray: true);
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        engine.Start();
        engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, null));
        engine.HostExistingWindow(guest.Hwnd, guest.Process.Id);
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready", 5000));
        Assert.Equal("user", engine.Status.Origin);
        engine.Present(200, 200, 900, 600, 0);
        Assert.True(StandIn.WaitFor(() => GuestWindow.IsWindowVisible(guest.Hwnd), 3000));

        engine.UiQuitting();
        engine.ExoExit();
        Assert.False(guest.Process.HasExited);
        var state = GuestWindow.Capture(guest.Hwnd);
        Assert.NotNull(state);
        Assert.Equal(GuestWindow.WsExAppWindow, state!.ExStyle & GuestWindow.WsExAppWindow);
        Assert.Equal(0, state.ExStyle & GuestWindow.WsExToolWindow);
        Assert.NotEqual(0, state.Style & GuestWindow.WsCaption);
    }

    [Fact]
    public void ACrashGivesTheGuestBackBeforeExoEndingReturns()
    {
        using var guest = StandIn.Start(titleBar: 44);
        var before = GuestWindow.Capture(guest.Hwnd);
        Assert.NotNull(before);
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        engine.Start();
        engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, null));
        engine.HostExistingWindow(guest.Hwnd, guest.Process.Id);
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready", 5000));
        var ui = GuestWindow.CreateContainer();
        GuestWindow.SetWindowPos(ui, 0, 300, 200, 1280, 720, 0);
        _ = GuestWindow.ShowWindow(ui, GuestWindow.SwShowNormal);
        engine.Present(340, 260, 1200, 640, ui);
        Assert.True(StandIn.WaitFor(() => GuestWindow.IsWindowVisible(guest.Hwnd), 3000));

        engine.UiGone();

        var restored = GuestWindow.Capture(guest.Hwnd);
        Assert.True(restored!.Style == before!.Style && restored.Left == before.Left && restored.Top == before.Top,
            $"not restored when ExoEnding returned: {restored.Style:X8}/{restored.Left},{restored.Top}");
        Assert.True(restored.Visible);
        engine.Present(600, 500, 800, 600, ui);
        Thread.Sleep(400);
        var after = GuestWindow.Capture(guest.Hwnd);
        Assert.Equal(before.Left, after!.Left);
        Assert.Equal(before.Top, after.Top);
        Assert.False(guest.Process.HasExited);
        _ = GuestWindow.DestroyWindow(ui);
    }

    [Fact]
    public void AnInitiallyMaximizedGuestComesBackMaximized()
    {
        using var guest = StandIn.Start(titleBar: 44, maximized: true);
        var before = GuestWindow.Capture(guest.Hwnd);
        Assert.NotNull(before);
        Assert.Equal(GuestWindow.SwShowMaximized, before!.ShowCmd);
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        engine.Start();
        engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, null));
        engine.HostExistingWindow(guest.Hwnd, guest.Process.Id);
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready", 5000));
        engine.Present(300, 200, 1000, 700, 0);
        Assert.True(StandIn.WaitFor(() => GuestWindow.IsWindowVisible(guest.Hwnd), 3000));
        Assert.True(StandIn.WaitFor(() => !GuestWindow.IsZoomed(guest.Hwnd), 3000),
            "a maximized guest must be un-zoomed to be hosted in the tab");

        engine.UiGone();
        Assert.True(GuestWindow.IsZoomed(guest.Hwnd), "the maximized window did not come back maximized");
        var after = GuestWindow.Capture(guest.Hwnd);
        Assert.Equal(before.Left, after!.Left);
        Assert.Equal(before.Top, after.Top);
        Assert.Equal(before.Right, after.Right);
        Assert.Equal(before.Bottom, after.Bottom);
    }

    [Fact]
    public void AGuestTheUserQuitStaysQuitUntilTheButton()
    {
        var guest = StandIn.Start(titleBar: 44);
        var pid = guest.Process.Id;
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        engine.Start();
        engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, null));
        engine.HostExistingWindow(guest.Hwnd, pid);
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready", 5000));
        engine.Present(300, 200, 1000, 700, 0);

        ProcessTermination.Kill(guest.Process);
        Assert.True(guest.Process.WaitForExit(5000));
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "guestQuit", 5000));

        engine.Present(320, 220, 980, 680, 0);
        Thread.Sleep(600);
        Assert.Equal("guestQuit", engine.Status.Phase);
        Assert.False(engine.Status.Running);
        guest.Dispose();
    }

    [Fact]
    public void CleanUiQuitTellsACleanExitFromACrash()
    {
        Assert.True(DiscordHostService.CleanUiQuit(announced: true, exitCode: 0));
        Assert.False(DiscordHostService.CleanUiQuit(announced: false, exitCode: 0));
        Assert.False(DiscordHostService.CleanUiQuit(announced: true, exitCode: 3));
        Assert.False(DiscordHostService.CleanUiQuit(announced: false, exitCode: null));
        Assert.False(DiscordHostService.CleanUiQuit(announced: true, exitCode: null));
    }

    [Fact]
    public void TheGuestSitsDirectlyAboveExoAndFollowsItsMoves()
    {
        using var guest = StandIn.Start(titleBar: 44);
        using var ui = MockExo.At(300, 200, 1280, 720);
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        engine.Start();
        engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, null));
        engine.HostExistingWindow(guest.Hwnd, guest.Process.Id);
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready"));
        engine.Present(340, 260, 1200, 640, ui.Hwnd);

        Assert.True(StandIn.WaitFor(() => GuestWindow.IsWindowVisible(guest.Hwnd)));
        Assert.False(GuestWindow.IsTopmost(ui.Hwnd));
        Assert.True(StandIn.WaitFor(() => GuestWindow.GetWindow(ui.Hwnd, GuestWindow.GwHwndPrev) == guest.Hwnd),
            "the guest is not directly above Exo: Exo would cover it and take its clicks");

        var middle = new GuestWindow.Point { X = 340 + 600, Y = 260 + 320 };
        Assert.True(StandIn.WaitFor(() => GuestWindow.WindowFromPoint(middle) == guest.Hwnd),
            "a click in the middle of the tab does not land on the guest");

        GuestWindow.SetWindowPos(ui.Hwnd, 0, 450, 290, 1280, 720, GuestWindow.SwpNoActivate);
        var captionRows = engine.Status.CaptionRows;
        Assert.True(StandIn.WaitFor(() =>
        {
            var state = GuestWindow.Capture(guest.Hwnd);
            return state is not null && state.Left == 490 && state.Top == 350 - captionRows &&
                   GuestWindow.GetWindow(ui.Hwnd, GuestWindow.GwHwndPrev) == guest.Hwnd;
        }), "the guest did not follow Exo's move and return to the Z-order slot above it");

        using var unrelated = MockExo.At(5, 5, 360, 220, activatable: true);
        var unrelatedTitle = new GuestWindow.Point { X = 70, Y = 65 };
        ClickAt(unrelatedTitle, unrelated.Hwnd);
        Assert.True(StandIn.WaitFor(() => GuestWindow.GetForegroundWindow() == unrelated.Hwnd));
        GuestWindow.SetWindowPos(unrelated.Hwnd, GuestWindow.HwndTop, 820, 450, 360, 220,
            GuestWindow.SwpNoActivate);
        Assert.True(StandIn.WaitFor(() => GuestWindow.WindowFromPoint(middle) == unrelated.Hwnd),
            "the hosted guest obscured an unrelated foreground window");

        var exposed = new GuestWindow.Point { X = 680, Y = 540 };
        ClickAt(exposed, guest.Hwnd);
        Assert.True(StandIn.WaitFor(() =>
            GuestWindow.GetForegroundWindow() == guest.Hwnd &&
            GuestWindow.GetWindow(ui.Hwnd, GuestWindow.GwHwndPrev) == guest.Hwnd &&
            GuestWindow.WindowFromPoint(middle) == guest.Hwnd),
            "the activated guest did not return to its slot above Exo");

        GuestWindow.SetWindowPos(ui.Hwnd, GuestWindow.HwndTop, 0, 0, 0, 0,
            GuestWindow.SwpNoMove | GuestWindow.SwpNoSize | GuestWindow.SwpNoActivate);
        Assert.True(StandIn.WaitFor(() =>
            GuestWindow.GetWindow(ui.Hwnd, GuestWindow.GwHwndPrev) == guest.Hwnd &&
            GuestWindow.WindowFromPoint(middle) == guest.Hwnd),
            "raising Exo again did not bring back the guest without moving it above other apps");

        using var topmost = MockExo.At(5, 5, 130, 100, topmost: true);
        ClickAt(exposed, guest.Hwnd);
        Assert.True(StandIn.WaitFor(() => GuestWindow.GetForegroundWindow() == guest.Hwnd));
        const uint zOnly = GuestWindow.SwpNoActivate | GuestWindow.SwpNoMove | GuestWindow.SwpNoSize;
        Assert.True(GuestWindow.SetWindowPos(guest.Hwnd, GuestWindow.HwndTopmost, 0, 0, 0, 0, zOnly));
        const int observeAcrossHostTicksMs = 660;
        var observation = Stopwatch.StartNew();
        Assert.True(StandIn.WaitFor(() =>
        {
            Assert.Equal(guest.Hwnd, GuestWindow.GetForegroundWindow());
            Assert.True(GuestWindow.IsTopmost(guest.Hwnd));
            Assert.True(GuestWindow.IsTopmost(topmost.Hwnd));
            Assert.False(GuestWindow.IsTopmost(ui.Hwnd));
            return observation.ElapsedMilliseconds >= observeAcrossHostTicksMs;
        }));
        engine.Hide();
        Assert.True(StandIn.WaitFor(() => !GuestWindow.IsWindowVisible(guest.Hwnd)));
        Assert.False(GuestWindow.IsTopmost(ui.Hwnd));
    }

    [Fact]
    public void ChildModeKeepsTheContainerAtTheTabAndTheGuestInsideIt()
    {
        using var guest = StandIn.Start(titleBar: 44);
        using var ui = MockExo.At(300, 200, 1280, 720);
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        engine.Start();
        engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Child, null));
        engine.HostExistingWindow(guest.Hwnd, guest.Process.Id);
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready", 8000),
            $"the engine never hosted the guest: {engine.Status.Phase} {engine.Status.Message}");
        Assert.Equal("child", engine.Status.Mode);
        engine.Present(400, 300, 1200, 640, ui.Hwnd);

        Assert.True(StandIn.WaitFor(() =>
        {
            var container = engine.ContainerHwnd;
            if (container == 0)
                return false;
            if (!GuestWindow.GetWindowRect(container, out var box))
                return false;
            return box.Left == 400 && box.Top == 300 && box.Right - box.Left == 1200 && box.Bottom - box.Top == 640;
        }, 8000), "the container is not the tab's content rectangle");
        var containerHwnd = engine.ContainerHwnd;
        var captionRows = engine.Status.CaptionRows;
        Assert.True(StandIn.WaitFor(() =>
        {
            var state = GuestWindow.Capture(guest.Hwnd);
            return state is not null && state.Parent == containerHwnd &&
                   state.Left == 400 && state.Top == 300 - captionRows &&
                   state.Right - state.Left == 1200 && state.Bottom - state.Top == 640 + captionRows;
        }, 4000), "the guest is not the tab plus one caption row inside the container");

        _ = GuestWindow.GetWindowThreadProcessId(containerHwnd, out var containerPid);
        Assert.NotEqual((uint)Environment.ProcessId, containerPid);

        Thread.Sleep(400);
        Assert.True(GuestWindow.GetWindowRect(containerHwnd, out var again));
        Assert.Equal(400, again.Left);
        Assert.Equal(300, again.Top);
        var settled = GuestWindow.Capture(guest.Hwnd);
        Assert.Equal(300 - captionRows, settled!.Top);

        GuestWindow.SetWindowPos(ui.Hwnd, 0, 400, 350, 1280, 720, GuestWindow.SwpNoActivate);
        Assert.True(StandIn.WaitFor(() =>
        {
            if (!GuestWindow.GetWindowRect(containerHwnd, out var box))
                return false;
            var state = GuestWindow.Capture(guest.Hwnd);
            return box.Left == 500 && box.Top == 450 && state is not null && state.Top == 450 - captionRows;
        }, 4000), "the container did not follow Exo");
        Assert.False(GuestWindow.IsTopmost(ui.Hwnd));
    }

    [Fact]
    public void TheGuestHidesWithExoAndComesBackWithIt()
    {
        using var guest = StandIn.Start(titleBar: 44);
        using var ui = MockExo.At(300, 200, 1280, 720);
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        engine.Start();
        engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, null));
        engine.HostExistingWindow(guest.Hwnd, guest.Process.Id);
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready", 5000));
        engine.Present(340, 260, 1200, 640, ui.Hwnd);
        Assert.True(StandIn.WaitFor(() => GuestWindow.IsWindowVisible(guest.Hwnd), 3000));

        _ = GuestWindow.ShowWindow(ui.Hwnd, GuestWindow.SwHide);
        Assert.True(StandIn.WaitFor(() => !GuestWindow.IsWindowVisible(guest.Hwnd), 4000),
            "the guest stayed on the desktop with Exo hidden in the tray");

        _ = GuestWindow.ShowWindow(ui.Hwnd, GuestWindow.SwShowNormal);
        Assert.True(StandIn.WaitFor(() => GuestWindow.IsWindowVisible(guest.Hwnd), 4000),
            "the guest did not come back with Exo");
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ADeadHostLeavesTheGuestRestoredAndUnthrottled(bool childMode)
    {
        using var guest = StandIn.Start(titleBar: 44);
        var before = GuestWindow.Capture(guest.Hwnd);
        Assert.NotNull(before);
        using var host = Process.Start(new ProcessStartInfo("cmd.exe", "/c ping -n 120 127.0.0.1 > nul")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
        })!;
        var statePath = Path.Combine(Path.GetTempPath(), "exo-custodian-test-" + Guid.NewGuid().ToString("n") + ".json");
        Assert.True(GuestWindow.TryProcessIdentity(guest.Process.Id, out var identity));
        var state = new DiscordHostEngine.CustodianState(before!, guest.Hwnd, identity, [identity]);
        File.WriteAllText(statePath, System.Text.Json.JsonSerializer.Serialize(state));
        var custodian = DiscordCustodian.Start(statePath, host.Id);
        try
        {
            var container = DiscordCustodian.WaitForContainer(statePath, 15000);
            nint surface = 0;
            if (childMode)
            {
                Assert.NotEqual(0, container);
                _ = GuestWindow.GetWindowThreadProcessId(container, out var containerPid);
                Assert.NotEqual((uint)Environment.ProcessId, containerPid);
                var hosted = StandIn.WaitFor(() => GuestWindow.Apply(guest.Hwnd, before!, DiscordEmbedMode.Child, container,
                    GuestPlacement.For(400, 300, 1200, 640, 44), visible: true), 3000);
                Assert.True(hosted,
                    $"the guest refused the custodian's container (hostEnded={host.HasExited} " +
                    $"custodianEnded={custodian.HasExited}) {DiscordCustodian.Log(statePath)}");
                surface = container;
            }
            else
            {
                Assert.True(GuestWindow.Apply(guest.Hwnd, before!, DiscordEmbedMode.Overlay, 0,
                    GuestPlacement.For(400, 300, 1200, 640, 44), visible: true));
            }
            Assert.True(GuestWindow.SetProcessThrottled(identity, true));
            Assert.True(StandIn.WaitFor(() => GuestWindow.QueryThrottle(guest.Process.Id).EcoQos, 3000),
                "the guest was not throttled first");
            ProcessTermination.Kill(host);
            Assert.True(host.WaitForExit(5000));
            Assert.True(custodian.WaitForExit(20000), DiscordCustodian.Log(statePath));

            Assert.True(StandIn.WaitFor(() =>
            {
                var now = GuestWindow.Capture(guest.Hwnd);
                return now is not null && now.Style == before!.Style && now.ExStyle == before.ExStyle &&
                       now.Left == before.Left && now.Top == before.Top && now.Parent == before.Parent;
            }, 20000), "the custodian never restored the guest after the host died");
            Assert.True(GuestWindow.IsWindow(guest.Hwnd));
            Assert.False(guest.Process.HasExited);
            var throttle = GuestWindow.QueryThrottle(guest.Process.Id);
            Assert.False(throttle.EcoQos, "the guest stayed in EcoQoS after the crash");
            Assert.Equal(0x0000_0020, throttle.Priority);
            if (surface != 0)
                Assert.False(GuestWindow.IsWindowVisible(surface), "the container outlived the restore");
        }
        finally
        {
            try { if (!custodian.HasExited) ProcessTermination.Kill(custodian); } catch {}
            custodian.Dispose();
            try { DeletionGate.DeleteFile(statePath); } catch {}
        }
    }

    [Fact]
    public void AnAudioChildSpawnedAfterAttachCountsAsACall()
    {
        var log = Path.Combine(Path.GetTempPath(), "exo-standin-audio-" + Guid.NewGuid().ToString("n") + ".log");
        using var guest = StandIn.Start(titleBar: 44, log: log);
        var engineLog = log + ".engine.log";
        using var engine = new DiscordHostEngine(message => File.AppendAllText(engineLog, message + Environment.NewLine), () => true);
        engine.Start();
        engine.Configure(new DiscordHostSettings(true, DiscordEmbedMode.Overlay, null));
        engine.HostExistingWindow(guest.Hwnd, guest.Process.Id);
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready", 5000));

        engine.Present(500, 300, 1100, 700, 0);
        engine.Hide();
        Assert.True(StandIn.WaitFor(() => !GuestWindow.IsWindowVisible(guest.Hwnd), 5000));
        Assert.True(StandIn.WaitFor(() => engine.Status.Throttled, 7000), File.Exists(engineLog) ? File.ReadAllText(engineLog) : engineLog);

        _ = GuestWindow.PostMessageW(guest.Hwnd, 0x8000 + 5, 0, 0);
        Assert.True(StandIn.WaitFor(() => LogContains(log + ".child.log", "\"event\":\"audio-only\",\"started\":true"), 30000),
            $"the WASAPI child never started: {log}.child.log");
        Assert.True(StandIn.WaitFor(() => engine.Status.Busy && engine.Status.Policy == "in a call" &&
            engine.Status.Pids?.Any(pid => pid != guest.Process.Id) == true, 5000),
            "a call started after attach was not seen: the guest would be throttled through it. " +
            $"pids={string.Join(",", engine.Status.Pids ?? [])} log={engineLog}");
        Assert.False(engine.Status.Throttled);
        Assert.True(StandIn.WaitFor(() => !GuestWindow.QueryThrottle(guest.Process.Id).EcoQos, 3000),
            "the guest is still in EcoQoS during the call");
        Assert.Equal(0x0000_0020, GuestWindow.QueryThrottle(guest.Process.Id).Priority);
        Assert.Contains($"cleared throttling for pid {guest.Process.Id}: in a call", File.ReadAllText(engineLog));
        Assert.True(StandIn.WaitFor(() => engine.Status.Policy != "in a call", 12000),
            "the host did not resample after the helper ended");
        Assert.True(StandIn.WaitFor(() => engine.Status.Throttled && GuestWindow.QueryThrottle(guest.Process.Id).EcoQos, 3000),
            File.ReadAllText(engineLog));
    }

    [Theory]
    [InlineData(unchecked((int)0x80070490), false)]
    [InlineData(unchecked((int)0x80070005), true)]
    public void AnIdleEndpointIsNotAnEnumerationFailure(int result, bool fails)
    {
        Exception? error = null;
        Assert.Empty(CoreAudioInterop.EnumerateSessions([new AudioManager(result)], ex => error = ex));
        Assert.Equal(fails, error is not null);
        if (fails)
            Assert.Equal(result, error!.HResult);
    }

    private sealed class AudioManager(int result) : CoreAudioInterop.IAudioSessionManager2
    {
        public int GetSessionEnumerator(out CoreAudioInterop.IAudioSessionEnumerator enumerator)
        {
            enumerator = null!;
            return result;
        }

        public int GetAudioSessionControl(nint grouping, uint flags, out CoreAudioInterop.IAudioSessionControl control) =>
            throw new NotSupportedException();
        public int GetSimpleAudioVolume(nint grouping, uint flags, out CoreAudioInterop.ISimpleAudioVolume volume) =>
            throw new NotSupportedException();
        public int RegisterSessionNotification(CoreAudioInterop.IAudioSessionNotification notification) =>
            throw new NotSupportedException();
        public int UnregisterSessionNotification(CoreAudioInterop.IAudioSessionNotification notification) =>
            throw new NotSupportedException();
        public int RegisterDuckNotification(string sessionId, nint notification) => throw new NotSupportedException();
        public int UnregisterDuckNotification(nint notification) => throw new NotSupportedException();
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ATopmostNeighbourDoesNotBuryTheGuest(bool child)
    {
        const int startupBeyondFormerSearchDeadlineMs = 4000;
        using var guest = StandIn.Start(titleBar: 40, startupDelayMilliseconds: startupBeyondFormerSearchDeadlineMs);
        using var ui = MockExo.At(300, 200, 1000, 680, activatable: true);
        using var topmost = MockExo.At(5, 5, 130, 100, topmost: true);
        const uint zOnly = GuestWindow.SwpNoActivate | GuestWindow.SwpNoMove | GuestWindow.SwpNoSize;
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        engine.Start();
        engine.Configure(new(true, child ? DiscordEmbedMode.Child : DiscordEmbedMode.Overlay, null));
        engine.HostExistingWindow(guest.Hwnd, guest.Process.Id);
        engine.Present(350, 260, 900, 570, ui.Hwnd);
        Assert.True(StandIn.WaitFor(() => engine.Status.Shown && (!child || engine.ContainerHwnd != 0)));
        var surface = child ? engine.ContainerHwnd : guest.Hwnd;
        GuestWindow.SetWindowPos(ui.Hwnd, GuestWindow.HwndTop, 0, 0, 0, 0, zOnly);
        var titleBar = new GuestWindow.Point { X = 600, Y = 215 };
        ClickAt(titleBar, ui.Hwnd);
        var inTab = new GuestWindow.Point { X = 600, Y = 500 };
        Assert.True(StandIn.WaitFor(() =>
            GuestWindow.GetForegroundWindow() == ui.Hwnd &&
            GuestWindow.GetWindow(ui.Hwnd, GuestWindow.GwHwndPrev) == surface &&
            !GuestWindow.IsTopmost(surface) && !GuestWindow.IsTopmost(ui.Hwnd) &&
            GuestWindow.WindowFromPoint(inTab) == guest.Hwnd),
            $"surface={surface} aboveExo={GuestWindow.GetWindow(ui.Hwnd, GuestWindow.GwHwndPrev)} " +
            $"topmost={topmost.Hwnd} fg={GuestWindow.GetForegroundWindow()}");
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void TheSurfaceFollowsATopmostExoAndRestoresItsOriginalBand(bool child)
    {
        using var guest = StandIn.Start(titleBar: 40);
        using var ui = MockExo.At(300, 200, 1000, 680, activatable: true, topmost: true);
        Assert.True(GuestWindow.IsTopmost(ui.Hwnd));
        var titleBar = new GuestWindow.Point { X = 600, Y = 215 };
        ClickAt(titleBar, ui.Hwnd);
        Assert.True(StandIn.WaitFor(() => GuestWindow.GetForegroundWindow() == ui.Hwnd));
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        engine.Start();
        engine.Configure(new(true, child ? DiscordEmbedMode.Child : DiscordEmbedMode.Overlay, null));
        engine.HostExistingWindow(guest.Hwnd, guest.Process.Id);
        engine.Present(350, 260, 900, 570, ui.Hwnd);
        Assert.True(StandIn.WaitFor(() => engine.Status.Shown && (!child || engine.ContainerHwnd != 0)));
        var surface = child ? engine.ContainerHwnd : guest.Hwnd;
        Assert.True(StandIn.WaitFor(() => GuestWindow.IsTopmost(surface) &&
            GuestWindow.GetWindow(ui.Hwnd, GuestWindow.GwHwndPrev) == surface),
            $"exo={ui.Hwnd}/{GuestWindow.IsTopmost(ui.Hwnd)} surface={surface}/{GuestWindow.IsTopmost(surface)} " +
            $"aboveExo={GuestWindow.GetWindow(ui.Hwnd, GuestWindow.GwHwndPrev)} fg={GuestWindow.GetForegroundWindow()}");
        engine.UiGone();
        Assert.True(GuestWindow.IsTopmost(ui.Hwnd));
        Assert.True(StandIn.WaitFor(() => !GuestWindow.IsTopmost(guest.Hwnd)));
    }

    [Theory]
    [InlineData(false, 96)]
    [InlineData(false, 144)]
    [InlineData(false, 240)]
    [InlineData(true, 96)]
    [InlineData(true, 144)]
    [InlineData(true, 240)]
    public void TheCaptionStaysOutOfTheTabAfterADpiChange(bool child, int dpi)
    {
        using var guest = StandIn.Start(titleBar: 40, resizeBorder: true);
        using var ui = MockExo.At(300, 200, 1000, 680);
        Assert.NotEqual(0, (int)GuestWindow.GetWindowLongPtrW(guest.Hwnd, GuestWindow.GwlStyle) & GuestWindow.WsThickFrame);
        guest.SetDpi(dpi);
        var expected = 40 * dpi / 96;
        Assert.True(StandIn.WaitFor(() => GuestWindow.MeasureCaptionRow(guest.Hwnd, dpi).Rows == expected),
            $"the stand-in never reported the {expected} caption rows at {dpi} dpi");

        using var engine = new DiscordHostEngine(_ => { }, () => false, windowDpi: StandIn.WindowDpi);
        engine.Start();
        engine.Configure(new(true, child ? DiscordEmbedMode.Child : DiscordEmbedMode.Overlay, null));
        engine.HostExistingWindow(guest.Hwnd, guest.Process.Id);
        engine.Present(350, 270, 900, 550, ui.Hwnd);
        AssertCrop(expected);
        guest.SetDpi(96);
        AssertCrop(40);
        guest.SetDpi(240);
        AssertCrop(100);

        void AssertCrop(int rows)
        {
            Assert.True(StandIn.WaitFor(() => engine.Status.Shown && engine.Status.CaptionRows == rows &&
                GuestWindow.GetWindowRect(guest.Hwnd, out var rect) && rect.Top == 270 - rows &&
                GuestWindow.WindowFromPoint(new GuestWindow.Point { X = 730, Y = 270 }) == guest.Hwnd &&
                ScreenPixel(360, 270) == 0x221f1e &&
                GuestWindow.WindowFromPoint(new GuestWindow.Point { X = 730, Y = 269 }) == ui.Hwnd &&
                GuestWindow.HitTestForTest(guest.Hwnd, rows) == GuestWindow.HtClient &&
                Enumerable.Range(270 - rows, rows).All(y => ScreenPixel(360, y) != 0xff00ffu), 60_000),
                $"caption={engine.Status.CaptionRows} expected={rows} child={child}");
        }
    }

    [Fact]
    public void AnUnmeasurableCaptionUsesTheScaledPhoenixCrop()
    {
        using var guest = StandIn.Start(titleBar: 0);
        guest.SetDpi(144);
        Assert.Equal(0, GuestWindow.MeasureCaptionRow(guest.Hwnd, 144).Rows);
        using var engine = new DiscordHostEngine(_ => { }, () => false, windowDpi: StandIn.WindowDpi);
        engine.Start();
        engine.Configure(new(true, DiscordEmbedMode.Overlay, null));
        engine.HostExistingWindow(guest.Hwnd, guest.Process.Id);
        engine.Present(350, 270, 900, 550, 0);
        Assert.True(StandIn.WaitFor(() => engine.Status.Shown && engine.Status.CaptionRows == 48 &&
            GuestWindow.GetWindowRect(guest.Hwnd, out var rect) && rect.Top == 222, 5000));
    }

    [Fact]
    public void AFailedDisarmMarkerDoesNotLetTheCustodianRestoreAReleasedWindowAgain()
    {
        var temp = TempDir();
        var oldTemp = Environment.GetEnvironmentVariable("TMP");
        try
        {
            Environment.SetEnvironmentVariable("TMP", temp);
            using var guest = StandIn.Start(titleBar: 40);
            using var ui = MockExo.At(300, 200, 1000, 680);
            var hwnd = guest.Hwnd;
            Assert.True(GuestWindow.GetWindowRect(hwnd, out var original));
            string? marker = null;
            using var engine = new DiscordHostEngine(_ => { }, () => false, isolatedWindows: () => [],
                writeDisarmMarker: path =>
                {
                    marker = path;
                    throw new IOException("fixture: no space for .done");
                });
            engine.Start();
            engine.Configure(new(true, DiscordEmbedMode.Child, null));
            engine.HostExistingWindow(hwnd, guest.Process.Id);
            engine.Present(350, 270, 900, 550, ui.Hwnd);
            Assert.True(StandIn.WaitFor(() => engine.Status.Shown && engine.ContainerHwnd != 0, 5000));
            GuestWindow.GetWindowThreadProcessId(engine.ContainerHwnd, out var custodianPid);
            using var custodian = Process.GetProcessById((int)custodianPid);
            try
            {
                engine.Configure(new(false, DiscordEmbedMode.Child, null));
                Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "off", 3500));
                Assert.NotNull(marker);
                Assert.Equal(temp, Path.GetDirectoryName(marker));
                Assert.EndsWith(".done", marker);
                Assert.True(custodian.WaitForExit(1000), "the disarm error left the custodian guarding the released guest");
                Assert.True(GuestWindow.GetWindowRect(hwnd, out var restored));
                Assert.Equal(original, restored);
                Assert.True(GuestWindow.SetWindowPos(hwnd, 0, 220, 170, 730, 470,
                    GuestWindow.SwpNoActivate | GuestWindow.SwpNoZOrder));
                Assert.True(GuestWindow.GetWindowRect(hwnd, out var moved));
                Assert.NotEqual(original, moved);
                engine.ExoExit();
                Assert.False(guest.Process.HasExited);
                Assert.True(GuestWindow.GetWindowRect(hwnd, out var afterExit));
                Assert.Equal(moved, afterExit);
            }
            finally
            {
                if (!custodian.HasExited)
                    ProcessTermination.Kill(custodian);
            }
        }
        finally
        {
            Environment.SetEnvironmentVariable("TMP", oldTemp);
            DeletionGate.DeleteDirectory(temp, recursive: true);
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void TabEntryRediscoversPhoenixWithoutShowingItBeforeBounds(bool failedToStart)
    {
        var searches = 0;
        var windows = Array.Empty<GuestWindowInfo>();
        using var ui = MockExo.At(300, 200, 1000, 680);
        var unusableApp = failedToStart ? Path.GetTempFileName() : null;
        try
        {
            using var engine = new DiscordHostEngine(_ => { }, () => false, isolatedWindows: () =>
            {
                Interlocked.Increment(ref searches);
                return Volatile.Read(ref windows);
            });
            var missingPhase = failedToStart ? "failed" : "notInstalled";
            engine.Start();
            engine.Configure(new(true, DiscordEmbedMode.Overlay, unusableApp));
            Assert.True(StandIn.WaitFor(() => engine.Status.Phase == missingPhase, 3000));
            engine.DiscoverOnEntry();
            Assert.True(StandIn.WaitFor(() => Volatile.Read(ref searches) == 2, 2000));
            engine.DiscoverOnEntry();
            Thread.Sleep(2100);
            Assert.Equal(2, Volatile.Read(ref searches));

            using var guest = StandIn.Start(titleBar: 40);
            Volatile.Write(ref windows, [new(guest.Hwnd, guest.Process.Id, "Zed::Window",
                @"C:\fixture\Discord\phoenix-2.0.101321\Discord.exe")]);
            engine.DiscoverOnEntry();
            Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready", 5000), engine.Status.Message);
            Assert.Equal(guest.Hwnd, (nint)engine.Status.Hwnd);
            Assert.False(engine.Status.Shown);
            Assert.False(GuestWindow.IsWindowVisible(guest.Hwnd));

            engine.Present(350, 270, 900, 550, ui.Hwnd);
            Assert.True(StandIn.WaitFor(() => engine.Status.Shown && GuestWindow.IsWindowVisible(guest.Hwnd), 3000));
        }
        finally
        {
            if (unusableApp is not null)
                DeletionGate.DeleteFile(unusableApp);
        }
    }

    [Fact]
    public void AnUnverifiedRestoreStopsTheCustodianAndAllowsAnotherGuest()
    {
        using var guest = StandIn.Start(titleBar: 40);
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        engine.Start();
        engine.Configure(new(true, DiscordEmbedMode.Child, null));
        engine.HostExistingWindow(guest.Hwnd, guest.Process.Id);
        engine.Present(350, 270, 900, 550, 0);
        Assert.True(StandIn.WaitFor(() => engine.Status.Shown && engine.ContainerHwnd != 0, 5000));
        GuestWindow.GetWindowThreadProcessId(engine.ContainerHwnd, out var custodianPid);
        using var custodian = Process.GetProcessById((int)custodianPid);
        _ = GuestWindow.PostMessageW(guest.Hwnd, 0x8000 + 7, 1, 0);
        Thread.Sleep(100);
        engine.Configure(new(false, DiscordEmbedMode.Child, null));
        Assert.True(custodian.WaitForExit(3500), "the failed restore left the custodian running");
        Assert.True(GuestWindow.GetWindowRect(guest.Hwnd, out var rect));
        Assert.NotEqual(120, rect.Left);
        using var replacement = StandIn.Start(titleBar: 40);
        engine.Configure(new(true, DiscordEmbedMode.Child, null));
        engine.HostExistingWindow(replacement.Hwnd, replacement.Process.Id);
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready" && engine.Status.Pid == replacement.Process.Id, 5000),
            engine.Status.Message);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ReleaseReturnsWithinItsDeadlineWithAHungGuest(bool uiLost)
    {
        var log = Path.Combine(TempDir(), "guest.log");
        using var guest = StandIn.Start(titleBar: 40, log: log);
        using var ui = MockExo.At(300, 200, 1000, 680);
        using var engine = new DiscordHostEngine(_ => { }, () => true);
        engine.Start();
        engine.Configure(new(true, DiscordEmbedMode.Child, null));
        engine.HostExistingWindow(guest.Hwnd, guest.Process.Id);
        engine.Present(350, 270, 900, 550, ui.Hwnd);
        Assert.True(StandIn.WaitFor(() => engine.Status.Shown && engine.Status.Throttled, 7000));
        var container = engine.ContainerHwnd;
        GuestWindow.GetWindowThreadProcessId(container, out var custodianPid);
        using var custodian = Process.GetProcessById((int)custodianPid);
        try
        {
            File.WriteAllText(Path.ChangeExtension(log, "hold"), "");
            engine.Present(360, 270, 880, 550, ui.Hwnd);
            Assert.True(StandIn.WaitFor(() => File.Exists(Path.ChangeExtension(log, "entered")), 3000));
            var watch = Stopwatch.StartNew();
            if (uiLost)
                engine.UiGone();
            else
                engine.ExoExit();
            Assert.True(watch.ElapsedMilliseconds < 3000, $"release blocked for {watch.Elapsed}");
            Assert.False(guest.Process.HasExited);
            Assert.False(custodian.HasExited);
            Assert.True(GuestWindow.IsWindow(container));
        }
        finally
        {
            File.WriteAllText(Path.ChangeExtension(log, "resume"), "");
            if (!custodian.HasExited)
                ProcessTermination.Kill(custodian);
        }
    }

    [Fact]
    public void AFailedSiblingPolicyWriteDoesNotKeepTheMainGuestThrottledDuringACall()
    {
        var log = Path.Combine(TempDir(), "guest.log");
        using var guest = StandIn.Start(titleBar: 40, log: log);
        var game = false;
        var blockedRestore = 0;
        var mainThrottled = false;
        var main = guest.Process.Id;
        var policyLog = new System.Collections.Concurrent.ConcurrentQueue<string>();
        using var engine = new DiscordHostEngine(policyLog.Enqueue, () => Volatile.Read(ref game),
            setProcessThrottled: (process, on) =>
            {
                if (process.Pid != main)
                    return GuestWindow.SetProcessThrottled(process, on);
                if (on)
                    mainThrottled = true;
                if (!on && mainThrottled && Interlocked.Increment(ref blockedRestore) == 1)
                    return false;
                return GuestWindow.SetProcessThrottled(process, on);
            });
        engine.Start();
        engine.Configure(new(true, DiscordEmbedMode.Overlay, null));
        engine.HostExistingWindow(guest.Hwnd, main);
        engine.Present(350, 270, 900, 550, 0);
        _ = GuestWindow.PostMessageW(guest.Hwnd, 0x8000 + 8, 0, 0);
        var childLog = log + ".child.log";
        var sibling = 0;
        Assert.True(StandIn.WaitFor(() =>
        {
            if (!File.Exists(childLog))
                return false;
            using var reader = new StreamReader(File.Open(childLog, FileMode.Open, FileAccess.Read, FileShare.ReadWrite));
            var line = reader.ReadLine();
            if (string.IsNullOrEmpty(line))
                return false;
            using var childInfo = System.Text.Json.JsonDocument.Parse(line);
            sibling = childInfo.RootElement.GetProperty("pid").GetInt32();
            return true;
        }, 5000));
        Assert.True(StandIn.WaitFor(() => engine.Status.Pids?.Contains(sibling) == true && !engine.Status.Busy, 7000),
            $"pids={string.Join(",", engine.Status.Pids ?? [])} sibling={sibling} policy={engine.Status.Policy}");
        var pids = engine.Status.Pids!;
        DenyPolicyWrites(sibling);
        Volatile.Write(ref game, true);
        Assert.True(StandIn.WaitFor(() => GuestWindow.QueryThrottle(main) == new ProcessThrottle(true, 0x4000), 3000));
        Assert.False(engine.Status.Throttled);
        _ = GuestWindow.PostMessageW(guest.Hwnd, 0x8000 + 2, 0, 0);
        Assert.True(StandIn.WaitFor(() => LogContains(log, "\"event\":\"busy\",\"busy\":true"), 30000),
            $"the main guest did not start WASAPI: {log}");
        Assert.True(StandIn.WaitFor(() => engine.Status.Policy == "in a call", 3500));
        Assert.True(StandIn.WaitFor(() => GuestWindow.QueryThrottle(main) == new ProcessThrottle(false, 0x20), 500));
        Assert.True(Volatile.Read(ref blockedRestore) >= 2);
        Assert.True(StandIn.WaitFor(() => policyLog.Contains($"discord-host: cleared throttling for pid {main}: in a call")));
        Assert.Equal(pids, engine.Status.Pids);
    }

    private static bool LogContains(string path, string text)
    {
        try
        {
            using var reader = new StreamReader(File.Open(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite));
            return reader.ReadToEnd().Contains(text, StringComparison.Ordinal);
        }
        catch (IOException)
        {
            return false;
        }
    }

    private static uint ScreenPixel(int x, int y)
    {
        var dc = GetDC(0);
        try { return GetPixel(dc, x, y); }
        finally { _ = ReleaseDC(0, dc); }
    }

    [DllImport("user32.dll")]
    private static extern nint GetDC(nint hwnd);

    [DllImport("user32.dll")]
    private static extern int ReleaseDC(nint hwnd, nint dc);

    [DllImport("gdi32.dll")]
    private static extern uint GetPixel(nint dc, int x, int y);

    internal static void ClickAt(GuestWindow.Point point, nint target)
    {
        Assert.True(StandIn.WaitFor(() => GuestWindow.WindowFromPoint(point) == target),
            $"Expected window {target} at ({point.X}, {point.Y}) before activation");
        Assert.True(SetCursorPos(point.X, point.Y));
        Assert.Equal(target, GuestWindow.WindowFromPoint(point));
        MouseEvent(2, 0, 0, 0, 0);
        MouseEvent(4, 0, 0, 0, 0);
    }

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetCursorPos(int x, int y);

    [DllImport("user32.dll", EntryPoint = "mouse_event")]
    private static extern void MouseEvent(uint flags, uint x, uint y, uint data, nuint extra);

    private static void DenyPolicyWrites(int pid)
    {
        const int writeDac = 0x40000;
        const int setInformation = 0x0200;
        using var process = new Microsoft.Win32.SafeHandles.SafeProcessHandle(
            GuestWindow.OpenProcess(writeDac, false, pid), ownsHandle: true);
        Assert.False(process.IsInvalid);
        Assert.True(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            "D:(D;;0x200;;;WD)(A;;GA;;;OW)(A;;GA;;;SY)", 1, out var descriptor, out _));
        try
        {
            Assert.True(SetKernelObjectSecurity(process, 4, descriptor));
        }
        finally
        {
            _ = LocalFree(descriptor);
        }
        using var denied = new Microsoft.Win32.SafeHandles.SafeProcessHandle(
            GuestWindow.OpenProcess(setInformation, false, pid), ownsHandle: true);
        Assert.True(denied.IsInvalid);
        Assert.True(GuestWindow.TryProcessIdentity(pid, out _));
    }

    [DllImport("advapi32.dll", CharSet = CharSet.Unicode, ExactSpelling = true, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool ConvertStringSecurityDescriptorToSecurityDescriptorW(
        string sddl, uint revision, out nint descriptor, out uint size);

    [DllImport("advapi32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetKernelObjectSecurity(
        Microsoft.Win32.SafeHandles.SafeProcessHandle process, uint securityInformation, nint descriptor);

    [DllImport("kernel32.dll")]
    private static extern nint LocalFree(nint memory);

    private static Microsoft.Win32.SafeHandles.SafeProcessHandle OpenExitHandle(int pid) =>
        new(GuestWindow.OpenProcess(0x101000, false, pid), ownsHandle: true);

    [DllImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetExitCodeProcess(Microsoft.Win32.SafeHandles.SafeProcessHandle process, out uint exitCode);

    private static string TempDir()
    {
        var dir = Path.Combine(Path.GetTempPath(), "exo-discord-test-" + Guid.NewGuid().ToString("n"));
        Directory.CreateDirectory(dir);
        return dir;
    }

    private static Process StartInterface() =>
        Process.Start(new ProcessStartInfo("cmd.exe", "/c ping -n 120 127.0.0.1 > nul")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
        })!;
}

internal sealed class MockExo : IDisposable
{
    private readonly Thread _thread;
    private readonly uint _threadId;

    private MockExo(Thread thread, uint threadId, nint hwnd) =>
        (_thread, _threadId, Hwnd) = (thread, threadId, hwnd);

    internal nint Hwnd { get; }

    internal static MockExo At(int x, int y, int w, int h, bool activatable = false, bool topmost = false)
    {
        using var ready = new ManualResetEventSlim(false);
        nint hwnd = 0;
        uint threadId = 0;
        var thread = new Thread(() =>
        {
            threadId = GuestWindow.GetCurrentThreadId();
            hwnd = GuestWindow.CreateContainer();
            if (hwnd != 0)
            {
                if (activatable)
                    GuestWindow.SetWindowLongPtrW(hwnd, GuestWindow.GwlExStyle, (nint)GuestWindow.WsExToolWindow);
                GuestWindow.SetWindowPos(hwnd, 0, x, y, w, h, 0);
                _ = GuestWindow.ShowWindow(hwnd, GuestWindow.SwShowNormal);
                if (topmost)
                    GuestWindow.SetWindowPos(hwnd, GuestWindow.HwndTopmost, 0, 0, 0, 0,
                        GuestWindow.SwpNoActivate | GuestWindow.SwpNoMove | GuestWindow.SwpNoSize);
            }
            ready.Set();
            if (hwnd == 0)
                return;
            while (GuestWindow.PumpMessage(hwnd, out _)) { }
            _ = GuestWindow.DestroyWindow(hwnd);
        }) { IsBackground = true };
        thread.Start();
        ready.Wait();
        if (hwnd == 0)
            throw new InvalidOperationException("could not make the stand-in Exo window");
        return new MockExo(thread, threadId, hwnd);
    }

    public void Dispose()
    {
        _ = GuestWindow.PostThreadMessageW(_threadId, GuestWindow.WmQuit, 0, 0);
        _thread.Join(TimeSpan.FromSeconds(1));
    }
}

internal static class DiscordCustodian
{
    internal static Process Start(string statePath, int hostPid)
    {
        var exe = Path.Combine(AppContext.BaseDirectory, "ExoLauncher.exe");
        Assert.True(File.Exists(exe), $"the custodian executable is not beside the tests: {exe}");
        var psi = new ProcessStartInfo(exe)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        psi.ArgumentList.Add("--discord-custodian");
        psi.ArgumentList.Add("--state");
        psi.ArgumentList.Add(statePath);
        psi.ArgumentList.Add("--host-pid");
        psi.ArgumentList.Add(hostPid.ToString());
        psi.ArgumentList.Add("--log");
        psi.ArgumentList.Add(statePath + ".log");
        return Process.Start(psi) ?? throw new InvalidOperationException("could not start the custodian");
    }

    internal static string Log(string statePath)
    {
        var path = statePath + ".log";
        try
        {
            return File.Exists(path) ? File.ReadAllText(path) : "(no custodian log)";
        }
        catch (IOException)
        {
            return "(custodian log busy)";
        }
    }

    internal static nint WaitForContainer(string statePath, int milliseconds)
    {
        var path = statePath + ".container";
        var watch = Stopwatch.StartNew();
        while (watch.ElapsedMilliseconds < milliseconds)
        {
            try
            {
                if (File.Exists(path))
                {
                    var text = File.ReadAllText(path).Trim();
                    if (long.TryParse(text, out var handle) && handle > 0 && GuestWindow.IsWindow((nint)handle))
                        return (nint)handle;
                }
            }
            catch (IOException)
            {
            }
            Thread.Sleep(50);
        }
        return 0;
    }
}

internal static class ExtraWindow
{
    private const string ClassName = "ExoTestExtraBytesWindow";
    private delegate nint WndProcSignature(nint hwnd, uint message, nint wparam, nint lparam);
    private static readonly WndProcSignature WindowProc = DefWindowProcW;
    private static readonly object Gate = new();
    private static bool _registered;

    internal static nint Create(int x, int y, int w, int h)
    {
        lock (Gate)
        {
            if (!_registered)
            {
                var wc = new WndClass
                {
                    Style = 0,
                    WndProc = Marshal.GetFunctionPointerForDelegate(WindowProc),
                    Instance = GetModuleHandleW(null),
                    ClassName = ClassName,
                    WindowExtra = 16,
                };
                _ = RegisterClassW(ref wc);
                _registered = true;
            }
        }
        const int overlapped = unchecked((int)0x00CF_0000);
        const int visible = 0x1000_0000;
        return CreateWindowExW(0, ClassName, "exo", overlapped | visible, x, y, w, h, 0, 0, GetModuleHandleW(null), 0);
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct WndClass
    {
        public uint Style;
        public nint WndProc;
        public int ClassExtra;
        public int WindowExtra;
        public nint Instance;
        public nint Icon;
        public nint Cursor;
        public nint Background;
        public string? MenuName;
        public string ClassName;
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "RegisterClassW")]
    private static extern ushort RegisterClassW(ref WndClass wc);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "CreateWindowExW", SetLastError = true)]
    private static extern nint CreateWindowExW(int exStyle, string className, string windowName, int style,
        int x, int y, int w, int h, nint parent, nint menu, nint instance, nint param);

    [DllImport("user32.dll", EntryPoint = "DefWindowProcW")]
    private static extern nint DefWindowProcW(nint hwnd, uint message, nint wparam, nint lparam);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, EntryPoint = "GetModuleHandleW")]
    private static extern nint GetModuleHandleW(string? name);
}

internal sealed class StandIn : IDisposable
{
    private readonly Process _process;

    private StandIn(Process process, nint hwnd)
    {
        _process = process;
        Hwnd = hwnd;
    }

    internal Process Process => _process;

    internal nint Hwnd { get; }

    internal static string ExePath()
    {
        var fromEnv = Environment.GetEnvironmentVariable("EXO_DISCORD_STANDIN");
        if (!string.IsNullOrWhiteSpace(fromEnv) && File.Exists(fromEnv))
            return fromEnv;
        const string exe = "exo-discord-standin.exe";
        var targetDir = Environment.GetEnvironmentVariable("CARGO_TARGET_DIR");
        if (!string.IsNullOrWhiteSpace(targetDir) && File.Exists(Path.Combine(targetDir, "debug", exe)))
            return Path.Combine(targetDir, "debug", exe);
        var dir = new DirectoryInfo(AppContext.BaseDirectory);
        for (var depth = 0; depth < 12 && dir is not null; depth++, dir = dir.Parent)
        {
            var inRepo = Path.Combine(dir.FullName, "native-ui", "target", "debug", exe);
            if (File.Exists(inRepo))
                return inRepo;
            if (dir.Parent is { } parent)
            {
                var sibling = Path.Combine(parent.FullName, dir.Name + "-target", "debug", exe);
                if (File.Exists(sibling))
                    return sibling;
            }
        }
        throw new InvalidOperationException(
            "The stand-in guest is not built. Run: cargo build -p exo-discord-standin in apps/launcher/native-ui " +
            "(or set EXO_DISCORD_STANDIN to its path).");
    }

    internal static StandIn Start(int titleBar, bool closeToTray = true, string? log = null, bool maximized = false,
        string? exePath = null, bool resizeBorder = false, int startupDelayMilliseconds = 0)
    {
        var exe = exePath ?? ExePath();
        var psi = new ProcessStartInfo(exe)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        if (startupDelayMilliseconds > 0)
            psi.Environment["EXO_DISCORD_STANDIN_DELAY_MS"] = startupDelayMilliseconds.ToString();
        foreach (var arg in new[]
                 {
                     "--titlebar", titleBar.ToString(),
                     "--close", closeToTray ? "tray" : "exit",
                     "--no-tray",
                     "--x", "120", "--y", "120", "--w", "900", "--h", "640",
                 })
        {
            psi.ArgumentList.Add(arg);
        }
        if (log is not null)
        {
            psi.ArgumentList.Add("--log");
            psi.ArgumentList.Add(log);
        }
        if (maximized)
            psi.ArgumentList.Add("--maximized");
        if (resizeBorder)
        {
            psi.Environment["EXO_DISCORD_STANDIN_RESIZE_BORDER"] = "1";
            psi.ArgumentList.Add("--render");
            psi.ArgumentList.Add("gdi");
        }
        var process = Process.Start(psi) ?? throw new InvalidOperationException("could not start the stand-in");
        nint hwnd = 0;
        if (!WaitFor(() =>
        {
            hwnd = GuestWindow.VisibleTopLevel()
                .FirstOrDefault(window => window.Pid == process.Id && window.ClassName == "Zed::Window").Hwnd;
            return hwnd != 0 || process.HasExited;
        }) || hwnd == 0)
        {
            using (process)
            {
                if (process.HasExited)
                    throw new InvalidOperationException($"the stand-in exited before opening its window ({process.ExitCode})");
                ProcessTermination.Kill(process);
            }
            throw new InvalidOperationException("the stand-in never opened its window");
        }
        return new StandIn(process, hwnd);
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "GetPropW")]
    private static extern nint GetProp(nint hwnd, string key);

    internal static int WindowDpi(nint hwnd) => (int)GetProp(hwnd, "ExoStandInDpi");

    internal void SetDpi(int dpi)
    {
        Assert.True(GuestWindow.PostMessageW(Hwnd, 0x8000 + 6, (nint)dpi, 0));
        Assert.True(WaitFor(() => WindowDpi(Hwnd) == dpi));
    }

    internal static bool WaitFor(Func<bool> condition, int milliseconds = 30_000)
    {
        var watch = Stopwatch.StartNew();
        while (watch.ElapsedMilliseconds < milliseconds)
        {
            if (condition())
                return true;
            Thread.Sleep(25);
        }
        return condition();
    }

    public void Dispose()
    {
        try
        {
            if (!_process.HasExited)
            {
                ProcessTermination.Kill(_process);
                _process.WaitForExit(2000);
            }
        }
        catch {}
        _process.Dispose();
    }
}
