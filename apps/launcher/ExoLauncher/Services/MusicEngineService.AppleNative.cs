using System.Text.Json;

namespace ExoLauncher.Services;

internal sealed partial class MusicEngineService
{
    private AppleMusicApiClient? _appleApi;
    private bool _appleNativePage;
    private long _applePlayRequest;
    private bool _appleEngineLatched;
    private string? _appleEngineFallbackReason;
    private bool _appleEngineChoiceLogged;
    private string? _applePageToken;
    private DateTimeOffset _applePageTokenExpiresAt;
    private CancellationTokenSource? _appleTokenRefresh;

    private enum ApplePageConfigureResult
    {
        Configured,
        Reloading,
        Deferred,
        Failed,
    }

    private AppleMusicApiClient AppleApi() => _appleApi ??= new AppleMusicApiClient(
        () => AppleMusicTokenProvider.GetAsync(_lifetimeCts.Token),
        () => AppleMusicUserToken.Read(), null, AppleMusicUserToken.Clear,
        () => AppleMusicTokenProvider.RefreshAsync(_lifetimeCts.Token));

    private async Task<bool> AppleNativePossibleAsync()
    {
        if (AppleMusicTokenProvider.WebForced(Environment.GetEnvironmentVariable(AppleMusicTokenProvider.EngineVariable)))
        {
            _appleEngineFallbackReason = $"forced by {AppleMusicTokenProvider.EngineVariable}=web";
            if (!_appleEngineChoiceLogged)
            {
                _appleEngineChoiceLogged = true;
                AppLog.Info($"Apple Music: using music.apple.com web engine ({_appleEngineFallbackReason}).");
            }
            return false;
        }
        var token = await AppleMusicTokenProvider.GetAsync(_lifetimeCts.Token);
        if (token is not null)
        {
            _appleEngineFallbackReason = null;
            if (!_appleEngineChoiceLogged)
            {
                _appleEngineChoiceLogged = true;
                AppLog.Info($"Apple Music: using native API + MusicKit engine (token source: {AppleMusicTokenProvider.LastSource ?? "unknown"}).");
            }
            return true;
        }
        _appleEngineFallbackReason = AppleMusicTokenProvider.LastFailureReason ?? "developer token unavailable";
        if (!_appleEngineChoiceLogged)
        {
            _appleEngineChoiceLogged = true;
            AppLog.Warn($"Apple Music: falling back to music.apple.com web engine because no developer token was available ({_appleEngineFallbackReason}).");
        }
        return false;
    }

    internal (string Engine, string? EngineNotice) AppleEngineInfo()
    {
        if (_appleNativePage) return ("native", null);
        var notice = _appleEngineFallbackReason is { Length: > 0 } reason
            ? $"Apple Music is running on the web player fallback ({reason})."
            : "Apple Music is running on the web player fallback (native API token unavailable).";
        return ("web", notice);
    }

    internal async Task<bool> AppleNativeLatchedAsync()
    {
        if (_appleEngineLatched) return _appleNativePage;
        _appleNativePage = await AppleNativePossibleAsync();
        if (_appleNativePage || _musicHost is not null) _appleEngineLatched = true;
        return _appleNativePage;
    }

    private async Task PublishAppleBootAsync(MusicWebHostWindow host, string service)
    {
        if (service == "apple" && _appleNativePage) await ConfigureApplePageFromProviderAsync(startsPlayback: false);
        await PublishMusicReadyWhenBootedAsync(host, service);
    }

    private async Task<ApplePageConfigureResult> ConfigureApplePageFromProviderAsync(bool startsPlayback, bool force = false)
    {
        if (_musicWebService != "apple" || !_appleNativePage) return ApplePageConfigureResult.Failed;
        if (await AppleMusicTokenProvider.GetWithExpiryAsync(_lifetimeCts.Token).ConfigureAwait(false) is not { } snapshot)
            return ApplePageConfigureResult.Failed;
        if (_applePageToken == snapshot.Token) return ApplePageConfigureResult.Configured;
        if (MusicCore is null) return ApplePageConfigureResult.Failed;
        return await ConfigureApplePageAsync(snapshot.Token, snapshot.ExpiresAt, startsPlayback, force).ConfigureAwait(false);
    }

