using System.Net;
using System.Text;
using System.Text.Json;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class AppleMusicApiClientTests
{
    [Fact]
    public async Task LyricsPermissionRefusalIsAccountScopedAndNeverClearsPlaybackSignIn()
    {
        var clear = 0;
        var handler = new FakeHandler { Respond = (r, _) => r.RequestUri!.AbsolutePath.EndsWith("/storefront", StringComparison.Ordinal)
            ? Json("""{"data":[{"id":"gb"}]}""")
            : Json("""{"errors":[{"code":"40012"}]}""", HttpStatusCode.BadRequest) };
        using var client = Client(handler, true, () => clear++, null);
        var response = await client.SongLyricsAsync("123", TestContext.Current.CancellationToken);
        Assert.Equal(400, response.Status);
        Assert.Null(response.Ttml);
        Assert.True(client.LyricsDenied);
        Assert.True(client.SignedIn);
        Assert.Equal(0, clear);
        client.NoteUserTokenChanged();
        Assert.False(client.LyricsDenied);
        Assert.Contains("/catalog/gb/songs/123/lyrics", handler.Requests.Last().Url);
    }

    [Fact]
    public async Task OptionalLyricsPreservePlaybackAfterAuthErrorsAndCanReturnTtmlOnRetry()
    {
        var tries = 0;
        var handler = new FakeHandler { Respond = (r, _) => r.RequestUri!.AbsolutePath.EndsWith("/storefront", StringComparison.Ordinal)
            ? Json("""{"data":[{"id":"gb"}]}""")
            : ++tries == 1 ? Json("{}", HttpStatusCode.Forbidden)
            : Json("""{"data":[{"attributes":{"ttml":"<tt/>"}}]}""") };
        using var client = Client(handler, true, () => Assert.Fail("Lyrics must not sign out playback"), null);
        var ct = TestContext.Current.CancellationToken;
        Assert.Equal(403, (await client.SongLyricsAsync("123", ct)).Status);
        Assert.True(client.SignedIn);
        Assert.False(client.LyricsDenied);
        Assert.Equal("<tt/>", (await client.SongLyricsAsync("123", ct)).Ttml);
    }

    private sealed class FakeHandler : HttpMessageHandler
    {
        internal readonly List<(string Method, string Url, string? Body, string? Auth, string? UserToken, string? Origin)> Requests = [];
        internal required Func<HttpRequestMessage, string?, HttpResponseMessage> Respond;

        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            var body = request.Content is null ? null : await request.Content.ReadAsStringAsync(cancellationToken);
            Requests.Add((request.Method.Method, request.RequestUri!.ToString(), body,
                request.Headers.Authorization?.Parameter, request.Headers.TryGetValues("Music-User-Token", out var userTokens) ? userTokens.FirstOrDefault() : null,
                request.Headers.TryGetValues("Origin", out var origins) ? origins.FirstOrDefault() : null));
            return Respond(request, body);
        }
    }

    private static HttpResponseMessage Json(string body, HttpStatusCode status = HttpStatusCode.OK, int? retryAfterSeconds = null)
    {
        var response = new HttpResponseMessage(status) { Content = new StringContent(body, Encoding.UTF8, "application/json") };
        if (retryAfterSeconds is { } seconds) response.Headers.RetryAfter = new System.Net.Http.Headers.RetryConditionHeaderValue(TimeSpan.FromSeconds(seconds));
        return response;
    }

    private static AppleMusicApiClient Client(FakeHandler handler, bool signedIn) =>
        Client(handler, signedIn, null, null);

    private static AppleMusicApiClient Client(FakeHandler handler, bool signedIn, Action? clear, Func<Task<string?>>? refresh) =>
        new(() => Task.FromResult<string?>("dev-token"), () => signedIn ? "user-token" : null,
            ExoHttp.Create(TimeSpan.FromSeconds(5), handler), clear, refresh);

    private static JsonElement Parse(string json)
    {
        using var doc = JsonDocument.Parse(json);
        return doc.RootElement.Clone();
    }

    private const string SongFixture = """
        {"id":"111","type":"songs","attributes":{"name":"Hello Song","artistName":"The Band","albumName":"The Album","durationInMillis":200000,"contentRating":"explicit","playParams":{"id":"111","kind":"song"},"artwork":{"url":"https://is1-ssl.mzstatic.com/image/thumb/{w}x{h}.jpg"},"url":"https://music.apple.com/us/song/hello/111"},"relationships":{"artists":{"data":[{"id":"222","type":"artists","attributes":{"name":"The Band"}}]},"albums":{"data":[{"id":"333","type":"albums","attributes":{"name":"The Album"}}]}}}
        """;

    [Theory]
    [InlineData(false, 0)]
    [InlineData(true, 1)]
    public async Task OnlyACompleteLibraryPageCanServePlayWithoutAnotherFetch(bool hasNext, int expectedReads)
    {
        var handler = new FakeHandler
        {
            Respond = (request, _) =>
            {
                var path = request.RequestUri!.AbsolutePath;
                if (path.EndsWith("/me/storefront")) return Json("""{"data":[{"id":"us"}]}""");
                if (path.EndsWith("/me/library/playlists/mix"))
                {
                    var next = hasNext ? ",\"next\":\"/tracks?offset=1\"" : "";
                    return Json("{\"data\":[{\"id\":\"mix\",\"type\":\"library-playlists\",\"attributes\":{\"name\":\"Mix\"},\"relationships\":{\"tracks\":{\"data\":[" + SongFixture + "]" + next + "}}}]}");
                }
                if (path.EndsWith("/mix/tracks")) return Json("{\"data\":[" + SongFixture + "]}");
                return Json("""{"data":[]}""");
            },
        };
        using var client = Client(handler, true);
        const string uri = "am:library-playlists:mix";
        var container = AppleMusicDtos.Parse(uri)!;
        await client.PageAsync("playlist", uri, 0, CancellationToken.None);
        var plan = await client.ResolveContainerForPlayAsync(container, "am:songs:111", 0, CancellationToken.None);
        Assert.Single(plan.Items);
        Assert.Equal(expectedReads, handler.Requests.Count(r => r.Url.Contains("/mix/tracks")));
        hasNext = true;
        await client.PageAsync("playlist", uri, 0, CancellationToken.None);
        await client.ResolveContainerForPlayAsync(container, "am:songs:111", 0, CancellationToken.None);
        Assert.Equal(expectedReads + 1, handler.Requests.Count(r => r.Url.Contains("/mix/tracks")));
        hasNext = false;
        await client.PageAsync("playlist", uri, 0, CancellationToken.None);
        client.NoteUserTokenChanged();
        await client.ResolveContainerForPlayAsync(container, "am:songs:111", 0, CancellationToken.None);
        Assert.Equal(expectedReads + 2, handler.Requests.Count(r => r.Url.Contains("/mix/tracks")));
    }

    [Fact]
    public void CardAndTrackShapingMatchesThePageEngine()
    {
        var song = Parse(SongFixture);
        var track = AppleMusicDtos.Track(song, null, null);
        Assert.NotNull(track);
        Assert.Equal("am:songs:111", track!["uri"]);
        Assert.Equal("Hello Song", track["title"]);
        Assert.Equal("https://is1-ssl.mzstatic.com/image/thumb/240x240.jpg", track["image"]);
        Assert.Equal(true, track["explicit"]);
        Assert.Equal(true, track["playable"]);
        var artists = Assert.IsType<List<Dictionary<string, object?>>>(track["artists"]);
        Assert.Equal("am:artists:222", artists[0]["uri"]);
        var album = Assert.IsType<Dictionary<string, object?>>(track["album"]);
        Assert.Equal("am:albums:333", album["uri"]);

        var card = AppleMusicDtos.Card(song);
        Assert.NotNull(card);
        Assert.Equal("track", card!["kind"]);
        Assert.Equal("The Band", card["subtitle"]);
    }

    [Fact]
    public void BadgesPreferTheHigherFormatsAndHeaderReadsTheAlbum()
    {
        var album = Parse("""
            {"id":"333","type":"albums","attributes":{"name":"The Album","artistName":"The Band","genreNames":["Rock"],"releaseDate":"2020-05-01","recordLabel":"A Label","copyright":"(c) 2020","trackCount":2,"audioTraits":["lossless","atmos","hi-res-lossless"],"artwork":{"url":"https://is1-ssl.mzstatic.com/image/thumb/{w}x{h}.jpg"},"url":"https://music.apple.com/us/album/333"},"relationships":{"artists":{"data":[{"id":"222","type":"artists","attributes":{"name":"The Band"}}]},"tracks":{"data":[]}}}
            """);
        var header = AppleMusicDtos.Header(album, wide: false);
        Assert.Equal("am:albums:333", header["uri"]);
        Assert.Equal(new[] { "Dolby Atmos", "Hi-Res Lossless" }, Assert.IsType<List<string>>(header["badges"]));
        Assert.Equal("https://is1-ssl.mzstatic.com/image/thumb/544x544.jpg", header["image"]);
    }

    [Fact]
    public void LibraryVideoCardUsesItsCatalogTwin()
    {
        var video = Parse("""
            {"id":"lib-video-9","type":"library-music-videos","attributes":{"name":"A Video","artistName":"The Band"},"relationships":{"catalog":{"data":[{"id":"999","type":"music-videos","attributes":{"name":"A Video"}}]}}}
            """);
        var card = AppleMusicDtos.Card(video);
        Assert.NotNull(card);
        Assert.Equal("am:music-videos:999", card!["uri"]);
    }

    [Fact]
    public async Task SearchSendsTheCatalogueAskAndShapesResults()
    {
        var handler = new FakeHandler
        {
            Respond = (_, _) => Json("{\"results\":{\"songs\":{\"data\":[" + SongFixture + "]},\"artists\":{\"data\":[{\"id\":\"222\",\"type\":\"artists\",\"attributes\":{\"name\":\"The Band\"}}]},\"topResults\":{\"data\":[{\"id\":\"222\",\"type\":\"artists\",\"attributes\":{\"name\":\"The Band\"}}]}}}"),
        };
        using var client = Client(handler, signedIn: false);
        var result = await client.SearchAsync("the band", CancellationToken.None);

        Assert.False(result.ContainsKey("error"));
        var tracks = Assert.IsType<List<Dictionary<string, object?>>>(result["tracks"]);
        Assert.Equal("am:songs:111", tracks[0]["uri"]);
        var top = Assert.IsType<List<Dictionary<string, object?>>>(result["top"]);
        Assert.Equal("am:artists:222", top[0]["uri"]);
        var ask = Assert.Single(handler.Requests);
        Assert.Contains("/v1/catalog/us/search", ask.Url);
        Assert.Contains("term=", ask.Url);
        Assert.Contains("the", ask.Url);
        Assert.Equal("dev-token", ask.Auth);
        Assert.Null(ask.UserToken);
    }

    [Fact]
    public async Task RateLimitedAskIsAskedAgain()
    {
        var calls = 0;
        var handler = new FakeHandler
        {
            Respond = (_, _) => ++calls == 1
                ? Json("{}", HttpStatusCode.TooManyRequests, retryAfterSeconds: 0)
                : Json("""{"results":{"songs":{"data":[]}}}"""),
        };
        using var client = Client(handler, signedIn: false);
        var result = await client.SearchAsync("x", CancellationToken.None);
        Assert.False(result.ContainsKey("error"));
        Assert.Equal(2, calls);
    }

    [Fact]
    public async Task PersonalStateAndWriteMasksAreReadThePagesWay()
    {
        var handler = new FakeHandler
        {
            Respond = (request, _) =>
            {
                if (request.RequestUri!.AbsolutePath.Contains("me/storefront"))
                    return Json("""{"data":[{"id":"gb","type":"storefronts"}]}""");
                if (request.RequestUri!.AbsolutePath.Contains("catalog/gb") && request.RequestUri.Query.Contains("personalRating"))
                    return Json("""{"data":[{"id":"111","type":"songs","attributes":{"personalRating":1,"inLibrary":true},"relationships":{"library":{"data":[{"id":"lib-1","type":"library-songs"}]}}}]}""");
                return Json("{}");
            },
        };
        using var client = Client(handler, signedIn: true);
        var personal = await client.PersonalAsync("songs", "111", CancellationToken.None);
        Assert.True(personal.Favorite);
        Assert.True(personal.InLibrary);
        Assert.Equal("lib-1", personal.LibraryId);
        var storefrontAsk = handler.Requests[0];
        Assert.Contains("/v1/me/storefront", storefrontAsk.Url);
        Assert.Equal("user-token", storefrontAsk.UserToken);
    }

    [Fact]
    public async Task WritesGoToThePathsThePagesMenusUse()
    {
        var handler = new FakeHandler { Respond = (_, _) => Json("{}") };
        using var client = Client(handler, signedIn: true);

        Assert.True(await client.WriteAsync("like", "am:songs:111", null, true, null, null, CancellationToken.None));
        var like = handler.Requests[^1];
        Assert.Equal("POST", like.Method);
        Assert.Contains("/v1/me/favorites", like.Url);
        Assert.Contains("ids%5Bsongs%5D=111", like.Url);

        Assert.True(await client.WriteAsync("suggestLess", "am:songs:111", null, true, null, null, CancellationToken.None));
        var less = handler.Requests[^1];
        Assert.Equal("PUT", less.Method);
        Assert.Contains("/v1/me/ratings/songs/111", less.Url);
        Assert.Contains("\"value\":-1", less.Body);

        Assert.True(await client.WriteAsync("createPlaylist", "am:songs:111", null, null, null, "{\"name\":\"Mine\",\"description\":\"\"}", CancellationToken.None));
        var create = handler.Requests[^1];
        Assert.Equal("POST", create.Method);
        Assert.Contains("/v1/me/library/playlists", create.Url);
        Assert.Contains("\"name\":\"Mine\"", create.Body);
    }

    [Fact]
    public async Task SongsPageOrdersAndFiltersTheWholeLibrary()
    {
        var handler = new FakeHandler
        {
            Respond = (_, _) => Json("""
                {"data":[
                  {"id":"lib-2","type":"library-songs","attributes":{"name":"Bravo","artistName":"Band","albumName":"Album","durationInMillis":1000,"dateAdded":"2024-02-01T00:00:00Z","playParams":{"id":"x"}}},
                  {"id":"lib-1","type":"library-songs","attributes":{"name":"Alpha","artistName":"Band","albumName":"Album","durationInMillis":1000,"dateAdded":"2024-01-01T00:00:00Z","playParams":{"id":"x"}}}
                ],"meta":{"total":2}}
                """),
        };
        using var client = Client(handler, signedIn: true);
        var result = await client.SongsAsync("title|alp", 0, CancellationToken.None);
        var tracks = Assert.IsType<List<Dictionary<string, object?>>>(result["tracks"]);
        Assert.Single(tracks);
        Assert.Equal("am:library-songs:lib-1", tracks[0]["uri"]);
        Assert.Equal("title", result["sort"]);
        Assert.Equal(1, Convert.ToInt32(result["total"]));
    }

    [Fact]
    public async Task AlbumPageCarriesFactsSavedStateAndShelves()
    {
        var handler = new FakeHandler
        {
            Respond = (request, _) =>
            {
                var url = request.RequestUri!.ToString();
                if ((url.Contains("/albums/333?") || url.Contains("/albums/333&")) && !url.Contains("views="))
                    return Json("""
                        {"data":[{"id":"333","type":"albums","attributes":{"name":"The Album","artistName":"The Band","genreNames":["Rock"],"releaseDate":"2020-05-01","trackCount":1,"artwork":{"url":"https://is1-ssl.mzstatic.com/image/thumb/{w}x{h}.jpg"}},"relationships":{"artists":{"data":[{"id":"222","type":"artists","attributes":{"name":"The Band"}}]},"tracks":{"data":[{"id":"111","type":"songs","attributes":{"name":"Hello Song","artistName":"The Band","durationInMillis":200000,"playParams":{"id":"111"}}}]}}}]}
                        """);
                if (url.Contains("views=more-by-artist"))
                    return Json("""{"data":[{"id":"333","type":"albums","views":{"more-by-artist":{"data":[{"id":"444","type":"albums","attributes":{"name":"Next Album"}}]}}}]}""");
                if (url.Contains("personalRating"))
                    return Json("""{"data":[{"id":"333","type":"albums","attributes":{"inLibrary":true}}]}""");
                if (url.Contains("/me/storefront"))
                    return Json("""{"data":[{"id":"us","type":"storefronts"}]}""");
                return Json("{}");
            },
        };
        using var client = Client(handler, signedIn: true);
        var page = await client.PageAsync("album", "am:albums:333", 0, CancellationToken.None);
        Assert.False(page.ContainsKey("error"));
        var header = Assert.IsType<Dictionary<string, object?>>(page["header"]);
        Assert.Equal("The Album", header["title"]);
        Assert.Equal(true, header["saved"]);
        var facts = Assert.IsType<List<string>>(header["facts"]);
        Assert.Contains(facts, fact => fact.Contains("song"));
        var sections = Assert.IsType<List<Dictionary<string, object?>>>(page["sections"]);
        Assert.Contains(sections, section => (string)section["title"]! == "More by The Band");
    }

    private sealed class SlowHandler : HttpMessageHandler
    {
        internal int Calls;
        internal required TimeSpan Delay;
        internal required Func<HttpRequestMessage, HttpResponseMessage> Respond;

        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            Interlocked.Increment(ref Calls);
            await Task.Delay(Delay);
            return Respond(request);
        }
    }

    private sealed class DelayHandler : HttpMessageHandler
    {
        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            await Task.Delay(TimeSpan.FromSeconds(30), cancellationToken);
            return Json("{}");
        }
    }

    [Fact]
    public async Task SlowApiTimesOutIntoAnErrorNotACancellation()
    {
        var handler = new DelayHandler();
        using var client = new AppleMusicApiClient(() => Task.FromResult<string?>("dev-token"), () => "user-token",
            ExoHttp.Create(TimeSpan.FromMilliseconds(200), handler));
        var search = await client.SearchAsync("x", CancellationToken.None);
        Assert.True(search.ContainsKey("error"));
        Assert.False(await client.WriteAsync("like", "am:songs:111", null, true, null, null, CancellationToken.None));
    }

    [Fact]
    public async Task RequestsCarryThePageOrigin()
    {
        var handler = new FakeHandler { Respond = (_, _) => Json("{\"results\":{\"songs\":{\"data\":[]}}}") };
        using var client = Client(handler, signedIn: false);
        await client.SearchAsync("x", CancellationToken.None);
        Assert.Equal("https://music.exo.local", handler.Requests[0].Origin);
    }

    [Fact]
    public async Task UnauthorizedClearsTheTokenOnceAndSignsOut()
    {
        var clears = 0;
        var handler = new FakeHandler { Respond = (request, _) => request.RequestUri!.AbsolutePath.Contains("me/account")
            ? Json("{}", HttpStatusCode.Unauthorized) : Json("{}") };
        using var client = new AppleMusicApiClient(() => Task.FromResult<string?>("dev-token"), () => "user-token",
            ExoHttp.Create(TimeSpan.FromSeconds(5), handler), () => clears++);
        var status = await client.StatusAsync(CancellationToken.None);
        Assert.False((bool)status["signedIn"]!);
        Assert.Equal(1, clears);
        Assert.False(client.SignedIn);
        var again = await client.StatusAsync(CancellationToken.None);
        Assert.False((bool)again["signedIn"]!);
        Assert.Equal(1, clears);
    }

    [Fact]
    public async Task StorefrontFallbackIsNotCachedAndIsKeyedToTheUser()
    {
        var token = "user-a";
        var storefrontCalls = 0;
        var handler = new FakeHandler
        {
            Respond = (request, _) =>
            {
                var user = request.Headers.TryGetValues("Music-User-Token", out var list) ? list.FirstOrDefault() : null;
                if (user == "user-b") return Json("{\"data\":[{\"id\":\"fr\",\"type\":\"storefronts\"}]}");
                return ++storefrontCalls <= 2
                    ? Json("{}", HttpStatusCode.InternalServerError)
                    : Json("{\"data\":[{\"id\":\"gb\",\"type\":\"storefronts\"}]}");
            },
        };
        using var client = new AppleMusicApiClient(() => Task.FromResult<string?>("dev-token"), () => token,
            ExoHttp.Create(TimeSpan.FromSeconds(5), handler), () => { });
        Assert.Null(await client.TryStorefrontAsync(CancellationToken.None));
        Assert.Equal("us", await client.StorefrontAsync(CancellationToken.None));
        Assert.Equal("gb", await client.StorefrontAsync(CancellationToken.None));
        token = "user-b";
        Assert.Equal("fr", await client.StorefrontAsync(CancellationToken.None));
    }

    private static string LibrarySong(string id, string title) =>
        "{\"data\":[{\"id\":\"" + id + "\",\"type\":\"library-songs\",\"attributes\":{\"name\":\"" + title + "\",\"artistName\":\"The Band\",\"durationInMillis\":200000,\"playParams\":{\"id\":\"" + id + "\"}}}],\"meta\":{\"total\":1}}";

    [Theory]
    [InlineData("am:library-songs:all")]
    [InlineData("am:library-playlists:mix")]
    public async Task ARemovedSongNeverPlaysTheReplacementAtItsOldIndex(string context)
    {
        var handler = new FakeHandler { Respond = (_, _) => Json(LibrarySong("i.other", "Other")) };
        using var client = Client(handler, true);
        var calls = 0;
        var result = await MusicEngineService.ExecuteApplePlayAsync(client, (_, _) =>
        {
            calls++;
            return Task.FromResult<JsonElement?>(JsonDocument.Parse("""{"ok":true}""").RootElement.Clone());
        }, "play", "am:library-songs:i.gone", context, 0, null, null, "title|", TestContext.Current.CancellationToken);
        Assert.Equal(0, calls);
        Assert.False(result.Ok);
        Assert.False(string.IsNullOrWhiteSpace(result.Message));
    }

    [Theory]
    [InlineData(1, 0)]
    [InlineData(3, 2)]
    public async Task RepeatedPlaylistSongKeepsItsClickedOccurrenceAfterSkippingUnavailableRows(int index, int start)
    {
        const string missing = """{"id":"i.dead","type":"library-songs","attributes":{"name":"Unavailable"}}""";
        var list = JsonSerializer.Serialize(new { data = new[] { Parse(missing), Parse(SongFixture),
            Parse(SongFixture.Replace("111", "222", StringComparison.Ordinal)), Parse(SongFixture) } });
        using var client = Client(new FakeHandler { Respond = (_, _) => Json(list) }, true);
        var plan = await client.ResolveContainerForPlayAsync(AppleMusicDtos.Parse("am:library-playlists:mix")!,
            "am:songs:111", index, TestContext.Current.CancellationToken);
        Assert.Null(plan.TargetSkipReason);
        Assert.Equal(3, plan.Items.Count);
        Assert.Equal(start, plan.StartWith);
        Assert.Equal(start, plan.CatalogStartWith);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task ASelectedPlaylistSongNeverFallsThroughToAnUnverifiedCatalogPosition(bool readFailed)
    {
        var handler = new FakeHandler { Respond = (req, _) => req.RequestUri!.AbsolutePath.EndsWith("/tracks", StringComparison.Ordinal)
            ? readFailed ? Json("{}", HttpStatusCode.NotFound) : Json(LibrarySong("i.upload", "Upload"))
            : Json("""{"data":[{"id":"p.mix","attributes":{"playParams":{"catalogId":"1234"}}}]}""") };
        using var client = Client(handler, true);
        var calls = 0;
        var result = await MusicEngineService.ExecuteApplePlayAsync(client, (_, _) =>
        {
            calls++;
            return Task.FromResult<JsonElement?>(Parse("""{"ok":false,"libraryFetchFailed":true,"reason":"library"}"""));
        }, "play", "am:library-songs:i.upload", "am:library-playlists:p.mix", 0, null, null, null, TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal(readFailed ? 0 : 1, calls);
        Assert.False(string.IsNullOrWhiteSpace(result.Message));
    }

    [Fact]
    public async Task LibrarySongsFollowTheAccount()
    {
        var token = "user-a";
        var handler = new FakeHandler
        {
            Respond = (request, _) =>
            {
                var user = request.Headers.TryGetValues("Music-User-Token", out var list) ? list.FirstOrDefault() : null;
                return Json(LibrarySong("lib-1", user == "user-b" ? "Bee Song" : "Ay Song"));
            },
        };
        using var client = new AppleMusicApiClient(() => Task.FromResult<string?>("dev-token"), () => token,
            ExoHttp.Create(TimeSpan.FromSeconds(5), handler), () => { });
        var first = await client.SongsAsync("title|", 0, CancellationToken.None);
        var firstTracks = Assert.IsType<List<Dictionary<string, object?>>>(first["tracks"]);
        Assert.Equal("Ay Song", firstTracks[0]["title"]);
        token = "user-b";
        var second = await client.SongsAsync("title|", 0, CancellationToken.None);
        var secondTracks = Assert.IsType<List<Dictionary<string, object?>>>(second["tracks"]);
        Assert.Equal("Bee Song", secondTracks[0]["title"]);
    }

    [Fact]
    public async Task FirstPageLibraryFailureIsNotCached()
    {
        var calls = 0;
        var handler = new FakeHandler
        {
            Respond = (_, _) => ++calls == 1 ? Json("{}", HttpStatusCode.InternalServerError) : Json(LibrarySong("lib-1", "Ay Song")),
        };
        using var client = Client(handler, signedIn: true);
        var failed = await client.SongsAsync("title|", 0, CancellationToken.None);
        Assert.True(failed.ContainsKey("error"));
        var retried = await client.SongsAsync("title|", 0, CancellationToken.None);
        Assert.False(retried.ContainsKey("error"));
        var tracks = Assert.IsType<List<Dictionary<string, object?>>>(retried["tracks"]);
        Assert.Single(tracks);
    }

    private static string PlaylistTracks(int offset, bool failSecond)
    {
        if (offset == 0)
            return "{\"data\":[{\"id\":\"t1\",\"type\":\"library-songs\"},{\"id\":\"t2\",\"type\":\"library-songs\"}],\"next\":\"next-page\",\"meta\":{\"total\":3}}";
        return "{\"data\":[{\"id\":\"t3\",\"type\":\"library-songs\"}],\"meta\":{\"total\":3}}";
    }

    [Fact]
    public async Task MovePlaylistTrackRefusesAnIncompleteRead()
    {
        var handler = new FakeHandler
        {
            Respond = (request, _) =>
            {
                var url = request.RequestUri!.ToString();
                if (url.Contains("/tracks") && url.Contains("offset=100")) return Json("{}", HttpStatusCode.InternalServerError);
                if (url.Contains("/tracks")) return Json(PlaylistTracks(0, true));
                return Json("{}");
            },
        };
        using var client = Client(handler, signedIn: true);
        var moved = await client.WriteAsync("movePlaylistTrack", "am:library-playlists:p1", "am:library-playlists:p1", null, "t1", "{\"from\":0,\"to\":2}", CancellationToken.None);
        Assert.False(moved);
        Assert.DoesNotContain(handler.Requests, request => request.Method == "PUT");
    }

    [Fact]
    public async Task MovePlaylistTrackWritesTheWholeListWhenReadCompletes()
    {
        var handler = new FakeHandler
        {
            Respond = (request, _) =>
            {
                var url = request.RequestUri!.ToString();
                if (url.Contains("/tracks") && url.Contains("offset=100")) return Json(PlaylistTracks(100, false));
                if (url.Contains("/tracks")) return Json(PlaylistTracks(0, false));
                return Json("{}");
            },
        };
        using var client = Client(handler, signedIn: true);
        var moved = await client.WriteAsync("movePlaylistTrack", "am:library-playlists:p1", "am:library-playlists:p1", null, "t3", "{\"from\":2,\"to\":0}", CancellationToken.None);
        Assert.True(moved);
        var put = Assert.Single(handler.Requests, request => request.Method == "PUT");
        Assert.Contains("t1", put.Body);
        Assert.Contains("t2", put.Body);
        Assert.Contains("t3", put.Body);
    }

    [Fact]
    public async Task LibraryToggleOffWithoutALibraryCopyFails()
    {
        var handler = new FakeHandler
        {
            Respond = (request, _) =>
            {
                var url = request.RequestUri!.ToString();
                if (url.Contains("me/storefront")) return Json("{\"data\":[{\"id\":\"gb\",\"type\":\"storefronts\"}]}");
                if (url.Contains("personalRating")) return Json("{\"data\":[{\"id\":\"111\",\"type\":\"songs\",\"attributes\":{\"personalRating\":0}}]}");
                return Json("{}");
            },
        };
        using var client = Client(handler, signedIn: true);
        var removed = await client.WriteAsync("library", "am:songs:111", null, false, null, null, CancellationToken.None);
        Assert.False(removed);
        Assert.DoesNotContain(handler.Requests, request => request.Method == "DELETE");
    }

    [Fact]
    public async Task SuggestLessOnClearsTheFavoriteAndPostIsNotRetriedOn429()
    {
        var handler = new FakeHandler { Respond = (_, _) => Json("{}") };
        using var client = Client(handler, signedIn: true);
        Assert.True(await client.WriteAsync("like", "am:songs:111", null, true, null, null, CancellationToken.None));
        Assert.Equal(true, client.FavoriteOverride("am:songs:111"));
        Assert.True(await client.WriteAsync("suggestLess", "am:songs:111", null, true, null, null, CancellationToken.None));
        Assert.Equal(false, client.FavoriteOverride("am:songs:111"));

        var limited = new FakeHandler { Respond = (_, _) => Json("{}", HttpStatusCode.TooManyRequests, retryAfterSeconds: 0) };
        using var limitedClient = Client(limited, signedIn: true);
        Assert.False(await limitedClient.WriteAsync("like", "am:songs:111", null, true, null, null, CancellationToken.None));
        Assert.Single(limited.Requests, request => request.Url.Contains("me/favorites"));
    }

    [Fact]
    public async Task RoomFailuresSurfaceAsErrorsNotEmptySuccess()
    {
        var handler = new FakeHandler { Respond = (_, _) => Json("{}", HttpStatusCode.InternalServerError) };
        using var client = Client(handler, signedIn: true);
        Assert.True((await client.HomeAsync(CancellationToken.None)).ContainsKey("error"));
        Assert.True((await client.BrowseAsync(CancellationToken.None)).ContainsKey("error"));
        Assert.True((await client.RecentAsync(CancellationToken.None)).ContainsKey("error"));
        Assert.True((await client.HistoryAsync(CancellationToken.None)).ContainsKey("error"));
        Assert.True((await client.PlaylistsAsync(CancellationToken.None)).ContainsKey("error"));
    }

    [Fact]
    public void MinutesRoundAndSingularizeLikeThePage()
    {
        Assert.Equal("1 minute", AppleMusicDtos.Minutes(60000));
        Assert.Equal("1 minute", AppleMusicDtos.Minutes(89000));
        Assert.Equal("2 minutes", AppleMusicDtos.Minutes(119000));
        Assert.Equal("1 hr 1 min", AppleMusicDtos.Minutes(3660000));
    }

    private const string AuthForbiddenBody = """
        {"errors":[{"id":"x1","title":"Forbidden","detail":"Invalid authentication","status":"403","code":"40300"}]}
        """;

    private const string ResourceForbiddenBody = """
        {"errors":[{"id":"x2","title":"Forbidden","detail":"The requested library item cannot be changed.","status":"403","code":"40301"}]}
        """;

    [Fact]
    public void ResourceForbiddenIsNotAnAuthFailure()
    {
        Assert.True(AppleMusicApiClient.IsUserTokenAuthFailure(403, Parse(AuthForbiddenBody)));
        Assert.False(AppleMusicApiClient.IsUserTokenAuthFailure(403, Parse(ResourceForbiddenBody)));
        Assert.False(AppleMusicApiClient.IsUserTokenAuthFailure(404, Parse(AuthForbiddenBody)));
        Assert.False(AppleMusicApiClient.IsUserTokenAuthFailure(500, Parse(AuthForbiddenBody)));
        Assert.True(AppleMusicApiClient.IsUserTokenAuthFailure(403, Parse("""{"errors":[{"title":"Unable to authenticate request","detail":"bad"}]}""")));
        Assert.False(AppleMusicApiClient.IsUserTokenAuthFailure(403, Parse("{}")));
        Assert.False(AppleMusicApiClient.IsUserTokenAuthFailure(403, null));
        Assert.True(AppleMusicApiClient.IsUserTokenAuthFailure(401, null));
    }

    [Fact]
    public async Task ForbiddenWriteOnAResourceKeepsTheUserToken()
    {
        var clears = 0;
        var handler = new FakeHandler { Respond = (_, _) => Json(ResourceForbiddenBody, HttpStatusCode.Forbidden) };
        using var client = Client(handler, signedIn: true, () => clears++, () => Task.FromResult<string?>("dev-token-fresh"));
        Assert.False(await client.WriteAsync("like", "am:songs:111", null, true, null, null, CancellationToken.None));
        Assert.Equal(0, clears);
        Assert.True(client.SignedIn);
    }

    [Fact]
    public async Task ForbiddenAuthWriteClearsOnceAfterAFreshDeveloperTokenRetry()
    {
        var clears = 0;
        var handler = new FakeHandler { Respond = (_, _) => Json(AuthForbiddenBody, HttpStatusCode.Forbidden) };
        using var client = Client(handler, signedIn: true, () => clears++, () => Task.FromResult<string?>("dev-token-fresh"));
        Assert.False(await client.WriteAsync("like", "am:songs:111", null, true, null, null, CancellationToken.None));
        Assert.Equal(1, clears);
        Assert.False(client.SignedIn);
        Assert.Equal(2, handler.Requests.Count);
        Assert.Equal("dev-token", handler.Requests[0].Auth);
        Assert.Equal("dev-token-fresh", handler.Requests[1].Auth);
    }

    [Fact]
    public async Task UnauthorizedRetryWithAFreshDeveloperTokenKeepsTheUserToken()
    {
        var clears = 0;
        var handler = new FakeHandler
        {
            Respond = (request, _) => request.Headers.Authorization?.Parameter == "dev-token-fresh"
                ? Json("{}")
                : Json("""{"errors":[{"title":"Unauthorized","detail":"Invalid authentication","status":"401","code":"40100"}]}""", HttpStatusCode.Unauthorized),
        };
        using var client = Client(handler, signedIn: true, () => clears++, () => Task.FromResult<string?>("dev-token-fresh"));
        Assert.True(await client.WriteAsync("like", "am:songs:111", null, true, null, null, CancellationToken.None));
        Assert.Equal(0, clears);
        Assert.True(client.SignedIn);
        Assert.Equal(2, handler.Requests.Count);
    }

    [Fact]
    public async Task UnauthorizedAfterAFreshDeveloperTokenStillClears()
    {
        var clears = 0;
        var handler = new FakeHandler { Respond = (_, _) => Json("{}", HttpStatusCode.Unauthorized) };
        using var client = Client(handler, signedIn: true, () => clears++, () => Task.FromResult<string?>("dev-token-fresh"));
        Assert.False(await client.WriteAsync("like", "am:songs:111", null, true, null, null, CancellationToken.None));
        Assert.Equal(1, clears);
        Assert.False(client.SignedIn);
    }

    [Fact]
    public async Task NonAuthForbiddenOnTheAccountReadDoesNotSignOut()
    {
        var clears = 0;
        var handler = new FakeHandler { Respond = (_, _) => Json(ResourceForbiddenBody, HttpStatusCode.Forbidden) };
        using var client = Client(handler, signedIn: true, () => clears++, null);
        var status = await client.StatusAsync(CancellationToken.None);
        Assert.True((bool)status["signedIn"]!);
        Assert.Equal(0, clears);
    }

    [Fact]
    public async Task AuthForbiddenOnTheAccountReadSignsOut()
    {
        var clears = 0;
        var handler = new FakeHandler { Respond = (_, _) => Json(AuthForbiddenBody, HttpStatusCode.Forbidden) };
        using var client = Client(handler, signedIn: true, () => clears++, null);
        var status = await client.StatusAsync(CancellationToken.None);
        Assert.False((bool)status["signedIn"]!);
        Assert.False((bool)status["subscribed"]!);
        Assert.Equal(1, clears);
    }

    [Fact]
    public async Task LaterLibraryPageFailureReportsTruncatedInsteadOfASilentPartial()
    {
        var handler = new FakeHandler
        {
            Respond = (request, _) => request.RequestUri!.ToString().Contains("offset=100")
                ? Json("{}", HttpStatusCode.InternalServerError)
                : Json("""{"data":[{"id":"p1","type":"library-playlists","attributes":{"name":"Mine"}}],"next":"https://api.music.apple.com/v1/me/library/playlist-folders/p.playlistsroot/children?offset=100"}"""),
        };
        using var client = Client(handler, signedIn: true);
        var result = await client.LibraryAsync(null, null, CancellationToken.None);
        Assert.False(result.ContainsKey("error"));
        Assert.True(result.TryGetValue("truncated", out var truncated) && truncated is true);
        var items = Assert.IsType<List<Dictionary<string, object?>>>(result["items"]);
        Assert.Single(items);
    }

    [Fact]
    public async Task OneCallersCancellationDoesNotPoisonTheStorefrontFlight()
    {
        var handler = new SlowHandler
        {
            Delay = TimeSpan.FromMilliseconds(600),
            Respond = _ => Json("""{"data":[{"id":"gb","type":"storefronts"}]}"""),
        };
        using var client = new AppleMusicApiClient(() => Task.FromResult<string?>("dev-token"), () => "user-token",
            ExoHttp.Create(TimeSpan.FromSeconds(10), handler), () => { });
        using var cts = new CancellationTokenSource(TimeSpan.FromMilliseconds(120));
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => client.TryStorefrontAsync(cts.Token));
        Assert.Equal("gb", await client.TryStorefrontAsync(CancellationToken.None));
        Assert.Equal(1, handler.Calls);
    }

    [Fact]
    public async Task OneCallersCancellationDoesNotPoisonTheLibraryFlight()
    {
        var handler = new SlowHandler
        {
            Delay = TimeSpan.FromMilliseconds(600),
            Respond = _ => Json(LibrarySong("lib-1", "Ay Song")),
        };
        using var client = new AppleMusicApiClient(() => Task.FromResult<string?>("dev-token"), () => "user-token",
            ExoHttp.Create(TimeSpan.FromSeconds(10), handler), () => { });
        using var cts = new CancellationTokenSource(TimeSpan.FromMilliseconds(120));
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => client.SongsAsync("title|", 0, cts.Token));
        var retry = await client.SongsAsync("title|", 0, CancellationToken.None);
        Assert.False(retry.ContainsKey("error"));
        var tracks = Assert.IsType<List<Dictionary<string, object?>>>(retry["tracks"]);
        Assert.Single(tracks);
        Assert.Equal(1, handler.Calls);
    }

    [Fact]
    public async Task OneCallersCancellationDoesNotPoisonTheAccountFlight()
    {
        var handler = new SlowHandler
        {
            Delay = TimeSpan.FromMilliseconds(600),
            Respond = _ => Json("""{"data":[{"id":"me","type":"me"}],"meta":{"subscription":{"active":true}}}"""),
        };
        using var client = new AppleMusicApiClient(() => Task.FromResult<string?>("dev-token"), () => "user-token",
            ExoHttp.Create(TimeSpan.FromSeconds(10), handler), () => { });
        using var cts = new CancellationTokenSource(TimeSpan.FromMilliseconds(120));
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => client.StatusAsync(cts.Token));
        var status = await client.StatusAsync(CancellationToken.None);
        Assert.True((bool)status["signedIn"]!);
        Assert.True((bool)status["subscribed"]!);
        Assert.Equal(1, handler.Calls);
    }

    [Fact]
    public void BadgesFallBackToTheCatalogTwin()
    {
        var album = Parse("""
            {"id":"lib-333","type":"library-albums","attributes":{"name":"The Album"},"relationships":{"catalog":{"data":[{"id":"333","type":"albums","attributes":{"name":"The Album","audioTraits":["atmos"]}}]}}}
            """);
        var header = AppleMusicDtos.Header(album, wide: false);
        Assert.Equal(new[] { "Dolby Atmos" }, Assert.IsType<List<string>>(header["badges"]));
    }

    [Fact]
    public async Task HomeNewAndRadioReturnDistinctContentWithoutRepeats()
    {
        var seenUrls = new List<string>();
        var handler = new FakeHandler
        {
            Respond = (req, _) =>
            {
                var pq = req.RequestUri!.PathAndQuery;
                seenUrls.Add(pq);
            if (pq.StartsWith("/v1/me/storefront", StringComparison.Ordinal))
                return Json("""{"data":[{"id":"us"}]}""");
            if (pq.StartsWith("/v1/me/recommendations", StringComparison.Ordinal))
                return Json("""
                {
                  "data": [
                    {
                      "id": "rec-1",
                      "type": "personal-recommendation",
                      "attributes": { "title": { "stringForDisplay": "Made for You" } },
                      "relationships": { "contents": { "data": [
                        { "id": "pl.favs", "type": "playlists", "attributes": { "name": "Favorites Mix" } }
                      ] } }
                    },
                    {
                      "id": "rec-2",
                      "type": "personal-recommendation",
                      "attributes": { "title": { "stringForDisplay": "New Music Mix" } },
                      "relationships": { "contents": { "data": [
                        { "id": "pl.newmix", "type": "playlists", "attributes": { "name": "New Music Mix" } }
                      ] } }
                    }
                  ]
                }
                """);
            if (pq.StartsWith("/v1/me/history/heavy-rotation", StringComparison.Ordinal))
            {
                if (!pq.Contains("limit=10", StringComparison.Ordinal)) return Json("""{"errors":[{"status":"400","title":"Invalid limit"}]}""", HttpStatusCode.BadRequest);
                return Json("""{"data":[{"id":"alb-hr1","type":"albums","attributes":{"name":"Heavy Album","artistName":"Artist H"}}]}""");
            }
            if (pq.StartsWith("/v1/me/recent/played/tracks", StringComparison.Ordinal))
                return Json("""{"data":[{"id":"i.seed1","type":"library-songs","attributes":{"name":"Seed Song","artistName":"Seed Artist","playParams":{"catalogId":"99001"}}}]}""");
            if (pq.StartsWith("/v1/me/recent/played", StringComparison.Ordinal))
            {
                if (!pq.Contains("limit=10", StringComparison.Ordinal) || !pq.Contains("types=", StringComparison.Ordinal))
                    return Json("""{"errors":[{"status":"400","title":"Invalid limit or missing types"}]}""", HttpStatusCode.BadRequest);
                return Json("""{"data":[{"id":"alb-hr1","type":"albums","attributes":{"name":"Heavy Album","artistName":"Artist H"}},{"id":"alb-rec1","type":"albums","attributes":{"name":"Recent Album","artistName":"Artist R"}}]}""");
            }
            if (pq.StartsWith("/v1/me/recent/radio-stations", StringComparison.Ordinal))
            {
                if (!pq.Contains("limit=10", StringComparison.Ordinal)) return Json("""{"errors":[{"status":"400","title":"Invalid limit"}]}""", HttpStatusCode.BadRequest);
                return Json("""{"data":[{"id":"ra.recent1","type":"stations","attributes":{"name":"Chill Station"}}]}""");
            }
            if (pq.StartsWith("/v1/catalog/us/stations?", StringComparison.Ordinal) && pq.Contains("apple-music-live-radio"))
                return Json("""{"data":[{"id":"ra.978194965","type":"stations","attributes":{"name":"Apple Music 1","isLive":true}}]}""");
            if (pq.StartsWith("/v1/catalog/us/stations?", StringComparison.Ordinal) && pq.Contains("personal"))
                return Json("""{"data":[{"id":"ra.u-me","type":"stations","attributes":{"name":"My Station","isLive":false}}]}""");
            if (pq.StartsWith("/v1/catalog/us/station-genres?", StringComparison.Ordinal))
                return Json("""{"data":[{"id":"sg-1","type":"station-genres","attributes":{"name":"Electronic"}}]}""");
            if (pq.StartsWith("/v1/catalog/us/station-genres/sg-1/stations", StringComparison.Ordinal))
                return Json("""{"data":[{"id":"ra.elec1","type":"stations","attributes":{"name":"Electronic Station"}}]}""");
            if (pq.StartsWith("/v1/catalog/us/search?", StringComparison.Ordinal))
                return Json("""{"results":{"playlists":{"data":[{"id":"pl.nmd","type":"playlists","attributes":{"name":"New Music Daily","curatorName":"Apple Music"}}]}}}""");
            if (pq.StartsWith("/v1/catalog/us/charts?", StringComparison.Ordinal))
                return Json("""
                {
                  "results": {
                    "albums": [{"name": "Top Albums", "data": [{"id": "alb-chart1", "type": "albums", "attributes": {"name": "Chart Album"}}]}],
                    "songs": [{"name": "Top Songs", "data": [{"id": "song-chart1", "type": "songs", "attributes": {"name": "Chart Song"}}]}],
                    "dailyGlobalTopCharts": [{"name": "Daily Top 100", "data": [{"id": "pl.top100", "type": "playlists", "attributes": {"name": "Top 100: Global"}}]}]
                  }
                }
                """);
                return new HttpResponseMessage(HttpStatusCode.NotFound);
            },
        };
        using var client = new AppleMusicApiClient(() => Task.FromResult<string?>("dev-token"), () => "user-token",
            ExoHttp.Create(TimeSpan.FromSeconds(5), handler));

        var home = await client.HomeAsync(CancellationToken.None);
        var browse = await client.BrowseAsync(CancellationToken.None);
        var radio = await client.RadioAsync(CancellationToken.None);

        Assert.DoesNotContain(seenUrls, u => u.Contains("name=listen-now", StringComparison.Ordinal));
        Assert.False((bool)home["duplicate"]!);
        Assert.False((bool)browse["duplicate"]!);
        Assert.False((bool)radio["duplicate"]!);

        var homeSections = Assert.IsType<List<Dictionary<string, object?>>>(home["sections"]);
        var browseSections = Assert.IsType<List<Dictionary<string, object?>>>(browse["sections"]);
        var radioSections = Assert.IsType<List<Dictionary<string, object?>>>(radio["sections"]);

        var homeTitles = homeSections.Select(s => (string)s["title"]!).ToList();
        Assert.Contains("Made for You", homeTitles);
        Assert.Contains("Heavy rotation", homeTitles);
        Assert.Contains("Recently played", homeTitles);
        var homeUris = homeSections.SelectMany(s => (List<Dictionary<string, object?>>)s["items"]!).Select(c => (string)c["uri"]!).ToList();
        Assert.Equal(homeUris.Count, homeUris.Distinct(StringComparer.Ordinal).Count());

        var browseTitles = browseSections.Select(s => (string)s["title"]!).ToList();
        Assert.Contains("New Music Mix", browseTitles);
        Assert.Contains("New releases & mixes", browseTitles);
        Assert.Contains("Daily Top 100", browseTitles);

        var radioTitles = radioSections.Select(s => (string)s["title"]!).ToList();
        Assert.Contains("Live radio", radioTitles);
        Assert.Contains("Recently played stations", radioTitles);
        Assert.Contains("Create a station", radioTitles);
        Assert.Contains("Electronic stations", radioTitles);
        var radioUris = radioSections.SelectMany(s => (List<Dictionary<string, object?>>)s["items"]!).Select(c => (string)c["uri"]!).ToList();
        Assert.Contains("am:song-station:99001", radioUris);
        Assert.DoesNotContain("am:albums:alb-chart1", radioUris);

        var recent = await client.RecentAsync(CancellationToken.None);
        Assert.False(recent.ContainsKey("error"));
        Assert.NotEmpty(Assert.IsType<List<Dictionary<string, object?>>>(recent["items"]));
    }

    [Fact]
    public async Task BrowseKeepsLocalizedEditorialPlaylistsOnNonEnglishStorefronts()
    {
        var handler = new FakeHandler
        {
            Respond = (req, _) =>
            {
                var pq = req.RequestUri!.PathAndQuery;
                if (pq.StartsWith("/v1/me/storefront", StringComparison.Ordinal))
                    return Json("""{"data":[{"id":"jp"}]}""");
                if (pq.StartsWith("/v1/me/recommendations", StringComparison.Ordinal))
                    return Json("""{"data":[]}""");
                if (pq.StartsWith("/v1/catalog/jp/search?", StringComparison.Ordinal))
                    return Json("""{"results":{"playlists":{"data":[{"id":"pl.jp1","type":"playlists","attributes":{"name":"ニュー・ミュージック・デイリー","curatorName":"Apple Music ポップ"}}]}}}""");
                if (pq.StartsWith("/v1/catalog/jp/charts?", StringComparison.Ordinal))
                    return Json("""{"results":{"albums":[{"name":"トップアルバム","data":[{"id":"alb-jp1","type":"albums","attributes":{"name":"Album JP"}}]}]}}""");
                return new HttpResponseMessage(HttpStatusCode.NotFound);
            },
        };
        using var client = new AppleMusicApiClient(() => Task.FromResult<string?>("dev-token"), () => "user-token",
            ExoHttp.Create(TimeSpan.FromSeconds(5), handler));

        var browse = await client.BrowseAsync(CancellationToken.None);
        Assert.False(browse.ContainsKey("error"));
        var sections = Assert.IsType<List<Dictionary<string, object?>>>(browse["sections"]);
        var newShelf = sections.FirstOrDefault(s => (string)s["title"]! == "New releases & mixes");
        Assert.NotNull(newShelf);
        var items = Assert.IsType<List<Dictionary<string, object?>>>(newShelf!["items"]);
        Assert.Contains(items, c => (string)c["uri"]! == "am:playlists:pl.jp1");
    }

    [Fact]
    public async Task DuplicateFlagIsSetTruthfullyWhenAViewDuplicatesAnother()
    {
        var handler = new FakeHandler
        {
            Respond = (req, _) =>
            {
                var pq = req.RequestUri!.PathAndQuery;
                if (pq.StartsWith("/v1/me/storefront", StringComparison.Ordinal))
                return Json("""{"data":[{"id":"us"}]}""");
            if (pq.StartsWith("/v1/me/", StringComparison.Ordinal))
                return Json("""{"data":[]}""");
            if (pq.StartsWith("/v1/catalog/us/search?", StringComparison.Ordinal))
                return Json("""{"results":{}}""");
            if (pq.StartsWith("/v1/catalog/us/charts?", StringComparison.Ordinal))
                return Json("""
                {
                  "results": {
                    "albums": [{"name": "Top Albums", "data": [{"id": "alb-1", "type": "albums", "attributes": {"name": "A1"}}]}],
                    "songs": [{"name": "Top Songs", "data": [{"id": "song-1", "type": "songs", "attributes": {"name": "S1"}}]}]
                  }
                }
                """);
                return new HttpResponseMessage(HttpStatusCode.NotFound);
            },
        };
        using var client = new AppleMusicApiClient(() => Task.FromResult<string?>("dev-token"), () => "user-token",
            ExoHttp.Create(TimeSpan.FromSeconds(5), handler));

        var home = await client.HomeAsync(CancellationToken.None);
        var browse = await client.BrowseAsync(CancellationToken.None);

        Assert.True((bool)home["duplicate"]!);
        Assert.True((bool)browse["duplicate"]!);
    }
}