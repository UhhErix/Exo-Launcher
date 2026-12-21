using System.Globalization;
using System.Text.Json;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class FreeGamesServiceTests : IDisposable
{
    private const string First = "641526672f1141f68b0c0d2ae293e523";
    private const string Second = "b5d4165634b946f2a40e5162a7b6288f";
    private readonly string? _prior = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
    private readonly string _folder = Path.Combine(Path.GetTempPath(), "exo-free-" + Guid.NewGuid().ToString("N"));
    private readonly SettingsService _settings = new();
    private readonly List<Uri> _requests = [];
    private DateTimeOffset _now = new(2036, 12, 16, 20, 0, 0, TimeSpan.Zero);
    private string? _body;

    public FreeGamesServiceTests()
    {
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _folder);
        _settings.Load();
        _body = Feed(
            Offer(First, "Sea Dogs Deluxe Edition", "2036-12-10T16:00:00.000Z", "2036-12-17T16:00:00.000Z", pageSlug: "sea-dogs--deluxe-edition"),
            Offer(Second, "Mystery Game 2", "2036-12-17T16:00:00.000Z", "2036-12-18T16:00:00.000Z", upcoming: true));
    }

    public void Dispose()
    {
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _prior);
        if (Directory.Exists(_folder)) DeletionGate.DeleteDirectory(_folder, true);
    }

    private FreeGamesService Create() => new(_settings, (address, _) =>
    {
        _requests.Add(address);
        return Task.FromResult(_body);
    }, () => _now, () => ("US", "en-US"));

    private static object Offer(string id, string title, string starts, string ends, bool upcoming = false, int percent = 0,
        string? pageSlug = null, string? productSlug = null, string offerType = "BASE_GAME")
    {
        object[] windows = [new { promotionalOffers = new[] { new { startDate = starts, endDate = ends, discountSetting = new { discountPercentage = percent } } } }];
        return new
        {
            title,
            id,
            offerType,
            productSlug,
            catalogNs = new { mappings = pageSlug is null ? [] : new[] { new { pageSlug } } },
            promotions = new
            {
                promotionalOffers = upcoming ? [] : windows,
                upcomingPromotionalOffers = upcoming ? windows : [],
            },
        };
    }

    private static string Feed(params object[] offers) =>
        JsonSerializer.Serialize(new { data = new { Catalog = new { searchStore = new { elements = offers } } } });

    [Fact]
    public void TheFeedIsReadIntoWhatIsFreeNowAndWhatComesNext()
    {
        var lists = EpicFreeGames.Parse(_body!, _now);

        Assert.NotNull(lists);
        var now = Assert.Single(lists.Value.Now);
        Assert.Equal((First, "epic", "Sea Dogs Deluxe Edition", "https://store.epicgames.com/p/sea-dogs--deluxe-edition"),
            (now.Id, now.Store, now.Title, now.Url));
        Assert.Equal(DateTimeOffset.Parse("2036-12-17T16:00:00Z", CultureInfo.InvariantCulture).ToUnixTimeMilliseconds(), now.EndsAt);
        var next = Assert.Single(lists.Value.Next);
        Assert.Equal((Second, EpicFreeGames.StorePage), (next.Id, next.Url));
    }

    [Fact]
    public void OnlyAFullDiscountInsideItsWindowCountsAsFree()
    {
        var feed = Feed(
            Offer(First, "Half Off", "2036-12-10T16:00:00.000Z", "2036-12-17T16:00:00.000Z", percent: 50),
            Offer(Second, "Already Over", "2036-12-01T16:00:00.000Z", "2036-12-08T16:00:00.000Z"),
            Offer("not-an-offer-id", "Bad Id", "2036-12-10T16:00:00.000Z", "2036-12-17T16:00:00.000Z"));

        var lists = EpicFreeGames.Parse(feed, _now);

        Assert.NotNull(lists);
        Assert.Empty(lists.Value.Now);
        Assert.Empty(lists.Value.Next);
        Assert.Null(EpicFreeGames.Parse("{\"data\":{}}", _now));
        Assert.Null(EpicFreeGames.Parse("<html>", _now));
    }

    [Theory]
    [InlineData("some-game/home", null, "BASE_GAME", "https://store.epicgames.com/p/some-game")]
    [InlineData(null, "a-bundle", "BUNDLE", "https://store.epicgames.com/bundles/a-bundle")]
    [InlineData(null, "[]", "OTHERS", EpicFreeGames.StorePage)]
    [InlineData("../../account", null, "BASE_GAME", EpicFreeGames.StorePage)]
    public void TheClaimPageIsEpicsOwnAndNothingElse(string? pageSlug, string? productSlug, string offerType, string expected)
    {
        var feed = Feed(Offer(First, "Game", "2036-12-10T16:00:00.000Z", "2036-12-17T16:00:00.000Z",
            pageSlug: pageSlug, productSlug: productSlug, offerType: offerType));

        Assert.Equal(expected, Assert.Single(EpicFreeGames.Parse(feed, _now)!.Value.Now).Url);
    }

    [Fact]
    public void TheRegionIsWindowsOwnOrAPlainDefault()
    {
        Assert.Equal(("DE", "de-DE"), EpicFreeGames.Region(new RegionInfo("DE"), new CultureInfo("de-DE")));
        Assert.Equal(("US", "en-US"), EpicFreeGames.Region(new RegionInfo("US"), CultureInfo.InvariantCulture));
        var address = EpicFreeGames.Address("DE", "de-DE");
        Assert.Equal(EpicFreeGames.Host, address.Host);
        Assert.Equal("?locale=de-DE&country=DE&allowCountries=DE", address.Query);
    }

    [Fact]
    public async Task AGameIsNewOnceAndTheListIsNotAskedForAgainUntilItChanges()
    {
        var service = Create();

        var first = await service.GetAsync(false, TestContext.Current.CancellationToken);

        Assert.True(first is { Ok: true, State: "ready", Enabled: true });
        Assert.True(Assert.Single(first.Now).Fresh);
        Assert.Equal(_now.AddHours(6).ToUnixTimeMilliseconds(), first.NextCheckAt);
        Assert.True(service.Seen([First, "unknown"]).Ok);

        _now = _now.AddHours(5);
        var again = await service.GetAsync(false, TestContext.Current.CancellationToken);
        Assert.False(Assert.Single(again.Now).Fresh);
        Assert.Single(_requests);

        var restarted = Create();
        Assert.False(Assert.Single((await restarted.GetAsync(false, TestContext.Current.CancellationToken)).Now).Fresh);
        Assert.Single(_requests);
    }

    [Fact]
    public async Task WhenAGiveawayEndsTheListIsReadAgainAndTheNextGameIsNew()
    {
        var service = Create();
        await service.GetAsync(false, TestContext.Current.CancellationToken);
        service.Seen([First]);

        _now = new(2036, 12, 17, 12, 0, 0, TimeSpan.Zero);
        Assert.Equal(DateTimeOffset.Parse("2036-12-17T16:00:00Z", CultureInfo.InvariantCulture).ToUnixTimeMilliseconds(),
            (await service.GetAsync(true, TestContext.Current.CancellationToken)).NextCheckAt);
        _now = new(2036, 12, 17, 16, 0, 1, TimeSpan.Zero);
        _body = Feed(Offer(Second, "The Mystery Revealed", "2036-12-17T16:00:00.000Z", "2036-12-18T16:00:00.000Z", pageSlug: "the-mystery"));
        var next = await service.GetAsync(false, TestContext.Current.CancellationToken);

        Assert.Equal(3, _requests.Count);
        var game = Assert.Single(next.Now);
        Assert.Equal((Second, "The Mystery Revealed", true), (game.Id, game.Title, game.Fresh));
    }

    [Fact]
    public async Task AListThatHasNotMovedOnYetIsReadAgainSoonAndAPlaceholderIsNeverAnnounced()
    {
        var service = Create();
        await service.GetAsync(false, TestContext.Current.CancellationToken);
        service.Seen([First]);

        _now = new(2036, 12, 17, 16, 0, 1, TimeSpan.Zero);
        var stale = await service.GetAsync(false, TestContext.Current.CancellationToken);
        Assert.Empty(stale.Now);
        Assert.Equal(_now.AddMinutes(5).ToUnixTimeMilliseconds(), stale.NextCheckAt);
        Assert.Equal(2, _requests.Count);

        _now = _now.AddMinutes(5);
        _body = Feed(Offer(Second, "Mystery Game 2", "2036-12-17T16:00:00.000Z", "2036-12-18T16:00:00.000Z"));
        var placeholder = await service.GetAsync(false, TestContext.Current.CancellationToken);
        Assert.Empty(placeholder.Now);
        Assert.Equal(_now.AddMinutes(5).ToUnixTimeMilliseconds(), placeholder.NextCheckAt);

        _now = _now.AddMinutes(5);
        _body = Feed(Offer(Second, "The Mystery Revealed", "2036-12-17T16:00:00.000Z", "2036-12-18T16:00:00.000Z", pageSlug: "the-mystery"));
        var moved = await service.GetAsync(false, TestContext.Current.CancellationToken);
        Assert.True(Assert.Single(moved.Now).Fresh);
        Assert.Equal(_now.AddHours(6).ToUnixTimeMilliseconds(), moved.NextCheckAt);
        Assert.Equal(4, _requests.Count);
    }

    [Fact]
    public async Task AFailedReadKeepsWhatIsStillFreeAndWaitsBeforeTryingAgain()
    {
        var service = Create();
        await service.GetAsync(false, TestContext.Current.CancellationToken);

        _body = null;
        _now = _now.AddHours(7);
        var kept = await service.GetAsync(false, TestContext.Current.CancellationToken);
        Assert.True(kept is { Ok: true, State: "ready" });
        Assert.Single(kept.Now);
        Assert.Equal(2, _requests.Count);

        _now = _now.AddMinutes(5);
        await service.GetAsync(false, TestContext.Current.CancellationToken);
        Assert.Equal(2, _requests.Count);

        _now = _now.AddMinutes(6);
        await service.GetAsync(false, TestContext.Current.CancellationToken);
        Assert.Equal(3, _requests.Count);
    }

    [Fact]
    public async Task WithNothingSavedAFailedReadSaysSo()
    {
        _body = "<html>blocked</html>";

        var reply = await Create().GetAsync(false, TestContext.Current.CancellationToken);

        Assert.True(reply is { Ok: false, State: "unavailable", Enabled: true });
        Assert.Empty(reply.Now);
    }

    [Fact]
    public async Task TurnedOffNothingIsAskedOfEpic()
    {
        var service = Create();

        Assert.True(service.Set(false).Ok);
        var off = await service.GetAsync(true, TestContext.Current.CancellationToken);

        Assert.True(off is { Ok: true, State: "off", Enabled: false });
        Assert.Empty(_requests);
        Assert.False(service.Set(null).Ok);

        Assert.True(service.Set(true).Ok);
        Assert.Single((await service.GetAsync(false, TestContext.Current.CancellationToken)).Now);
        Assert.Single(_requests);
    }
}