using System.Buffers;
using System.Runtime;
using System.Runtime.InteropServices;

namespace ExoLauncher.Helpers;

/// Releases working-set pages for our own process tree while Exo is in the
/// background. Never touches processes outside the tree.
internal static class HostTrim
{
    private static int _hidden = -1;

    internal static void SetHidden(bool hidden)
    {
        if (Interlocked.Exchange(ref _hidden, hidden ? 1 : 0) == (hidden ? 1 : 0)) return;
        BackgroundTrim.SetHostEfficiencyMode(hidden);
        BackgroundGuard.Queue(() => ApplyTree(hidden));
    }

    private static void ApplyTree(bool hidden)
    {
        try
        {
            var self = Environment.ProcessId;
            var low = hidden;
            if (low) BackgroundTrim.CompactIdleHeap();
            var identities = new List<ManagedProcessIdentity>();
            foreach (var pid in BackgroundTrim.TreePids(self))
                if (ManagedProcessResources.Identify(pid) is { } identity) identities.Add(identity);
            foreach (var identity in identities) BackgroundTrim.ApplyManaged(identity, low, low);
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            AppLog.Debug("Background: the window's trim failed: " + ex.GetType().Name);
        }
    }
}

internal static class BackgroundTrim
{
    private const uint ProcessQueryInformation = 0x0400;
    private const uint ProcessQueryLimitedInformation = 0x1000;
    private const uint ProcessSetQuota = 0x0100;
    private const uint ProcessSetInformation = 0x0200;
    private const int ProcessMemoryPriority = 0;
    private const int ProcessPowerThrottling = 4;
    private const uint MemoryPriorityLow = 2;
    private const uint MemoryPriorityNormal = 5;
    private const uint PowerThrottlingExecutionSpeed = 0x1;
    private static readonly Lock HostGate = new();
    private static int _ecoQosUnavailableLogged;
    private static long _lastCompactTick;

    internal static void CompactIdleHeap(bool force = false)
    {
        if (!force && Services.GameRunningSignal.Running) return;
        var now = Environment.TickCount64;
        var last = Interlocked.Read(ref _lastCompactTick);
        if (!force && last != 0 && now - last < 180_000) return;
        if (Interlocked.CompareExchange(ref _lastCompactTick, now, last) != last && !force) return;
        try
        {
            GCSettings.LargeObjectHeapCompactionMode = GCLargeObjectHeapCompactionMode.CompactOnce;
            GC.Collect(GC.MaxGeneration, GCCollectionMode.Aggressive, blocking: true, compacting: true);
        }
        catch { }
    }
    private const int ProcessIoPriority = 33, IoPriorityLow = 1, IoPriorityNormal = 2;
    [DllImport("ntdll.dll")] private static extern int NtSetInformationProcess(IntPtr process, int infoClass, ref int info, int length);

    /// The root pid plus every descendant in the current process table. A
    /// parent pid outlives its process: Windows reuses the number, so a
    /// process whose real parent exited can look like the child of whatever
    /// started later with that pid. A child older than its supposed parent is
    /// therefore not a child, and Exo itself is never part of another tree.
    internal static IReadOnlyList<int> TreePids(int rootPid)
    {
        var pids = new List<int> { rootPid };
        var self = Environment.ProcessId;
        var created = new Dictionary<int, long>();
        foreach (var pid in Descendants(rootPid, ProcessTable().Select(entry => (entry.Pid, entry.Parent)).ToArray(), (child, parent) =>
                     IsTreeChild(child, parent, self, created)))
            pids.Add(pid);
        return pids;
    }

    /// TreePids' membership test: never Exo itself, never a child older than its supposed parent.
    internal static bool IsTreeChild(int child, int parent, int self, Dictionary<int, long> created) =>
        child != self && !StartedBefore(child, parent, created);

    /// Breadth-first descendant selection from a (pid, parent) table.
    internal static List<int> Descendants(int root, IReadOnlyList<(int pid, int parent)> table,
        Func<int, int, bool> isChild)
    {
        var found = new List<int>();
        var seen = new HashSet<int> { root };
        var children = table.ToLookup(entry => entry.parent, entry => entry.pid);
        var queue = new Queue<int>();
        queue.Enqueue(root);
        while (queue.TryDequeue(out var current))
        {
            foreach (var pid in children[current])
            {
                if (pid <= 0 || seen.Contains(pid) || !isChild(pid, current)) continue;
                seen.Add(pid);
                found.Add(pid);
                queue.Enqueue(pid);
            }
        }
        return found;
    }

    /// True only when both start times are readable and the child's is
    /// earlier; an unreadable process keeps the table's word for it.
    internal static bool StartedBefore(int child, int parent, Dictionary<int, long> cache)
    {
        var childStart = StartTicks(child, cache);
        var parentStart = StartTicks(parent, cache);
        return childStart != 0 && parentStart != 0 && childStart < parentStart;
    }

