using System.Diagnostics;
using ExoLauncher.Adapters;
using Microsoft.Win32;

namespace ExoLauncher.Tests;

[Collection("HandleLeak")]
public sealed class HandleLeakRegressionTests
{
    private static int SampleHandles()
    {
        GC.Collect(GC.MaxGeneration, GCCollectionMode.Forced, blocking: true, compacting: false);
        GC.WaitForPendingFinalizers();
        GC.Collect(GC.MaxGeneration, GCCollectionMode.Forced, blocking: true, compacting: false);
        using var proc = Process.GetCurrentProcess();
        return proc.HandleCount;
    }

    [Fact]
    public void ProcessSnapshotAndProcessQueriesDoNotLeakHandlesOver1000Iterations()
    {
        var selfPid = Environment.ProcessId;
        for (var i = 0; i < 10; i++)
        {
            _ = ProcessSnapshot.Read();
            _ = SteamOutage.StartedAt();
            _ = WebViewEnvironmentLifetime.HasWebViewProcessesForFolder("nonexistent-v5-folder");
            _ = ProcessHelper.TryGetExecutablePath(selfPid);
        }

        var before = SampleHandles();
        for (var i = 0; i < 1000; i++)
        {
            _ = ProcessSnapshot.Read();
            _ = SteamOutage.StartedAt();
            _ = WebViewEnvironmentLifetime.HasWebViewProcessesForFolder("nonexistent-v5-folder");
            _ = ProcessHelper.TryGetExecutablePath(selfPid);
        }
        var after = SampleHandles();

        Assert.True(after - before < 32, $"Handle count grew by {after - before} over 1000 process-query iterations (before={before}, after={after}).");
    }

    [Fact]
    public void RegisteredWaitAndRegistryAndWatcherPathsDoNotLeakHandlesOver1000Iterations()
    {
        var dir = Path.Combine(Path.GetTempPath(), "exo-handle-leak-test-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            using var ev = new ManualResetEvent(false);
            for (var i = 0; i < 10; i++)
            {
                var rwh = ThreadPool.RegisterWaitForSingleObject(ev, static (_, _) => { }, null, Timeout.Infinite, executeOnlyOnce: true);
                rwh.Unregister(null);
            }

            var before = SampleHandles();
            for (var i = 0; i < 1000; i++)
            {
                var rwh = ThreadPool.RegisterWaitForSingleObject(ev, static (_, _) => { }, null, Timeout.Infinite, executeOnlyOnce: true);
                rwh.Unregister(null);

                using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion");
                _ = key?.ValueCount;

                using var watcher = new FileSystemWatcher(dir)
                {
                    IncludeSubdirectories = false,
                    EnableRaisingEvents = true,
                };
            }
            var after = SampleHandles();

            Assert.True(after - before < 32, $"Handle count grew by {after - before} over 1000 wait/registry/watcher iterations (before={before}, after={after}).");
        }
        finally
        {
            try { DeletionGate.DeleteDirectory(dir, true); } catch { }
        }
    }

    [Fact]
    public void HostIdleDiagnosticsHandleEnumerationDoesNotLeakOver1000Iterations()
    {
        for (var i = 0; i < 5; i++)
            _ = HostIdleDiagnostics.ReadHandlesByType(out _);

        var before = SampleHandles();
        for (var i = 0; i < 1000; i++)
            _ = HostIdleDiagnostics.ReadHandlesByType(out _);
        var after = SampleHandles();

        Assert.True(after - before < 32, $"Handle count grew by {after - before} over 1000 handle-enumeration iterations (before={before}, after={after}).");
    }
}

[CollectionDefinition("HandleLeak", DisableParallelization = true)]
public sealed class HandleLeakCollection;
