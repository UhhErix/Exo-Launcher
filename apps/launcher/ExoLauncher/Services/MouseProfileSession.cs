namespace ExoLauncher.Services;

internal sealed class MouseProfileSession
{
    private readonly Dictionary<string, bool> _running = new(StringComparer.Ordinal);
    private bool _armed;

    internal bool Armed => _armed;

    internal IReadOnlyList<(string Id, bool IsRunning)> Observe(string? gameId, bool isRunning)
    {
        if (string.IsNullOrEmpty(gameId)) return [];
        if (_running.TryGetValue(gameId, out var was) && was == isRunning) return [];
        _running[gameId] = isRunning;
        if (!_armed) return [];
        return [(gameId, isRunning)];
    }

    internal IReadOnlyList<(string Id, bool IsRunning)> Arm(IEnumerable<string>? runningNow)
    {
        _armed = true;
        if (runningNow is not null)
        {
            foreach (var id in runningNow)
            {
                if (string.IsNullOrEmpty(id) || _running.ContainsKey(id)) continue;
                _running[id] = true;
            }
        }
        var replay = new List<(string Id, bool IsRunning)>();
        foreach (var (id, on) in _running)
        {
            if (on) replay.Add((id, true));
        }
        return replay;
    }

    internal bool PageClosed() => _armed;

    internal void Shutdown()
    {
        _armed = false;
        _running.Clear();
    }
}
