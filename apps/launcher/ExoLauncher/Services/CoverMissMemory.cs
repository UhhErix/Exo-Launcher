using System.Text.Json;

namespace ExoLauncher.Services;

/// <summary>
/// Games whose art search found nothing, remembered for a day so a warm does not ask the shared cache, the store
/// searches and the catalogs again on every launch. Kept in <c>cover-misses.json</c> beside the covers, so it survives
/// a restart. "Find cover" (CoverArtService.RefetchComputedAsync) forgets a game at once. Ways this could fail silently:
/// - a game is suppressed forever (the file never expires an entry, so an old miss blocks art a store added later);
/// - a corrupt file throws and every warm fails (a corrupt file must read as empty);
/// - "Find cover" does not clear the entry, so the button does nothing.
/// </summary>
internal sealed class CoverMissMemory(string path)
{
    internal static readonly TimeSpan Window = TimeSpan.FromHours(24);
    internal static CoverMissMemory Default { get; } = new(Path.Combine(CoverArtService.CacheRoot, "cover-misses.json"));

    private const int BatchSize = 32;
    private readonly Lock _gate = new();
    private readonly Dictionary<string, DateTimeOffset> _entries = new(StringComparer.Ordinal);
    private HashSet<string>? _forgottenBeforeLoad;
    private bool _loaded;
    private int _batches;
    private int _changes;
    private DateTimeOffset _lastMiss;

    internal IDisposable BeginBatch()
    {
        lock (_gate) _batches++;
        return new Batch(this);
    }

    private sealed class Batch(CoverMissMemory owner) : IDisposable
    {
        private CoverMissMemory? _owner = owner;

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _owner, null) is not { } memory) return;
            lock (memory._gate)
            {
                memory._batches--;
                if (memory._changes != 0) memory.Load();
                memory.Save();
            }
        }
    }

    internal bool Suppressed(string gameId, DateTimeOffset now)
    {
        lock (_gate)
        {
            Load();
            return _entries.TryGetValue(gameId, out var missedAt) && now >= missedAt && now - missedAt < Window;
        }
    }

    internal void Remember(string gameId, DateTimeOffset now)
    {
        lock (_gate)
        {
            Load();
            _lastMiss = now;
            if (!_entries.TryGetValue(gameId, out var previous) || previous != now)
            {
                _entries[gameId] = now;
                _changes++;
            }
            if (_batches == 0 || _changes >= BatchSize) Save();
        }
    }

    internal void Forget(string gameId)
    {
        lock (_gate)
        {
            Load();
            var changed = _entries.Remove(gameId);
            if (!_loaded) changed |= (_forgottenBeforeLoad ??= new(StringComparer.Ordinal)).Add(gameId);
            if (changed) _changes++;
            if (_batches == 0 || _changes >= BatchSize) Save();
        }
    }

    private void Load()
    {
        if (_loaded) return;
        try
        {
            using var input = File.OpenRead(path);
            using var doc = JsonDocument.Parse(input);
            if (doc.RootElement.ValueKind == JsonValueKind.Object)
                foreach (var row in doc.RootElement.EnumerateObject())
                    if (row.Value.ValueKind == JsonValueKind.String && row.Value.TryGetDateTimeOffset(out var at) &&
                        _forgottenBeforeLoad?.Contains(row.Name) != true)
                        _entries.TryAdd(row.Name, at);
        }
        catch (Exception ex) when (ex is FileNotFoundException or DirectoryNotFoundException) { }
        catch (JsonException) { AppLog.Debug("Cover miss memory unreadable, starting empty."); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            AppLog.Debug("Cover miss memory unavailable: " + ex.GetType().Name);
            return;
        }
        _forgottenBeforeLoad = null;
        _loaded = true;
    }

    private void Save()
    {
        if (_changes == 0 || !_loaded) return;
        foreach (var (key, at) in _entries)
            if (_lastMiss - at >= Window) _entries.Remove(key);
        try
        {
            AtomicFile.WriteJson(path, _entries);
            _changes = 0;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            AppLog.Debug("Cover miss memory not saved: " + ex.GetType().Name);
        }
    }
}

/// <summary>
/// Notes whether a cover request failed on the network during the warm that is running. A store that answered (a match, or
/// a 404 for "no such art") is a real answer; an unreachable or failing one (no response, a timeout, a 5xx) is not, so the warm
/// remembers no miss for that game.
/// </summary>
internal sealed class CoverNetworkWatch(HttpMessageHandler inner) : DelegatingHandler(inner)
{
    /// <summary>The warm running in this async flow; null outside a warm.</summary>
    internal static readonly System.Threading.AsyncLocal<WarmFlag?> Current = new();

    internal sealed record SteamListing(string AppId, Dictionary<string, string>? Assets);

    internal sealed class WarmFlag
    {
        internal SteamListing? Steam { get; set; }
        public bool Failed { get; private set; }
        internal void Mark() => Failed = true;
    }

    protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
    {
        HttpResponseMessage response;
        try
        {
            response = await base.SendAsync(request, cancellationToken).ConfigureAwait(false);
        }
        catch (Exception ex) when (ex is HttpRequestException or OperationCanceledException or IOException)
        {
            Current.Value?.Mark();
            throw;
        }
        if ((int)response.StatusCode >= 500 ||
            response.StatusCode is System.Net.HttpStatusCode.RequestTimeout or System.Net.HttpStatusCode.TooManyRequests)
            Current.Value?.Mark();
        return response;
    }
}
