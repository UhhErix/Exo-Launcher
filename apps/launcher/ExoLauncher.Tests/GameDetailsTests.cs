using System.Text.Json;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class GameDetailsTests : IDisposable
{
    private readonly string _tempDir = Path.Combine(Path.GetTempPath(), "exo-game-details-tests-" + Guid.NewGuid().ToString("N"));

    public void Dispose()
    {
        try { if (Directory.Exists(_tempDir)) DeletionGate.DeleteDirectory(_tempDir, recursive: true); } catch (IOException) { }
    }

    private const string AppDetailsJson = """
        {"1245620":{"success":true,"data":{
          "type":"game","name":"ELDEN RING","steam_appid":1245620,
          "short_description":"Journey through the Lands Between.",
          "developers":["FromSoftware, Inc."],"publishers":["Bandai Namco Entertainment"],
          "controller_support":"full",
          "metacritic":{"score":96,"url":"https://www.metacritic.com/game/pc/elden-ring"},
          "categories":[{"id":2,"description":"Single-player"},{"id":38,"description":"Online Co-op"},{"id":36,"description":"Online PvP"},{"id":62,"description":"Steam Cloud"}],
          "genres":[{"id":1,"description":"Action"},{"id":3,"description":"RPG"}],
          "screenshots":[{"id":0,"path_full":"https://cdn.example/shot1_full.jpg","path_thumbnail":"https://cdn.example/shot1_thumb.jpg"},{"path":"https://cdn.example/shot2.jpg"}],
          "release_date":{"coming_soon":false,"date":"Feb 25, 2022"},
          "reviews":"<p>96% of the 500000 user reviews for this game are positive.</p>"
        }}}
        """;

    private const string ReviewsSummaryJson = """{"success":1,"query_summary":{"num_reviews":0,"review_score":9,"review_score_desc":"Super Positive","total_positive":450000,"total_negative":20000,"total_reviews":470000}}""";

    private const string NewsJson = """{"appnews":{"appid":1245620,"newsitems":[{"title":"Update 1.16.0 out now","url":"https://store.example/news/1","date":1796687563},{"title":"","url":"https://store.example/news/2","date":1796687563}]}}""";

    private const string GogProductJson = """{"id":1207664643,"title":"Example Quest","slug":"example_quest","release_date":"2015-05-18T18:00:00-05:00","images":{"background":"//images.gog-statics.com/bg.jpg","logo":"//images.gog-statics.com/logo.png"}}""";

    private const string MicrosoftCatalogJson = """
        {"Product":{"LocalizedProperties":[{"DeveloperName":"Mojang","PublisherName":"Xbox Game Studios","ShortDescription":"Explore worlds.","Images":[{"Purpose":"Screenshot","Uri":"https://img.example/shot.jpg"},{"Purpose":"BoxArt","Uri":"https://img.example/box.jpg"}]}],"Properties":{"Categories":["Action & adventure","Simulation"],"OriginalReleaseDate":"2011-11-18"}}}
        """;

    private const string AcfText = "\"AppState\" { \"appid\" \"1245620\" \"installdir\" \"ELDEN RING\" \"BuildID\" \"1234567\" \"LastUpdated\" \"1796687563\" \"SizeOnDisk\" \"70000000000\" }";

    [Fact]
    public void SteamAppDetailsGivesFactsModesRatingAndScreenshots()
    {
        var record = GameDetailsParsers.ParseSteamAppDetails(AppDetailsJson, "1245620");
        Assert.NotNull(record);
        Assert.Equal("Journey through the Lands Between.", record.Description);
        Assert.Equal("FromSoftware, Inc.", record.Developer);
        Assert.Equal("Bandai Namco Entertainment", record.Publisher);
        Assert.Equal("2022-02-25", record.ReleaseDate);
        Assert.Equal(["Action", "RPG"], record.Genres);
        Assert.Equal(["single-player", "co-op", "multiplayer", "online"], record.Modes);
        Assert.Equal("full", record.ControllerSupport);
        Assert.True(record.CloudSaves);
        Assert.Equal(96, record.MetacriticScore);
        Assert.Equal("Metacritic", record.RatingSource);
        Assert.Equal(["https://cdn.example/shot1_full.jpg", "https://cdn.example/shot2.jpg"], record.Screenshots);
        Assert.Equal("Steam store", record.Source);
    }

    [Fact]
    public async Task RecordedSteamPayloadReachesThePageContractWithoutLosingFields()
    {
        const string recorded = """
            {"730":{"success":true,"data":{
              "detailed_description":"<p>A long store description that must remain visible on the game page.</p>",
              "developers":["Valve"],"release_date":{"date":"Nov 16, 2004"},
              "genres":[{"description":"Action"},{"description":"FPS"}],
              "metacritic":{"score":96},
              "screenshots":[
                {"path_full":"https://cdn.example/1.jpg"},{"path_full":"https://cdn.example/2.jpg"},
                {"path_full":"https://cdn.example/3.jpg"},{"path_full":"https://cdn.example/4.jpg"},
                {"path_full":"https://cdn.example/5.jpg"},{"path_full":"https://cdn.example/6.jpg"},
                {"path_full":"https://cdn.example/7.jpg"},{"path_full":"https://cdn.example/8.jpg"}
              ]
            }}}
            """;
        const string recordedReviews = """{"success":1,"query_summary":{"review_score_desc":"Overwhelmingly Positive","total_positive":190,"total_negative":10,"total_reviews":200}}""";
        const string recordedNews = """
            {"appnews":{"newsitems":[
            {"title":"One","url":"https://news.example/1","date":1796687563},
            {"title":"Two","url":"https://news.example/2","date":1796687564},
            {"title":"Three","url":"https://news.example/3","date":1796687565},
            {"title":"Four","url":"https://news.example/4","date":1796687566},
            {"title":"Five","url":"https://news.example/5","date":1796687567}
            ]}}
            """;
        var now = new DateTimeOffset(2026, 12, 9, 12, 0, 0, TimeSpan.Zero);
        Task<string?> Fetch(string url, CancellationToken ct) =>
            Task.FromResult<string?>(url.Contains("appdetails") ? recorded
                : url.Contains("appreviews") ? recordedReviews
                : url.Contains("GetNewsForApp") ? recordedNews : null);
        using var service = new GameDetailsService(_tempDir, Fetch, () => now);
        var game = new GameEntry
        {
            Id = "steam:730",
            Title = "Counter-Strike 2",
            Store = StoreKind.Steam,
            Installed = true,
            Owned = true,
            Path = @"C:\Steam\steamapps\common\Counter-Strike 2",
            LaunchTarget = "730",
            SizeBytes = 42_000_000_000L,
        };
        var record = await service.RefreshAsync(game, [], CancellationToken.None);
        var dto = WebHostBridge.MapGameDetails(record);
        using var wire = JsonDocument.Parse(JsonSerializer.Serialize(dto));
        var root = wire.RootElement;
        Assert.Equal("A long store description that must remain visible on the game page.", root.GetProperty("description").GetString());
        Assert.Equal("Valve", root.GetProperty("developer").GetString());
        Assert.Equal("2004-11-16", root.GetProperty("releaseDate").GetString());
        Assert.Equal(["Action", "FPS"], root.GetProperty("genres").EnumerateArray().Select(x => x.GetString()).ToArray());
        Assert.Equal(96, root.GetProperty("metacriticScore").GetInt32());
        Assert.Equal("Overwhelmingly Positive", root.GetProperty("steamReviewLabel").GetString());
        Assert.Equal(8, root.GetProperty("screenshots").GetArrayLength());
        Assert.Equal(5, root.GetProperty("news").GetArrayLength());
        Assert.Equal("https://news.example/5", root.GetProperty("news")[4].GetProperty("url").GetString());
        Assert.Equal(@"C:\Steam\steamapps\common\Counter-Strike 2", root.GetProperty("installFolder").GetString());
        Assert.Equal("Counter-Strike 2", Path.GetFileName(root.GetProperty("installFolder").GetString()));
    }
    [Fact]
    public void SteamAppDetailsMissingOrHtmlAnswersGiveNothing()
    {
        Assert.Null(GameDetailsParsers.ParseSteamAppDetails("{\"1\":{\"success\":false}}", "1"));
        Assert.Null(GameDetailsParsers.ParseSteamAppDetails("<html>bot wall</html>", "1245620"));
        Assert.Null(GameDetailsParsers.ParseSteamAppDetails(null, "1245620"));
    }

    [Fact]
    public void ReviewsSummaryParsesAndHtmlIsNull()
    {
        var (label, positive, total) = GameDetailsParsers.ParseSteamReviewsSummary(ReviewsSummaryJson);
        Assert.Equal("Super Positive", label);
        Assert.Equal(450000, positive);
        Assert.Equal(470000, total);
        var (htmlLabel, _, _) = GameDetailsParsers.ParseSteamReviewsSummary("<html>Welcome to Steam</html>");
        Assert.Null(htmlLabel);
    }

    [Fact]
    public void SteamNewsTakesHeadlinesWithDatesAndSkipsEmptyTitles()
    {
        var news = GameDetailsParsers.ParseSteamNews(NewsJson);
        var only = Assert.Single(news);
        Assert.Equal("Update 1.16.0 out now", only.Title);
        Assert.Equal(DateTimeOffset.FromUnixTimeSeconds(1796687563), only.DateUtc);
        Assert.Empty(GameDetailsParsers.ParseSteamNews("not json"));
    }

    [Fact]
    public void GogProductGivesReleaseDateAndImages()
    {
        var record = GameDetailsParsers.ParseGogProduct(GogProductJson);
        Assert.NotNull(record);
        Assert.Equal("2015-05-18", record.ReleaseDate);
        Assert.Equal("https://www.gog.com/game/example_quest", record.StoreUrl);
        Assert.Equal("https://images.gog-statics.com/bg.jpg", record.Screenshots[0]);
        Assert.Null(GameDetailsParsers.ParseGogProduct("{}"));
    }

    [Fact]
    public void MicrosoftCatalogGivesMakerDescriptionCategoriesAndShots()
    {
        var record = GameDetailsParsers.ParseMicrosoftCatalog(MicrosoftCatalogJson, "9NBLGGH2JHXJ");
        Assert.NotNull(record);
        Assert.Equal("Mojang", record.Developer);
        Assert.Equal("Xbox Game Studios", record.Publisher);
        Assert.Equal("Explore worlds.", record.Description);
        Assert.Equal(["Action & adventure", "Simulation"], record.Genres);
        Assert.Equal("2011-11-18", record.ReleaseDate);
        Assert.Equal(["https://img.example/shot.jpg"], record.Screenshots);
    }

    [Fact]
    public void AcfManifestGivesBuildUpdateTimeSizeAndFolder()
    {
        var (buildId, lastUpdated, size, installDir) = GameDetailsParsers.ParseAcfInstall(AcfText);
        Assert.Equal("1234567", buildId);
        Assert.Equal(DateTimeOffset.FromUnixTimeSeconds(1796687563), lastUpdated);
        Assert.Equal(70000000000L, size);
        Assert.Equal("ELDEN RING", installDir);
    }

    [Fact]
    public void WikiFactsGiveGenresAndNormalisedModes()
    {
        var json = "{\"steam:1\":{\"Facts\":{\"Genres\":[\"action\",\"rpg\"],\"Modes\":[\"singleplayer\",\"multiplayer\"]}}}";
        var (genres, modes) = GameDetailsParsers.ParseWikiFacts(json, "steam:1");
        Assert.Equal(["action", "rpg"], genres);
        Assert.Equal(["single-player", "multiplayer"], modes);
        Assert.Empty(GameDetailsParsers.ParseWikiFacts(json, "steam:2").Genres);
    }

    [Fact]
    public void TitleMatchIsExactUniqueAndNotJunk()
    {
        Assert.True(GameDetailsParsers.TryConfidentSteamMatch("Hades", [("1145360", "Hades", "app")], out var id));
        Assert.Equal("1145360", id);
        Assert.True(GameDetailsParsers.TryConfidentSteamMatch("Hades II", [("1145360", "Hades", "app"), ("228980", "Hades II", "app")], out id));
        Assert.Equal("228980", id);
        Assert.False(GameDetailsParsers.TryConfidentSteamMatch("Hades", [("1", "Hades", "app"), ("2", "Hades", "app")], out _));
        Assert.False(GameDetailsParsers.TryConfidentSteamMatch("Hades", [("1", "Hades Soundtrack", "app")], out _));
        Assert.False(GameDetailsParsers.TryConfidentSteamMatch("Ha", [("1", "Ha", "app")], out _));
        Assert.False(GameDetailsParsers.TryConfidentSteamMatch("Hades", [("1", "Hades: Arena", "app")], out _));
    }

    private static GameEntry SteamGame() => new()
    {
        Id = "steam:1245620",
        Title = "ELDEN RING",
        Store = StoreKind.Steam,
        Installed = true,
        Owned = true,
        Path = @"C:\Steam\steamapps\common\ELDEN RING",
        LaunchTarget = "1245620",
        SizeBytes = 70000000000L,
    };

    private static AchievementEntry Achievement(string name, double? percent, DateTimeOffset? unlockedAt) => new()
    {
        Definition = new AchievementDefinition
        {
            ProviderId = "steam",
            SourceGameId = "steam:1245620",
            ExternalId = name,
            Name = name,
            GlobalUnlockPercent = percent,
        },
        State = new AchievementState
        {
            ExternalId = name,
            Unlocked = unlockedAt is not null,
            UnlockedAtUtc = unlockedAt,
            ObservedAtUtc = DateTimeOffset.UtcNow,
        },
    };

    private Func<string, CancellationToken, Task<string?>> SteamFetch(Action<string>? onUrl = null) => (url, ct) =>
    {
        onUrl?.Invoke(url);
        if (url.Contains("appdetails")) return Task.FromResult<string?>(AppDetailsJson);
        if (url.Contains("appreviews")) return Task.FromResult<string?>(ReviewsSummaryJson);
        if (url.Contains("GetNewsForApp")) return Task.FromResult<string?>(NewsJson);
        return Task.FromResult<string?>(null);
    };

    [Fact]
    public async Task RefreshFetchesCachesAndGetServesWithoutRefetching()
    {
        var now = new DateTimeOffset(2026, 12, 9, 12, 0, 0, TimeSpan.Zero);
        var calls = 0;
        using var service = new GameDetailsService(_tempDir, SteamFetch(_ => calls++), () => now);
        var game = SteamGame();
        var fresh = await service.RefreshAsync(game, [], CancellationToken.None);
        Assert.Equal("FromSoftware, Inc.", fresh.Developer);
        Assert.Equal("Super Positive", fresh.SteamReviewLabel);
        Assert.Single(fresh.News);
        Assert.True(calls >= 2);

        var served = service.Get(game, [Achievement("First Steps", 82.5, now.AddDays(-2))]);
        Assert.False(served.Pending);
        Assert.Equal("FromSoftware, Inc.", served.Developer);
        Assert.Equal(1, served.AchievementsTotal);
        Assert.Equal(82.5, served.RecentAchievements[0].GlobalUnlockPercent);
        Assert.Equal(now.AddDays(-2).ToUniversalTime(), served.RecentAchievements[0].UnlockedAtUtc!.Value.ToUniversalTime());
    }

    [Fact]
    public async Task SharedMetadataNeverPersistsAnInstallLocationOrAnAccountsAchievementHistory()
    {
        var at = DateTimeOffset.Parse("2026-03-04T12:00:00Z");
        using var service = new GameDetailsService(_tempDir, SteamFetch(), () => at,
            networkAllowed: () => false, dataDir: _tempDir);
        var game = SteamGame();
        var first = await service.RefreshAsync(game, [Achievement("Private history", 5, at)], TestContext.Current.CancellationToken);
        Assert.Equal(game.Path, first.InstallFolder);
        Assert.Equal("Private history", Assert.Single(first.RecentAchievements).Name);
        var file = Assert.Single(Directory.GetFiles(_tempDir, "*-details.json"));
        var disk = File.ReadAllText(file);
        Assert.DoesNotContain("Private history", disk);
        using var json = JsonDocument.Parse(disk);
        Assert.Equal("FromSoftware, Inc.", json.RootElement.GetProperty("developer").GetString());
        foreach (var field in new[] { "installFolder", "installSizeBytes", "installLastUpdatedUtc", "buildId",
            "achievementsTotal", "achievementsUnlocked", "recentAchievements", "firstPlayedUtc", "lastPlayedUtc",
            "addedToLibraryUtc", "playtimeLastTwoWeeksMinutes", "friendsWhoOwn", "friendsRecentlyPlayed" })
            Assert.False(json.RootElement.TryGetProperty(field, out _), field);
        var offline = service.Get(new GameEntry { Id = game.Id, Store = game.Store, Title = game.Title }, []);
        Assert.Equal(first.Description, offline.Description);
        Assert.Null(offline.InstallFolder);
        Assert.Null(offline.InstallSizeBytes);
        Assert.Null(offline.AchievementsUnlocked);
        Assert.Empty(offline.RecentAchievements);
    }

    [Fact]
    public async Task OldDetailFilesCannotRestoreAnotherPlayersDatesAchievementsOrLocalFiles()
    {
        var at = DateTimeOffset.Parse("2026-03-04T12:00:00Z");
        var game = new GameEntry { Id = "local:fixture", Title = "Fixture", Store = StoreKind.Local, Installed = true };
        using var service = new GameDetailsService(_tempDir, (_, _) => Task.FromResult<string?>(null),
            () => at, networkAllowed: () => false, dataDir: _tempDir);
        await service.RefreshAsync(game, [], TestContext.Current.CancellationToken);
        var file = Assert.Single(Directory.GetFiles(_tempDir, "*-details.json"));
        File.WriteAllText(file, """
            {"id":"local:fixture","developer":"Public studio","steamAppId":"499999937",
             "firstSeenUtc":"2020-01-01T12:00:00Z","addedToLibraryUtc":"2020-01-01T12:00:00Z",
             "firstPlayedUtc":"2020-01-02T12:00:00Z","lastPlayedUtc":"2025-11-30T12:00:00Z",
             "installFolder":"C:\\Old","installSizeBytes":555,"buildId":"old",
             "installLastUpdatedUtc":"2020-01-02T12:00:00Z","playtimeLastTwoWeeksMinutes":180,
             "achievementsTotal":2,"achievementsUnlocked":1,"recentAchievements":[{"name":"Private"}],
             "friendsWhoOwn":["Other account"],"friendsRecentlyPlayed":["Other account"]}
            """);
        var fresh = service.Get(game, []);
        Assert.Equal("Public studio", fresh.Developer);
        Assert.Null(fresh.InstallFolder);
        Assert.Null(fresh.InstallSizeBytes);
        Assert.Null(fresh.InstallLastUpdatedUtc);
        Assert.Null(fresh.BuildId);
        Assert.Null(fresh.AddedToLibraryUtc);
        Assert.Null(fresh.FirstPlayedUtc);
        Assert.Null(fresh.LastPlayedUtc);
        Assert.Null(fresh.PlaytimeLastTwoWeeksMinutes);
        Assert.Null(fresh.AchievementsTotal);
        Assert.Null(fresh.AchievementsUnlocked);
        Assert.Empty(fresh.RecentAchievements);
        Assert.Empty(fresh.FriendsWhoOwn);
        Assert.Empty(fresh.FriendsRecentlyPlayed);
    }

    [Fact]
    public async Task ASharedRefreshDoesNotBroadcastTheFirstReadersAchievements()
    {
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var resume = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var updated = new TaskCompletionSource<GameDetailsRecord>(TaskCreationOptions.RunContinuationsAsynchronously);
        async Task<string?> Fetch(string url, CancellationToken ct)
        {
            entered.TrySetResult();
            await resume.Task.WaitAsync(ct);
            return url.Contains("appdetails") ? AppDetailsJson : null;
        }
        var ct = TestContext.Current.CancellationToken;
        using var service = new GameDetailsService(_tempDir, Fetch, dataDir: _tempDir);
        service.Refreshed += row => updated.TrySetResult(row);
        try
        {
            var first = service.Get(SteamGame(), [Achievement("Private", 75, DateTimeOffset.UtcNow)]);
            Assert.True(first.Pending);
            Assert.Single(first.RecentAchievements);
            await entered.Task.WaitAsync(TimeSpan.FromSeconds(5), ct);
            var next = service.Get(SteamGame(), []);
            Assert.True(next.Pending);
            Assert.Empty(next.RecentAchievements);
            resume.TrySetResult();
            var result = await updated.Task.WaitAsync(TimeSpan.FromSeconds(8), ct);
            Assert.Equal("FromSoftware, Inc.", result.Developer);
            Assert.Empty(result.RecentAchievements);
            Assert.Null(result.AchievementsUnlocked);
        }
        finally { resume.TrySetResult(); }
    }

    [Fact]
    public async Task RefreshAfterStaticTtlFetchesAgain()
    {
        var now = new DateTimeOffset(2026, 12, 9, 12, 0, 0, TimeSpan.Zero);
        var calls = 0;
        using var service = new GameDetailsService(_tempDir, SteamFetch(_ => calls++), () => now);
        var game = SteamGame();
        await service.RefreshAsync(game, [], CancellationToken.None);
        var afterFirst = calls;
        now = now.AddDays(22);
        await service.RefreshAsync(game, [], CancellationToken.None);
        Assert.True(calls > afterFirst, "a record older than the static window is fetched again");
    }

    [Fact]
    public async Task FailedFetchStillReturnsLocalFacts()
    {
        using var service = new GameDetailsService(_tempDir,
            (_, _) => throw new HttpRequestException("refused"), () => DateTimeOffset.UtcNow);
        var record = await service.RefreshAsync(SteamGame(), [], CancellationToken.None);
        Assert.Equal(@"C:\Steam\steamapps\common\ELDEN RING", record.InstallFolder);
        Assert.Equal(70000000000L, record.InstallSizeBytes);
        Assert.Null(record.FetchedAtUtc);
        Assert.Null(record.Description);
    }

    [Fact]
    public async Task CancelledRefreshKeepsPreviousCache()
    {
        var gate = new TaskCompletionSource<string?>();
        async Task<string?> Blocking(string url, CancellationToken ct)
        {
            using var linked = CancellationTokenSource.CreateLinkedTokenSource(ct);
            var done = await Task.WhenAny(gate.Task, Task.Delay(Timeout.InfiniteTimeSpan, linked.Token));
            return done == gate.Task ? gate.Task.Result : throw new OperationCanceledException(linked.Token);
        }
        using var service = new GameDetailsService(_tempDir, Blocking, () => DateTimeOffset.UtcNow);
        using var cts = new CancellationTokenSource();
        var refreshing = service.RefreshAsync(SteamGame(), [], cts.Token);
        await Task.Delay(100, TestContext.Current.CancellationToken);
        cts.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => refreshing);
        var served = service.Get(SteamGame(), []);
        Assert.Null(served.Description);
    }

    [Fact]
    public async Task GetIsPendingWhileRefreshRunsAndEventLands()
    {
        var gate = new TaskCompletionSource<string?>();
        async Task<string?> Gated(string url, CancellationToken ct)
        {
            var body = url.Contains("appdetails") ? AppDetailsJson
                : url.Contains("appreviews") ? ReviewsSummaryJson
                : url.Contains("GetNewsForApp") ? NewsJson : null;
            await gate.Task.WaitAsync(ct);
            return body;
        }
        using var service = new GameDetailsService(_tempDir, Gated, () => DateTimeOffset.UtcNow);
        var landed = new TaskCompletionSource<GameDetailsRecord>();
        service.Refreshed += record => landed.TrySetResult(record);
        var first = service.Get(SteamGame(), []);
        Assert.True(first.Pending);
        gate.SetResult(null);
        var fresh = await landed.Task.WaitAsync(TimeSpan.FromSeconds(10), TestContext.Current.CancellationToken);
        Assert.Equal("FromSoftware, Inc.", fresh.Developer);
        Assert.False(fresh.Pending);
    }

    [Fact]
    public void OfflineModeServesCacheWithoutFetching()
    {
        var calls = 0;
        using var service = new GameDetailsService(_tempDir, SteamFetch(_ => calls++), () => DateTimeOffset.UtcNow, networkAllowed: () => false);
        var served = service.Get(SteamGame(), []);
        Assert.False(served.Pending);
        Assert.Equal(0, calls);
        Assert.Equal(70000000000L, served.InstallSizeBytes);
    }

    [Fact]
    public void OfflineEpicMetadataRequiresTheExactArtifactAndTitle()
    {
        var metadata = Directory.CreateDirectory(Path.Combine(_tempDir, "metadata")).FullName;
        File.WriteAllText(Path.Combine(metadata, "Control.json"),
            """{"metadata":{"title":"Control","description":"<p>Explore the Oldest House.</p>","developer":"Remedy Entertainment"}}""");
        GameEntry Game(string id, string title) => new() { Store = StoreKind.Epic, Id = "epic:" + id, Title = title };
        var cached = GameDetailsService.LocalEpicFacts(Game("Control", "Control"), [metadata]);
        Assert.Equal("Explore the Oldest House.", cached?.Description);
        Assert.Equal("Remedy Entertainment", cached?.Developer);
        Assert.Null(GameDetailsService.LocalEpicFacts(Game("Control", "Control 2"), [metadata]));
        Assert.Null(GameDetailsService.LocalEpicFacts(Game("../metadata/Control", "Control"), [metadata]));
    }

    [Fact]
    public async Task NewsRefreshDoesNotExtendTheLifetimeOfStoreFacts()
    {
        var now = DateTimeOffset.UtcNow;
        using var service = new GameDetailsService(_tempDir, SteamFetch(), () => now);
        var original = await service.RefreshAsync(SteamGame(), [], CancellationToken.None);
        now = now.AddDays(2);
        var newer = await service.RefreshAsync(SteamGame(), [], CancellationToken.None);
        Assert.Equal(original.FetchedAtUtc, newer.FetchedAtUtc);
        Assert.Equal(now, newer.NewsFetchedAtUtc);
    }

    [Fact]
    public void StoreFactsUseTheBaseGameAndSkipAmbiguousOrMalformedMatches()
    {
        const string epic = """
            {"productName":"Alan Wake 2","pages":[
              {"type":"offer","data":{"about":{"shortDescription":"Deluxe add-on"}}},
              {"type":"productHome","data":{"about":{"shortDescription":"<b>Two worlds</b>",
                "developerAttribution":"Remedy Entertainment","publisherAttribution":"Epic Games Publishing"}}}]}
            """;
        var game = GameDetailsParsers.ParseEpicProduct(epic, "ALAN WAKE 2");
        Assert.Equal("Two worlds", game?.Description);
        Assert.Equal("Remedy Entertainment", game?.Developer);
        Assert.Equal("Epic Games Publishing", game?.Publisher);
        Assert.Null(GameDetailsParsers.ParseEpicProduct(epic, "Alan Wake"));
        Assert.Null(GameDetailsParsers.ParseEpicProduct("<html>503</html>", "Alan Wake 2"));
        var gog = GameDetailsParsers.ParseGogProduct("""{"id":7,"description":{"lead":"<img>","full":"<p>Full text</p>"}}""");
        Assert.Equal("Full text", gog?.Description);
        var catalog = GameDetailsParsers.FreeGameIndex("""[{"title":"One Game"},{"title":"One: Game"}]""");
        Assert.Null(catalog["onegame"]);
        Assert.False(GameDetailsParsers.TryConfidentSteamMatch("One Game", [("", "One Game", "app")], out _));
    }

    [Fact]
    public async Task NativeStoreTextWinsAndThePublicListIsSharedAcrossUnmatchedGames()
    {
        var calls = new List<string>();
        Task<string?> Fetch(string url, CancellationToken ct)
        {
            calls.Add(url);
            return Task.FromResult<string?>(url switch
            {
                "https://store-content.ak.epicgames.com/api/en-US/content/products/fortnite" =>
                    """{"productName":"Fortnite","pages":[{"type":"productHome","data":{"about":{"shortDescription":"Official text"}}}]}""",
                "https://www.freetogame.com/api/games?platform=pc" =>
                    """[{"title":"Fortnite","short_description":"Alternative text","genre":"Shooter","developer":"Epic Games","release_date":"2017-09-26"},{"title":"Valorant","developer":"Riot Games","short_description":"Tactical shooter"}]""",
                _ => """{"items":[]}""",
            });
        }

        using var service = new GameDetailsService(_tempDir, Fetch);
        var fortnite = new GameEntry { Id = "epic:Fortnite", Title = "Fortnite", Store = StoreKind.Epic };
        var riot = new GameEntry { Id = "riot:valorant", Title = "VALORANT", Store = StoreKind.Riot };
        var first = await service.RefreshAsync(fortnite, [], CancellationToken.None);
        Assert.Equal("Official text", first.Description);
        Assert.Equal("Epic Games", first.Developer);
        Assert.Equal("2017-09-26", first.ReleaseDate);
        Assert.Equal("Shooter", Assert.Single(first.Genres));
        Assert.Equal("FreeToGame", first.Source);
        var second = await service.RefreshAsync(riot, [], CancellationToken.None);
        Assert.Equal("Tactical shooter", second.Description);
        Assert.Equal("Riot Games", second.Developer);
        Assert.Single(calls, url => url.Contains("freetogame.com"));
        Assert.False(service.Get(riot, []).Pending);
        Assert.False(service.Get(fortnite, []).Pending);
        Assert.DoesNotContain(calls, url => url.Contains("GetNewsForApp") || url.Contains("appreviews"));
    }

    [Fact]
    public async Task GameDetailsLiveReport()
    {
        if (Environment.GetEnvironmentVariable("EXO_GAME_DETAILS_REPORT") != "1") return;
        var dataDir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "ExoLauncher");
        var libraryPath = Path.Combine(dataDir, "library-cache.json");
        Assert.True(File.Exists(libraryPath), "real library cache not found at " + libraryPath);
        using var doc = JsonDocument.Parse(File.ReadAllText(libraryPath));
        var games = new List<GameEntry>();
        foreach (var item in doc.RootElement.GetProperty("games").EnumerateArray())
        {
            var storeText = item.TryGetProperty("store", out var storeEl) ? storeEl.GetString() ?? "Local" : "Local";
            if (!Enum.TryParse<StoreKind>(storeText, true, out var store)) store = StoreKind.Local;
            games.Add(new GameEntry
            {
                Id = item.GetProperty("id").GetString() ?? "",
                Title = item.TryGetProperty("title", out var t) ? t.GetString() ?? "" : "",
                Store = store,
                Installed = item.TryGetProperty("installed", out var inst) && inst.ValueKind == JsonValueKind.True,
                Path = item.TryGetProperty("path", out var pathEl) ? pathEl.GetString() : null,
                LaunchTarget = item.TryGetProperty("launchTarget", out var lt) ? lt.GetString() : null,
                SizeBytes = item.TryGetProperty("sizeBytes", out var sizeEl) && sizeEl.TryGetInt64(out var size) ? size : null,
                LastPlayedUtc = item.TryGetProperty("lastPlayedUtc", out var lp) && lp.ValueKind == JsonValueKind.String && DateTimeOffset.TryParse(lp.GetString(), out var last) ? last : null,
            });
        }
        var previousDataDir = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, dataDir);
        using var achievements = new AchievementService();
        await achievements.InitializeAsync(CancellationToken.None);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, previousDataDir);
        IReadOnlyList<AchievementEntry> AchOf(GameEntry g)
        {
            try { return achievements.GetEntries(g.Id); } catch { return []; }
        }
        var reportDir = Path.Combine(_tempDir, "live-cache");
        using var service = new GameDetailsService(reportDir, dataDir: dataDir);
        var local = GameDetailsService.LocalCoverage(service, games, AchOf);
        Console.WriteLine("LIVE REPORT games=" + games.Count);
        Console.WriteLine("LOCAL (no network): " + string.Join(", ", local.OrderBy(kv => kv.Key).Select(kv => kv.Key + "=" + kv.Value)));
        var sample = games.Where(g => g.Store == StoreKind.Steam).Take(6)
            .Concat(games.Where(g => g.Store != StoreKind.Steam)).Take(12).ToList();
        var fetched = new Dictionary<string, int>(StringComparer.Ordinal);
        void Bump(string field) => fetched[field] = fetched.GetValueOrDefault(field) + 1;
        foreach (var game in sample)
        {
            GameDetailsRecord record;
            try { record = await service.RefreshAsync(game, AchOf(game), CancellationToken.None); }
            catch (Exception ex) { Console.WriteLine("LIVE " + game.Id + " FAILED " + ex.GetType().Name); continue; }
            if (!string.IsNullOrWhiteSpace(record.Description)) Bump(nameof(GameDetailsRecord.Description));
            if (!string.IsNullOrWhiteSpace(record.Developer)) Bump(nameof(GameDetailsRecord.Developer));
            if (!string.IsNullOrWhiteSpace(record.Publisher)) Bump(nameof(GameDetailsRecord.Publisher));
            if (!string.IsNullOrWhiteSpace(record.ReleaseDate)) Bump(nameof(GameDetailsRecord.ReleaseDate));
            if (record.Genres.Count > 0) Bump(nameof(GameDetailsRecord.Genres));
            if (record.Modes.Count > 0) Bump(nameof(GameDetailsRecord.Modes));
            if (record.MetacriticScore is not null) Bump(nameof(GameDetailsRecord.MetacriticScore));
            if (!string.IsNullOrWhiteSpace(record.SteamReviewLabel)) Bump(nameof(GameDetailsRecord.SteamReviewLabel));
            if (record.Screenshots.Count > 0) Bump(nameof(GameDetailsRecord.Screenshots));
            if (!string.IsNullOrWhiteSpace(record.ControllerSupport)) Bump(nameof(GameDetailsRecord.ControllerSupport));
            if (record.CloudSaves is not null) Bump(nameof(GameDetailsRecord.CloudSaves));
            if (record.News.Count > 0) Bump(nameof(GameDetailsRecord.News));
            Console.WriteLine("LIVE " + game.Id + " store=" + game.Store + " source=" + record.Source + " desc=" + (!string.IsNullOrWhiteSpace(record.Description)) + " dev=" + record.Developer + " meta=" + record.MetacriticScore + " shots=" + record.Screenshots.Count + " news=" + record.News.Count);
        }
        Console.WriteLine("LIVE-FETCHED sample=" + sample.Count + ": " + string.Join(", ", fetched.OrderBy(kv => kv.Key).Select(kv => kv.Key + "=" + kv.Value)));
    }
}