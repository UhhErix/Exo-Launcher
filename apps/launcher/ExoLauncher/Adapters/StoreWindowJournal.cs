using System.Text.Json;

namespace ExoLauncher.Adapters;

internal static class StoreWindowJournal
{
    private static readonly object Gate = new();
    private static FileStream? s_owner;
    private static bool s_decided;
    private static bool s_off;
    private static readonly object FileGate = new();
    private static (long Seq, IReadOnlyList<StoreWindowEngine.HiddenWindow> Hidden)? s_pending;
    private static long s_seq;
    private static long s_written;
    private static Task? s_writer;

    internal static string Path => System.IO.Path.Combine(PathHelper.AppDataDir, "store-windows.json");

    private static bool Owns()
    {
        lock (Gate)
        {
            if (!s_decided)
            {
                s_decided = true;
                if (!HostMode.IsDisposable)
                {
                    try
                    {
                        Directory.CreateDirectory(PathHelper.AppDataDir);
                        s_owner = new FileStream(Path + ".owner", FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None);
                    }
                    catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
                }
            }
            return s_owner is not null && !s_off;
        }
    }

    internal static bool Save(IReadOnlyList<StoreWindowEngine.HiddenWindow> hidden, bool durable)
    {
        if (HostMode.IsDisposable) return true;
        if (!Owns()) return !durable;
        long seq;
        lock (Gate)
        {
            seq = ++s_seq;
            if (!durable)
            {
                s_pending = (seq, hidden);
                s_writer ??= Task.Run(Drain);
                return true;
            }
        }
        if (WriteIfNewer(seq, hidden)) return true;
        lock (Gate)
            if (s_pending is not { } waiting || waiting.Seq < seq) s_pending = (seq, hidden);
        return false;
    }

    internal static void Flush(TimeSpan upTo)
    {
        Task? writer;
        lock (Gate)
        {
            if (s_writer is null && s_pending is not null) s_writer = Task.Run(Drain);
            writer = s_writer;
        }
        try { writer?.Wait(upTo); }
        catch (AggregateException) { }
    }

    private static void Drain()
    {
        while (true)
        {
            (long Seq, IReadOnlyList<StoreWindowEngine.HiddenWindow> Hidden) next;
            lock (Gate)
            {
                if (s_pending is not { } pending)
                {
                    s_writer = null;
                    return;
                }
                next = pending;
                s_pending = null;
            }
            if (WriteIfNewer(next.Seq, next.Hidden)) continue;
            lock (Gate)
            {
                if (s_pending is not null) continue;
                s_pending = next;
                s_writer = null;
                return;
            }
        }
    }

    private static bool WriteIfNewer(long seq, IReadOnlyList<StoreWindowEngine.HiddenWindow> hidden)
    {
        lock (FileGate)
        {
            if (seq <= s_written) return true;
            if (!Write(hidden)) return false;
            s_written = seq;
            return true;
        }
    }
    private static bool Write(IReadOnlyList<StoreWindowEngine.HiddenWindow> hidden)
    {
        try
        {
            if (hidden.Count == 0 && !File.Exists(Path)) return true;
            var tmp = Path + ".exo-tmp";
            File.WriteAllText(tmp, JsonSerializer.Serialize(hidden.Select(h => new[] { h.Handle, h.ProcessId, h.ExStyle })));
            File.Move(tmp, Path, overwrite: true);
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn("Store windows: the list of hidden windows could not be saved: " + ex.Message);
            return false;
        }
    }

    internal static IReadOnlyList<StoreWindowEngine.HiddenWindow>? Load()
    {
        if (!Owns()) return null;
        try
        {
            if (!File.Exists(Path)) return [];
            var rows = JsonSerializer.Deserialize<long[][]>(File.ReadAllText(Path)) ?? [];
            return [.. rows.Where(r => r is { Length: 3 } && r[1] is > 0 and <= int.MaxValue)
                .Select(r => new StoreWindowEngine.HiddenWindow(r[0], (int)r[1], r[2]))];
        }
        catch (JsonException)
        {
            return [];
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn("Store windows: the list of windows hidden before could not be read; it is kept for the next start.");
            lock (Gate) s_off = true;
            return null;
        }
    }
}