    private static long StartTicks(int pid, Dictionary<int, long> cache)
    {
        if (cache.TryGetValue(pid, out var known)) return known;
        long ticks = 0;
        var handle = Win32Native.OpenProcess(ProcessQueryLimitedInformation, false, pid);
        if (handle != IntPtr.Zero)
        {
            try { if (Win32Native.GetProcessTimes(handle, out var created, out _, out _, out _)) ticks = created; }
            finally { Win32Native.CloseHandle(handle); }
        }
        cache[pid] = ticks;
        return ticks;
    }

    /// EcoQoS on the host process only — renderers, GPU and utilities keep
    /// full speed so music playback is never throttled.
    internal static void SetHostEfficiencyMode(bool on)
    {
        lock (HostGate) ApplyHost(on);
    }

    // Under HostGate.
    private static void ApplyHost(bool efficient)
    {
        try
        {
            var process = GetCurrentProcess();
            var state = new ProcessPowerThrottlingState
            {
                Version = 1,
                ControlMask = PowerThrottlingExecutionSpeed,
                StateMask = efficient ? PowerThrottlingExecutionSpeed : 0,
            };
            // PowerThrottlingOff=1 (a tweak playbook's) makes Windows refuse EcoQoS on the whole PC: unavailable here, not a
            // failure; the I/O priority below still applies.
            if (!SetProcessInformation(process, ProcessPowerThrottling, ref state, Marshal.SizeOf<ProcessPowerThrottlingState>())
                && Marshal.GetLastWin32Error() == 1 && Interlocked.Exchange(ref _ecoQosUnavailableLogged, 1) == 0)
                AppLog.Info("Background: EcoQoS unavailable on this PC (power throttling is off); priorities still apply.");
            // Away or in a game, the host's disk reads (library scans, covers) yield to the game's.
            var io = efficient ? IoPriorityLow : IoPriorityNormal;
            NtSetInformationProcess(process, ProcessIoPriority, ref io, sizeof(int));
        }
        catch { }
    }

    internal static bool ApplyManaged(ManagedProcessIdentity identity, bool low, bool trim)
    {
        var access = ProcessQueryInformation | ProcessSetInformation | (trim ? ProcessSetQuota : 0);
        var handle = Win32Native.OpenProcess(access, false, identity.Pid);
        if (handle == IntPtr.Zero) return false;
        try
        {
            if (!Win32Native.GetProcessTimes(handle, out var created, out _, out _, out _) ||
                DateTime.FromFileTimeUtc(created).Ticks != identity.StartedUtcTicks) return false;
            var info = new MemoryPriorityInformation { MemoryPriority = low ? MemoryPriorityLow : MemoryPriorityNormal };
            var changed = SetProcessInformation(handle, ProcessMemoryPriority, ref info, Marshal.SizeOf<MemoryPriorityInformation>());
            if (trim) changed &= EmptyWorkingSet(handle);
            return changed;
        }
        catch { return false; }
        finally { Win32Native.CloseHandle(handle); }
    }

    /// Every process with its parent pid and executable file name (".exe" included; "" for the idle process). One
    /// NtQuerySystemInformation call reads the kernel's list in place: ToolHelp copied that same list into a snapshot
    /// and handed it out a marshalled row at a time, twice the processor time per table (9 ms against 4.6 ms on 240
    /// processes), and the run-state poll, the idle check and the store sweep each read one.
    internal static List<(int Pid, int Parent, string Name)> ProcessTable()
    {
        // Processes start between the ask and the answer: room for some more.
        // SYSTEM_PROCESS_INFORMATION (x64): NextEntryOffset at 0, ImageName (UNICODE_STRING) at 0x38,
        // UniqueProcessId at 0x50, InheritedFromUniqueProcessId at 0x58. The name points into the buffer.
        var rows = ProcessSnapshot.Read();
        var table = new List<(int, int, string)>(rows.Count);
        for (var i = 0; i < rows.Count; i++)
            table.Add((rows[i].Pid, rows[i].Parent, rows[i].Name));
        return table;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct MemoryPriorityInformation
    {
        public uint MemoryPriority;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct ProcessPowerThrottlingState
    {
        public uint Version;
        public uint ControlMask;
        public uint StateMask;
    }

    [DllImport("psapi.dll")] private static extern bool EmptyWorkingSet(IntPtr hProcess);
    [DllImport("kernel32.dll")] private static extern IntPtr GetCurrentProcess();
    [DllImport("kernel32.dll", SetLastError = true)] private static extern bool SetProcessInformation(IntPtr hProcess, int informationClass, ref MemoryPriorityInformation info, int size);
    [DllImport("kernel32.dll", SetLastError = true)] private static extern bool SetProcessInformation(IntPtr hProcess, int informationClass, ref ProcessPowerThrottlingState state, int size);
}
