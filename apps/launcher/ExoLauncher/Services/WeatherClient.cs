using System.Globalization;
using System.Net.Http.Headers;
using System.Text.Json;

namespace ExoLauncher.Services;

internal sealed record WeatherPlace(string Name, string Detail, double Lat, double Lon)
{
    internal bool Valid => !string.IsNullOrWhiteSpace(Name) && Name.Length <= 256 && Detail is { Length: <= 512 }
        && !Name.Any(char.IsControl) && !Detail.Any(char.IsControl) && Lat is >= -90 and <= 90 && Lon is >= -180 and <= 180;
}

internal sealed record WeatherNow(int Temp, int FeelsLike, string Condition, bool Daylight, int Humidity, int Wind);
internal sealed record WeatherHour(long At, int Temp, string Condition, bool Daylight, int PrecipChance);
internal sealed record WeatherDay(long At, int High, int Low, string Condition, int PrecipChance);
internal sealed record WeatherAttribution(string Name, string LegalUrl, string Logo);
internal sealed record Weather(string Place, string Unit, long FetchedAt, WeatherNow Current,
    WeatherHour[] Hours, WeatherDay[] Days, WeatherAttribution Attribution);
internal sealed record WeatherReply(bool Ok, string State, string Mode, WeatherPlace? Place = null, Weather? Weather = null);
internal sealed record WeatherPlacesReply(bool Ok, WeatherPlace[] Places);
internal sealed record WeatherSetReply(bool Ok);

internal sealed class WeatherClient(HttpClient http, AppleWeatherTokenProvider tokens, string language, TimeZoneInfo zone, bool metric)
{
    private const string Maps = "https://maps-api.apple.com/v1/";
    private const string WeatherKit = "https://weatherkit.apple.com/";
    private readonly string _lang = Uri.EscapeDataString(string.IsNullOrEmpty(language) ? "en" : language);
    private readonly string _timeZone = Uri.EscapeDataString(zone.HasIanaId ? zone.Id :
        TimeZoneInfo.TryConvertWindowsIdToIanaId(zone.Id, out var id) ? id : "Etc/UTC");

    internal string Unit => metric ? "C" : "F";

    internal static WeatherClient Create(HttpClient http, Func<DateTimeOffset> clock) =>
        new(http, new AppleWeatherTokenProvider(http, clock, Environment.GetEnvironmentVariable),
            CultureInfo.CurrentUICulture.Name, TimeZoneInfo.Local, RegionInfo.CurrentRegion.IsMetric);

    private async Task<JsonDocument> GetAsync(string url, string? token, CancellationToken ct)
    {
        if (token is null) throw new InvalidOperationException();
        using var request = new HttpRequestMessage(HttpMethod.Get, url);
        request.Headers.Authorization = new AuthenticationHeaderValue("Bearer", token);
        return await AppleWeatherTokenProvider.SendAsync(http, request, 2 * 1024 * 1024, ct).ConfigureAwait(false);
    }

    private static string? Text(JsonElement row, string field) =>
        row.ValueKind == JsonValueKind.Object && row.TryGetProperty(field, out var value) && value.ValueKind == JsonValueKind.String &&
        value.GetString()?.Trim() is { Length: > 0 } text ? text : null;

    private static JsonElement Address(JsonElement row) =>
        row.ValueKind == JsonValueKind.Object && row.TryGetProperty("structuredAddress", out var address) ? address : default;

    private static bool Point(JsonElement row, string field, out double lat, out double lon)
    {
        lat = lon = 0;
        if (row.ValueKind != JsonValueKind.Object || !row.TryGetProperty(field, out var point) || point.ValueKind != JsonValueKind.Object ||
            !point.TryGetProperty("latitude", out var a) || a.ValueKind != JsonValueKind.Number ||
            !point.TryGetProperty("longitude", out var b) || b.ValueKind != JsonValueKind.Number) return false;
        lat = a.GetDouble();
        lon = b.GetDouble();
        return true;
    }

    private const string PlaceKinds = "Country,AdministrativeArea,SubAdministrativeArea,Locality,SubLocality,PostalCode";

