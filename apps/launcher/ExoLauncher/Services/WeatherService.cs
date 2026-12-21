using System.Text.Json;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

internal sealed class WeatherService(
    SettingsService settings, WeatherClient client, Func<DateTimeOffset> clock,
    Func<CancellationToken, Task<(double Lat, double Lon)?>> locate, CancellationToken lifetime = default)
{
    private sealed record Choice(string Mode, WeatherPlace? Place);
    private sealed record Snapshot(int Schema, Choice Choice, string Coordinates, long AttributedAt, Weather Weather);
    private const int CacheLimit = 512 * 1024;
    private static string CachePath => Path.Combine(PathHelper.AppDataDir, "weather.json");
    private readonly Lock _gate = new();
    private Snapshot? _snapshot;
    private bool _loaded;
    private Task<WeatherReply>? _flight;
    private CancellationTokenSource? _refresh;
    private DateTimeOffset _retryAt;
    private string? _failure;

    private static Choice ReadChoice(AppSettings current) => current.WeatherMode switch
    {
        "auto" => new("auto", null),
        "place" when current.WeatherPlaceName is { } name && current.WeatherPlaceLat is { } lat && current.WeatherPlaceLon is { } lon =>
            new("place", new(name, current.WeatherPlaceDetail ?? "", lat, lon)),
        _ => new("off", null),
    };

    internal WeatherSetReply SetPlace(string? mode, WeatherPlace? place)
    {
        if (mode is not ("auto" or "place" or "off") || mode == "place" && place is not { Valid: true })
            return new(false);
        if (mode != "place") place = null;
        lock (_gate)
        {
            var choice = new Choice(mode, place);
            if (ReadChoice(settings.Shared) == choice) return new(true);
            try
            {
                settings.UpdateProfile(current =>
                {
                    current.WeatherMode = mode;
                    current.WeatherPlaceName = place?.Name;
                    current.WeatherPlaceDetail = place?.Detail;
                    current.WeatherPlaceLat = place?.Lat;
                    current.WeatherPlaceLon = place?.Lon;
                });
            }
            catch (InvalidOperationException) { return new(false); }
            if (ReadChoice(settings.Shared) != choice) return new(false);
            _refresh?.Cancel();
            _refresh = null;
            _flight = null;
            _snapshot = null;
            _loaded = true;
            _failure = null;
            try { if (File.Exists(CachePath)) DeletionGate.DeleteFile(CachePath); }
            catch (Exception) { }
            return new(true);
        }
    }

    internal Task<WeatherPlacesReply> PlacesAsync(string? query, CancellationToken ct) =>
        ReadChoice(settings.Shared).Mode == "off" ? Task.FromResult(new WeatherPlacesReply(true, [])) : client.PlacesAsync(query, ct);

    internal Task<WeatherReply> GetAsync(bool force, CancellationToken ct = default)
    {
        lock (_gate)
        {
            var choice = ReadChoice(settings.Shared);
            if (choice.Mode == "off") return Task.FromResult(new WeatherReply(true, "off", "off"));
            if (choice.Place is { Valid: false }) return Task.FromResult(new WeatherReply(false, "noLocation", "place"));
            if (!_loaded)
            {
                _snapshot = Load();
                _loaded = true;
            }
            var now = clock();
            var cached = _snapshot is { } entry && entry.Choice == choice && entry.Weather.Unit == client.Unit
                && Fresh(entry.Weather.FetchedAt, now, TimeSpan.FromDays(1)) ? entry : null;
            if (!force && _failure is { } failure && now < _retryAt)
                return Task.FromResult(Fallback(choice, cached, failure));
            if (!force && cached is not null && Fresh(cached.Weather.FetchedAt, now, TimeSpan.FromMinutes(15)))
                return Task.FromResult(Ready(cached));
            if (_flight is null || _flight.IsCompleted)
            {
                var refresh = CancellationTokenSource.CreateLinkedTokenSource(lifetime);
                _refresh = refresh;
                _flight = Task.Run(() => RefreshAsync(choice, cached, refresh));
            }
            if (!force && cached is not null && Fresh(cached.Weather.FetchedAt, now, TimeSpan.FromHours(3)))
                return Task.FromResult(Ready(cached));
            return _flight.WaitAsync(ct);
        }
    }

    private static bool Fresh(long at, DateTimeOffset now, TimeSpan limit) =>
        at <= now.ToUnixTimeMilliseconds() && at >= (now - limit).ToUnixTimeMilliseconds();

    private static WeatherReply Ready(Snapshot entry) =>
        new(true, "ready", entry.Choice.Mode, entry.Choice.Place, entry.Weather);

    private WeatherReply Fallback(Choice choice, Snapshot? cached, string failure) =>
        failure == "unavailable" && cached is not null && Fresh(cached.Weather.FetchedAt, clock(), TimeSpan.FromDays(1))
            ? Ready(cached) : new(false, failure, choice.Mode, choice.Place);

    private async Task<WeatherReply> RefreshAsync(Choice choice, Snapshot? cached, CancellationTokenSource refresh)
    {
        var ct = refresh.Token;
        var failure = "unavailable";
        Snapshot? updated = null;
        try
        {
            var now = clock();
            string coordinates;
            if (choice.Place is { } place)
            {
                coordinates = FormattableString.Invariant($"{place.Lat:F2},{place.Lon:F2}");
            }
            else
            {
                failure = "noLocation";
                var point = await locate(ct).ConfigureAwait(false);
                if (point is not { Lat: >= -90 and <= 90, Lon: >= -180 and <= 180 } position)
                    throw new InvalidOperationException();
                coordinates = FormattableString.Invariant($"{position.Lat:F2},{position.Lon:F2}");
                failure = "unavailable";
            }
            ct.ThrowIfCancellationRequested();
            var name = choice.Place?.Name ?? (cached?.Coordinates == coordinates ? cached.Weather.Place : null);
            var reuse = cached is not null && Fresh(cached.AttributedAt, now, TimeSpan.FromDays(1)) &&
                cached.Weather.Attribution.Logo.Length > 0;
            var attribution = reuse ? cached!.Weather.Attribution : null;
            var weather = await client.ForecastAsync(coordinates, name, attribution, now, ct).ConfigureAwait(false);
            updated = new(1, choice, coordinates, reuse ? cached!.AttributedAt : now.ToUnixTimeMilliseconds(), weather);
        }
        catch (Exception) { }

        lock (_gate)
        {
            using (refresh)
            {
                if (_refresh != refresh || ct.IsCancellationRequested)
                {
                    if (_refresh == refresh) _refresh = null;
                    var current = ReadChoice(settings.Shared);
                    return current.Mode == "off" ? new(true, "off", "off") : new(false, "unavailable", current.Mode, current.Place);
                }
                _refresh = null;
                if (updated is null)
                {
                    _failure = failure;
                    _retryAt = clock().AddMinutes(failure == "noLocation" ? 15 : 1);
                    return Fallback(choice, cached, failure);
                }
                _failure = null;
                _snapshot = updated;
                Save(updated);
                return Ready(updated);
            }
        }
    }

    private static Snapshot? Load()
    {
        try
        {
            using var stream = File.OpenRead(CachePath);
            if (stream.Length > CacheLimit) return null;
            var entry = JsonSerializer.Deserialize<Snapshot>(stream, JsonSerializerOptions.Web);
            if (entry is not { Schema: 1, Weather: { Place: not null, Current.Condition: not null,
                Hours.Length: <= 12, Days.Length: <= 7, Attribution: { Name: not null, LegalUrl: not null, Logo: not null } } })
                return null;
            return entry.Weather.Hours.All(hour => hour?.Condition is not null) &&
                entry.Weather.Days.All(day => day?.Condition is not null) ? entry : null;
        }
        catch (Exception) { return null; }
    }

    private static void Save(Snapshot entry)
    {
        try
        {
            var bytes = JsonSerializer.SerializeToUtf8Bytes(entry, JsonSerializerOptions.Web);
            if (bytes.Length <= CacheLimit) AtomicFile.WriteAllBytes(CachePath, bytes);
        }
        catch (Exception) { }
    }
}
