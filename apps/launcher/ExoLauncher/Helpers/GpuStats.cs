using System.Diagnostics;
using System.Runtime.InteropServices;

namespace ExoLauncher.Helpers;

internal sealed unsafe class GpuStats : IDisposable
{
    private const int StatisticsSize = 0x328, ResultAt = 24, InputAt = 0x320, FullScanEvery = 16;
    private const int TypeAdapter = 0, TypeSegment = 3, TypeNode = 5;
    private const int QueryAdapterPerfData = 62;
    private const int Temperature = 56, PerfDataSize = 64;

    private readonly uint _adapter;
    private readonly long _luid;
    private readonly uint _segments, _nodes;
    private readonly long[] _running, _at;
    private uint _busiest;
    private int _reads;

    private GpuStats(uint adapter, long luid, uint segments, uint nodes)
    {
        (_adapter, _luid, _segments, _nodes) = (adapter, luid, segments, nodes);
        (_running, _at) = (new long[nodes], new long[nodes]);
    }


    internal static GpuStats? Open()
    {
        var infos = stackalloc AdapterInfo[16];
        var list = new EnumAdapters { Count = 16, Adapters = infos };
        if (D3DKMTEnumAdapters2(&list) != 0) return null;
        var stats = stackalloc byte[StatisticsSize];
        (uint Handle, long Luid, uint Segments, uint Nodes, ulong Memory)? best = null;
        for (var i = 0; i < list.Count; i++)
        {
            var (handle, luid) = (infos[i].Handle, infos[i].Luid);
            var memory = 0ul;
            uint segments = 0, nodes = 0;
            if (Query(stats, TypeAdapter, luid, 0))
            {
                (segments, nodes) = (*(uint*)(stats + ResultAt), *(uint*)(stats + ResultAt + 4));
                for (uint segment = 0; segment < segments; segment++)
                    if (Query(stats, TypeSegment, luid, segment) && Dedicated(stats)) memory += *(ulong*)(stats + ResultAt);
            }
            if (nodes > 0 && (best is null || memory > best.Value.Memory))
            {
                if (best is { } old) Close(old.Handle);
                best = (handle, luid, segments, nodes, memory);
            }
            else Close(handle);
        }
        return best is { Nodes: > 0 } card ? new GpuStats(card.Handle, card.Luid, card.Segments, card.Nodes) : null;
    }

    private static bool Dedicated(byte* stats) => *(uint*)(stats + ResultAt + 40) == 0;

    internal (int? Use, int? Temperature, long? MemoryBytes) Read(bool use, bool temperature, bool memory)
    {
        var stats = stackalloc byte[StatisticsSize];
        return (use ? ReadUse(stats) : null, temperature ? ReadTemperature() : null, memory ? ReadMemory(stats) : null);
    }

    private int? ReadUse(byte* stats)
    {
        var first = _reads++ == 0;
        var scan = first || _reads <= 2 || _reads % FullScanEvery == 0;
        double? busiest = null;
        var now = Stopwatch.GetTimestamp();
        for (uint node = scan ? 0 : _busiest; node < (scan ? _nodes : _busiest + 1); node++)
        {
            if (!Query(stats, TypeNode, _luid, node)) continue;
            var running = *(long*)(stats + ResultAt);
            var seconds = (now - _at[node]) / (double)Stopwatch.Frequency;
            if (_at[node] > 0 && seconds > 0 && running >= _running[node])
            {
                var busy = (running - _running[node]) / 1e7 / seconds;
                if (busiest is null || busy > busiest)
                {
                    busiest = busy;
                    _busiest = node;
                }
            }
            (_running[node], _at[node]) = (running, now);
        }
        return busiest is { } use ? (int)Math.Round(Math.Clamp(use, 0, 1) * 100) : null;
    }

    private long? ReadMemory(byte* stats)
    {
        long? memory = null;
        for (uint segment = 0; segment < _segments; segment++)
            if (Query(stats, TypeSegment, _luid, segment) && Dedicated(stats)) memory = (memory ?? 0) + *(long*)(stats + ResultAt + 16);
        return memory;
    }

    private int? ReadTemperature()
    {
        var perf = stackalloc byte[PerfDataSize];
        new Span<byte>(perf, PerfDataSize).Clear();
        var query = new QueryAdapterInfo { Adapter = _adapter, Type = QueryAdapterPerfData, Data = perf, Size = PerfDataSize };
        if (D3DKMTQueryAdapterInfo(&query) != 0) return null;
        var degrees = *(uint*)(perf + Temperature) / 10;
        return degrees is > 0 and < 150 ? (int)degrees : null;
    }

    private static bool Query(byte* stats, int type, long luid, uint input)
    {
        new Span<byte>(stats, StatisticsSize).Clear();
        *(int*)stats = type;
        *(long*)(stats + 4) = luid;
        *(uint*)(stats + InputAt) = input;
        return D3DKMTQueryStatistics(stats) == 0;
    }

    public void Dispose() => Close(_adapter);

    private static void Close(uint handle) => D3DKMTCloseAdapter(&handle);

    [StructLayout(LayoutKind.Sequential, Pack = 4)] private struct AdapterInfo { public uint Handle; public long Luid; public uint Sources; public int PreciseRegions; }
    [StructLayout(LayoutKind.Sequential)] private struct EnumAdapters { public uint Count; public AdapterInfo* Adapters; }
    [StructLayout(LayoutKind.Sequential)] private struct QueryAdapterInfo { public uint Adapter; public int Type; public void* Data; public uint Size; }

    [DllImport("gdi32.dll")] private static extern int D3DKMTEnumAdapters2(EnumAdapters* list);
    [DllImport("gdi32.dll")] private static extern int D3DKMTCloseAdapter(uint* handle);
    [DllImport("gdi32.dll")] private static extern int D3DKMTQueryStatistics(byte* statistics);
    [DllImport("gdi32.dll")] private static extern int D3DKMTQueryAdapterInfo(QueryAdapterInfo* query);
}
