using System.Collections.Concurrent;
using System.Net;
using System.Text.Json;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class WeatherServiceTests : IDisposable
{
    private static readonly WeatherPlace Selected = new("Test Borough", "Test District", 0.125, -0.25);
    private readonly string? _prior = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
    private readonly string _folder = Path.Combine(Path.GetTempPath(), "exo-weather-" + Guid.NewGuid().ToString("N"));
    private readonly SettingsService _settings = new();
    private readonly ConcurrentQueue<Uri> _requests = new();
    private readonly HttpClient _http;
    private readonly string _access = Guid.NewGuid().ToString("N");
    private DateTimeOffset _now = new(2036, 2, 1, 12, 30, 0, TimeSpan.Zero);
    private (double Lat, double Lon)? _location = (0.126789, -0.234567);
    private object _reverse = new
    {
        name = "Test Building",
        structuredAddress = new { locality = "Test Borough", administrativeArea = "Test District", fullThoroughfare = "1 Test Street" },
    };
    private string? _completions;
    private bool _badGeocode;
    private string _logo = "/assets/branding/en/test-dark-2x.png";
    private int _reads;
    private bool _offline;
    private bool _undeployed;
    private bool _attributionDown;
    private TaskCompletionSource? _hold;
    private readonly TaskCompletionSource _entered = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private string Cache => Path.Combine(_folder, "weather.json");

    public WeatherServiceTests()
    {
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _folder);
        _settings.Load();
        _http = ExoHttp.Create(TimeSpan.FromSeconds(5), new Handler(RespondAsync));
    }

    public void Dispose()
    {
        _http.Dispose();
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _prior);
        if (Directory.Exists(_folder)) DeletionGate.DeleteDirectory(_folder, true);
    }

    private WeatherService Create(bool metric = true, SettingsService? settings = null)
    {
        var provider = new AppleWeatherTokenProvider(_http, () => _now, _ => null);
        var client = new WeatherClient(_http, provider, "en", TimeZoneInfo.Utc, metric);
        return new(settings ?? _settings, client, () => _now, _ =>
        {
            Interlocked.Increment(ref _reads);
            return Task.FromResult(_location);
        });
    }

    private sealed class Handler(Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> respond) : HttpMessageHandler
    {
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken) =>
            respond(request, cancellationToken);
    }

    private static HttpResponseMessage Json(object value) => new(HttpStatusCode.OK)
    {
        Content = new StringContent(JsonSerializer.Serialize(value)),
    };

    private async Task<HttpResponseMessage> RespondAsync(HttpRequestMessage request, CancellationToken ct)
    {
        var uri = request.RequestUri!;
        _requests.Enqueue(uri);
        if (_offline) return new(HttpStatusCode.ServiceUnavailable);
        if (_undeployed && uri.Host == "covers.getexo.app") return new(HttpStatusCode.NotFound);
        var jwt = $"{_access}.{_access}.{_access}";
        if (uri.Host == "covers.getexo.app")
            return Json(new { ok = true, token = uri.AbsolutePath.Contains("maps") ? _access : jwt, expiresAt = _now.AddMinutes(45) });
        if (request.Headers.Authorization is not { Scheme: "Bearer" } auth ||
            auth.Parameter != (uri.Host == "maps-api.apple.com" ? _access : jwt)) return new(HttpStatusCode.Unauthorized);
        if (uri.AbsolutePath == "/v1/reverseGeocode") return Json(new { results = new[] { _reverse } });
        if (uri.AbsolutePath == "/v1/searchAutocomplete")
        {
            if (_completions is not null) return new(HttpStatusCode.OK) { Content = new StringContent(_completions) };
            var rows = new List<object>
            {
                42,
                new { displayLines = Array.Empty<string>(), location = new { latitude = 0, longitude = 0 } },
                new { displayLines = new[] { " " }, location = new { latitude = 0, longitude = 0 } },
                new { displayLines = new[] { "No point" } },
                new { displayLines = new[] { "Out of range" }, location = new { latitude = 91, longitude = 0 } },
            };
            rows.AddRange(Enumerable.Range(0, 8).Select(i => (object)new
            {
                displayLines = i == 1 ? new[] { "Test Name" } : new[] { $"Test Town {i}, TD", "Test Country" },
                location = new { latitude = i * 0.01, longitude = -0.125 },
            }));
            rows.Insert(6, new { displayLines = new[] { "Test Town 0, TD", "Test Country" }, location = new { latitude = 0.0, longitude = -0.125 } });
            return Json(new { results = rows });
        }
        if (uri.AbsolutePath == "/v1/geocode")
        {
            if (_badGeocode) return Json(new { results = "unreadable" });
            var rows = new List<object> { false, new { name = "Invalid" }, new { name = "Out of range", coordinate = new { latitude = 91, longitude = 0 } } };
            rows.AddRange(Enumerable.Range(0, 8).Select(i => new
            {
                name = "Test Name",
                structuredAddress = new { locality = i == 1 ? null : $"Test Town {i}", administrativeArea = i == 1 ? null : "Test District" },
                country = "Test Country",
                coordinate = new { latitude = i * 0.01, longitude = -0.125 },
            }));
            return Json(new { results = rows });
        }
        if (uri.AbsolutePath == "/attribution/en" && _attributionDown)
            return new(HttpStatusCode.OK) { Content = new StringContent("<!DOCTYPE html>", System.Text.Encoding.UTF8, "text/html") };
        if (uri.AbsolutePath == "/attribution/en")
            return Json(new Dictionary<string, string>
            {
                ["serviceName"] = "Test Weather",
                ["logoDark@2x"] = _logo, ["logoLight@2x"] = "/assets/branding/en/test-light-2x.png",
            });
        if (!uri.AbsolutePath.StartsWith("/api/v1/weather/en/", StringComparison.Ordinal)) return new(HttpStatusCode.NotFound);
        if (_hold is not null)
        {
            _entered.TrySetResult();
            await _hold.Task.WaitAsync(ct);
        }
        var midnight = new DateTimeOffset(_now.UtcDateTime.Date, TimeSpan.Zero);
        return Json(new
        {
            currentWeather = new { temperature = 10.4, temperatureApparent = -1.6, conditionCode = "MostlyCloudy", daylight = false, humidity = 0.704, windSpeed = 16.1 },
            forecastHourly = new
            {
                hours = Enumerable.Range(-2, 20).Select(i => new
                {
                    forecastStart = midnight.AddHours(_now.Hour + i), temperature = i, conditionCode = "Clear", daylight = true, precipitationChance = 0.25,
                }),
            },
            forecastDaily = new
            {
                days = Enumerable.Range(-2, 13).Select(i => new
                {
                    forecastStart = midnight.AddDays(i), temperatureMax = 20 + i, temperatureMin = -5, conditionCode = "Rain", precipitationChance = 0.37,
                }),
            },
        });
    }

    [Theory]
    [InlineData(true, "C", 10, -2, 16, 1, 20, -5)]
    [InlineData(false, "F", 51, 29, 10, 34, 68, 23)]
    public async Task ForecastUsesLocalUnitsUpcomingHoursAndToday(bool metric, string unit, int temp, int feels,
        int wind, int firstHour, int high, int low)
    {
        var result = await Create(metric).GetAsync(false, TestContext.Current.CancellationToken);
        Assert.True(result.Ok);
        Assert.Equal("auto", result.Mode);
        Assert.Equal("ready", result.State);
        var weather = Assert.IsType<Weather>(result.Weather);
        Assert.Equal(unit, weather.Unit);
        Assert.Equal(_now.ToUnixTimeMilliseconds(), weather.FetchedAt);
        Assert.Equal("Test Borough", weather.Place);
        Assert.Equal(new WeatherNow(temp, feels, "MostlyCloudy", false, 70, wind), weather.Current);
        Assert.Equal(12, weather.Hours.Length);
        Assert.Equal(new WeatherHour(_now.AddMinutes(30).ToUnixTimeMilliseconds(), firstHour, "Clear", true, 25), weather.Hours[0]);
        Assert.Equal(7, weather.Days.Length);
        Assert.Equal(new WeatherDay(_now.AddHours(-12.5).ToUnixTimeMilliseconds(), high, low, "Rain", 37), weather.Days[0]);
        Assert.Equal(new WeatherAttribution("Test Weather", "https://developer.apple.com/weatherkit/data-source-attribution/",
            "https://weatherkit.apple.com/assets/branding/en/test-dark-2x.png"), weather.Attribution);
        Assert.Contains(_requests, u => u.Host == "weatherkit.apple.com" && u.AbsolutePath == "/api/v1/weather/en/0.13/-0.23"
            && u.Query.StartsWith("?dataSets=currentWeather,forecastHourly,forecastDaily&timezone=", StringComparison.Ordinal));
        Assert.Contains(_requests, u => u.Host == "maps-api.apple.com" && u.PathAndQuery == "/v1/reverseGeocode?loc=0.13,-0.23&lang=en");
        Assert.DoesNotContain("126789", File.ReadAllText(Cache));
        Assert.DoesNotContain(_access, File.ReadAllText(Cache));
        Assert.Equal(1, _reads);
    }

    [Theory]
    [InlineData("Secondary", "Secondary")]
    [InlineData(null, "Test District")]
    public async Task ReverseNameFallsBackAndIsReusedOnlyAtTheSameRoundedPoint(string? locality, string expected)
    {
        _reverse = new { name = "Test Landmark", structuredAddress = new { locality, administrativeArea = "Test District" } };
        var service = Create();
        Assert.Equal(expected, (await service.GetAsync(false, TestContext.Current.CancellationToken)).Weather!.Place);
        _reverse = new { name = "Test Landmark", structuredAddress = new { locality = "Next Test Town" } };
        _location = (0.131, -0.231);
        Assert.Equal(expected, (await service.GetAsync(true, TestContext.Current.CancellationToken)).Weather!.Place);
        _location = (0.151, -0.231);
        Assert.Equal("Next Test Town", (await service.GetAsync(true, TestContext.Current.CancellationToken)).Weather!.Place);
        Assert.Equal(2, _requests.Count(u => u.AbsolutePath == "/v1/reverseGeocode"));
        Assert.Equal(1, _requests.Count(u => u.AbsolutePath == "/attribution/en"));
    }

    [Fact]
    public async Task AReverseReplyWithOnlyALandmarkAndStreetLeavesTheNameBlank()
    {
        _reverse = new { name = "Test Building", structuredAddress = new { fullThoroughfare = "1 Test Street" } };
        var reply = await Create().GetAsync(false, TestContext.Current.CancellationToken);
        Assert.Empty(reply.Weather!.Place);
        var cached = File.ReadAllText(Cache);
        Assert.DoesNotContain("Test Building", cached);
        Assert.DoesNotContain("Test Street", cached);
    }

    [Fact]
    public async Task SearchEscapesTheQuerySkipsInvalidRowsAndLimitsTheResults()
    {
        var service = Create();
        Assert.Empty((await service.PlacesAsync("  ", TestContext.Current.CancellationToken)).Places);
        Assert.Empty(_requests);
        var result = await service.PlacesAsync("  a&b /  ", TestContext.Current.CancellationToken);
        Assert.True(result.Ok);
        Assert.Equal(6, result.Places.Length);
        Assert.Equal(new WeatherPlace("Test Town 0, TD", "Test Country", 0, -0.125), result.Places[0]);
        Assert.Equal(new WeatherPlace("Test Name", "", 0.01, -0.125), result.Places[1]);
        Assert.Equal(new WeatherPlace("Test Town 2, TD", "Test Country", 0.02, -0.125), result.Places[2]);
        Assert.Contains(_requests, u => u.PathAndQuery == "/v1/searchAutocomplete?q=a%26b%20%2F&resultTypeFilter=Address&includeAddressCategories=Country,AdministrativeArea,SubAdministrativeArea,Locality,SubLocality,PostalCode&lang=en");
        Assert.DoesNotContain(_requests, u => u.AbsolutePath == "/v1/geocode");
    }

    [Theory]
    [InlineData("""{"results":[]}""")]
    [InlineData("""{"results":[null,{},{"displayLines":[]}]}""")]
    [InlineData("<html>")]
    public async Task SearchFallsBackToGeocodingAndNamesTheTownNotTheLandmark(string completions)
    {
        _completions = completions;
        var result = await Create().PlacesAsync("Test Town", TestContext.Current.CancellationToken);
        Assert.True(result.Ok);
        Assert.Equal(6, result.Places.Length);
        Assert.Equal(new WeatherPlace("Test Town 0", "Test District, Test Country", 0, -0.125), result.Places[0]);
        Assert.Equal(new WeatherPlace("Test Name", "Test Country", 0.01, -0.125), result.Places[1]);
        Assert.Contains(_requests, u => u.PathAndQuery == "/v1/geocode?q=Test%20Town&lang=en");
    }

    [Fact]
    public async Task AnUnreadableGeocodeIsNotASuccessfulEmptySearch()
    {
        _completions = "{}";
        _badGeocode = true;
        var result = await Create().PlacesAsync("Test Town", TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Empty(result.Places);
    }

    [Fact]
    public async Task OffAndDeniedLocationMakeNoRequestsAndDeniedReadsBackOff()
    {
        var service = Create();
        _location = null;
        Assert.Equal("noLocation", (await service.GetAsync(false, TestContext.Current.CancellationToken)).State);
        Assert.Equal("noLocation", (await service.GetAsync(false, TestContext.Current.CancellationToken)).State);
        Assert.Equal(1, _reads);
        Assert.True(service.SetPlace("off", null).Ok);
        Assert.Equal(new WeatherReply(true, "off", "off"), await service.GetAsync(true, TestContext.Current.CancellationToken));
        Assert.Empty((await service.PlacesAsync("test", TestContext.Current.CancellationToken)).Places);
        Assert.Empty(_requests);
        Assert.Equal(1, _reads);
    }

    [Fact]
    public async Task MissingTokenRoutesBackOffWithoutSendingQueriesOrCoordinatesToApple()
    {
        _undeployed = true;
        var service = Create();
        var ct = TestContext.Current.CancellationToken;
        for (var i = 0; i < 2; i++)
        {
            Assert.Equal("unavailable", (await service.GetAsync(true, ct)).State);
            var search = await service.PlacesAsync("Test Town", ct);
            Assert.False(search.Ok);
            Assert.Empty(search.Places);
        }
        Assert.Equal(2, _requests.Count);
        Assert.All(_requests, uri => Assert.Equal("covers.getexo.app", uri.Host));
        Assert.Equal(new[] { "/v1/apple-maps/token", "/v1/apple-weather/token" }, _requests.Select(u => u.PathAndQuery).Order());
        _undeployed = false;
        _now = _now.AddMinutes(1);
        Assert.Equal("ready", (await service.GetAsync(false, ct)).State);
    }

    [Fact]
    public async Task SelectedCitySurvivesReloadAndChangingItOrModeDropsTheCache()
    {
        var service = Create();
        Assert.True(service.SetPlace("place", Selected).Ok);
        var result = await service.GetAsync(false, TestContext.Current.CancellationToken);
        Assert.Equal(Selected.Name, result.Weather!.Place);
        Assert.Equal("/api/v1/weather/en/0.12/-0.25", Assert.Single(_requests, u => u.AbsolutePath.Contains("/weather/en/")).AbsolutePath);
        Assert.Equal(0, _reads);
        Assert.DoesNotContain(_requests, u => u.AbsolutePath.Contains("maps") || u.Host == "maps-api.apple.com");
        Assert.True(File.Exists(Cache));
        var settings = new SettingsService();
        settings.Load();
        var restarted = Create(settings: settings);
        _requests.Clear();
        _now = _now.AddMinutes(15);
        Assert.Equal(Selected, (await restarted.GetAsync(false, TestContext.Current.CancellationToken)).Place);
        Assert.Empty(_requests);
        Assert.True(restarted.SetPlace("place", Selected).Ok);
        Assert.True(File.Exists(Cache));
        Assert.True(restarted.SetPlace("place", Selected with { Name = "Next Test Town" }).Ok);
        Assert.False(File.Exists(Cache));
        Assert.Equal("Next Test Town", (await restarted.GetAsync(false, TestContext.Current.CancellationToken)).Weather!.Place);
        Assert.True(restarted.SetPlace("auto", null).Ok);
        Assert.False(File.Exists(Cache));
        Assert.Null(settings.Current.WeatherPlaceLat);
    }

    [Fact]
    public async Task WarmCacheAnswersWhileOneBackgroundRefreshServesConcurrentForcedReads()
    {
        var service = Create();
        var initial = await service.GetAsync(false, TestContext.Current.CancellationToken);
        _now = _now.AddHours(3);
        _hold = new(TaskCreationOptions.RunContinuationsAsynchronously);
        var warm = service.GetAsync(false, TestContext.Current.CancellationToken);
        await _entered.Task.WaitAsync(TimeSpan.FromSeconds(3), TestContext.Current.CancellationToken);
        Assert.True(warm.IsCompletedSuccessfully);
        Assert.Equal(initial, await warm);
        var reads = Enumerable.Range(0, 6).Select(_ => service.GetAsync(true, TestContext.Current.CancellationToken)).ToArray();
        _hold.SetResult();
        Assert.All(await Task.WhenAll(reads), result => Assert.Equal(_now.ToUnixTimeMilliseconds(), result.Weather!.FetchedAt));
        Assert.Equal(2, _reads);
        Assert.Equal(2, _requests.Count(u => u.AbsolutePath.Contains("/weather/en/")));
        Assert.Equal(1, _requests.Count(u => u.AbsolutePath.Contains("/attribution/")));
    }

    [Fact]
    public async Task StaleCacheRequiresRefreshAndExpiresEvenDuringAnOutage()
    {
        var service = Create();
        var saved = (await service.GetAsync(false, TestContext.Current.CancellationToken)).Weather!.FetchedAt;
        _offline = true;
        _now = _now.AddHours(4);
        var stale = await service.GetAsync(false, TestContext.Current.CancellationToken);
        Assert.Equal(2, _reads);
        Assert.Equal("ready", stale.State);
        Assert.Equal(saved, stale.Weather!.FetchedAt);
        _now = _now.AddHours(20);
        Assert.Equal("ready", (await service.GetAsync(false, TestContext.Current.CancellationToken)).State);
        _now = _now.AddSeconds(1);
        var expired = await service.GetAsync(false, TestContext.Current.CancellationToken);
        Assert.Equal("unavailable", expired.State);
        Assert.Null(expired.Weather);
    }

    [Fact]
    public async Task ACacheFromDifferentSettingsCannotReappearAfterRestore()
    {
        var service = Create();
        Assert.True(service.SetPlace("place", Selected).Ok);
        Assert.True((await service.GetAsync(false, TestContext.Current.CancellationToken)).Ok);
        _settings.UpdateProfile(s => s.WeatherPlaceLon = 0.625);
        _offline = true;
        var mismatch = await Create().GetAsync(false, TestContext.Current.CancellationToken);
        Assert.Equal("unavailable", mismatch.State);
        Assert.Null(mismatch.Weather);
        Assert.Equal(0.625, mismatch.Place!.Lon);
    }

    [Fact]
    public async Task CancellingOneCallerDoesNotCancelTheSharedRefresh()
    {
        var service = Create();
        _hold = new(TaskCreationOptions.RunContinuationsAsynchronously);
        using var caller = CancellationTokenSource.CreateLinkedTokenSource(TestContext.Current.CancellationToken);
        var first = service.GetAsync(true, caller.Token);
        await _entered.Task.WaitAsync(TimeSpan.FromSeconds(3), TestContext.Current.CancellationToken);
        var other = service.GetAsync(true, TestContext.Current.CancellationToken);
        caller.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => first);
        _hold.SetResult();
        Assert.True((await other).Ok);
        Assert.Equal(1, _reads);
    }

    [Fact]
    public async Task OffCancelsAnOldReadBeforeItCanRestoreTheFile()
    {
        var service = Create();
        _hold = new(TaskCreationOptions.RunContinuationsAsynchronously);
        var read = service.GetAsync(false, TestContext.Current.CancellationToken);
        await _entered.Task.WaitAsync(TimeSpan.FromSeconds(3), TestContext.Current.CancellationToken);
        Assert.True(service.SetPlace("off", null).Ok);
        _hold.SetResult();
        Assert.Equal(new WeatherReply(true, "off", "off"), await read);
        Assert.False(File.Exists(Cache));
        Assert.Equal("off", (await service.GetAsync(false, TestContext.Current.CancellationToken)).State);
    }

    [Fact]
    public async Task WrongSchemaAndOversizedFileCannotServeAnOfflineForecast()
    {
        var service = Create();
        Assert.True((await service.GetAsync(false, TestContext.Current.CancellationToken)).Ok);
        var json = File.ReadAllText(Cache);
        Assert.Contains("\"schema\":1", json);
        _offline = true;
        File.WriteAllText(Cache, json.Replace("\"schema\":1", "\"schema\":2"));
        Assert.Equal("unavailable", (await Create().GetAsync(false, TestContext.Current.CancellationToken)).State);
        File.WriteAllText(Cache, json.PadRight(512 * 1024 + 1));
        Assert.Equal("unavailable", (await Create().GetAsync(false, TestContext.Current.CancellationToken)).State);
    }

    [Fact]
    public async Task AttributionExpiresIndependentlyOfTheForecast()
    {
        var service = Create();
        await service.GetAsync(false, TestContext.Current.CancellationToken);
        _now = _now.AddHours(23);
        await service.GetAsync(false, TestContext.Current.CancellationToken);
        Assert.Equal(1, _requests.Count(u => u.AbsolutePath.Contains("/attribution/")));
        _now = _now.AddHours(2);
        await service.GetAsync(true, TestContext.Current.CancellationToken);
        Assert.Equal(2, _requests.Count(u => u.AbsolutePath.Contains("/attribution/")));
    }

    [Fact]
    public async Task AllThreeRpcRepliesMatchTheNativeWireNames()
    {
        static JsonElement Reply(object result)
        {
            using var doc = JsonDocument.Parse(ExoBridgeProtocol.SerializeResponseUtf8("1", true, result, null));
            return doc.RootElement.GetProperty("result").Clone();
        }
        static void Keys(JsonElement row, string names) =>
            Assert.Equal(names.Split(' ').Order(), row.EnumerateObject().Select(p => p.Name).Order());
        var service = Create();
        var parameters = JsonSerializer.SerializeToElement(new { mode = "place", place = Selected }, ExoBridgeProtocol.JsonOptions);
        var saved = Reply(WebHostBridge.SetWeatherPlace(service, parameters, true));
        Keys(saved, "ok");
        Assert.True(saved.GetProperty("ok").GetBoolean());
        var places = Reply(await service.PlacesAsync("test", TestContext.Current.CancellationToken));
        Keys(places, "ok places");
        Keys(places.GetProperty("places")[0], "name detail lat lon");
        var get = Reply(await service.GetAsync(false, TestContext.Current.CancellationToken));
        Keys(get, "ok state mode place weather");
        Keys(get.GetProperty("place"), "name detail lat lon");
        var weather = get.GetProperty("weather");
        Keys(weather, "place unit fetchedAt current hours days attribution");
        Keys(weather.GetProperty("current"), "temp feelsLike condition daylight humidity wind");
        Keys(weather.GetProperty("hours")[0], "at temp condition daylight precipChance");
        Keys(weather.GetProperty("days")[0], "at high low condition precipChance");
        Keys(weather.GetProperty("attribution"), "name legalUrl logo");
        Assert.False(service.SetPlace("place", Selected with { Lon = double.NaN }).Ok);
        Assert.False(service.SetPlace("place", null).Ok);
        Assert.False(service.SetPlace("other", null).Ok);
        Assert.True(service.SetPlace("off", null).Ok);
        Keys(Reply(await service.GetAsync(false, TestContext.Current.CancellationToken)), "ok state mode");
    }

    [Fact]
    public void Windows_location_switches_skip_the_location_request()
    {
        static Func<Microsoft.Win32.RegistryHive, string, string?> Read(string? machine, string? user, string? desktop) =>
            (hive, path) => hive == Microsoft.Win32.RegistryHive.LocalMachine ? machine
                : path.EndsWith(@"\NonPackaged", StringComparison.Ordinal) ? desktop : user;
        Assert.False(WebHostBridge.LocationTurnedOff(Read("Allow", "Allow", "Allow")));
        Assert.False(WebHostBridge.LocationTurnedOff(Read(null, null, null)));
        Assert.True(WebHostBridge.LocationTurnedOff(Read("Deny", "Allow", "Allow")));
        Assert.True(WebHostBridge.LocationTurnedOff(Read("Allow", "Deny", "Allow")));
        Assert.True(WebHostBridge.LocationTurnedOff(Read("Allow", "Allow", "deny")));
    }

    [Fact]
    public async Task AnOffOriginLogoIsNotSentToTheUiOrReusedOnRefresh()
    {
        _logo = "//i.scdn.co/unrelated.png";
        var service = Create();
        var first = await service.GetAsync(false, TestContext.Current.CancellationToken);
        Assert.Empty(first.Weather!.Attribution.Logo);
        Assert.DoesNotContain("i.scdn.co", File.ReadAllText(Cache));
        _logo = "/assets/branding/en/test-dark-2x.png";
        var second = await service.GetAsync(true, TestContext.Current.CancellationToken);
        Assert.Equal("https://weatherkit.apple.com/assets/branding/en/test-dark-2x.png", second.Weather!.Attribution.Logo);
    }

    [Fact]
    public async Task AnUnreadableAttributionStillShowsTheForecastAndIsAskedAgain()
    {
        _attributionDown = true;
        var service = Create();
        var first = await service.GetAsync(false, TestContext.Current.CancellationToken);
        Assert.Equal("ready", first.State);
        Assert.Equal(WeatherClient.FallbackAttribution, first.Weather!.Attribution);
        _attributionDown = false;
        _now = _now.AddMinutes(20);
        var second = await service.GetAsync(true, TestContext.Current.CancellationToken);
        Assert.Equal("https://weatherkit.apple.com/assets/branding/en/test-dark-2x.png", second.Weather!.Attribution.Logo);
        Assert.Equal(WeatherClient.LegalAttribution, second.Weather.Attribution.LegalUrl);
        Assert.Equal(2, _requests.Count(u => u.AbsolutePath == "/attribution/en"));
    }
}
