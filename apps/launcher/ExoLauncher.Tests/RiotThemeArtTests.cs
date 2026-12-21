using System.Net;
using System.Text;
using System.Text.Json;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[Collection("CoverCacheStatics")]
public sealed class RiotThemeArtTests : IDisposable
{
    private const string Manifest = "https://valorant.secure.dyn.riotcdn.net/channels/public/rccontent/theme/03/manifest.json";
    private const string PageBackground = "https://valorant.secure.dyn.riotcdn.net/channels/public/rccontent/theme/product-details-background-image.jpg";
    private readonly List<string> _files = [];
    private readonly List<string> _asked = [];

    public void Dispose()
    {
        foreach (var file in _files) { try { DeletionGate.DeleteFile(file); } catch (IOException) { } }
    }

    private const string Theme = """
        {
            "product_image": "../product-image.png",
            "splash_image": "../product-image-centered.png",
            "game_library": { "game_card_image": "../game-card-image.png" },
            "product_details": { "background_image": "../product-details-background-image.jpg", "background_video": "../hero.webm" }
        }
        """;

    private static string ProductConfig(string product, string? manifest = Manifest, string key = "default_theme_manifest") =>
        JsonSerializer.Serialize(new Dictionary<string, object>
        {
            ["keystone.products." + product + ".patchlines.live"] = new Dictionary<string, object>
            {
                ["metadata"] = new Dictionary<string, object>
                {
                    ["deu"] = new Dictionary<string, string> { [key] = Manifest.Replace("manifest.json", "manifest_de.json", StringComparison.Ordinal) },
                    ["default"] = manifest is null ? new Dictionary<string, string>() : new Dictionary<string, string> { [key] = manifest },
                },
            },
        });

    private static HttpResponseMessage Json(string body) =>
        new(HttpStatusCode.OK) { Content = new StringContent(body, Encoding.UTF8, "application/json") };

    private static HttpResponseMessage Jpeg(byte[] bytes) =>
        new(HttpStatusCode.OK) { Content = new ByteArrayContent(bytes) { Headers = { ContentType = new("image/jpeg") } } };

    private HttpClient Riot(Func<string, HttpResponseMessage?> answer) =>
        ExoHttp.Create(TimeSpan.FromSeconds(10), new StubHandler(request =>
        {
            var url = request.RequestUri!.AbsoluteUri;
            lock (_asked) _asked.Add(url);
            return answer(url) ?? new HttpResponseMessage(HttpStatusCode.NotFound);
        }));

    private async Task<(GameEntry Game, string Product, string Hero, byte[] Old)> RiotGameWithStoreBanner()
    {
        var product = "exo_test_" + Guid.NewGuid().ToString("N")[..8];
        var game = new GameEntry { Id = "riot:" + product, Title = "VALORANT", Store = StoreKind.Riot, LaunchTarget = product, Installed = true };
        Directory.CreateDirectory(CoverArtService.CacheRoot);
        var hero = Path.Combine(CoverArtService.CacheRoot, CoverArtService.WideArtFileName(game.Id));
        _files.AddRange([hero, CoverArtService.RiotHeroStamp(product), CoverArtService.RiotHeroDone(product)]);
        var old = await HeroQualityUpgradeTests.Banner(1, 1920, 1080);
        await File.WriteAllBytesAsync(hero, old, TestContext.Current.CancellationToken);
        return (game, product, hero, old);
    }

    [Fact]
    public void TheClientsTextlessPageBackgroundComesFirst()
    {
        using var doc = JsonDocument.Parse(Theme);

        Assert.Equal(
            ["../product-details-background-image.jpg", "../product-image-centered.png", "../product-image.png"],
            CoverArtService.ReadThemeWideImages(doc.RootElement));
    }

    [Fact]
    public void RiotsPublicProductConfigNamesTheThemeManifest()
    {
        using var current = JsonDocument.Parse(ProductConfig("valorant"));
        using var older = JsonDocument.Parse(ProductConfig("valorant", key: "theme_manifest"));
        using var empty = JsonDocument.Parse(ProductConfig("valorant", manifest: null));

        Assert.Equal(Manifest, CoverArtService.ReadProductConfigThemeManifest(current.RootElement, "valorant", "live"));
        Assert.Equal(Manifest, CoverArtService.ReadProductConfigThemeManifest(older.RootElement, "valorant", "live"));
        Assert.Null(CoverArtService.ReadProductConfigThemeManifest(current.RootElement, "valorant", "pbe"));
        Assert.Null(CoverArtService.ReadProductConfigThemeManifest(current.RootElement, "league_of_legends", "live"));
        Assert.Null(CoverArtService.ReadProductConfigThemeManifest(empty.RootElement, "valorant", "live"));
    }

    [Fact]
    public async Task AStoreBannerIsSwappedOnceForTheArtTheRiotClientDraws()
    {
        var (game, product, hero, _) = await RiotGameWithStoreBanner();
        var page = await HeroQualityUpgradeTests.Banner(2, 1920, 1081);
        using var http = Riot(url =>
            url == CoverArtService.RiotProductConfigUrl(product) ? Json(ProductConfig(product)) :
            url == Manifest ? Json(Theme) :
            url == PageBackground ? Jpeg(page) : null);

        Assert.True(CoverArtService.NeedsRiotClientHero(game));
        Assert.True(await CoverArtService.UpgradeRiotHeroAsync(http, game, TestContext.Current.CancellationToken));

        Assert.Equal(page, await File.ReadAllBytesAsync(hero, TestContext.Current.CancellationToken));
        Assert.False(CoverArtService.NeedsRiotClientHero(game));
        var asked = _asked.Count;
        Assert.False(await CoverArtService.UpgradeRiotHeroAsync(http, game, TestContext.Current.CancellationToken));
        Assert.Equal(asked, _asked.Count);
    }

    [Fact]
    public async Task WhenRiotCannotBeReachedTheBannerStaysAndIsAskedAgainTheNextDay()
    {
        var (game, product, hero, old) = await RiotGameWithStoreBanner();
        using var http = Riot(_ => null);

        Assert.False(await CoverArtService.UpgradeRiotHeroAsync(http, game, TestContext.Current.CancellationToken));

        Assert.Equal(old, await File.ReadAllBytesAsync(hero, TestContext.Current.CancellationToken));
        Assert.Contains(CoverArtService.RiotProductConfigUrl(product), _asked);
        Assert.False(CoverArtService.NeedsRiotClientHero(game));
        File.SetLastWriteTimeUtc(CoverArtService.RiotHeroStamp(product), DateTime.UtcNow - TimeSpan.FromDays(2));
        Assert.True(CoverArtService.NeedsRiotClientHero(game));
    }

    [Fact]
    public async Task AnUninstalledRiotGameIsLeftAlone()
    {
        var (game, _, _, _) = await RiotGameWithStoreBanner();

        Assert.False(CoverArtService.NeedsRiotClientHero(new GameEntry
        {
            Id = game.Id, Title = game.Title, Store = StoreKind.Riot, LaunchTarget = game.LaunchTarget, Installed = false,
        }));
    }

    private sealed class StubHandler(Func<HttpRequestMessage, HttpResponseMessage> respond) : HttpMessageHandler
    {
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken) =>
            Task.FromResult(respond(request));
    }
}
