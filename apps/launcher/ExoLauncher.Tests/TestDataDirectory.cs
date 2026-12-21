using System.Runtime.CompilerServices;

namespace ExoLauncher.Tests;

/// <summary>
/// Before any test runs, all app state (settings, logs, caches) goes to a folder of this run's own.
/// Tests that set <see cref="PathHelper.DataDirOverrideVariable"/> themselves still can; without this,
/// anything logged before such a test (the log's path is fixed on its first line) went to the
/// user's real app.log.
/// </summary>
internal static class TestDataDirectory
{
    internal static string Root { get; } =
        Path.Combine(Path.GetTempPath(), "exo-tests-" + Environment.ProcessId);

    [ModuleInitializer]
    internal static void Isolate()
    {
        HostMode.TestLocalApplicationData = Path.Combine(Root, "LocalAppData");
        Environment.SetEnvironmentVariable("EXO_DISCORD_HOST_ONLY_CHOSEN", "1");
        Directory.CreateDirectory(Root);
        if (!string.IsNullOrEmpty(Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable))) return;
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, Root);
        AppDomain.CurrentDomain.ProcessExit += (_, _) =>
        {
            try { DeletionGate.DeleteDirectory(Root, recursive: true); } catch { /* the open app.log; temp is fine */ }
        };
    }
}