    private static IEnumerable<JsonElement> Rows(JsonElement root) =>
        root.ValueKind == JsonValueKind.Object && root.TryGetProperty("results", out var rows) && rows.ValueKind == JsonValueKind.Array
            ? rows.EnumerateArray() : throw new InvalidDataException();

    private static void Add(List<WeatherPlace> places, WeatherPlace place)
    {
        if (place.Valid && !places.Any(p => p.Name == place.Name && p.Detail == place.Detail)) places.Add(place);
    }

    private static void AddCompletions(JsonElement root, List<WeatherPlace> places)
    {
        foreach (var row in Rows(root))
        {
            if (row.ValueKind != JsonValueKind.Object || !row.TryGetProperty("displayLines", out var lines) ||
                lines.ValueKind != JsonValueKind.Array || lines.GetArrayLength() == 0 || lines[0].ValueKind != JsonValueKind.String ||
                lines[0].GetString()?.Trim() is not { Length: > 0 } name || !Point(row, "location", out var lat, out var lon)) continue;
            var detail = lines.GetArrayLength() > 1 && lines[1].ValueKind == JsonValueKind.String ? lines[1].GetString()!.Trim() : "";
            Add(places, new WeatherPlace(name, detail, lat, lon));
            if (places.Count == 6) break;
        }
    }

    private static void AddGeocoded(JsonElement root, List<WeatherPlace> places)
    {
        foreach (var row in Rows(root))
        {
            var address = Address(row);
            if ((Text(address, "locality") ?? Text(row, "name")) is not { } name || !Point(row, "coordinate", out var lat, out var lon)) continue;
            var detail = string.Join(", ", new[] { Text(address, "administrativeArea"), Text(row, "country") }.OfType<string>());
            Add(places, new WeatherPlace(name, detail, lat, lon));
            if (places.Count == 6) break;
        }
    }

    private static string Required(JsonElement row, string field) => Text(row, field) ?? throw new InvalidDataException();

    internal async Task<WeatherPlacesReply> PlacesAsync(string? query, CancellationToken ct)
    {
        if (string.IsNullOrWhiteSpace(query)) return new(true, []);
        if (query.Length > 256) return new(false, []);
        try
        {
            var token = await tokens.MapsAsync(ct).ConfigureAwait(false);
            var q = Uri.EscapeDataString(query.Trim());
            var places = new List<WeatherPlace>();
            try
            {
                using var doc = await GetAsync($"{Maps}searchAutocomplete?q={q}&resultTypeFilter=Address&includeAddressCategories={PlaceKinds}&lang={_lang}", token, ct).ConfigureAwait(false);
                AddCompletions(doc.RootElement, places);
            }
            catch (Exception ex) when (ex is JsonException or InvalidDataException)
            {
                ct.ThrowIfCancellationRequested();
            }
            if (places.Count == 0)
            {
                using var doc = await GetAsync($"{Maps}geocode?q={q}&lang={_lang}", token, ct).ConfigureAwait(false);
                AddGeocoded(doc.RootElement, places);
            }
            return new(true, places.ToArray());
        }
        catch (Exception) when (!ct.IsCancellationRequested) { return new(false, []); }
    }

    private async Task<string> LocalityAsync(string coordinates, CancellationToken ct)
    {
        try
        {
            var token = await tokens.MapsAsync(ct).ConfigureAwait(false);
            using var doc = await GetAsync($"{Maps}reverseGeocode?loc={coordinates}&lang={_lang}", token, ct).ConfigureAwait(false);
            var address = Address(Rows(doc.RootElement).FirstOrDefault());
            return Text(address, "locality") ?? Text(address, "subLocality") ?? Text(address, "administrativeArea") ?? "";
        }
        catch (Exception) when (!ct.IsCancellationRequested) { return ""; }
    }

    internal const string LegalAttribution = "https://developer.apple.com/weatherkit/data-source-attribution/";

    internal static readonly WeatherAttribution FallbackAttribution = new("Apple Weather", LegalAttribution, "");