    private async Task<ApplePageConfigureResult> ConfigureApplePageAsync(string token, DateTimeOffset expiresAt, bool startsPlayback, bool force = false)
    {
        if (_musicWebService != "apple" || !_appleNativePage || MusicCore is null) return ApplePageConfigureResult.Failed;
        var reply = await WebMusicCallAsync("apple", AppleMusicPage.Configure(token), attempts: 3, timeout: TimeSpan.FromSeconds(20));
        if (reply is { ValueKind: JsonValueKind.True })
        {
            _applePageToken = token;
            _applePageTokenExpiresAt = expiresAt;
            StartAppleTokenRefreshLoop();
            return ApplePageConfigureResult.Configured;
        }
        if (reply is { ValueKind: JsonValueKind.String } text && text.GetString() == "reload")
        {
            if (!force && _appleSignInGate.InFlight) return ApplePageConfigureResult.Deferred;
            if (!await ApplePageReloadSafeAsync(startsPlayback, force).ConfigureAwait(false))
                return ApplePageConfigureResult.Deferred;
            _applePageToken = null;
            _applePageTokenExpiresAt = default;
            PostUi(() => MusicCore?.Reload());
            return ApplePageConfigureResult.Reloading;
        }
        return ApplePageConfigureResult.Failed;
    }

    private async Task<bool> ApplePageReloadSafeAsync(bool startsPlayback, bool force = false)
    {
        if (!force && MusicSignInRequested()) return false;
        if (!force && _appleSignInGate.InFlight) return false;
        if (Volatile.Read(ref _musicWebAudio)) return false;
        var playing = false;
        var hasItem = true;
        var page = await WebMusicCallAsync("apple", AppleMusicPage.Status(), attempts: 1, timeout: TimeSpan.FromSeconds(3));
        if (page is { ValueKind: JsonValueKind.Object } answer)
        {
            playing = answer.TryGetProperty("playing", out var playingEl) && playingEl.ValueKind == JsonValueKind.True;
            hasItem = answer.TryGetProperty("hasItem", out var itemEl) && itemEl.ValueKind == JsonValueKind.True;
        }
        return AppleMusicPage.RotationShouldReload(playing, hasItem, startsPlayback, _applePageTokenExpiresAt, DateTimeOffset.UtcNow);
    }

    private int _applePageTokenCheckRunning;
    internal Func<Task>? ApplePageTokenCheckForTests;

    internal void StartApplePageTokenCheck()
    {
        if (Interlocked.CompareExchange(ref _applePageTokenCheckRunning, 1, 0) != 0) return;
        _ = ObserveFaultsAsync(CheckTokenAfterWakeAsync());

        async Task CheckTokenAfterWakeAsync()
        {
            try
            {
                await Task.Yield();
                await (ApplePageTokenCheckForTests?.Invoke() ?? EnsureApplePageTokenAsync(startsPlayback: false)).ConfigureAwait(false);
            }
            finally { Volatile.Write(ref _applePageTokenCheckRunning, 0); }
        }
    }

    private async Task EnsureApplePageTokenAsync(bool startsPlayback, bool force = false)
    {
        if (_appleSignInGate.InFlight && !force) return;
        var result = await ConfigureApplePageFromProviderAsync(startsPlayback, force).ConfigureAwait(false);
        if (result == ApplePageConfigureResult.Reloading && _applePageToken is null)
            await MusicWebPolicy.WaitUntilAsync(() => _musicWebReady && _applePageToken is not null,
                () => _musicWebClosed || _musicWebService != "apple", TimeSpan.FromSeconds(30), _lifetimeCts.Token);
    }

    private void StartAppleTokenRefreshLoop()
    {
        var cts = new CancellationTokenSource();
        if (Interlocked.CompareExchange(ref _appleTokenRefresh, cts, null) is not null)
        {
            cts.Dispose();
            return;
        }
        _ = AppleTokenRefreshLoopAsync(cts);
    }

