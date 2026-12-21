using System.Net;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Text;
using ExoLauncher.Models;
using ExoLauncher.Services;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace ExoLauncher.Tests;

[Collection("CoverCacheStatics")]
public sealed class HeroQualityUpgradeTests : IDisposable
{
    private readonly List<string> _files = [];
    private int _requests;

    public void Dispose()
    {
        foreach (var file in _files) { try { DeletionGate.DeleteFile(file); } catch (IOException) { } }
    }

    private static GameEntry SteamGame(string id, bool installed = true) =>
        new() { Id = "steam:" + id, Title = "Hades", Store = StoreKind.Steam, LaunchTarget = id, Installed = installed };

    internal static async Task<byte[]> Banner(int seed, int width, int height)
    {
        var pixels = new byte[width * height * 4];
        var random = new Random(seed);
        var block = new byte[3];
        for (var top = 0; top < height; top += 16)
        {
            for (var left = 0; left < width; left += 16)
            {
                random.NextBytes(block);
                for (var y = top; y < Math.Min(top + 16, height); y++)
                {
                    for (var x = left; x < Math.Min(left + 16, width); x++)
                    {
                        var i = (y * width + x) * 4;
                        pixels[i] = block[0];
                        pixels[i + 1] = block[1];
                        pixels[i + 2] = block[2];
                        pixels[i + 3] = 255;
                    }
                }
            }
        }
        using var bitmap = SoftwareBitmap.CreateCopyFromBuffer(pixels.AsBuffer(), BitmapPixelFormat.Bgra8, width, height, BitmapAlphaMode.Ignore);
        using var output = new InMemoryRandomAccessStream();
        var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.JpegEncoderId, output);
        encoder.SetSoftwareBitmap(bitmap);
        await encoder.FlushAsync();
        var bytes = new byte[output.Size];
        await output.GetInputStreamAt(0).ReadAsync(bytes.AsBuffer(), (uint)bytes.Length, InputStreamOptions.None);
        return bytes;
    }

    private async Task<(GameEntry Game, string AppId, string Hero, byte[] Old)> GameWithBanner(int width, int height)
    {
        var id = (8_000_000 + Random.Shared.Next(1, 900_000)).ToString();
        var game = SteamGame(id);
        Directory.CreateDirectory(CoverArtService.CacheRoot);
        var hero = Path.Combine(CoverArtService.CacheRoot, CoverArtService.WideArtFileName(game.Id));
        _files.AddRange([hero, CoverArtService.HeroQualityStamp(id), CoverArtService.HeroNoGainStamp(id)]);
        var old = await Banner(1, width, height);
        await File.WriteAllBytesAsync(hero, old, TestContext.Current.CancellationToken);
        return (game, id, hero, old);
    }

    private HttpClient Steam(Func<HttpRequestMessage, HttpResponseMessage> answer) =>
        ExoHttp.Create(TimeSpan.FromSeconds(10), new StubHandler(request =>
        {
            Interlocked.Increment(ref _requests);
            return answer(request);
        }));

    private static bool IsStoreApi(HttpRequestMessage request) => request.RequestUri!.Host == "api.steampowered.com";

    private static bool IsDoubleHero(HttpRequestMessage request) =>
        request.RequestUri!.AbsolutePath.EndsWith("/library_hero_2x.jpg", StringComparison.Ordinal);

    private static HttpResponseMessage Jpeg(byte[] bytes) =>
        new(HttpStatusCode.OK) { Content = new ByteArrayContent(bytes) { Headers = { ContentType = new("image/jpeg") } } };

    private static HttpResponseMessage Missing() => new(HttpStatusCode.NotFound);

    private static HttpResponseMessage StoreItem(string appId, bool doubleHero) =>
        new(HttpStatusCode.OK)
        {
            Content = new StringContent(
                "{\"response\":{\"store_items\":[{\"assets\":{\"asset_url_format\":\"steam/apps/" + appId +
                "/${FILENAME}?t=1\",\"library_hero\":\"library_hero.jpg\"" +
                (doubleHero ? ",\"library_hero_2x\":\"library_hero_2x.jpg\"" : "") + "}}]}}",
                Encoding.UTF8,
                "application/json"),
        };

    private static void Age(string path, TimeSpan age) => File.SetLastWriteTimeUtc(path, DateTime.UtcNow - age);

    [Fact]
    public async Task ABlurryBannerIsReplacedBySteamsDoubleSizeHero()
    {
        var (game, id, hero, _) = await GameWithBanner(1920, 620);
        var sharp = await Banner(2, 3840, 1240);
        var http = Steam(request => IsStoreApi(request) ? StoreItem(id, doubleHero: true) : IsDoubleHero(request) ? Jpeg(sharp) : Missing());

        Assert.True(CoverArtService.NeedsHeroQualityUpgrade(game));
        Assert.True(await CoverArtService.UpgradeCachedHeroAsync(http, game, TestContext.Current.CancellationToken));

        Assert.Equal(3840, CoverArtService.ReadImageSize(hero)?.Width);
        Assert.Equal(sharp, await File.ReadAllBytesAsync(hero, TestContext.Current.CancellationToken));
        Assert.False(CoverArtService.NeedsHeroQualityUpgrade(game));
    }

    [Fact]
    public async Task ABannerAlreadyAtDoubleSizeIsNeverFetchedAgain()
    {
        var (game, _, hero, old) = await GameWithBanner(3840, 1240);
        var http = Steam(_ => Missing());

        Assert.False(CoverArtService.NeedsHeroQualityUpgrade(game));
        Assert.False(await CoverArtService.UpgradeCachedHeroAsync(http, game, TestContext.Current.CancellationToken));

        Assert.Equal(0, _requests);
        Assert.Equal(old, await File.ReadAllBytesAsync(hero, TestContext.Current.CancellationToken));
    }

    [Fact]
    public async Task AnUninstalledGamesBannerIsLeftAlone()
    {
        var (_, id, _, _) = await GameWithBanner(1920, 620);

        Assert.False(CoverArtService.NeedsHeroQualityUpgrade(SteamGame(id, installed: false)));
    }

    [Fact]
    public async Task WhenSteamHasNoDoubleSizeHeroTheBannerStaysAndIsNotAskedAgainForAMonth()
    {
        var (game, id, hero, old) = await GameWithBanner(1920, 620);
        var http = Steam(request => IsStoreApi(request) ? StoreItem(id, doubleHero: false) : Missing());

        Assert.False(await CoverArtService.UpgradeCachedHeroAsync(http, game, TestContext.Current.CancellationToken));

        Assert.Equal(old, await File.ReadAllBytesAsync(hero, TestContext.Current.CancellationToken));
        Age(CoverArtService.HeroQualityStamp(id), TimeSpan.FromDays(2));
        Assert.False(CoverArtService.NeedsHeroQualityUpgrade(game));
        Age(CoverArtService.HeroNoGainStamp(id), TimeSpan.FromDays(31));
        Assert.True(CoverArtService.NeedsHeroQualityUpgrade(game));
    }

    [Fact]
    public async Task AHeroNoWiderThanTheBannerDoesNotReplaceIt()
    {
        var (game, id, hero, old) = await GameWithBanner(1920, 620);
        var same = await Banner(3, 1920, 620);
        var http = Steam(request => IsStoreApi(request) ? StoreItem(id, doubleHero: true) : IsDoubleHero(request) ? Jpeg(same) : Missing());

        Assert.False(await CoverArtService.UpgradeCachedHeroAsync(http, game, TestContext.Current.CancellationToken));

        Assert.Equal(old, await File.ReadAllBytesAsync(hero, TestContext.Current.CancellationToken));
        Age(CoverArtService.HeroQualityStamp(id), TimeSpan.FromDays(2));
        Assert.False(CoverArtService.NeedsHeroQualityUpgrade(game));
    }

    [Theory]
    [InlineData("offline")]
    [InlineData("store busy")]
    [InlineData("download failed")]
    public async Task WhenSteamCannotAnswerTheBannerStaysAndIsTriedAgainTheNextDay(string trouble)
    {
        var (game, id, hero, old) = await GameWithBanner(1920, 620);
        var http = Steam(request => trouble switch
        {
            "offline" => throw new HttpRequestException("offline"),
            "store busy" => IsStoreApi(request) ? new HttpResponseMessage(HttpStatusCode.TooManyRequests) : Missing(),
            _ => IsStoreApi(request) ? StoreItem(id, doubleHero: true) : new HttpResponseMessage(HttpStatusCode.ServiceUnavailable),
        });

        Assert.False(await CoverArtService.UpgradeCachedHeroAsync(http, game, TestContext.Current.CancellationToken));

        Assert.Equal(old, await File.ReadAllBytesAsync(hero, TestContext.Current.CancellationToken));
        Assert.False(CoverArtService.NeedsHeroQualityUpgrade(game));
        Age(CoverArtService.HeroQualityStamp(id), TimeSpan.FromDays(2));
        Assert.True(CoverArtService.NeedsHeroQualityUpgrade(game));
    }

    private sealed class StubHandler(Func<HttpRequestMessage, HttpResponseMessage> respond) : HttpMessageHandler
    {
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken) =>
            Task.FromResult(respond(request));
    }
}