    private static string LogoUrl(string? value)
    {
        var origin = new Uri(WeatherKit);
        return value is not null && Uri.TryCreate(origin, value, out var uri) &&
            uri.Scheme == origin.Scheme && uri.Host == origin.Host && uri.IsDefaultPort && uri.UserInfo.Length == 0
            ? uri.AbsoluteUri : "";
    }

    private async Task<WeatherAttribution> AttributionAsync(CancellationToken ct)
    {
        try
        {
            var token = await tokens.WeatherAsync(ct).ConfigureAwait(false);
            using var doc = await GetAsync($"{WeatherKit}attribution/{_lang}", token, ct).ConfigureAwait(false);
            var row = doc.RootElement;
            return new(Text(row, "serviceName") ?? FallbackAttribution.Name,
                LegalAttribution, LogoUrl(Text(row, "logoDark@2x")));
        }
        catch (Exception) when (!ct.IsCancellationRequested) { return FallbackAttribution; }
    }

    internal async Task<Weather> ForecastAsync(string coordinates, string? name, WeatherAttribution? attribution,
        DateTimeOffset now, CancellationToken ct)
    {
        var locality = string.IsNullOrEmpty(name) ? LocalityAsync(coordinates, ct) : Task.FromResult(name);
        var credit = attribution is null ? AttributionAsync(ct) : Task.FromResult(attribution);
        var forecast = ReadForecastAsync(coordinates, now, ct);
        await Task.WhenAll(locality, credit, forecast).ConfigureAwait(false);
        var data = await forecast.ConfigureAwait(false);
        return new(await locality.ConfigureAwait(false), Unit, now.ToUnixTimeMilliseconds(), data.Current,
            data.Hours, data.Days, await credit.ConfigureAwait(false));
    }

    private async Task<(WeatherNow Current, WeatherHour[] Hours, WeatherDay[] Days)> ReadForecastAsync(
        string coordinates, DateTimeOffset now, CancellationToken ct)
    {
        var token = await tokens.WeatherAsync(ct).ConfigureAwait(false);
        var url = $"{WeatherKit}api/v1/weather/{_lang}/{coordinates.Replace(',', '/')}?dataSets=currentWeather,forecastHourly,forecastDaily&timezone={_timeZone}";
        using var doc = await GetAsync(url, token, ct).ConfigureAwait(false);
        var root = doc.RootElement;

        static int Round(double value) => checked((int)Math.Round(value, MidpointRounding.AwayFromZero));
        int Temp(JsonElement row, string field = "temperature")
        {
            var value = row.GetProperty(field).GetDouble();
            return Round(metric ? value : value * 1.8 + 32);
        }
        static int Percent(JsonElement row, string field = "precipitationChance") =>
            Round(Math.Clamp(row.GetProperty(field).GetDouble(), 0, 1) * 100);
        static string Condition(JsonElement row) => Required(row, "conditionCode");
        static bool Daylight(JsonElement row) => row.GetProperty("daylight").GetBoolean();
        static DateTimeOffset Start(JsonElement row) => row.GetProperty("forecastStart").GetDateTimeOffset();

        var current = root.GetProperty("currentWeather");
        var wind = current.GetProperty("windSpeed").GetDouble();
        var reading = new WeatherNow(Temp(current), Temp(current, "temperatureApparent"), Condition(current),
            Daylight(current), Percent(current, "humidity"), Round(metric ? wind : wind / 1.609344));
        var hours = root.GetProperty("forecastHourly").GetProperty("hours").EnumerateArray()
            .Where(row => Start(row) >= now).Take(12)
            .Select(row => new WeatherHour(Start(row).ToUnixTimeMilliseconds(), Temp(row), Condition(row), Daylight(row), Percent(row)))
            .ToArray();
        var today = TimeZoneInfo.ConvertTime(now, zone).Date;
        var days = root.GetProperty("forecastDaily").GetProperty("days").EnumerateArray()
            .Where(row => TimeZoneInfo.ConvertTime(Start(row), zone).Date >= today).Take(7)
            .Select(row => new WeatherDay(Start(row).ToUnixTimeMilliseconds(), Temp(row, "temperatureMax"),
                Temp(row, "temperatureMin"), Condition(row), Percent(row)))
            .ToArray();
        return (reading, hours, days);
    }
}
