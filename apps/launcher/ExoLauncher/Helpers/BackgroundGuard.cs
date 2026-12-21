namespace ExoLauncher.Helpers;

internal static class BackgroundGuard
{
    private const int MaxLogged = 256;
    private static readonly long LogWindow = 600_000;
    private static readonly Lock Gate = new();
    private static readonly Dictionary<string, long> Logged = new(StringComparer.Ordinal);
    internal static readonly AsyncLocal<Action<string>?> Observer = new();
    internal static Func<long> Clock = () => Environment.TickCount64;

    internal static void Run(Action action, CancellationToken ct = default)
    {
        try { action(); }
        catch (Exception ex) { Warn(ex, ct); }
    }

    internal static async Task RunAsync(Func<Task> action, CancellationToken ct = default)
    {
        try { await action().ConfigureAwait(false); }
        catch (Exception ex) { Warn(ex, ct); }
    }

    internal static void Queue(Action action, CancellationToken ct = default) => _ = Task.Run(() => Run(action, ct), ct);

    internal static void QueueAsync(Func<Task> action, CancellationToken ct = default) => _ = Task.Run(() => RunAsync(action, ct), ct);

    internal static void Detach(Func<Task> action, CancellationToken ct = default) => _ = RunAsync(action, ct);

    internal static async Task Observe(Task task, CancellationToken ct = default)
    {
        try { await task.ConfigureAwait(false); }
        catch (Exception ex) { Warn(ex, ct); }
    }

    internal static void Warn(Exception ex, CancellationToken ct = default)
    {
        var cancellation = ex is OperationCanceledException;
        if (cancellation && ct.IsCancellationRequested) return;
        var type = ex.GetType().Name;
        var frame = CrashBreadcrumb.FirstExoFrame(ex);
        if (!Track((cancellation ? "cancel" : type) + "|" + frame)) return;
        var line = cancellation ? $"Background work cancelled: {frame}" : $"Background failure ignored: {type} at {frame}.";
        if (cancellation) AppLog.Info(line);
        else AppLog.Warn(line);
        try { Observer.Value?.Invoke(line); } catch { }
    }

    internal static bool Track(string key)
    {
        lock (Gate)
        {
            var now = Clock();
            if (Logged.TryGetValue(key, out var seen) && now >= seen && now - seen < LogWindow) return false;
            if (Logged.Count >= MaxLogged) Logged.Clear();
            Logged[key] = now;
            return true;
        }
    }

    internal static int LoggedCountForTests { get { lock (Gate) return Logged.Count; } }

    internal static void ResetForTests()
    {
        lock (Gate) Logged.Clear();
        Clock = () => Environment.TickCount64;
        Observer.Value = null;
    }
}
