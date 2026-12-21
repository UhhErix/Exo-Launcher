using System.Diagnostics;
using System.Runtime.InteropServices;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class HandOverLiveDesktopTests
{
    private const string SkipReason = "Needs a real desktop session with the real exo-ui.exe and a scratch LOCALAPPDATA; the lead runs it when the owner is away.";

    private delegate bool EnumWindowsProc(nint hwnd, nint lParam);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsProc callback, nint lParam);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(nint hwnd);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(nint hwnd, out uint pid);
    [DllImport("user32.dll")] private static extern nint GetWindow(nint hwnd, uint command);
    [DllImport("ntdll.dll")] private static extern int NtSuspendProcess(nint processHandle);

    private static string? FindExoUi()
    {
        foreach (var relative in new[] { Path.Combine("native-ui", "target", "release", "exo-ui.exe"), Path.Combine("native-ui", "target", "debug", "exo-ui.exe") })
        {
            var path = Repo.PathOf(relative);
            if (File.Exists(path)) return path;
        }
        return null;
    }

    private static HashSet<int> ExoProcessIds(string exe)
    {
        var result = new HashSet<int>();
        foreach (var process in Process.GetProcessesByName("exo-ui"))
        {
            try
            {
                if (string.Equals(process.MainModule?.FileName, exe, StringComparison.OrdinalIgnoreCase)) result.Add(process.Id);
            }
            catch { }
            finally { process.Dispose(); }
        }
        return result;
    }

    private static int VisibleTopLevelWindows(int pid)
    {
        var count = 0;
        EnumWindows((hwnd, _) =>
        {
            GetWindowThreadProcessId(hwnd, out var owner);
            if (owner == (uint)pid && IsWindowVisible(hwnd) && GetWindow(hwnd, 4) == 0) count++;
            return true;
        }, 0);
        return count;
    }

    private static async Task WaitUntil(Func<bool> condition, string what)
    {
        var deadline = DateTime.UtcNow.AddSeconds(30);
        while (!condition())
        {
            if (DateTime.UtcNow > deadline) throw new TimeoutException(what);
            await Task.Delay(20, TestContext.Current.CancellationToken);
        }
    }

    private static void Suspend(int pid)
    {
        using var process = Process.GetProcessById(pid);
        var opened = OpenProcess(0x0800, false, pid);
        if (opened == nint.Zero) throw new InvalidOperationException("cannot open process");
        try { _ = NtSuspendProcess(opened); }
        finally { CloseHandle(opened); }
    }

    [DllImport("kernel32.dll")] private static extern nint OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32.dll")] private static extern bool CloseHandle(nint handle);

    private static async Task RunScenario(string scenario)
    {
        var exe = FindExoUi();
        Assert.False(string.IsNullOrEmpty(exe), "build exo-ui.exe first");
        var baseline = ExoProcessIds(exe!);
        var scratch = Path.Combine(Path.GetTempPath(), "exo-live-handover-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(scratch);
        var priorData = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
        var priorLocal = Environment.GetEnvironmentVariable("LOCALAPPDATA");
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, scratch);
        Environment.SetEnvironmentVariable("LOCALAPPDATA", scratch);
        using var stop = new CancellationTokenSource();
        var run = Task.Run(() => RuneHostSession.Run(new RuneHostSession.Options("exo-live-ho-" + Guid.NewGuid().ToString("N"), SpawnUi: true, UiExecutableOverride: exe), new AppServices(), stop.Token), TestContext.Current.CancellationToken);
        try
        {
            await WaitUntil(() => RuneHostSession.ActiveUiProcessId() != 0, "first interface");
            var oldPid = RuneHostSession.ActiveUiProcessId();
            var handover = RuneHostSession.HandOverUi(exe!, stop.Token);
            if (scenario == "new-never-ready")
            {
                await WaitUntil(() => ExoProcessIds(exe!).Concat(baseline).Except(baseline).Any(pid => pid != oldPid), "second interface");
                var newPid = ExoProcessIds(exe!).First(pid => pid != oldPid);
                Suspend(newPid);
                var result = await handover.WaitAsync(TimeSpan.FromSeconds(15), TestContext.Current.CancellationToken);
                Assert.False(result.Ok);
                await WaitUntil(() => ExoProcessIds(exe!).Count(pid => !baseline.Contains(pid)) == 1, "one process left");
            }
            else if (scenario == "old-ignores-swap")
            {
                await WaitUntil(() => ExoProcessIds(exe!).Concat(baseline).Except(baseline).Any(pid => pid != oldPid), "second interface");
                Suspend(oldPid);
                var result = await handover.WaitAsync(TimeSpan.FromSeconds(15), TestContext.Current.CancellationToken);
                Assert.True(result.Ok, result.Reason);
                await WaitUntil(() => ExoProcessIds(exe!).Count(pid => !baseline.Contains(pid)) == 1, "one process left");
            }
            else
            {
                var result = await handover.WaitAsync(TimeSpan.FromSeconds(15), TestContext.Current.CancellationToken);
                Assert.True(result.Ok, result.Reason);
            }
            var remaining = ExoProcessIds(exe!).Where(pid => !baseline.Contains(pid)).ToArray();
            Assert.Single(remaining);
            Assert.Equal(1, VisibleTopLevelWindows(remaining[0]));
        }
        finally
        {
            stop.Cancel();
            try { await run.WaitAsync(TimeSpan.FromSeconds(15), TestContext.Current.CancellationToken); } catch { }
            foreach (var pid in ExoProcessIds(exe!).Where(pid => !baseline.Contains(pid)))
            {
                try
                {
                    using var process = Process.GetProcessById(pid);
                    ProcessTermination.Kill(process, entireProcessTree: true);
                    process.WaitForExit(2000);
                }
                catch { }
            }
            Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, priorData);
            Environment.SetEnvironmentVariable("LOCALAPPDATA", priorLocal);
            try { DeletionGate.DeleteDirectory(scratch, true); } catch { }
        }
    }

    [Fact(Skip = SkipReason)]
    public Task GoodSwapLeavesOneRealProcessAndOneVisibleWindow() => RunScenario("good");

    [Fact(Skip = SkipReason)]
    public Task NewInterfaceNeverReadyLeavesOneRealProcessAndOneVisibleWindow() => RunScenario("new-never-ready");

    [Fact(Skip = SkipReason)]
    public Task OldInterfaceIgnoringSwapLeavesOneRealProcessAndOneVisibleWindow() => RunScenario("old-ignores-swap");
}