    private async Task AppleTokenRefreshLoopAsync(CancellationTokenSource cts)
    {
        try
        {
            while (!cts.IsCancellationRequested)
            {
                await Task.Delay(TimeSpan.FromSeconds(30), cts.Token).ConfigureAwait(false);
                if (_musicWebClosed || _musicWebService != "apple" || !_appleNativePage || MusicCore is not { } core) return;
                if (_musicWebIdle || MusicWebSuspended(core) || MusicSignInRequested()) continue;
                await EnsureApplePageTokenAsync(startsPlayback: false).ConfigureAwait(false);
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { AppLog.Warn("Apple Music: token refresh loop stopped: " + ex.GetType().Name); }
        finally
        {
            if (ReferenceEquals(_appleTokenRefresh, cts)) _appleTokenRefresh = null;
            cts.Dispose();
        }
    }

    private async Task<JsonElement?> ApplePageCallAsync(string expression, int attempts = 3, bool click = false, TimeSpan? timeout = null, bool startsPlayback = false,
        bool signIn = false, long? playRequest = null)
    {
        await EnsureApplePageTokenAsync(startsPlayback, force: signIn).ConfigureAwait(false);
        return await WebMusicCallAsync("apple", expression, attempts: attempts, click: click, timeout: timeout, applePlayRequest: playRequest);
    }

    private static bool AppleNativeFailure(Dictionary<string, object?> view, out string message)
    {
        if (view.TryGetValue("error", out var error) && error is string text) { message = text; return true; }
        message = "";
        return false;
    }

    private async Task<object> AppleLyricsAsync(AppleMusicApiClient client, string? uri, string? query, CancellationToken ct)
    {
        var storefront = await client.TryStorefrontAsync(ct);
        if (storefront is null && client.SignedIn) return new { ok = false, message = "Apple Music couldn’t load this page." };
        var status = 0;
        var result = "permission";
        if (!client.LyricsDenied)
        {
            await ApplePageCallAsync("window.__exoMK&&window.__exoMK.setStorefront(" +
                JsonSerializer.Serialize(storefront ?? "us") + ")", attempts: 1);
            var reply = await ApplePageCallAsync(AppleMusicPage.View("lyrics", uri, null, 0));
            if (reply is { ValueKind: JsonValueKind.Object } page)
            {
                if (SyncedLyrics.HasLines(page)) return AppleLyricsReply(page, "musickit");
                status = page.TryGetProperty("httpStatus", out var code) && code.ValueKind == JsonValueKind.Number
                    && code.TryGetInt32(out var n) ? n : 0;
                result = page.TryGetProperty("reason", out var why) && why.ValueKind == JsonValueKind.String
                    ? why.GetString() switch
                    {
                        "unsupported" or "sign-in" or "lookup" or "no-catalog" or "request" or "empty" or "parse" => why.GetString()!,
                        _ => "request"
                    } : "request";
                if (result == "request" && status is 0 or 400 && page.TryGetProperty("catalogId", out var id)
                    && id.ValueKind == JsonValueKind.String && client.SignedIn)
                {
                    var native = await client.SongLyricsAsync(id.GetString()!, ct);
                    status = native.Status;
                    if (native.Ttml is { } text)
                    {
                        var parsed = await ApplePageCallAsync("window.__exoMK&&window.__exoMK.parseLyrics(" +
                            JsonSerializer.Serialize(text) + ")", attempts: 1);
                        if (parsed is { ValueKind: JsonValueKind.Object } lines && SyncedLyrics.HasLines(lines))
                            return AppleLyricsReply(lines, "catalog");
                    }
                    if (client.LyricsDenied) result = "permission";
                }
            }
            else result = "request";
        }
        if (await AppleLyricsLookupAsync(uri, query, native: true) is { } fallback) return fallback;
        AppLog.Info($"PERF apple-lyrics lines=0 synced=False http={status} result={result}");
        if (result is "request" or "lookup" && (status is 0 or 408 or 429 or >= 500))
            return new { ok = false, message = "Apple Music couldn’t load lyrics." };
        return new { ok = true, data = new { synced = false, lines = Array.Empty<object>() } };
    }

    private static object AppleLyricsReply(JsonElement page, string source)
    {
        var lines = page.GetProperty("lines");
        var synced = page.TryGetProperty("synced", out var sync) && sync.ValueKind == JsonValueKind.True;
        AppLog.Info($"PERF apple-lyrics lines={lines.GetArrayLength()} synced={synced} result={source}");
        return new { ok = true, data = new { lines, synced } };
    }

    private async Task<object> AppleNativeViewAsync(string view, string? uri, string? query, int offset)
    {
        var label = MusicWebPolicy.Label("apple");
        var ct = _lifetimeCts.Token;
        var client = AppleApi();
        Dictionary<string, object?>? data;
        switch (view)
        {
            case "status": data = await client.StatusAsync(ct); break;
            case "home": data = await client.HomeAsync(ct); break;
            case "browse": data = await client.BrowseAsync(ct); break;
            case "radio": data = await client.RadioAsync(ct); break;
            case "recent": data = await client.RecentAsync(ct); break;
            case "history": data = await client.HistoryAsync(ct); break;
            case "search": data = await client.SearchAsync(query, ct); break;
            case "library": data = await client.LibraryAsync(uri, query, ct); break;
            case "songs": data = await client.SongsAsync(query, offset, ct); break;
            case "playlists": data = await client.PlaylistsAsync(ct); break;
            case "ratings": data = await client.RatingsAsync(uri ?? "", ct); break;
            case "playlist": data = await client.PageAsync("playlist", uri ?? "", offset, ct); break;
            case "album": data = await client.PageAsync("album", uri ?? "", offset, ct); break;
            case "artist": data = await client.PageAsync("artist", uri ?? "", offset, ct); break;
            case "queue":
            case "player":
            case "audio":
            case "lyrics":
            {
                if (!await MusicWebUpAsync("apple"))
                    return new { ok = false, message = label + " is not answering. Try again." };
                if (view == "lyrics") return await AppleLyricsAsync(client, uri, query, ct);
                var page = await ApplePageCallAsync(AppleMusicPage.View(view, uri, query, offset));
                if (page is not { ValueKind: JsonValueKind.Object } pageObj)
                    return new { ok = false, message = label + " is not answering. Try again." };
                if (pageObj.TryGetProperty("error", out _))
                {
                    AppLog.Warn(label + " room " + view + ": player page failed.");
                    return new { ok = false, message = label + " could not load this page." };
                }

                if (view == "player" && pageObj.TryGetProperty("trackUri", out var trackUri) && trackUri.ValueKind == JsonValueKind.String
                    && AppleMusicDtos.Parse(trackUri.GetString()) is { } parsed && parsed.Type.EndsWith("songs", StringComparison.Ordinal))
                {
                    var liked = client.FavoriteOverride(trackUri.GetString() ?? "")
                        ?? (await client.PersonalAsync(parsed.Type, parsed.Id, ct)).Favorite;
                    var artists = parsed.Library ? null : await client.CatalogArtistsAsync(parsed.Type, parsed.Id, ct);
                    var enriched = pageObj.GetRawText();
                    using var doc = JsonDocument.Parse(enriched);
                    var dict = new Dictionary<string, object?>();
                    foreach (var property in doc.RootElement.EnumerateObject())
                        dict[property.Name] = property.Name switch
                        {
                            "liked" => liked,
                            "artists" when artists is { Count: > 0 } => artists,
                            _ => DeserializeLoose(property.Value),
                        };
                    return new { ok = true, data = dict };
                }
                return new { ok = true, data = page };
            }
            default:
                return new { ok = false, message = "Unknown page." };
        }
        var nativeError = "";
        if (data is null || AppleNativeFailure(data, out nativeError))
        {
            if (nativeError.Length > 0) AppLog.Warn(label + " room " + view + ": API request failed.");
            return new { ok = false, message = label + " could not load this page." };
        }
        return new { ok = true, data = (object)data };
    }

    private static object? DeserializeLoose(JsonElement value) => value.ValueKind switch
    {
        JsonValueKind.String => value.GetString(),
        JsonValueKind.True => true,
        JsonValueKind.False => false,
        JsonValueKind.Number => value.TryGetInt64(out var number) ? number : value.GetDouble(),
        JsonValueKind.Array => value.EnumerateArray().Select(DeserializeLoose).ToList(),
        JsonValueKind.Object => value.EnumerateObject().ToDictionary(p => p.Name, p => DeserializeLoose(p.Value)),
        _ => null,
    };

    private static readonly HashSet<string> AppleNativeWrites =
        ["like", "suggestLess", "library", "addToPlaylist", "removeFromPlaylist", "createPlaylist", "editPlaylist", "deletePlaylist", "movePlaylistTrack"];

    private static readonly HashSet<string> AppleNativePlayback =
        ["play", "enqueue", "playNext", "skipTo", "dequeue", "clearQueue", "station", "shuffle", "repeat", "autoplay", "audio"];

    private static bool IsOkReply(JsonElement? reply) =>
        reply is { ValueKind: JsonValueKind.True }
        || (reply is { ValueKind: JsonValueKind.Object } answer
            && answer.TryGetProperty("ok", out var ok)
            && ok.ValueKind == JsonValueKind.True);

    internal static bool IsLibraryFetchFailure(JsonElement? reply)
    {
        if (reply is not { ValueKind: JsonValueKind.Object } failed) return false;
        if (failed.TryGetProperty("libraryFetchFailed", out var flag))
        {
            if (flag.ValueKind == JsonValueKind.True) return true;
            if (flag.ValueKind == JsonValueKind.False) return false;
        }
        if (failed.TryGetProperty("reason", out var reasonEl) && reasonEl.ValueKind == JsonValueKind.String
            && string.Equals(reasonEl.GetString(), "library", StringComparison.OrdinalIgnoreCase))
            return true;
        if (failed.TryGetProperty("error", out var errEl) && errEl.ValueKind == JsonValueKind.String)
        {
            var msg = errEl.GetString() ?? "";
            return msg.Contains("REQUEST_ERROR", StringComparison.OrdinalIgnoreCase)
                || msg.Contains("Unable to read body as JSON", StringComparison.OrdinalIgnoreCase)
                || msg.Contains("/v1/me/library/", StringComparison.OrdinalIgnoreCase)
                || msg.Contains("NOT_FOUND", StringComparison.OrdinalIgnoreCase);
        }
        return false;
    }

    private static void LogApplePlayFailure(string label, string action, JsonElement failed)
    {
        var status = failed.TryGetProperty("httpStatus", out var code) && code.ValueKind == JsonValueKind.Number &&
            code.TryGetInt32(out var value) && value is >= 100 and <= 599 ? value : 0;
        AppLog.Warn($"{label} room {action}: playback failed (httpStatus={status}, library={IsLibraryFetchFailure(failed)}).");
    }


    internal static async Task<(bool Ok, string? Message)> ExecuteApplePlayAsync(
        AppleMusicApiClient client,
        Func<string, bool, Task<JsonElement?>> callPage,
        string action,
        string? uri,
        string? context,
        int? index,
        bool? on,
        string? uid,
        string? query,
        CancellationToken ct)
    {
        var label = MusicWebPolicy.Label("apple");
        var playAction = action is "play" or "station" or "skipTo";
        var startsPlayback = action is "play" or "station";
        var contextParsed = AppleMusicDtos.Parse(context);
        var uriParsed = AppleMusicDtos.Parse(uri);

        string expression;
        List<string>? songIds = null;
        var songStartWith = 0;
        AppleMusicApiClient.PlayQueuePlan? libraryPlan = null;

        if (action == "play" && contextParsed is { Type: "library-songs", Id: "all" })
        {
            libraryPlan = await client.ResolveOrderedLibrarySongsForPlayAsync(query, uri, index ?? 0, ct).ConfigureAwait(false);
            if (libraryPlan.TargetSkipReason is not null) return (false, libraryPlan.TargetSkipReason);
            if (libraryPlan.Items.Count == 0) return (false, "Nothing to play.");
            expression = AppleMusicPage.PlayItems(libraryPlan.Items, libraryPlan.StartWith);
        }
        else if (action == "play" && contextParsed is { Library: true, Type: "library-albums" or "library-playlists" } libContainerFirst)
        {
            libraryPlan = await client.ResolveContainerForPlayAsync(libContainerFirst, uri, index ?? 0, ct).ConfigureAwait(false);
            if (libraryPlan.TargetSkipReason is not null) return (false, libraryPlan.TargetSkipReason);
            expression = libraryPlan.Items.Count > 0
                ? AppleMusicPage.PlayItems(libraryPlan.Items, libraryPlan.StartWith)
                : AppleMusicPage.Act(action, uri, context, index, on, uid);
        }
        else if (action == "play" && contextParsed is null && uriParsed is { Type: "library-songs" })
        {
            libraryPlan = await client.ResolveSingleLibrarySongForPlayAsync(uriParsed.Id, ct).ConfigureAwait(false);
            if (libraryPlan.TargetSkipReason is not null) return (false, libraryPlan.TargetSkipReason);
            expression = libraryPlan.Items.Count > 0
                ? AppleMusicPage.PlayItems(libraryPlan.Items, 0)
                : AppleMusicPage.Act(action, uri, context, index, on, uid);
        }
        else if (action == "play" && contextParsed is { } artistContext && artistContext.Type.EndsWith("artists", StringComparison.Ordinal))
        {
            var page = await client.PageAsync("artist", context!, 0, ct).ConfigureAwait(false);
            var ids = new List<string>();
            var startWith = uri is null ? 0 : -1;
            if (page.TryGetValue("tracks", out var tracksObj) && tracksObj is List<Dictionary<string, object?>> tracks)
            {
                foreach (var track in tracks)
                {
                    if (track.TryGetValue("uri", out var trackUri) && trackUri is string trackText
                        && AppleMusicDtos.Parse(trackText) is { } parsedTrack)
                    {
                        if (track.TryGetValue("playable", out var playableFlag) && playableFlag is bool playable && !playable) continue;
                        if (trackText == uri) startWith = ids.Count;
                        ids.Add(parsedTrack.Id);
                    }
                }
            }
            if (ids.Count == 0) return (false, "Nothing to play.");
            if (startWith < 0) return (false, "This song is no longer in the list. Refresh and try again.");
            songIds = ids;
            songStartWith = startWith;
            expression = AppleMusicPage.PlaySongs(ids, startWith);
        }
        else if (action == "station" && uriParsed is { Library: true } stationParsed)
        {
            var catalogId = await client.CatalogTwinIdAsync(stationParsed, ct).ConfigureAwait(false);
            if (catalogId.Length == 0) return (false, label + " did not take that. Try again.");
            var stationUri = "am:" + stationParsed.Type.Replace("library-", "", StringComparison.Ordinal) + ":" + catalogId;
            expression = AppleMusicPage.Act(action, stationUri, context, index, on, uid);
        }
        else
        {
            expression = AppleMusicPage.Act(action, uri, context, index, on, uid);
        }

        var reply = await callPage(expression, startsPlayback).ConfigureAwait(false);
        if (IsOkReply(reply)) return (true, null);

        if (action == "play" && IsLibraryFetchFailure(reply))
        {
            if (reply is { ValueKind: JsonValueKind.Object } initialFail)
                LogApplePlayFailure(label, action, initialFail);
            string? fallbackExpression = null;
            if (libraryPlan is not null)
            {
                if (libraryPlan.CatalogIds.Count > 0 && libraryPlan.CatalogStartWith >= 0)
                {
                    if (libraryPlan.Items.Count > libraryPlan.CatalogIds.Count)
                        AppLog.Info($"{label} room play: skipped {libraryPlan.Items.Count - libraryPlan.CatalogIds.Count} uploaded/matched track(s) without catalog IDs during catalog fallback.");
                    fallbackExpression = contextParsed is null && uriParsed is { Type: "library-songs" }
                        ? AppleMusicPage.Act("play", "am:songs:" + libraryPlan.CatalogIds[0], null, null, on, uid)
                        : AppleMusicPage.PlaySongs(libraryPlan.CatalogIds, libraryPlan.CatalogStartWith);
                }
                else if (uri is null && libraryPlan.CatalogIds.Count > 0)
                {
                    AppLog.Info($"{label} room play: skipped {libraryPlan.Items.Count - libraryPlan.CatalogIds.Count} uploaded/matched track(s) without catalog IDs; starting at first catalog-backed track.");
                    fallbackExpression = AppleMusicPage.PlaySongs(libraryPlan.CatalogIds, 0);
                }
                else if (uri is null && contextParsed is { Library: true, Type: "library-albums" or "library-playlists" } libContainerPlan)
                {
                    var twin = await client.CatalogTwinIdAsync(libContainerPlan, ct).ConfigureAwait(false);
                    if (twin.Length > 0)
                    {
                        var catalogContext = "am:" + libContainerPlan.Type.Replace("library-", "", StringComparison.Ordinal) + ":" + twin;
                        fallbackExpression = AppleMusicPage.Act("play", uri, catalogContext, index, on, uid);
                    }
                }
                if (fallbackExpression is null && libraryPlan.CatalogStartWith < 0)
                {
                    var name = !string.IsNullOrWhiteSpace(libraryPlan.TargetTitle) ? $"\"{libraryPlan.TargetTitle}\"" : "This library song";
                    AppLog.Warn($"{label} room play: uploaded/matched track has no catalog ID and library playback failed.");
                    return (false, $"{name} is an uploaded or matched library track that Apple Music couldn't stream here.");
                }
            }
            else if (songIds is { Count: > 0 } && songIds.Any(id => id.StartsWith("i.", StringComparison.Ordinal)))
            {
                var (catalogIds, catalogStart) = await client.ResolveCatalogSongIdsAsync(songIds, songStartWith, ct).ConfigureAwait(false);
                if (catalogIds.Count > 0) fallbackExpression = AppleMusicPage.PlaySongs(catalogIds, catalogStart);
            }
            else if (uriParsed is { Type: "library-songs" })
            {
                var (catalogIds, _) = await client.ResolveCatalogSongIdsAsync([uriParsed.Id], 0, ct).ConfigureAwait(false);
                if (catalogIds.Count > 0)
                    fallbackExpression = AppleMusicPage.Act("play", "am:songs:" + catalogIds[0], null, null, on, uid);
            }

            if (fallbackExpression is not null)
            {
                AppLog.Info(label + " room play: library fetch failed on page; retrying with catalog ids.");
                reply = await callPage(fallbackExpression, true).ConfigureAwait(false);
                if (IsOkReply(reply)) return (true, null);
            }
        }

        if (reply is { ValueKind: JsonValueKind.Object } failed && failed.TryGetProperty("error", out var error))
        {
            var errText = error.GetString();
            var reason = failed.TryGetProperty("reason", out var reasonEl) && reasonEl.ValueKind == JsonValueKind.String ? reasonEl.GetString() : null;
            LogApplePlayFailure(label, action, failed);
            if (playAction) return (false, AppleMusicNative.DescribePlayFailure(errText, reason));
        }
        else if (playAction)
        {
            AppLog.Warn(label + " room " + action + ": player did not reply or timed out.");
            return (false, AppleMusicNative.DescribePlayFailure(null, "timeout"));
        }
        return (false, label + " did not take that. Try again.");
    }

    private async Task<object> AppleNativeActAsync(string action, string? uri, string? context, int? index, bool? on, string? uid,
        string? query, string? text, long? playRequest)
    {
        var label = MusicWebPolicy.Label("apple");
        var ct = _lifetimeCts.Token;
        var client = AppleApi();
        if (AppleNativeWrites.Contains(action))
        {
            var wrote = await client.WriteAsync(action, uri, context, on, uid, text, ct);
            return wrote ? new { ok = true } : new { ok = false, message = label + " did not take that. Try again." };
        }
        if (!AppleNativePlayback.Contains(action))
            return new { ok = false, message = "Unknown action." };
        var timer = System.Diagnostics.Stopwatch.StartNew();
        if (!await MusicWebUpAsync("apple"))
            return new { ok = false, message = label + " did not take that. Try again." };
        var playAction = playRequest is not null;
        var readyMs = timer.ElapsedMilliseconds;
        long pageMs = 0;
        var kitTiming = "";
        var reused = false;
        var calls = 0;
        async Task<JsonElement?> PlayOnPage(string expression, bool starts)
        {
            var before = timer.ElapsedMilliseconds;
            calls++;
            try
            {
                var result = await ApplePageCallAsync(expression, attempts: playAction ? 2 : 1, click: true,
                    startsPlayback: starts, playRequest: playRequest).ConfigureAwait(false);
                if (starts && result is { ValueKind: JsonValueKind.Object } answer &&
                    answer.TryGetProperty("kitQueueMs", out var queued) && queued.ValueKind == JsonValueKind.Number && queued.TryGetInt32(out var queueMs) &&
                    answer.TryGetProperty("kitConfirmMs", out var confirmed) && confirmed.ValueKind == JsonValueKind.Number && confirmed.TryGetInt32(out var confirmMs))
                {
                    reused = answer.TryGetProperty("kitReused", out var hit) && hit.ValueKind == JsonValueKind.True;
                    kitTiming = $" kitQueueMs={queueMs} kitConfirmMs={confirmMs} kitReused={reused}";
                }
                return result;
            }
            finally { pageMs += timer.ElapsedMilliseconds - before; }
        }
        var (ok, message) = await ExecuteApplePlayAsync(
            client, PlayOnPage, action, uri, context, index, on, uid, query, ct).ConfigureAwait(false);
        if (playAction && (reused || timer.ElapsedMilliseconds >= 500))
            AppLog.Info($"PERF apple-play readyMs={readyMs} queueMs={timer.ElapsedMilliseconds - readyMs - pageMs} pageMs={pageMs} calls={calls} ok={ok}{kitTiming}");
        if (ok)
        {
            if (playAction) _musicNowPlaying?.Wake();
            return new { ok = true };
        }
        return new { ok = false, message = message ?? (label + " did not take that. Try again.") };
    }

    private bool SaveAppleUserToken(string userToken)
    {
        if (userToken.Length <= 20 || !AppleMusicUserToken.Save(userToken)) return false;
        AppleApi().NoteUserTokenChanged();
        InvalidateMusicViews();
        return true;
    }

    internal static readonly TimeSpan AppleSignInOpenTimeout = TimeSpan.FromSeconds(10);
    internal static readonly TimeSpan AppleSignInPostCloseGrace = TimeSpan.FromSeconds(10);

    internal sealed record AppleSignInResolution(string? UserToken, bool Cancelled, bool TimedOutOpening);

    internal static async Task<AppleSignInResolution> ResolveAppleSignInAsync(
        AppleSignInGate gate,
        Task<JsonElement?> authorizeCall,
        Func<Task<JsonElement?>> readUserToken,
        Func<Task> cancelAuthorize,
        TimeSpan postCloseGrace)
    {
        var cancelledTask = gate.CancelledTask ?? new TaskCompletionSource().Task;
        JsonElement? reply = null;
        var cancelled = false;
        var timedOutOpening = false;
        if (await Task.WhenAny(authorizeCall, cancelledTask).ConfigureAwait(false) == authorizeCall)
        {
            reply = await authorizeCall.ConfigureAwait(false);
        }
        else if (gate.TimedOutOpening)
        {
            timedOutOpening = true;
            _ = ObserveFaultsAsync(authorizeCall);
            _ = ObserveFaultsAsync(cancelAuthorize());
        }
        else
        {
            var settledBeforeGrace = await Task.WhenAny(authorizeCall, Task.Delay(postCloseGrace)).ConfigureAwait(false) == authorizeCall;
            if (settledBeforeGrace)
                reply = await authorizeCall.ConfigureAwait(false);
            if (reply is not { ValueKind: JsonValueKind.String } okEl || okEl.GetString() is not { Length: > 20 })
            {
                JsonElement? fallbackToken = null;
                try { fallbackToken = await readUserToken().ConfigureAwait(false); } catch { }
                if (fallbackToken is { ValueKind: JsonValueKind.String } tokEl && tokEl.GetString() is { Length: > 20 })
                {
                    reply = fallbackToken;
                }
                else
                {
                    cancelled = true;
                    if (!settledBeforeGrace)
                    {
                        _ = ObserveFaultsAsync(authorizeCall);
                        _ = ObserveFaultsAsync(cancelAuthorize());
                    }
                }
            }
        }
        var token = reply is { ValueKind: JsonValueKind.String } el && el.GetString() is { Length: > 20 } s ? s : null;
        return new AppleSignInResolution(token, cancelled, timedOutOpening);
    }

    internal static async Task<(bool Ok, string? Message)> WaitForAppleSignInOpenAsync(
        AppleSignInGate gate,
        Task<(bool Ok, string? Message)> completion,
        TimeSpan openTimeout)
    {
        var openedTask = gate.WindowOpenedTask ?? new TaskCompletionSource().Task;
        var first = await Task.WhenAny(openedTask, completion, Task.Delay(openTimeout)).ConfigureAwait(false);
        if (first == completion)
            return await completion.ConfigureAwait(false);
        if (first == openedTask)
        {
            _ = ObserveFaultsAsync(completion);
            return (true, AppleSignInOpenPrompt);
        }
        gate.Cancel(timedOutOpening: true);
        return await completion.ConfigureAwait(false);
    }

    private async Task<object> AppleNativeSignInAsync()
    {
        if (!_appleSignInGate.TryBegin())
        {
            FocusAppleSignInWindow();
            return new { ok = true, message = AppleSignInOpenPrompt };
        }
        if (!await MusicWebUpAsync("apple"))
        {
            _appleSignInGate.Release();
            return new { ok = false, message = "The player is still opening. Try again." };
        }
        _musicSignInUntil = DateTime.UtcNow.AddMinutes(10);
        var call = ApplePageCallAsync(AppleMusicPage.Authorize(), attempts: 1, click: true,
            timeout: TimeSpan.FromMinutes(3), signIn: true);
        var completion = CompleteAppleNativeSignInAsync(call);
        var (ok, message) = await WaitForAppleSignInOpenAsync(_appleSignInGate, completion, AppleSignInOpenTimeout).ConfigureAwait(false);
        return message is null ? new { ok } : new { ok, message };
    }

    private async Task<(bool Ok, string? Message)> CompleteAppleNativeSignInAsync(Task<JsonElement?> call)
    {
        var label = MusicWebPolicy.Label("apple");
        try
        {
            var resolution = await ResolveAppleSignInAsync(
                _appleSignInGate,
                call,
                () => ApplePageCallAsync(AppleMusicPage.UserToken(), attempts: 1, timeout: TimeSpan.FromSeconds(3)),
                () => ApplePageCallAsync(AppleMusicPage.CancelAuthorize(), attempts: 1, timeout: TimeSpan.FromSeconds(5)),
                AppleSignInPostCloseGrace).ConfigureAwait(false);
            _appleSignInGate.CloseWindow();
            if (resolution.UserToken is { } userToken && SaveAppleUserToken(userToken))
            {
                _musicSignInFailure = null;
                AppLog.Info("Music sign-in: Apple Music native sign-in landed.");
                PublishMusicStatus("apple", "running", null);
                return (true, null);
            }
            var failMessage = resolution.TimedOutOpening
                ? label + " did not open its sign-in window. Try again."
                : resolution.Cancelled
                    ? label + " sign-in was cancelled. Try again."
                    : label + " could not start sign-in. Try again.";
            _musicSignInFailure = ("apple", failMessage);
            AppLog.Warn(failMessage);
            PublishMusicStatus("apple", "signedOut", failMessage);
            return (false, failMessage);
        }
        catch
        {
            NoteMusicSignInFailed("apple");
            var failMessage = label + " could not start sign-in. Try again.";
            PublishMusicStatus("apple", "signedOut", failMessage);
            return (false, failMessage);
        }
        finally
        {
            _appleSignInGate.CloseWindow();
            _appleSignInGate.Release();
            _musicSignInUntil = default;
        }
    }

    private async Task<JsonElement?> AppleStatusCallAsync(int attempts, TimeSpan? timeout)
    {
        if (await AppleNativeLatchedAsync()) return await AppleNativeStatusAsync();
        return await WebMusicAppleCallAsync(installed => AppleMusicNative.View("status", null, null, 0, installed), attempts: attempts, timeout: timeout);
    }

    private async Task<JsonElement?> AppleNativeStatusAsync()
    {
        JsonElement Ready(bool ready, bool signedIn, bool subscribed) =>
            JsonSerializer.Deserialize<JsonElement>(JsonSerializer.Serialize(new { ready, signedIn, subscribed }));
        var page = await ApplePageCallAsync(AppleMusicPage.Status(), attempts: 1, timeout: TimeSpan.FromSeconds(6));
        if (page is not { ValueKind: JsonValueKind.Object } answer || !answer.TryGetProperty("ready", out var readyEl) || readyEl.ValueKind != JsonValueKind.True)
            return Ready(false, false, false);
        var pageSignedIn = answer.TryGetProperty("signedIn", out var signedEl) && signedEl.ValueKind == JsonValueKind.True;
        var host = await AppleApi().StatusAsync(_lifetimeCts.Token);
        var hostSignedIn = host.TryGetValue("signedIn", out var hostFlag) && hostFlag is true;
        var subscribed = host.TryGetValue("subscribed", out var subFlag) && subFlag is true;
        return Ready(true, pageSignedIn && hostSignedIn, pageSignedIn && hostSignedIn && subscribed);
    }
}
