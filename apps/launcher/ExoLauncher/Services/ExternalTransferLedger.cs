using ExoLauncher.Adapters;

namespace ExoLauncher.Services;

internal sealed class ExternalTransferLedger
{
    internal readonly record struct Line(
        string GameId,
        string Title,
        string Store,
        string State,
        bool External,
        string? Phase = null,
        double? Percent = null,
        long? BytesDownloaded = null,
        long? BytesToDownload = null);

    internal const int MissingScansBeforeRemoval = 3;

    private readonly Dictionary<string, Line> _byId = new(StringComparer.OrdinalIgnoreCase);
    private readonly List<string> _order = new();
    private readonly Dictionary<string, int> _misses = new(StringComparer.OrdinalIgnoreCase);

    internal int Count => _byId.Count;

    internal IReadOnlyList<Line> Lines()
    {
        var lines = new List<Line>(_byId.Count);
        foreach (var id in _order)
            if (_byId.TryGetValue(id, out var line))
                lines.Add(line);
        return lines;
    }

    internal bool Has(string gameId) => _byId.ContainsKey(gameId);

    internal bool HasActive(string gameId) =>
        _byId.TryGetValue(gameId, out var line) && line.State is "downloading" or "installing" or "verifying" or "allocating";

    internal bool Observe(string gameId, string title, string store, SteamTransferReading reading)
    {
        if (reading.State == SteamTransferState.None) return Remove(gameId);
        var next = LineFor(gameId, title, store, reading);
        _misses.Remove(gameId);
        if (_byId.TryGetValue(gameId, out var existing))
        {
            _byId[gameId] = next;
            return existing != next;
        }
        _byId[gameId] = next;
        _order.Add(gameId);
        return true;
    }

    internal bool UpdateReading(string gameId, SteamTransferReading reading)
    {
        if (reading.State == SteamTransferState.None || !_byId.TryGetValue(gameId, out var line)) return false;
        var next = line with
        {
            State = Text(reading.State),
            Phase = Phase(reading.State),
            Percent = reading.Percent,
            BytesDownloaded = reading.Done,
            BytesToDownload = reading.Total,
        };
        if (next == line) return false;
        _byId[gameId] = next;
        return true;
    }

    internal bool Remove(string gameId)
    {
        _misses.Remove(gameId);
        if (!_byId.Remove(gameId)) return false;
        _order.RemoveAll(id => string.Equals(id, gameId, StringComparison.OrdinalIgnoreCase));
        return true;
    }

    internal bool Prune(Func<string, bool> keep)
    {
        var changed = false;
        foreach (var id in _order.ToArray())
        {
            if (keep(id))
            {
                _misses.Remove(id);
                continue;
            }
            var misses = _misses.GetValueOrDefault(id) + 1;
            _misses[id] = misses;
            if (misses >= MissingScansBeforeRemoval) changed |= Remove(id);
        }
        return changed;
    }

    internal static Line LineFor(string gameId, string title, string store, SteamTransferReading reading) =>
        new(gameId, title, store, Text(reading.State), true,
            Phase(reading.State), reading.Percent, reading.Done, reading.Total);

    internal static string? Phase(SteamTransferState state) => state switch
    {
        SteamTransferState.Staging => "installing",
        SteamTransferState.Downloading => "downloading",
        SteamTransferState.Verifying => "verifying",
        SteamTransferState.Allocating => "allocating",
        _ => null,
    };

    internal static string Text(SteamTransferState state) => state switch
    {
        SteamTransferState.Staging => "installing",
        SteamTransferState.Verifying => "verifying",
        SteamTransferState.Allocating => "allocating",
        SteamTransferState.Paused => "paused",
        SteamTransferState.Queued => "queued",
        _ => "downloading",
    };
}
