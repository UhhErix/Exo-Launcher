using System.Buffers;
using System.Buffers.Binary;
using System.Collections.Concurrent;
using System.Diagnostics;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace ExoLauncher.Helpers;

internal static partial class HostIdleDiagnostics
{
    internal const string EnvOutVariable = "EXO_HOST_DIAG_OUT";
    internal const string EnvSecondsVariable = "EXO_HOST_DIAG_SECONDS";
    internal const string EnvDelayVariable = "EXO_HOST_DIAG_DELAY";
    internal const string CliFlag = "--diag-idle";
    internal const string CliOutFlag = "--diag-out";

    private const int ProcessHandleInformation = 51;
    private const int ObjectTypeInformation = 2;
    private const int StatusInfoLengthMismatch = unchecked((int)0xC0000004);
    private const uint ThreadQueryLimitedInformation = 0x0800;
    private const uint MemCommit = 0x1000;
    private const uint MemPrivate = 0x20000;
    private const uint MemMapped = 0x40000;
    private const uint MemImage = 0x1000000;
    private const uint PageExecuteMask = 0xF0;
    private const uint FileTypeDisk = 1;
    private const uint FileTypeChar = 2;
    private const uint FileTypePipe = 3;

    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        WriteIndented = true,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };

    private static int _activeSessions;
    private static readonly ConcurrentDictionary<string, CounterSlot> TickCounters = new(StringComparer.Ordinal);
    private static readonly ConcurrentDictionary<string, CounterSlot> WorkCounters = new(StringComparer.Ordinal);
    private static Func<Dictionary<string, object?>>? _domainCacheProbe;

    private sealed class CounterSlot
    {
        public long Value;
    }

    internal static void RegisterDomainCacheProbe(Func<Dictionary<string, object?>> probe) =>
        Volatile.Write(ref _domainCacheProbe, probe);

    internal static void RecordTick(string source)
    {
        if (Volatile.Read(ref _activeSessions) == 0 || string.IsNullOrEmpty(source)) return;
        var slot = TickCounters.GetOrAdd(source, static _ => new CounterSlot());
        Interlocked.Increment(ref slot.Value);
    }

    internal static void RecordWorkItem(string source)
    {
        if (Volatile.Read(ref _activeSessions) == 0 || string.IsNullOrEmpty(source)) return;
        var slot = WorkCounters.GetOrAdd(source, static _ => new CounterSlot());
        Interlocked.Increment(ref slot.Value);
    }

    internal static bool IsDiagCommand(string[]? args)
    {
        if (args is null) return false;
        foreach (var arg in args)
        {
            if (arg.Equals(CliFlag, StringComparison.OrdinalIgnoreCase) ||
                arg.StartsWith(CliFlag + "=", StringComparison.OrdinalIgnoreCase))
                return true;
        }
        return false;
    }

    internal static bool TryParseCliArgs(string[]? args, out int seconds, out string outPath)
    {
        seconds = 60;
        outPath = Path.Combine(PathHelper.LogsDir, $"host-idle-diag-{DateTime.UtcNow:yyyyMMdd-HHmmss}.json");
        if (args is null || args.Length == 0) return false;
        var found = false;
        for (var i = 0; i < args.Length; i++)
        {
            var arg = args[i];
            if (arg.Equals(CliFlag, StringComparison.OrdinalIgnoreCase))
            {
                found = true;
                if (i + 1 < args.Length && int.TryParse(args[i + 1], out var parsed))
                {
                    seconds = Math.Clamp(parsed, 1, 600);
                    i++;
                }
            }
            else if (arg.StartsWith(CliFlag + "=", StringComparison.OrdinalIgnoreCase))
            {
                found = true;
                if (int.TryParse(arg[(CliFlag.Length + 1)..], out var parsed))
                    seconds = Math.Clamp(parsed, 1, 600);
            }
            else if (arg.Equals(CliOutFlag, StringComparison.OrdinalIgnoreCase) && i + 1 < args.Length)
            {
                outPath = args[++i];
            }
            else if (arg.StartsWith(CliOutFlag + "=", StringComparison.OrdinalIgnoreCase))
            {
                outPath = arg[(CliOutFlag.Length + 1)..];
            }
        }
        return found;
    }

    internal static bool TryHandleActivationArgs(string[]? args)
    {
        if (!TryParseCliArgs(args, out var seconds, out var outPath)) return false;
        BackgroundGuard.QueueAsync(() => RunToFileAsync(seconds, outPath, CancellationToken.None));
        return true;
    }

    internal static void StartFromEnvIfConfigured(CancellationToken ct)
    {
        var outPath = Environment.GetEnvironmentVariable(EnvOutVariable);
        if (string.IsNullOrWhiteSpace(outPath)) return;
        var seconds = int.TryParse(Environment.GetEnvironmentVariable(EnvSecondsVariable), out var s) ? Math.Clamp(s, 1, 600) : 60;
        var delay = int.TryParse(Environment.GetEnvironmentVariable(EnvDelayVariable), out var d) ? Math.Clamp(d, 0, 300) : 10;
        BackgroundGuard.QueueAsync(async () =>
        {
            try
            {
                if (delay > 0) await Task.Delay(TimeSpan.FromSeconds(delay), ct).ConfigureAwait(false);
                await RunToFileAsync(seconds, outPath.Trim(), ct).ConfigureAwait(false);
            }
            catch (OperationCanceledException) { }
            catch (Exception ex) { AppLog.Warn("HostIdleDiagnostics failed: " + ex.GetType().Name + ": " + ex.Message); }
        }, ct);
    }

    internal static async Task<string> RunToFileAsync(int durationSeconds, string outPath, CancellationToken ct)
    {
        var report = await CaptureAsync(TimeSpan.FromSeconds(Math.Clamp(durationSeconds, 1, 600)), ct).ConfigureAwait(false);
        var json = JsonSerializer.Serialize(report, JsonOptions);
        var full = Path.GetFullPath(outPath);
        if (Path.GetDirectoryName(full) is { Length: > 0 } dir) Directory.CreateDirectory(dir);
        var tmp = full + ".tmp";
        await File.WriteAllTextAsync(tmp, json, ct).ConfigureAwait(false);
        File.Move(tmp, full, overwrite: true);
        AppLog.Info($"HostIdleDiagnostics: wrote {durationSeconds}s report to {full}");
        return full;
    }

    internal static async Task<Report> CaptureAsync(TimeSpan duration, CancellationToken ct = default)
    {
        Interlocked.Increment(ref _activeSessions);
        try
        {
            var startUtc = DateTimeOffset.UtcNow;
            var sw = Stopwatch.StartNew();
            var startTicks = SnapshotCounters(TickCounters);
            var startWork = SnapshotCounters(WorkCounters);
            var startWorkCompleted = ThreadPool.CompletedWorkItemCount;
            var startThreadCount = ThreadPool.ThreadCount;
            var startHandlesByType = ReadHandlesByType(out var startHandleTotal, out var startDiskFiles);
            var startProc = SnapshotProcess();
            var startThreads = SnapshotThreadTimes();
            var startGen0 = GC.CollectionCount(0);
            var startGen1 = GC.CollectionCount(1);
            var startGen2 = GC.CollectionCount(2);

            await Task.Delay(duration, ct).ConfigureAwait(false);

            sw.Stop();
            var endUtc = DateTimeOffset.UtcNow;
            var elapsedSec = Math.Max(0.001, sw.Elapsed.TotalSeconds);
            var endTicks = SnapshotCounters(TickCounters);
            var endWork = SnapshotCounters(WorkCounters);
            var endWorkCompleted = ThreadPool.CompletedWorkItemCount;
            var endThreadCount = ThreadPool.ThreadCount;
            var endHandlesByType = ReadHandlesByType(out var endHandleTotal, out var endDiskFiles);
            var endProc = SnapshotProcess();
            var endThreads = SnapshotThreadTimes();
            var activeTimers = SnapshotActiveTimers();
            var gcInfo = GC.GetGCMemoryInfo();
            var vmSummary = SnapshotVirtualMemory();

            ThreadPool.GetMinThreads(out var minWorkers, out var minIo);

            var cpuDeltaMs = Math.Max(0.0, (endProc.CpuTicks - startProc.CpuTicks) / 10_000.0);
            var idleCpuPct = 100.0 * cpuDeltaMs / (elapsedSec * 1000.0);

            var threadDeltas = ComputeThreadDeltas(startThreads, endThreads, elapsedSec);
            var handleDeltas = ComputeHandleDeltas(startHandlesByType, endHandlesByType);
            var tickRates = ComputeCounterDeltas(startTicks, endTicks, elapsedSec);
            var workRates = ComputeCounterDeltas(startWork, endWork, elapsedSec);

            Dictionary<string, object?>? caches = null;
            try { caches = Volatile.Read(ref _domainCacheProbe)?.Invoke(); }
            catch { }

            return new Report
            {
                Pid = Environment.ProcessId,
                StartedUtc = startUtc.ToString("O"),
                FinishedUtc = endUtc.ToString("O"),
                DurationSeconds = Math.Round(elapsedSec, 3),
                Cpu = new CpuSection
                {
                    ProcessCpuMs = Math.Round(cpuDeltaMs, 2),
                    IdleCpuPctOfOneCore = Math.Round(idleCpuPct, 4),
                    StartOsThreads = startProc.ThreadCount,
                    EndOsThreads = endProc.ThreadCount,
                    BusiestThreads = threadDeltas,
                },
                Timers = new TimerSection
                {
                    ActiveCount = activeTimers.Count,
                    ActiveTimers = activeTimers,
                    Ticks = tickRates,
                },
                ThreadPool = new ThreadPoolSection
                {
                    StartThreads = startThreadCount,
                    EndThreads = endThreadCount,
                    CompletedWorkItemsDelta = Math.Max(0, endWorkCompleted - startWorkCompleted),
                    PendingWorkItemsEnd = ThreadPool.PendingWorkItemCount,
                    MinWorkers = minWorkers,
                    MinIo = minIo,
                    WorkItemsBySource = workRates,
                },
                Handles = new HandleSection
                {
                    StartTotal = startProc.HandleCount,
                    EndTotal = endProc.HandleCount,
                    DeltaTotal = endProc.HandleCount - startProc.HandleCount,
                    EnumeratedStart = startHandleTotal,
                    EnumeratedEnd = endHandleTotal,
                    ByType = handleDeltas,
                    DiskFileDeltas = ComputeHandleDeltas(startDiskFiles, endDiskFiles).Where(d => d.Delta != 0).Take(30).ToList(),
                },
                Memory = new MemorySection
                {
                    StartPrivateMB = RoundMB(startProc.PrivateBytes),
                    EndPrivateMB = RoundMB(endProc.PrivateBytes),
                    DeltaPrivateMB = RoundMB(endProc.PrivateBytes - startProc.PrivateBytes),
                    StartWorkingSetMB = RoundMB(startProc.WorkingSetBytes),
                    EndWorkingSetMB = RoundMB(endProc.WorkingSetBytes),
                    DeltaWorkingSetMB = RoundMB(endProc.WorkingSetBytes - startProc.WorkingSetBytes),
                    GcHeapMB = RoundMB(gcInfo.HeapSizeBytes),
                    GcCommittedMB = RoundMB(gcInfo.TotalCommittedBytes),
                    GcFragmentedMB = RoundMB(gcInfo.FragmentedBytes),
                    Gen0MB = gcInfo.GenerationInfo.Length > 0 ? RoundMB(gcInfo.GenerationInfo[0].SizeAfterBytes) : 0,
                    Gen1MB = gcInfo.GenerationInfo.Length > 1 ? RoundMB(gcInfo.GenerationInfo[1].SizeAfterBytes) : 0,
                    Gen2MB = gcInfo.GenerationInfo.Length > 2 ? RoundMB(gcInfo.GenerationInfo[2].SizeAfterBytes) : 0,
                    LohMB = gcInfo.GenerationInfo.Length > 3 ? RoundMB(gcInfo.GenerationInfo[3].SizeAfterBytes) : 0,
                    PohMB = gcInfo.GenerationInfo.Length > 4 ? RoundMB(gcInfo.GenerationInfo[4].SizeAfterBytes) : 0,
                    Gen0Delta = GC.CollectionCount(0) - startGen0,
                    Gen1Delta = GC.CollectionCount(1) - startGen1,
                    Gen2Delta = GC.CollectionCount(2) - startGen2,
                    PinnedObjects = gcInfo.PinnedObjectsCount,
                    VirtualMemory = vmSummary,
                },
                DomainCaches = caches,
            };
        }
        finally
        {
            Interlocked.Decrement(ref _activeSessions);
        }
    }

    internal static Dictionary<string, int> ReadHandlesByType(out int total) =>
        ReadHandlesByType(out total, out _);

    internal static unsafe Dictionary<string, int> ReadHandlesByType(out int total, out Dictionary<string, int> diskFiles)
    {
        var counts = new Dictionary<string, int>(StringComparer.Ordinal);
        diskFiles = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        total = 0;
        var size = 256 * 1024;
        var process = GetCurrentProcess();
        for (var attempt = 0; attempt < 6; attempt++)
        {
            var buffer = ArrayPool<byte>.Shared.Rent(size);
            try
            {
                fixed (byte* ptr = buffer)
                {
                    var status = NtQueryInformationProcess(process, ProcessHandleInformation, ptr, (uint)buffer.Length, out var needed);
                    if (status == StatusInfoLengthMismatch)
                    {
                        size = (int)Math.Max((uint)buffer.Length * 2, needed + 65536);
                        continue;
                    }
                    if (status < 0) return counts;
                    var span = buffer.AsSpan(0, Math.Min(buffer.Length, (int)needed));
                    if (span.Length < 16) return counts;
                    var count = (int)Math.Min(BinaryPrimitives.ReadUInt64LittleEndian(span), (ulong)((span.Length - 16) / 40));
                    total = count;
                    var typeNames = new Dictionary<uint, string>();
                    for (var i = 0; i < count; i++)
                    {
                        var offset = 16 + i * 40;
                        var handle = (nint)BinaryPrimitives.ReadInt64LittleEndian(span.Slice(offset, 8));
                        var typeIndex = BinaryPrimitives.ReadUInt32LittleEndian(span.Slice(offset + 28, 4));
                        if (!typeNames.TryGetValue(typeIndex, out var typeName))
                        {
                            typeName = QueryHandleTypeName(handle) ?? $"Type#{typeIndex}";
                            typeNames[typeIndex] = typeName;
                        }
                        counts[typeName] = counts.GetValueOrDefault(typeName) + 1;
                        if (string.Equals(typeName, "File", StringComparison.Ordinal))
                        {
                            var ft = GetFileType(handle);
                            var subKey = ft switch
                            {
                                FileTypeDisk => "File:Disk",
                                FileTypePipe => "File:Pipe",
                                FileTypeChar => "File:Char",
                                _ => "File:Other",
                            };
                            counts[subKey] = counts.GetValueOrDefault(subKey) + 1;
                            if (ft == FileTypeDisk)
                            {
                                var fileName = QueryDiskFilePath(handle);
                                if (!string.IsNullOrEmpty(fileName))
                                    diskFiles[fileName] = diskFiles.GetValueOrDefault(fileName) + 1;
                            }
                        }
                    }
                    return counts;
                }
            }
            finally
            {
                ArrayPool<byte>.Shared.Return(buffer);
            }
        }
        return counts;
    }

    private static unsafe string? QueryDiskFilePath(nint handle)
    {
        var buf = stackalloc char[512];
        var len = GetFinalPathNameByHandleW(handle, buf, 512, 0);
        if (len == 0 || len >= 512) return null;
        return new string(buf, 0, (int)len);
    }

    private static unsafe string? QueryHandleTypeName(nint handle)
    {
        var buf = stackalloc byte[512];
        var status = NtQueryObject(handle, ObjectTypeInformation, buf, 512, out _);
        if (status < 0) return null;
        var lenBytes = *(ushort*)buf;
        var strPtr = *(nint*)(buf + 8);
        if (lenBytes == 0 || strPtr == 0) return null;
        return Marshal.PtrToStringUni(strPtr, lenBytes / 2);
    }

    internal static List<ActiveTimerInfo> SnapshotActiveTimers()
    {
        var results = new List<ActiveTimerInfo>();
        try
        {
            var queueType = typeof(Timer).Assembly.GetType("System.Threading.TimerQueue");
            if (queueType is null) return results;
            var instancesProp = queueType.GetProperty("Instances", BindingFlags.Static | BindingFlags.NonPublic | BindingFlags.Public);
            if (instancesProp?.GetValue(null) is not Array queues) return results;

            var shortField = queueType.GetField("_shortTimers", BindingFlags.Instance | BindingFlags.NonPublic)
                ?? queueType.GetField("m_shortTimers", BindingFlags.Instance | BindingFlags.NonPublic);
            var longField = queueType.GetField("_longTimers", BindingFlags.Instance | BindingFlags.NonPublic)
                ?? queueType.GetField("m_longTimers", BindingFlags.Instance | BindingFlags.NonPublic);
            var timerType = typeof(Timer).Assembly.GetType("System.Threading.TimerQueueTimer");
            if (timerType is null) return results;

            var nextField = timerType.GetField("_next", BindingFlags.Instance | BindingFlags.NonPublic)
                ?? timerType.GetField("m_next", BindingFlags.Instance | BindingFlags.NonPublic);
            var dueField = timerType.GetField("_dueTime", BindingFlags.Instance | BindingFlags.NonPublic)
                ?? timerType.GetField("m_dueTime", BindingFlags.Instance | BindingFlags.NonPublic);
            var periodField = timerType.GetField("_period", BindingFlags.Instance | BindingFlags.NonPublic)
                ?? timerType.GetField("m_period", BindingFlags.Instance | BindingFlags.NonPublic);
            var cbField = timerType.GetField("_timerCallback", BindingFlags.Instance | BindingFlags.NonPublic)
                ?? timerType.GetField("m_timerCallback", BindingFlags.Instance | BindingFlags.NonPublic);
            var stateField = timerType.GetField("_state", BindingFlags.Instance | BindingFlags.NonPublic)
                ?? timerType.GetField("m_state", BindingFlags.Instance | BindingFlags.NonPublic);

            foreach (var queue in queues)
            {
                if (queue is null) continue;
                var entered = false;
                try
                {
                    Monitor.TryEnter(queue, 50, ref entered);
                    if (!entered) continue;
                    WalkTimerList(shortField?.GetValue(queue), nextField, dueField, periodField, cbField, stateField, results);
                    WalkTimerList(longField?.GetValue(queue), nextField, dueField, periodField, cbField, stateField, results);
                }
                finally
                {
                    if (entered) Monitor.Exit(queue);
                }
            }
        }
        catch { }
        results.Sort((a, b) => a.PeriodMs.CompareTo(b.PeriodMs));
        return results;
    }

    private static void WalkTimerList(
        object? head,
        FieldInfo? nextField,
        FieldInfo? dueField,
        FieldInfo? periodField,
        FieldInfo? cbField,
        FieldInfo? stateField,
        List<ActiveTimerInfo> results)
    {
        var current = head;
        var guard = 0;
        while (current is not null && guard++ < 4096)
        {
            var due = ReadUint(dueField?.GetValue(current));
            var period = ReadUint(periodField?.GetValue(current));
            var cb = cbField?.GetValue(current) as Delegate;
            var state = stateField?.GetValue(current);
            var callbackName = DescribeCallback(cb, state);
            results.Add(new ActiveTimerInfo
            {
                Callback = callbackName,
                StateType = state?.GetType().FullName,
                DueMs = due == uint.MaxValue ? -1 : due,
                PeriodMs = period == uint.MaxValue ? -1 : period,
            });
            current = nextField?.GetValue(current);
        }
    }

    private static long ReadUint(object? value) => value switch
    {
        uint u => u,
        int i => i < 0 ? uint.MaxValue : (uint)i,
        _ => uint.MaxValue,
    };

    private static string DescribeCallback(Delegate? cb, object? state)
    {
        if (cb is null) return state?.GetType().FullName ?? "(unknown)";
        var method = cb.Method;
        var declaring = method.DeclaringType;
        var owner = declaring;
        while (owner is not null && owner.Name.StartsWith('<') && owner.DeclaringType is { } outer)
            owner = outer;
        var targetName = cb.Target?.GetType().FullName;
        var methodName = $"{owner?.FullName ?? declaring?.FullName ?? "?"}.{method.Name}";
        return targetName is not null && !targetName.StartsWith(owner?.FullName ?? "", StringComparison.Ordinal)
            ? $"{methodName} [{targetName}]"
            : methodName;
    }

    private static VirtualMemorySection SnapshotVirtualMemory()
    {
        long privateCommit = 0;
        long privateRw = 0;
        long privateExec = 0;
        long mappedCommit = 0;
        long imageCommit = 0;
        var privateByAlloc = new Dictionary<nuint, long>();
        nuint addr = 0;
        var mbiSize = (nuint)Marshal.SizeOf<MemoryBasicInformation>();
        while (VirtualQuery(addr, out var mbi, mbiSize) != 0)
        {
            if (mbi.State == MemCommit)
            {
                var bytes = (long)mbi.RegionSize;
                if (mbi.Type == MemPrivate)
                {
                    privateCommit += bytes;
                    if ((mbi.Protect & PageExecuteMask) != 0) privateExec += bytes;
                    else privateRw += bytes;
                    privateByAlloc[mbi.AllocationBase] = privateByAlloc.GetValueOrDefault(mbi.AllocationBase) + bytes;
                }
                else if (mbi.Type == MemMapped)
                {
                    mappedCommit += bytes;
                }
                else if (mbi.Type == MemImage)
                {
                    imageCommit += bytes;
                }
            }
            var next = mbi.BaseAddress + mbi.RegionSize;
            if (next <= addr) break;
            addr = next;
        }
        var topRegions = privateByAlloc
            .OrderByDescending(kv => kv.Value)
            .Take(12)
            .Select(kv => new MemoryRegionInfo
            {
                BaseHex = $"0x{kv.Key:X}",
                CommitMB = RoundMB(kv.Value),
            })
            .ToList();
        return new VirtualMemorySection
        {
            PrivateCommitMB = RoundMB(privateCommit),
            PrivateRwMB = RoundMB(privateRw),
            PrivateExecMB = RoundMB(privateExec),
            MappedCommitMB = RoundMB(mappedCommit),
            ImageCommitMB = RoundMB(imageCommit),
            PrivateAllocationCount = privateByAlloc.Count,
            TopPrivateAllocations = topRegions,
        };
    }

    private static Dictionary<string, long> SnapshotCounters(ConcurrentDictionary<string, CounterSlot> map)
    {
        var copy = new Dictionary<string, long>(StringComparer.Ordinal);
        foreach (var kv in map)
            copy[kv.Key] = Interlocked.Read(ref kv.Value.Value);
        return copy;
    }

    private static List<CounterDeltaInfo> ComputeCounterDeltas(
        Dictionary<string, long> start,
        Dictionary<string, long> end,
        double elapsedSec)
    {
        var list = new List<CounterDeltaInfo>();
        foreach (var kv in end)
        {
            var delta = kv.Value - start.GetValueOrDefault(kv.Key);
            if (delta <= 0) continue;
            list.Add(new CounterDeltaInfo
            {
                Source = kv.Key,
                Count = delta,
                RatePerMin = Math.Round(delta * 60.0 / elapsedSec, 2),
            });
        }
        list.Sort((a, b) => b.Count.CompareTo(a.Count));
        return list;
    }

    private static List<HandleTypeDelta> ComputeHandleDeltas(
        Dictionary<string, int> start,
        Dictionary<string, int> end)
    {
        var keys = new HashSet<string>(start.Keys, StringComparer.Ordinal);
        keys.UnionWith(end.Keys);
        var list = new List<HandleTypeDelta>(keys.Count);
        foreach (var key in keys)
        {
            var s = start.GetValueOrDefault(key);
            var e = end.GetValueOrDefault(key);
            list.Add(new HandleTypeDelta { Type = key, Start = s, End = e, Delta = e - s });
        }
        list.Sort((a, b) =>
        {
            var cmp = Math.Abs(b.Delta).CompareTo(Math.Abs(a.Delta));
            return cmp != 0 ? cmp : b.End.CompareTo(a.End);
        });
        return list;
    }

    private static (long CpuTicks, long PrivateBytes, long WorkingSetBytes, int HandleCount, int ThreadCount) SnapshotProcess()
    {
        using var self = Process.GetCurrentProcess();
        return (self.TotalProcessorTime.Ticks, self.PrivateMemorySize64, self.WorkingSet64, self.HandleCount, self.Threads.Count);
    }

    private static Dictionary<int, (long CpuTicks, string Name)> SnapshotThreadTimes()
    {
        var result = new Dictionary<int, (long, string)>();
        using var self = Process.GetCurrentProcess();
        (nint From, nint To, string Name)[] modules;
        try { modules = [.. self.Modules.Cast<ProcessModule>().Select(m => (m.BaseAddress, m.BaseAddress + m.ModuleMemorySize, m.ModuleName))]; }
        catch { modules = []; }
        foreach (ProcessThread thread in self.Threads)
        {
            using (thread)
            {
                try
                {
                    var name = ThreadDescription(thread.Id) ?? FindModule(modules, thread.StartAddress);
                    result[thread.Id] = (thread.TotalProcessorTime.Ticks, name);
                }
                catch { }
            }
        }
        return result;
    }

    private static List<ThreadCpuInfo> ComputeThreadDeltas(
        Dictionary<int, (long CpuTicks, string Name)> start,
        Dictionary<int, (long CpuTicks, string Name)> end,
        double elapsedSec)
    {
        var list = new List<ThreadCpuInfo>();
        foreach (var kv in end)
        {
            var deltaTicks = kv.Value.CpuTicks - (start.TryGetValue(kv.Key, out var prev) ? prev.CpuTicks : 0);
            if (deltaTicks <= 0) continue;
            var cpuMs = deltaTicks / 10_000.0;
            list.Add(new ThreadCpuInfo
            {
                ThreadId = kv.Key,
                Name = kv.Value.Name,
                CpuMs = Math.Round(cpuMs, 2),
                CpuPctOfOneCore = Math.Round(100.0 * cpuMs / (elapsedSec * 1000.0), 4),
            });
        }
        list.Sort((a, b) => b.CpuMs.CompareTo(a.CpuMs));
        return list;
    }

    private static string FindModule((nint From, nint To, string Name)[] modules, nint start)
    {
        foreach (var (from, to, name) in modules)
            if (start >= from && start < to) return name;
        return "unknown";
    }

    private static string? ThreadDescription(int id)
    {
        var handle = OpenThread(ThreadQueryLimitedInformation, false, (uint)id);
        if (handle == 0) return null;
        try
        {
            if (GetThreadDescription(handle, out var text) < 0 || text == 0) return null;
            try { return Marshal.PtrToStringUni(text) is { Length: > 0 } name ? name : null; }
            finally { Win32Native.LocalFree(text); }
        }
        finally { Win32Native.CloseHandle(handle); }
    }

    private static double RoundMB(long bytes) => Math.Round(bytes / (1024.0 * 1024.0), 2);

    [StructLayout(LayoutKind.Sequential)]
    private struct MemoryBasicInformation
    {
        public nuint BaseAddress;
        public nuint AllocationBase;
        public uint AllocationProtect;
        public ushort PartitionId;
        public ushort Reserved1;
        public nuint RegionSize;
        public uint State;
        public uint Protect;
        public uint Type;
        public uint Reserved2;
    }

    [LibraryImport("kernel32.dll")]
    private static partial nint GetCurrentProcess();

    [LibraryImport("ntdll.dll")]
    private static unsafe partial int NtQueryInformationProcess(nint processHandle, int processInformationClass, byte* processInformation, uint processInformationLength, out uint returnLength);

    [LibraryImport("ntdll.dll")]
    private static unsafe partial int NtQueryObject(nint handle, int objectInformationClass, byte* objectInformation, uint objectInformationLength, out uint returnLength);

    [LibraryImport("kernel32.dll")]
    private static partial nuint VirtualQuery(nuint address, out MemoryBasicInformation buffer, nuint length);

    [LibraryImport("kernel32.dll")]
    private static partial uint GetFileType(nint handle);

    [LibraryImport("kernel32.dll")]
    private static unsafe partial uint GetFinalPathNameByHandleW(nint handle, char* path, uint length, uint flags);

    [LibraryImport("kernel32.dll")]
    private static partial nint OpenThread(uint access, [MarshalAs(UnmanagedType.Bool)] bool inherit, uint id);

    [LibraryImport("kernel32.dll")]
    private static partial int GetThreadDescription(nint thread, out nint description);

    internal sealed class Report
    {
        public int Pid { get; init; }
        public string StartedUtc { get; init; } = "";
        public string FinishedUtc { get; init; } = "";
        public double DurationSeconds { get; init; }
        public CpuSection Cpu { get; init; } = new();
        public TimerSection Timers { get; init; } = new();
        public ThreadPoolSection ThreadPool { get; init; } = new();
        public HandleSection Handles { get; init; } = new();
        public MemorySection Memory { get; init; } = new();
        public Dictionary<string, object?>? DomainCaches { get; init; }
    }

    internal sealed class CpuSection
    {
        public double ProcessCpuMs { get; init; }
        public double IdleCpuPctOfOneCore { get; init; }
        public int StartOsThreads { get; init; }
        public int EndOsThreads { get; init; }
        public List<ThreadCpuInfo> BusiestThreads { get; init; } = [];
    }

    internal sealed class ThreadCpuInfo
    {
        public int ThreadId { get; init; }
        public string Name { get; init; } = "";
        public double CpuMs { get; init; }
        public double CpuPctOfOneCore { get; init; }
    }

    internal sealed class TimerSection
    {
        public int ActiveCount { get; init; }
        public List<ActiveTimerInfo> ActiveTimers { get; init; } = [];
        public List<CounterDeltaInfo> Ticks { get; init; } = [];
    }

    internal sealed class ActiveTimerInfo
    {
        public string Callback { get; init; } = "";
        public string? StateType { get; init; }
        public long DueMs { get; init; }
        public long PeriodMs { get; init; }
    }

    internal sealed class CounterDeltaInfo
    {
        public string Source { get; init; } = "";
        public long Count { get; init; }
        public double RatePerMin { get; init; }
    }

    internal sealed class ThreadPoolSection
    {
        public int StartThreads { get; init; }
        public int EndThreads { get; init; }
        public long CompletedWorkItemsDelta { get; init; }
        public long PendingWorkItemsEnd { get; init; }
        public int MinWorkers { get; init; }
        public int MinIo { get; init; }
        public List<CounterDeltaInfo> WorkItemsBySource { get; init; } = [];
    }

    internal sealed class HandleSection
    {
        public int StartTotal { get; init; }
        public int EndTotal { get; init; }
        public int DeltaTotal { get; init; }
        public int EnumeratedStart { get; init; }
        public int EnumeratedEnd { get; init; }
        public List<HandleTypeDelta> ByType { get; init; } = [];
        public List<HandleTypeDelta>? DiskFileDeltas { get; init; }
    }

    internal sealed class HandleTypeDelta
    {
        public string Type { get; init; } = "";
        public int Start { get; init; }
        public int End { get; init; }
        public int Delta { get; init; }
    }

    internal sealed class MemorySection
    {
        public double StartPrivateMB { get; init; }
        public double EndPrivateMB { get; init; }
        public double DeltaPrivateMB { get; init; }
        public double StartWorkingSetMB { get; init; }
        public double EndWorkingSetMB { get; init; }
        public double DeltaWorkingSetMB { get; init; }
        public double GcHeapMB { get; init; }
        public double GcCommittedMB { get; init; }
        public double GcFragmentedMB { get; init; }
        public double Gen0MB { get; init; }
        public double Gen1MB { get; init; }
        public double Gen2MB { get; init; }
        public double LohMB { get; init; }
        public double PohMB { get; init; }
        public int Gen0Delta { get; init; }
        public int Gen1Delta { get; init; }
        public int Gen2Delta { get; init; }
        public long PinnedObjects { get; init; }
        public VirtualMemorySection VirtualMemory { get; init; } = new();
    }

    internal sealed class VirtualMemorySection
    {
        public double PrivateCommitMB { get; init; }
        public double PrivateRwMB { get; init; }
        public double PrivateExecMB { get; init; }
        public double MappedCommitMB { get; init; }
        public double ImageCommitMB { get; init; }
        public int PrivateAllocationCount { get; init; }
        public List<MemoryRegionInfo> TopPrivateAllocations { get; init; } = [];
    }

    internal sealed class MemoryRegionInfo
    {
        public string BaseHex { get; init; } = "";
        public double CommitMB { get; init; }
    }
}
