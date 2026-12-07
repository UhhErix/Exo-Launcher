namespace ExoLauncher.Services.DiscordClient;

internal enum WatchStep
{
    None,
    Watching,
    Ask,
    Connect,
    Retry,
    Ended,
}

internal sealed class WatchedStream(string key, string userId)
{
    internal string Key { get; } = key;
    internal string UserId { get; } = userId;
    internal long Generation { get; set; } = 1;
    internal long Asked { get; set; } = 1;
    internal long Opened { get; set; }
    internal int Retries { get; set; }
    internal string? Server { get; set; }
    internal string? Channel { get; set; }
    internal string? Endpoint { get; set; }
    internal string? Token { get; set; }
}

internal readonly record struct WatchMove(WatchStep Step, WatchedStream? Stream = null, int DelayMs = 0);

internal sealed class StreamWatches
{
    internal static readonly int[] Backoff = [1_000, 2_500, 5_000];
    private const int DeleteMemoryMs = 5_000;
    private readonly Dictionary<string, WatchedStream> _streams = [];
    private readonly Dictionary<string, (int Count, long At)> _askedDeletes = [];

    internal int Count => _streams.Count;
    internal bool Has(string key) => _streams.ContainsKey(key);
    internal WatchedStream? Find(string key) => _streams.GetValueOrDefault(key);
    internal IReadOnlyCollection<string> Keys => _streams.Keys;

    internal WatchMove Watch(string key, string userId, long now)
    {
        Prune(now);
        if (_streams.TryGetValue(key, out var stream)) return new WatchMove(WatchStep.Watching, stream);
        var watch = new WatchedStream(key, userId);
        _streams[key] = watch;
        return new WatchMove(WatchStep.Ask, watch);
    }

    internal List<WatchedStream> Stop(string? userId, long now)
    {
        Prune(now);
        var stopped = _streams.Values.Where(w => userId is null || w.UserId == userId).ToList();
        foreach (var watch in stopped)
        {
            _streams.Remove(watch.Key);
            _askedDeletes[watch.Key] = _askedDeletes.TryGetValue(watch.Key, out var asked) ? (asked.Count + 1, now) : (1, now);
        }
        return stopped;
    }

    internal List<WatchedStream> TakeAll()
    {
        var all = _streams.Values.ToList();
        _streams.Clear();
        return all;
    }

    internal void Abandon(WatchedStream stream) => _streams.Remove(stream.Key);

    internal void Opened(WatchedStream stream) => stream.Opened = stream.Generation;

    internal WatchMove Create(string key, string? server, string? channel)
    {
        if (!_streams.TryGetValue(key, out var stream) || stream.Asked != stream.Generation) return new WatchMove(WatchStep.None);
        stream.Server = server;
        stream.Channel = channel;
        return Ready(stream);
    }

    internal WatchMove Update(string key, string? endpoint, string? token)
    {
        if (!_streams.TryGetValue(key, out var stream) || stream.Asked != stream.Generation) return new WatchMove(WatchStep.None);
        stream.Endpoint = endpoint;
        stream.Token = token;
        return Ready(stream);
    }

    internal WatchMove Delete(string key, long now)
    {
        if (_askedDeletes.TryGetValue(key, out var asked))
        {
            if (asked.Count <= 1) _askedDeletes.Remove(key);
            else _askedDeletes[key] = (asked.Count - 1, asked.At);
            return new WatchMove(WatchStep.None);
        }
        if (!_streams.TryGetValue(key, out var stream)) return new WatchMove(WatchStep.None);
        stream.Generation++;
        stream.Asked = 0;
        stream.Opened = 0;
        stream.Server = stream.Channel = stream.Endpoint = stream.Token = null;
        if (stream.Retries >= Backoff.Length)
        {
            _streams.Remove(key);
            return new WatchMove(WatchStep.Ended, stream);
        }
        return new WatchMove(WatchStep.Retry, stream, Backoff[stream.Retries++]);
    }

    internal WatchMove RetryDue(string key, long generation, long now)
    {
        Prune(now);
        if (!_streams.TryGetValue(key, out var stream) || stream.Generation != generation || stream.Asked != 0) return new WatchMove(WatchStep.None);
        stream.Asked = stream.Generation;
        return new WatchMove(WatchStep.Ask, stream);
    }

    private static WatchMove Ready(WatchedStream stream) =>
        stream.Opened == stream.Generation || stream.Server is null || stream.Endpoint is null || stream.Token is null
            ? new WatchMove(WatchStep.None)
            : new WatchMove(WatchStep.Connect, stream);

    private void Prune(long now)
    {
        if (_askedDeletes.Count == 0) return;
        List<string>? old = null;
        foreach (var (key, asked) in _askedDeletes)
            if (now - asked.At > DeleteMemoryMs) (old ??= []).Add(key);
        if (old is null) return;
        foreach (var key in old) _askedDeletes.Remove(key);
    }
}
