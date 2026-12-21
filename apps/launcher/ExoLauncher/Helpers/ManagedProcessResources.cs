using System.Diagnostics;

namespace ExoLauncher.Helpers;

internal readonly record struct ManagedProcessIdentity(int Pid, long StartedUtcTicks);

internal static class ManagedProcessResources
{
    internal static ManagedProcessIdentity? Identify(int pid)
    {
        try
        {
            using var process = Process.GetProcessById(pid);
            return process.HasExited ? null : new ManagedProcessIdentity(pid, process.StartTime.ToUniversalTime().Ticks);
        }
        catch { return null; }
    }
}
