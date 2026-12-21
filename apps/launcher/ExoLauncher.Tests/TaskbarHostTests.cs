using System.Diagnostics;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using ExoLauncher.Services;
using ExoLauncher.Services.DiscordHost;

namespace ExoLauncher.Tests;

[Collection(nameof(DiscordDesktopCollection))]
public sealed class TaskbarHostTests
{
    [Theory]
    [InlineData(false, false)]
    [InlineData(false, true)]
    [InlineData(true, false)]
    [InlineData(true, true)]
    public void DiscordLeavesTheTaskbarUntilUnhostOrExoExit(bool child, bool cleanExit)
    {
        using var shell = new ShellButtons();
        using var guest = StandIn.Start(titleBar: 44);
        var hwnd = guest.Hwnd;
        Assert.True(StandIn.WaitFor(() => shell.Contains(hwnd), 4000), "Explorer never added the standalone guest");
        var before = Assert.IsType<GuestWindowState>(GuestWindow.Capture(hwnd));
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        engine.Start();
        var settings = new DiscordHostSettings(true, child ? DiscordEmbedMode.Child : DiscordEmbedMode.Overlay, null);
        engine.Configure(settings);
        engine.HostExistingWindow(hwnd, guest.Process.Id);
        Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "ready" && !shell.Contains(hwnd), 6000));

        var additions = shell.Additions(hwnd);
        GuestWindow.ShowWindow(hwnd, GuestWindow.SwShowNoActivate);
        AssertTaskbarHidden(shell, hwnd, additions);
        engine.Present(200, 200, 900, 600, 0);
        Assert.True(StandIn.WaitFor(() => GuestWindow.Capture(hwnd) is { Visible: true } window &&
            window.Bottom - window.Top > 600 && window.Left != before.Left, 4000), "Exo never presented Discord's window");
        AssertTaskbarHidden(shell, hwnd, additions);

        if (cleanExit)
        {
            engine.UiQuitting();
            engine.ExoExit();
        }
        else
        {
            engine.Configure(settings with { Enabled = false });
            Assert.True(StandIn.WaitFor(() => engine.Status.Phase == "off", 6000));
        }

        AssertRestored(shell, hwnd, before);
        Assert.False(guest.Process.HasExited);
    }

    [Theory]
    [InlineData("overlay")]
    [InlineData("child")]
    public void ARealHostCrashReturnsDiscordToTheTaskbar(string mode)
    {
        using var shell = new ShellButtons();
        var fixture = Path.Combine(TestDataDirectory.Root, "taskbar-crash-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(fixture);
        File.WriteAllText(Path.Combine(fixture, "settings.json"), JsonSerializer.Serialize(new
        {
            discordHostEnabled = true,
            discordHostMode = mode,
            discordHostAppPath = StandIn.ExePath(),
        }));
        var pipeName = "exo-taskbar-test-" + Guid.NewGuid().ToString("N");
        var start = new ProcessStartInfo(Path.Combine(AppContext.BaseDirectory, "ExoLauncher.exe"))
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            WorkingDirectory = fixture,
        };
        start.ArgumentList.Add("--host-pipe");
        start.ArgumentList.Add(pipeName);
        start.Environment["EXO_LAUNCHER_DATA_DIR"] = fixture;
        start.Environment["EXO_DISCORD_HOST_ONLY_CHOSEN"] = "1";
        start.Environment["EXO_DISCORD_STANDIN_GDI"] = "1";
        start.Environment["TEMP"] = fixture;
        start.Environment["TMP"] = fixture;

        using var host = Process.Start(start)!;
        using var pipe = new NamedPipeClientStream(".", pipeName, PipeDirection.InOut);
        Process? guest = null;
        try
        {
            pipe.Connect(10000);
            string? statePath = null;
            Assert.True(StandIn.WaitFor(() =>
            {
                statePath = Directory.GetFiles(fixture, $"exo-discord-custodian-{host.Id}-*.json").SingleOrDefault();
                return statePath is not null && File.Exists(statePath + ".armed");
            }, 15000), "the real host did not arm its custodian");
            var state = Assert.IsType<DiscordHostEngine.CustodianState>(
                JsonSerializer.Deserialize<DiscordHostEngine.CustodianState>(File.ReadAllText(statePath!)));
            var hwnd = (nint)state.Hwnd;
            guest = Process.GetProcessById(state.Guest.Pid);
            Assert.True(StandIn.WaitFor(() => shell.WasRemoved(hwnd), 6000), "Explorer never removed the stand-in");

            var additions = shell.Additions(hwnd);
            GuestWindow.ShowWindow(hwnd, GuestWindow.SwShowNoActivate);
            AssertTaskbarHidden(shell, hwnd, additions);

            using var writer = new StreamWriter(pipe, new UTF8Encoding(false), leaveOpen: true) { AutoFlush = true };
            writer.WriteLine("""{"id":"1","method":"discord.host.bounds","params":{"x":260,"y":230,"w":920,"h":610}}""");
            Assert.True(StandIn.WaitFor(() => GuestWindow.Capture(hwnd) is { Visible: true } window &&
                window.Right - window.Left == 920, 6000), "the real host did not show the guest in the tab");
            AssertTaskbarHidden(shell, hwnd, additions);

            Assert.True(ProcessTermination.Kill(host));
            Assert.True(host.WaitForExit(5000));
            AssertRestored(shell, hwnd, state.Saved);
            Assert.False(guest.HasExited);
            Assert.True(StandIn.WaitFor(() => DiscordCustodian.Log(statePath!).Contains("restored to a normal window"), 5000),
                DiscordCustodian.Log(statePath!));
        }
        finally
        {
            if (!host.HasExited)
                ProcessTermination.Kill(host);
            if (guest is not null)
            {
                using (guest)
                    if (!guest.HasExited)
                        ProcessTermination.Kill(guest);
            }
        }
    }

    [Fact]
    public async Task TheBuiltJumpListContainsOneDiscordTaskAndItsArgumentsReachTheRunningInstance()
    {
        var exe = Path.Combine(AppContext.BaseDirectory, "ExoLauncher.exe");
        var tasks = TaskbarJumpList.BuildTasks(exe);
        string args;
        try
        {
            tasks.GetCount(out var count);
            Assert.Equal(1u, count);
            tasks.GetAt(0, typeof(ShellLinkFile.IShellLinkW).GUID, out var item);
            try
            {
                var link = (ShellLinkFile.IShellLinkW)item;
                var value = new StringBuilder(1024);
                link.GetPath(value, value.Capacity, 0, 4);
                Assert.Equal(exe, value.ToString(), ignoreCase: true);
                value.Clear();
                link.GetArguments(value, value.Capacity);
                args = value.ToString();
                ((TaskbarJumpList.IPropertyStore)item).GetValue(TaskbarJumpList.TitleKey, out var title);
                try
                {
                    Assert.Equal(31, title.Type);
                    Assert.Equal("Discord", Marshal.PtrToStringUni(title.Pointer));
                }
                finally { _ = PropVariantClear(ref title); }
            }
            finally { Marshal.ReleaseComObject(item); }
        }
        finally { Marshal.ReleaseComObject(tasks); }

        var place = new TaskCompletionSource<ExoLinks.Place?>(TaskCreationOptions.RunContinuationsAsynchronously);
        var instanceKey = "exo-taskbar-test-" + Guid.NewGuid().ToString("N");
        using var primary = Win32SingleInstance.Acquire(instanceKey);
        primary.SetActivationHandler(forwarded => place.TrySetResult(ExoLinks.Find(forwarded)));
        using var secondary = Win32SingleInstance.Acquire(instanceKey);
        Assert.False(secondary.IsPrimary);
        Assert.True(secondary.TryForwardActivation([args], timeoutMs: 5000));
        Assert.Equal(new ExoLinks.Place("discord", null),
            await place.Task.WaitAsync(TimeSpan.FromSeconds(8), TestContext.Current.CancellationToken));
    }

    private static void AssertTaskbarHidden(ShellButtons shell, nint hwnd, int priorAdds)
    {
        Assert.Equal(GuestWindow.WsExToolWindow, (int)GuestWindow.GetWindowLongPtrW(hwnd, GuestWindow.GwlExStyle) &
            (GuestWindow.WsExToolWindow | GuestWindow.WsExAppWindow));
        Assert.False(StandIn.WaitFor(() => shell.Additions(hwnd) > priorAdds, 350), "Explorer re-added the hosted guest");
        Assert.False(shell.Contains(hwnd));
    }

    private static void AssertRestored(ShellButtons shell, nint hwnd, GuestWindowState before)
    {
        Assert.True(StandIn.WaitFor(() => shell.Contains(hwnd), 6000), "Explorer did not put Discord back on the taskbar");
        var after = Assert.IsType<GuestWindowState>(GuestWindow.Capture(hwnd));
        Assert.Equal(before.Style, after.Style);
        Assert.Equal(before.ExStyle, after.ExStyle);
        Assert.Equal(before.Owner, after.Owner);
        Assert.Equal(before.Parent, after.Parent);
        Assert.Equal(before.Visible, after.Visible);
    }

    [DllImport("ole32.dll")]
    private static extern int PropVariantClear(ref TaskbarJumpList.PropVariant value);

    private sealed class ShellButtons : IDisposable
    {
        private const int WindowCreated = 1;
        private const int WindowDestroyed = 2;
        private readonly nint _hwnd;
        private readonly uint _message;
        private readonly HashSet<nint> _listed = [];
        private readonly HashSet<nint> _removed = [];
        private readonly Dictionary<nint, int> _additions = [];

        internal ShellButtons()
        {
            _message = RegisterWindowMessageW("SHELLHOOK");
            _hwnd = GuestWindow.CreateContainer();
            Assert.NotEqual(0, _hwnd);
            Assert.True(RegisterShellHookWindow(_hwnd));
        }

        internal bool Contains(nint hwnd)
        {
            Poll();
            return _listed.Contains(hwnd);
        }

        internal bool WasRemoved(nint hwnd)
        {
            Poll();
            return _removed.Contains(hwnd);
        }

        internal int Additions(nint hwnd)
        {
            Poll();
            return _additions.GetValueOrDefault(hwnd);
        }

        private void Poll()
        {
            while (PeekMessageW(out var msg, _hwnd, _message, _message, 1))
            {
                switch ((int)msg.WParam)
                {
                    case WindowCreated:
                        _listed.Add(msg.LParam);
                        _additions[msg.LParam] = _additions.GetValueOrDefault(msg.LParam) + 1;
                        break;
                    case WindowDestroyed:
                        _listed.Remove(msg.LParam);
                        _removed.Add(msg.LParam);
                        break;
                }
            }
        }

        public void Dispose()
        {
            DeregisterShellHookWindow(_hwnd);
            GuestWindow.DestroyWindow(_hwnd);
        }

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern uint RegisterWindowMessageW(string name);

        [DllImport("user32.dll")]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool RegisterShellHookWindow(nint hwnd);

        [DllImport("user32.dll")]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool DeregisterShellHookWindow(nint hwnd);

        [DllImport("user32.dll")]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool PeekMessageW(out GuestWindow.Msg msg, nint hwnd, uint min, uint max, uint remove);
    }
}
