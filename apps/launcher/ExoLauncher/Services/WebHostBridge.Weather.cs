using System.Text.Json;
using Microsoft.Win32;
using Windows.Devices.Geolocation;

namespace ExoLauncher.Services;

public sealed partial class WebHostBridge
{
    private static readonly HttpClient WeatherHttp = ExoHttp.Create(TimeSpan.FromSeconds(10),
        new SocketsHttpHandler { AllowAutoRedirect = false });
    private readonly Lazy<WeatherService> _weather;

    private WeatherService CreateWeatherService()
    {
        static DateTimeOffset Clock() => DateTimeOffset.UtcNow;
        return new(_services.Settings, WeatherClient.Create(WeatherHttp, Clock), Clock, LocateAsync, _bridgeLifetime.Token);
    }

    private const string LocationConsent = @"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location";

    internal static bool LocationTurnedOff(Func<RegistryHive, string, string?> read) =>
        IsDeny(read(RegistryHive.LocalMachine, LocationConsent)) ||
        IsDeny(read(RegistryHive.CurrentUser, LocationConsent)) ||
        IsDeny(read(RegistryHive.CurrentUser, LocationConsent + @"\NonPackaged"));

    private static bool IsDeny(string? value) => string.Equals(value, "Deny", StringComparison.OrdinalIgnoreCase);

    private static string? ReadConsent(RegistryHive hive, string path)
    {
        try
        {
            using var root = RegistryKey.OpenBaseKey(hive, RegistryView.Default);
            using var key = root.OpenSubKey(path);
            return key?.GetValue("Value") as string;
        }
        catch (Exception)
        {
            return null;
        }
    }

    private async Task<(double Lat, double Lon)?> LocateAsync(CancellationToken ct)
    {
        if (LocationTurnedOff(ReadConsent)) return null;
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timeout.CancelAfter(TimeSpan.FromSeconds(10));
        var token = timeout.Token;
        var access = await RunOnUiAsync(() => Geolocator.RequestAccessAsync().AsTask(token),
            GeolocationAccessStatus.Unspecified, token).ConfigureAwait(false);
        if (access != GeolocationAccessStatus.Allowed) return null;
        var result = await new Geolocator().GetGeopositionAsync(TimeSpan.FromMinutes(30), TimeSpan.FromSeconds(10))
            .AsTask(token).WaitAsync(token).ConfigureAwait(false);
        var position = result.Coordinate.Point.Position;
        return (position.Latitude, position.Longitude);
    }

    internal static WeatherSetReply SetWeatherPlace(WeatherService service, JsonElement p, bool hasParams)
    {
        var mode = ReadString(p, hasParams, "mode");
        WeatherPlace? place = null;
        if (mode == "place" && p.TryGetProperty("place", out var value) &&
            ReadString(value, true, "name") is { } name && ReadString(value, true, "detail") is { } detail &&
            ReadDouble(value, true, "lat") is { } lat && ReadDouble(value, true, "lon") is { } lon)
            place = new(name.Trim(), detail.Trim(), lat, lon);
        return service.SetPlace(mode, place);
    }
}
