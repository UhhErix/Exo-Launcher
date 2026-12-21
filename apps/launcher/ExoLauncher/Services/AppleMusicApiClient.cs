using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace ExoLauncher.Services;

internal sealed class AppleMusicApiClient : IDisposable
{
    private static readonly Uri BaseUri = new("https://api.music.apple.com/v1/");
    private static readonly TimeSpan RetryCap = TimeSpan.FromSeconds(30);
    private static readonly TimeSpan RequestTimeout = TimeSpan.FromSeconds(20);

    private readonly Func<Task<string?>> _developerToken;
    private readonly Func<Task<string?>>? _refreshDeveloperToken;
    private readonly Func<string?> _userToken;
    private readonly Action? _clearUserToken;
    private readonly HttpClient _http;
    private readonly bool _ownsHttp;
    private readonly Lock _gate = new();
    private string? _storefront;
    private string? _storefrontForUserHash;
    private (string Hash, Task<string?> Flight)? _storefrontFlight;
    private string? _accountHash;
    private bool _lyricsDenied;
    internal bool LyricsDenied { get { lock (_gate) return _lyricsDenied; } }
    private string? _revokedHash;
    private (DateTimeOffset At, string Hash, Task<bool> Subscribed)? _account;
    private readonly Dictionary<string, bool> _favoriteOverrides = new(StringComparer.Ordinal);
    private readonly Dictionary<string, List<Dictionary<string, object?>>> _waiting = new(StringComparer.Ordinal);
    private readonly List<string> _waitingKeys = [];
    private (DateTimeOffset At, string? Hash, Task<LibraryRead> List)? _librarySongs;
    private readonly Dictionary<string, (DateTimeOffset At, Personal Personal)> _personalCache = new(StringComparer.Ordinal);
    private readonly Dictionary<string, List<Dictionary<string, object?>>> _catalogArtists = new(StringComparer.Ordinal);
    private (DateTimeOffset At, string Hash, List<JsonElement> Items)? _recommendationsCache;
    private readonly Dictionary<string, HashSet<string>> _viewItemUris = new(StringComparer.Ordinal);

    private sealed class SongRow
    {
        internal required Dictionary<string, object?> Track;
        internal long Added;
        internal string Title = "";
        internal string Artist = "";
        internal string Album = "";
        internal string LibraryId = "";
        internal string CatalogId = "";
        internal Dictionary<string, object?>? PlayResource;
        internal string? SkipReason;
    }

    internal sealed record PlayQueuePlan(
        List<Dictionary<string, object?>> Items,
        int StartWith,
        List<string> CatalogIds,
        int CatalogStartWith,
        string? TargetTitle,
        string? TargetSkipReason,
        int SkippedCount);

    internal sealed record Personal(bool Favorite, bool Less, bool InLibrary, string LibraryId);

    private sealed record LibraryRead(List<SongRow> Rows, bool Failed, bool Truncated);

    internal AppleMusicApiClient(Func<Task<string?>> developerToken, Func<string?> userToken, HttpClient? http = null, Action? clearUserToken = null,
        Func<Task<string?>>? refreshDeveloperToken = null)
    {
        _developerToken = developerToken;
        _refreshDeveloperToken = refreshDeveloperToken;
        _userToken = userToken;
        _clearUserToken = clearUserToken;
        _http = http ?? ExoHttp.Create(RequestTimeout);
        _ownsHttp = http is null;
    }

    public void Dispose()
    {
        if (_ownsHttp) _http.Dispose();
    }

    internal bool SignedIn => EffectiveUserToken() is not null;

    private static string HashUser(string token) => Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(token)))[..32];

    private sealed record PlayPage(AppleMusicDtos.ParsedUri Container, DateTimeOffset ReadAt, List<JsonElement> Tracks);
    private PlayPage? _playPage;
    private long _playRevision;

    private void ForgetPlayPageLocked()
    {
        _playPage = null;
        ++_playRevision;
    }

    private List<JsonElement>? ReadPlayPage(AppleMusicDtos.ParsedUri container, AppleMusicDtos.ParsedUri? target, int index)
    {
        if (EffectiveUserToken() is null) return null;
        lock (_gate)
        {
            if (_playPage is not { } page || page.Container != container ||
                DateTimeOffset.UtcNow - page.ReadAt > TimeSpan.FromMinutes(2)) return null;
            if (target is null ? index >= page.Tracks.Count : !page.Tracks.Any(t => Text(t, "id") == target.Id))
                return null;
            return page.Tracks;
        }
    }

    private void FlushUserCachesLocked()
    {
        ForgetPlayPageLocked();
        _storefront = null;
        _storefrontForUserHash = null;
        _storefrontFlight = null;
        _account = null;
        _lyricsDenied = false;
        _favoriteOverrides.Clear();
        _waiting.Clear();
        _waitingKeys.Clear();
        _librarySongs = null;
        _personalCache.Clear();
        _recommendationsCache = null;
        _viewItemUris.Clear();
    }

    private string? EffectiveUserToken()
    {
        var token = _userToken();
        lock (_gate)
        {
            if (token is null)
            {
                if (_accountHash is not null) { FlushUserCachesLocked(); _accountHash = null; }
                return null;
            }
            var hash = HashUser(token);
            if (hash != _accountHash) { FlushUserCachesLocked(); _accountHash = hash; }
            return hash == _revokedHash ? null : token;
        }
    }

    private void RejectUserToken(string? used)
    {
        if (used is null) return;
        var hash = HashUser(used);
        lock (_gate)
        {
            if (hash == _revokedHash) return;
            _revokedHash = hash;
            if (hash == _accountHash) FlushUserCachesLocked();
        }
        try { _clearUserToken?.Invoke(); } catch { }
    }

    internal void NoteUserTokenChanged()
    {
        lock (_gate)
        {
            _revokedHash = null;
            FlushUserCachesLocked();
            var token = _userToken();
            _accountHash = token is null ? null : HashUser(token);
        }
    }

    private void InvalidatePersonal(string? uri)
    {
        if (uri is null || AppleMusicDtos.Parse(uri) is not { } parsed) return;
        lock (_gate) _personalCache.Remove(parsed.Type + ":" + parsed.Id);
    }

    internal bool? FavoriteOverride(string uri)
    {
        lock (_gate) return _favoriteOverrides.TryGetValue(uri, out var liked) ? liked : null;
    }

    private void NoteFavorite(string uri, bool liked)
    {
        lock (_gate) _favoriteOverrides[uri] = liked;
        InvalidatePersonal(uri);
    }

    private sealed record Reply(int Status, JsonElement? Data)
    {
        internal bool Ok => Status is >= 200 and < 300 && Data is { ValueKind: JsonValueKind.Object };
        internal List<JsonElement> DataList()
        {
            var list = new List<JsonElement>();
            if (Data is { } data && data.TryGetProperty("data", out var items) && items.ValueKind == JsonValueKind.Array)
                foreach (var item in items.EnumerateArray()) list.Add(item);
            return list;
        }
        internal string? Next => Data is { } data && data.TryGetProperty("next", out var next) && next.ValueKind == JsonValueKind.String ? next.GetString() : null;
        internal long? MetaTotal => Data is { } data && data.TryGetProperty("meta", out var meta) && meta.ValueKind == JsonValueKind.Object
            && meta.TryGetProperty("total", out var total) && total.ValueKind == JsonValueKind.Number && total.TryGetInt64(out var count) ? count : null;
    }

    private static (string Code, string Title, string Detail)? FirstError(JsonElement? data)
    {
        if (data is not { ValueKind: JsonValueKind.Object } root || !root.TryGetProperty("errors", out var errors)
            || errors.ValueKind != JsonValueKind.Array)
            return null;
        foreach (var error in errors.EnumerateArray())
        {
            if (error.ValueKind != JsonValueKind.Object) continue;
            var code = "";
            if (error.TryGetProperty("code", out var codeEl))
            {
                if (codeEl.ValueKind == JsonValueKind.Number && codeEl.TryGetInt64(out var number))
                    code = number.ToString(System.Globalization.CultureInfo.InvariantCulture);
                else if (codeEl.ValueKind == JsonValueKind.String)
                    code = codeEl.GetString()?.Trim() ?? "";
            }
            var title = error.TryGetProperty("title", out var titleEl) && titleEl.ValueKind == JsonValueKind.String ? titleEl.GetString() ?? "" : "";
            var detail = error.TryGetProperty("detail", out var detailEl) && detailEl.ValueKind == JsonValueKind.String ? detailEl.GetString() ?? "" : "";
            return (code, title, detail);
        }
        return null;
    }

    internal static bool IsUserTokenAuthFailure(int status, JsonElement? data)
    {
        if (status == 401) return true;
        if (status != 403) return false;
        var error = FirstError(data);
        if (error is null) return false;
        if (error.Value.Code == "40300") return true;
        var text = (error.Value.Title + " " + error.Value.Detail).ToLowerInvariant();
        return text.Contains("authent");
    }

    private async Task<string?> FreshDeveloperTokenAsync(string used, CancellationToken cancellationToken)
    {
        if (_refreshDeveloperToken is null) return null;
        string? fresh;
        try
        {
            fresh = await _refreshDeveloperToken().ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested) { throw; }
        catch (Exception) { return null; }
        return fresh is not null && fresh != used ? fresh : null;
    }

    private static async Task<JsonElement?> ParseBodyAsync(HttpContent? content, CancellationToken cancellationToken)
    {
        if (content is null) return null;
        var body = await ExoHttp.ReadBodyLimitedAsync(content, 8 * 1024 * 1024, cancellationToken).ConfigureAwait(false);
        if (body is null) return null;
        try { using var doc = JsonDocument.Parse(body); return doc.RootElement.Clone(); }
        catch (JsonException) { return null; }
    }

    private static string QueryString(IReadOnlyDictionary<string, string>? query) =>
        query is null ? "" : "?" + string.Join("&", query.Select(pair =>
            Uri.EscapeDataString(pair.Key) + "=" + Uri.EscapeDataString(pair.Value)));

    private async Task<Reply> GetAsync(string path, IReadOnlyDictionary<string, string>? query, bool user, CancellationToken cancellationToken, bool optionalLyrics = false)
    {
        var developer = await _developerToken().ConfigureAwait(false);
        if (developer is null) return new Reply(0, null);
        var userToken = user ? EffectiveUserToken() : null;
        if (user && userToken is null) return new Reply(401, null);
        var retriedFresh = false;
        for (var attempt = 0; ; attempt++)
        {
            HttpResponseMessage response;
            try
            {
                using var request = new HttpRequestMessage(HttpMethod.Get, new Uri(BaseUri, path + QueryString(query)));
                request.Headers.Authorization = new System.Net.Http.Headers.AuthenticationHeaderValue("Bearer", developer);
                request.Headers.TryAddWithoutValidation("Origin", "https://music.exo.local");
                if (userToken is not null) request.Headers.TryAddWithoutValidation("Music-User-Token", userToken);
                response = await _http.SendAsync(request, cancellationToken).ConfigureAwait(false);
            }
            catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested) { throw; }
            catch (OperationCanceledException)
            {
                AppLog.Warn("Apple Music API ask timed out.");
                return new Reply(0, null);
            }
            catch (Exception ex)
            {
                AppLog.Warn("Apple Music API ask failed: " + ex.GetType().Name);
                return new Reply(0, null);
            }
            var status = (int)response.StatusCode;
            if (!optionalLyrics && status == 429 && attempt < 2)
            {
                var wait = response.Headers.RetryAfter?.Delta is { } asked ? (asked > RetryCap ? RetryCap : asked) : TimeSpan.FromSeconds(1);
                response.Dispose();
                if (wait > TimeSpan.Zero) await Task.Delay(wait, cancellationToken).ConfigureAwait(false);
                continue;
            }
            using (response)
            {
                JsonElement? data;
                try
                {
                    data = await ParseBodyAsync(response.Content, cancellationToken).ConfigureAwait(false);
                }
                catch (OperationCanceledException) when (!cancellationToken.IsCancellationRequested) { return new Reply(0, null); }
                if (optionalLyrics)
                {
                    if (status == 400 && FirstError(data)?.Code == "40012" && userToken is not null)
                        lock (_gate) if (_accountHash == HashUser(userToken)) _lyricsDenied = true;
                    return new Reply(status, data);
                }
                if (user && status is 401 or 403)
                {
                    if (!retriedFresh)
                    {
                        retriedFresh = true;
                        if (await FreshDeveloperTokenAsync(developer, cancellationToken).ConfigureAwait(false) is { } fresh)
                        {
                            developer = fresh;
                            continue;
                        }
                    }
                    if (IsUserTokenAuthFailure(status, data)) RejectUserToken(userToken);
                }
                if (status >= 400) AppLog.Warn($"Apple Music API request failed (HTTP {status}).");
                return new Reply(status, data);
            }
        }
    }

    private async Task<bool> SendAsync(HttpMethod method, string path, IReadOnlyDictionary<string, string>? query,
        string? jsonBody, CancellationToken cancellationToken)
    {
        var developer = await _developerToken().ConfigureAwait(false);
        var userToken = EffectiveUserToken();
        if (developer is null || userToken is null) return false;
        var retriedFresh = false;
        for (var attempt = 0; ; attempt++)
        {
            HttpResponseMessage response;
            try
            {
                using var request = new HttpRequestMessage(method, new Uri(BaseUri, path + QueryString(query)));
                request.Headers.Authorization = new System.Net.Http.Headers.AuthenticationHeaderValue("Bearer", developer);
                request.Headers.TryAddWithoutValidation("Origin", "https://music.exo.local");
                request.Headers.TryAddWithoutValidation("Music-User-Token", userToken);
                if (jsonBody is not null) request.Content = new StringContent(jsonBody, Encoding.UTF8, "application/json");
                response = await _http.SendAsync(request, cancellationToken).ConfigureAwait(false);
            }
            catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested) { throw; }
            catch (OperationCanceledException)
            {
                AppLog.Warn("Apple Music API write timed out.");
                return false;
            }
            catch (Exception ex)
            {
                AppLog.Warn("Apple Music API write failed: " + ex.GetType().Name);
                return false;
            }
            var status = (int)response.StatusCode;
            if (status == 429 && attempt < 1 && (method == HttpMethod.Get || method == HttpMethod.Put || method == HttpMethod.Delete))
            {
                var wait = response.Headers.RetryAfter?.Delta is { } asked ? (asked > RetryCap ? RetryCap : asked) : TimeSpan.FromSeconds(1);
                response.Dispose();
                if (wait > TimeSpan.Zero) await Task.Delay(wait, cancellationToken).ConfigureAwait(false);
                continue;
            }
            using (response)
            {
                JsonElement? data;
                try { data = await ParseBodyAsync(response.Content, cancellationToken).ConfigureAwait(false); }
                catch (OperationCanceledException) when (!cancellationToken.IsCancellationRequested) { return false; }
                if (status is 401 or 403)
                {
                    if (!retriedFresh)
                    {
                        retriedFresh = true;
                        if (await FreshDeveloperTokenAsync(developer, cancellationToken).ConfigureAwait(false) is { } fresh)
                        {
                            developer = fresh;
                            continue;
                        }
                    }
                    if (IsUserTokenAuthFailure(status, data)) RejectUserToken(userToken);
                }
                return status is >= 200 and < 300;
            }
        }
    }

    private static string Json(object value) => JsonSerializer.Serialize(value);

    private static Dictionary<string, object?> Error(string message) => new() { ["error"] = message };

    internal async Task<string> StorefrontAsync(CancellationToken cancellationToken) =>
        await TryStorefrontAsync(cancellationToken).ConfigureAwait(false) ?? "us";

    internal async Task<string?> TryStorefrontAsync(CancellationToken cancellationToken)
    {
        var userToken = EffectiveUserToken();
        if (userToken is null) return "us";
        var hash = HashUser(userToken);
        Task<string?> flight;
        lock (_gate)
        {
            if (_storefront is not null && _storefrontForUserHash == hash) return _storefront;
            if (_storefrontFlight is { } existing && existing.Hash == hash) flight = existing.Flight;
            else
            {
                flight = FetchStorefrontAsync(hash, CancellationToken.None);
                _storefrontFlight = (hash, flight);
            }
        }
        try
        {
            return await flight.WaitAsync(cancellationToken).ConfigureAwait(false);
        }
        finally
        {
            lock (_gate)
            {
                if (flight.IsCompleted && _storefrontFlight is { } current && ReferenceEquals(current.Flight, flight)) _storefrontFlight = null;
            }
        }
    }

    private async Task<string?> FetchStorefrontAsync(string hash, CancellationToken cancellationToken)
    {
        var reply = await GetAsync("me/storefront", null, user: true, cancellationToken).ConfigureAwait(false);
        if (!reply.Ok) return null;
        var first = reply.DataList().FirstOrDefault();
        if (first.ValueKind != JsonValueKind.Object || !first.TryGetProperty("id", out var id) || id.ValueKind != JsonValueKind.String
            || id.GetString() is not { Length: > 0 } found) return null;
        lock (_gate)
        {
            _storefront = found;
            _storefrontForUserHash = hash;
        }
        return found;
    }

    internal async Task<Dictionary<string, object?>> StatusAsync(CancellationToken cancellationToken)
    {
        var userToken = EffectiveUserToken();
        if (userToken is null)
            return new() { ["signedIn"] = false, ["subscribed"] = false, ["ready"] = true };
        var hash = HashUser(userToken);
        Task<bool> flight;
        lock (_gate)
        {
            if (_account is { } kept && kept.Hash == hash && DateTimeOffset.UtcNow - kept.At < TimeSpan.FromMinutes(1)) flight = kept.Subscribed;
            else
            {
                flight = SubscribedAsync(CancellationToken.None);
                _account = (DateTimeOffset.UtcNow, hash, flight);
            }
        }
        var subscribed = await flight.WaitAsync(cancellationToken).ConfigureAwait(false);
        var stillSignedIn = EffectiveUserToken() is not null;
        return new() { ["signedIn"] = stillSignedIn, ["subscribed"] = stillSignedIn && subscribed, ["ready"] = true };
    }

    private async Task<bool> SubscribedAsync(CancellationToken cancellationToken)
    {
        var reply = await GetAsync("me/account", new Dictionary<string, string>
        {
            ["meta"] = "subscription",
            ["challenge[subscriptionCapabilities]"] = "voice,premium",
        }, user: true, cancellationToken).ConfigureAwait(false);
        if (IsUserTokenAuthFailure(reply.Status, reply.Data)) return false;
        if (!reply.Ok) return true;
        JsonElement? subscription = null;
        if (reply.Data is { } data && data.TryGetProperty("meta", out var meta) && meta.ValueKind == JsonValueKind.Object
            && meta.TryGetProperty("subscription", out var sub) && sub.ValueKind == JsonValueKind.Object)
            subscription = sub;
        if (subscription is not { } found) return true;
        return !(found.TryGetProperty("active", out var active) && active.ValueKind == JsonValueKind.False);
    }

    internal async Task<Personal> PersonalAsync(string type, string id, CancellationToken cancellationToken)
    {
        var defaults = new Personal(false, false, type.StartsWith("library-", StringComparison.Ordinal), type.StartsWith("library-", StringComparison.Ordinal) ? id : "");
        if (!SignedIn) return defaults;
        var cacheKey = type + ":" + id;
        lock (_gate)
        {
            if (_personalCache.TryGetValue(cacheKey, out var hit) && DateTimeOffset.UtcNow - hit.At < TimeSpan.FromSeconds(30)) return hit.Personal;
        }
        var library = type.StartsWith("library-", StringComparison.Ordinal);
        var path = library ? "me/library" : "catalog/" + Uri.EscapeDataString(await StorefrontAsync(cancellationToken).ConfigureAwait(false));
        var reply = await GetAsync(path, new Dictionary<string, string>
        {
            ["omit[resource]"] = "autos",
            ["relate"] = "library",
            [$"ids[{type}]"] = id,
            [$"fields[{type}]"] = library ? "personalRating" : "inLibrary,personalRating",
        }, user: true, cancellationToken).ConfigureAwait(false);
        if (!reply.Ok) return defaults;
        var resource = reply.DataList().FirstOrDefault();
        if (resource.ValueKind != JsonValueKind.Object)
            return defaults;
        var rating = resource.TryGetProperty("attributes", out var attrs) && attrs.ValueKind == JsonValueKind.Object
            && attrs.TryGetProperty("personalRating", out var value) && value.ValueKind == JsonValueKind.Number ? value.GetInt32() : 0;
        var libraryId = AppleMusicDtos.Rel(resource, "library").FirstOrDefault() is { ValueKind: JsonValueKind.Object } lib
            && lib.TryGetProperty("id", out var libId) && libId.ValueKind == JsonValueKind.String ? libId.GetString() ?? "" : "";
        var inLibraryFlag = library || (resource.TryGetProperty("attributes", out var a2) && a2.ValueKind == JsonValueKind.Object
            && a2.TryGetProperty("inLibrary", out var inLib) && inLib.ValueKind == JsonValueKind.True);
        var personal = new Personal(rating == 1, rating == -1, inLibraryFlag, libraryId.Length > 0 ? libraryId : library ? id : "");
        lock (_gate) _personalCache[cacheKey] = (DateTimeOffset.UtcNow, personal);
        return personal;
    }

    internal async Task RateAsync(List<Dictionary<string, object?>> tracks, CancellationToken cancellationToken)
    {
        if (!SignedIn || tracks.Count == 0) return;
        var byType = new Dictionary<string, List<string>>(StringComparer.Ordinal);
        foreach (var track in tracks)
        {
            if (track.TryGetValue("uri", out var uriObj) && uriObj is string uri && AppleMusicDtos.Parse(uri) is { } parsed && parsed.Type.EndsWith("songs", StringComparison.Ordinal))
                (byType.TryGetValue(parsed.Type, out var ids) ? ids : byType[parsed.Type] = []).Add(parsed.Id);
        }
        var storefront = byType.Keys.Any(type => !type.StartsWith("library-", StringComparison.Ordinal))
            ? await StorefrontAsync(cancellationToken).ConfigureAwait(false) : null;
        foreach (var (type, ids) in byType)
        {
            var library = type.StartsWith("library-", StringComparison.Ordinal);
            var path = library ? "me/library" : "catalog/" + Uri.EscapeDataString(storefront ?? "us");
            var reply = await GetAsync(path, new Dictionary<string, string>
            {
                ["omit[resource]"] = "autos",
                [$"ids[{type}]"] = string.Join(",", ids.Take(300)),
                [$"fields[{type}]"] = library ? "personalRating" : "inLibrary,personalRating",
            }, user: true, cancellationToken).ConfigureAwait(false);
            if (!reply.Ok) continue;
            var states = new Dictionary<string, JsonElement>(StringComparer.Ordinal);
            foreach (var resource in reply.DataList())
            {
                if (resource.ValueKind == JsonValueKind.Object && resource.TryGetProperty("id", out var rid) && rid.ValueKind == JsonValueKind.String
                    && resource.TryGetProperty("attributes", out var attrs) && attrs.ValueKind == JsonValueKind.Object)
                    states[Text(resource, "type") + ":" + rid.GetString()] = attrs;
            }
            foreach (var track in tracks)
            {
                if (track.TryGetValue("uri", out var uriObj) && uriObj is string uri && states.TryGetValue(uri[3..], out var attrs))
                {
                    var rating = attrs.TryGetProperty("personalRating", out var value) && value.ValueKind == JsonValueKind.Number ? value.GetInt32() : 0;
                    track["liked"] = rating == 1;
                    track["disliked"] = rating == -1;
                    if (!library) track["inLibrary"] = attrs.TryGetProperty("inLibrary", out var inLib) && inLib.ValueKind == JsonValueKind.True;
                }
            }
        }
    }

    private static string Text(JsonElement resource, string name) =>
        resource.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString() ?? "" : "";

    internal bool RateLater(string uri, List<Dictionary<string, object?>> tracks)
    {
        if (!SignedIn || tracks.Count == 0) return false;
        lock (_gate)
        {
            if (!_waiting.ContainsKey(uri))
            {
                _waitingKeys.Add(uri);
                if (_waitingKeys.Count > 6)
                {
                    _waiting.Remove(_waitingKeys[0]);
                    _waitingKeys.RemoveAt(0);
                }
            }
            _waiting[uri] = tracks;
        }
        return true;
    }

    internal async Task<Dictionary<string, object?>> RatingsAsync(string uri, CancellationToken cancellationToken)
    {
        List<Dictionary<string, object?>>? list;
        lock (_gate) _waiting.TryGetValue(uri, out list);
        if (list is null) return new() { ["ratings"] = new List<Dictionary<string, object?>>() };
        await RateAsync(list, cancellationToken).ConfigureAwait(false);
        var ratings = list
            .Where(track => track.ContainsKey("liked") || track.ContainsKey("disliked") || track.ContainsKey("inLibrary"))
            .Select(track => new Dictionary<string, object?>
            {
                ["uri"] = track.GetValueOrDefault("uri"),
                ["liked"] = track.GetValueOrDefault("liked"),
                ["disliked"] = track.GetValueOrDefault("disliked"),
                ["inLibrary"] = track.GetValueOrDefault("inLibrary"),
            })
            .ToList();
        return new() { ["ratings"] = ratings };
    }

    private static void AddUniqueSection(
        List<Dictionary<string, object?>> sections,
        HashSet<string> seenUris,
        string title,
        IEnumerable<Dictionary<string, object?>> cards,
        int limit = 20)
    {
        var cleanTitle = title.Trim();
        if (cleanTitle.Length == 0) return;
        var unique = new List<Dictionary<string, object?>>();
        foreach (var card in cards)
        {
            var uri = card.TryGetValue("uri", out var uriObj) && uriObj is string u ? u : "";
            if (uri.Length == 0 || !seenUris.Add(uri)) continue;
            unique.Add(card);
            if (unique.Count >= limit) break;
        }
        if (unique.Count > 0)
            sections.Add(new() { ["title"] = cleanTitle.Length <= 120 ? cleanTitle : cleanTitle[..120], ["items"] = unique });
    }

    private static HashSet<string> SectionUris(List<Dictionary<string, object?>> sections)
    {
        var uris = new HashSet<string>(StringComparer.Ordinal);
        foreach (var section in sections)
        {
            if (section.TryGetValue("items", out var itemsObj) && itemsObj is List<Dictionary<string, object?>> items)
                foreach (var item in items)
                    if (item.TryGetValue("uri", out var uriObj) && uriObj is string u && u.Length > 0)
                        uris.Add(u);
        }
        return uris;
    }

    private bool RecordAndCheckDuplicate(string view, List<Dictionary<string, object?>> sections, params string[] compareAgainst)
    {
        var mine = SectionUris(sections);
        lock (_gate)
        {
            _viewItemUris[view] = mine;
            if (mine.Count == 0) return false;
            foreach (var otherView in compareAgainst)
            {
                if (!_viewItemUris.TryGetValue(otherView, out var other) || other.Count == 0) continue;
                var overlap = 0;
                foreach (var uri in mine)
                    if (other.Contains(uri)) overlap++;
                if (overlap * 5 >= mine.Count * 4) return true;
            }
            return false;
        }
    }

    private async Task<List<JsonElement>> RecommendationsRawAsync(CancellationToken cancellationToken)
    {
        var token = EffectiveUserToken();
        if (token is null) return [];
        var hash = HashUser(token);
        lock (_gate)
        {
            if (_recommendationsCache is { } hit && hit.Hash == hash && DateTimeOffset.UtcNow - hit.At < TimeSpan.FromMinutes(2))
                return hit.Items;
        }
        var reply = await GetAsync("me/recommendations", new Dictionary<string, string>
        {
            ["limit"] = "10",
            ["include[albums]"] = "artists",
            ["include[library-playlists]"] = "catalog",
            ["omit[resource]"] = "autos",
        }, user: true, cancellationToken).ConfigureAwait(false);
        var list = reply.Ok ? reply.DataList() : [];
        if (list.Count > 0)
            lock (_gate) _recommendationsCache = (DateTimeOffset.UtcNow, hash, list);
        return list;
    }

    private static IEnumerable<(string Title, List<Dictionary<string, object?>> Cards)> UnpackRecommendations(IEnumerable<JsonElement> resources)
    {
        foreach (var resource in resources)
        {
            var title = "";
            if (resource.TryGetProperty("attributes", out var attrs) && attrs.ValueKind == JsonValueKind.Object
                && attrs.TryGetProperty("title", out var titleEl))
            {
                title = titleEl.ValueKind == JsonValueKind.String ? titleEl.GetString() ?? ""
                    : titleEl.ValueKind == JsonValueKind.Object && titleEl.TryGetProperty("stringForDisplay", out var display) && display.ValueKind == JsonValueKind.String
                        ? display.GetString() ?? "" : "";
            }
            var direct = AppleMusicDtos.Cards(AppleMusicDtos.Rel(resource, "contents"));
            if (title.Length > 0 && direct.Count > 0)
                yield return (title, direct);
            foreach (var nested in AppleMusicDtos.Rel(resource, "recommendations"))
            {
                foreach (var sub in UnpackRecommendations([nested]))
                    yield return (sub.Title.Length > 0 ? sub.Title : title, sub.Cards);
            }
        }
    }

    private async Task<List<Dictionary<string, object?>>> ChartSectionsAsync(
        string storefront,
        CancellationToken cancellationToken,
        bool includeGlobalAndCity = false,
        HashSet<string>? seenUris = null)
    {
        var parameters = new Dictionary<string, string>
        {
            ["types"] = "albums,songs,playlists,music-videos",
            ["limit"] = "20",
            ["omit[resource]"] = "autos",
        };
        if (includeGlobalAndCity) parameters["with"] = "dailyGlobalTopCharts,cityCharts";
        var reply = await GetAsync($"catalog/{Uri.EscapeDataString(storefront)}/charts", parameters, user: false, cancellationToken).ConfigureAwait(false);
        var sections = new List<Dictionary<string, object?>>();
        var seen = seenUris ?? new HashSet<string>(StringComparer.Ordinal);
        if (!reply.Ok || reply.Data is not { } data || !data.TryGetProperty("results", out var results) || results.ValueKind != JsonValueKind.Object)
            return sections;
        var order = includeGlobalAndCity
            ? new[]
            {
                ("albums", "Top albums"),
                ("songs", "Top songs"),
                ("dailyGlobalTopCharts", "Daily Top 100"),
                ("cityCharts", "City charts"),
                ("playlists", "Top playlists"),
                ("music-videos", "Top music videos"),
            }
            : new[]
            {
                ("songs", "Top songs"),
                ("albums", "Top albums"),
                ("playlists", "Top playlists"),
                ("music-videos", "Top music videos"),
            };
        foreach (var (kind, fallback) in order)
        {
            if (!results.TryGetProperty(kind, out var charts) || charts.ValueKind != JsonValueKind.Array) continue;
            var chart = charts.EnumerateArray().FirstOrDefault();
            if (chart.ValueKind != JsonValueKind.Object) continue;
            var name = chart.TryGetProperty("name", out var chartName) && chartName.ValueKind == JsonValueKind.String ? chartName.GetString() ?? "" : "";
            var items = chart.TryGetProperty("data", out var chartData) && chartData.ValueKind == JsonValueKind.Array
                ? AppleMusicDtos.Cards(chartData.EnumerateArray()) : [];
            AddUniqueSection(sections, seen, name.Length > 0 ? AppleMusicDtos.Text(chartName, 120) : fallback, items, limit: 20);
        }
        return sections;
    }

    internal async Task<(int Status, string? Ttml)> SongLyricsAsync(string id, CancellationToken cancellationToken)
    {
        if (id.Length is 0 or > 24 || !id.All(char.IsAsciiDigit)) return (400, null);
        if (!SignedIn) return (401, null);
        var storefront = await TryStorefrontAsync(cancellationToken).ConfigureAwait(false);
        if (storefront is null) return (0, null);
        if (LyricsDenied) return (400, null);
        var reply = await GetAsync($"catalog/{Uri.EscapeDataString(storefront)}/songs/{id}/lyrics",
            null, user: true, cancellationToken, optionalLyrics: true).ConfigureAwait(false);
        if (reply.Ok && reply.DataList().FirstOrDefault() is { ValueKind: JsonValueKind.Object } item
            && item.TryGetProperty("attributes", out var attrs) && attrs.ValueKind == JsonValueKind.Object
            && attrs.TryGetProperty("ttml", out var ttml) && ttml.ValueKind == JsonValueKind.String
            && ttml.GetString() is { Length: > 0 and <= 524288 } text)
            return (reply.Status, text);
        return (reply.Status, null);
    }

    internal static string CatalogIdOf(JsonElement resource)
    {
        if (resource.ValueKind != JsonValueKind.Object) return "";
        var twin = AppleMusicDtos.CatalogOf(resource);
        if (twin is { } found && found.TryGetProperty("id", out var cid) && cid.ValueKind == JsonValueKind.String
            && cid.GetString() is { Length: > 0 } relId)
            return relId;
        if (resource.TryGetProperty("attributes", out var attrs) && attrs.ValueKind == JsonValueKind.Object
            && attrs.TryGetProperty("playParams", out var pp) && pp.ValueKind == JsonValueKind.Object
            && pp.TryGetProperty("catalogId", out var ppc) && ppc.ValueKind == JsonValueKind.String
            && ppc.GetString() is { Length: > 0 } ppId)
            return ppId;
        return "";
    }

    internal async Task<string> CatalogTwinIdAsync(AppleMusicDtos.ParsedUri parsed, CancellationToken cancellationToken)
    {
        if (!parsed.Library) return parsed.Id;
        var type = parsed.Type.Replace("library-", "", StringComparison.Ordinal);
        var reply = await GetAsync($"me/library/{type}/{Uri.EscapeDataString(parsed.Id)}", new Dictionary<string, string> { ["include"] = "catalog" }, user: true, cancellationToken).ConfigureAwait(false);
        if (!reply.Ok) return "";
        return CatalogIdOf(reply.DataList().FirstOrDefault());
    }

    internal async Task<(List<string> Ids, int StartWith)> ResolveCatalogSongIdsAsync(
        IReadOnlyList<string> songIds,
        int startWith,
        CancellationToken cancellationToken)
    {
        if (songIds.Count == 0) return ([], 0);
        var clampedStart = Math.Clamp(startWith, 0, songIds.Count - 1);
        var map = new Dictionary<string, string>(StringComparer.Ordinal);
        lock (_gate)
        {
            if (_librarySongs is { List: { IsCompletedSuccessfully: true } list } && !list.Result.Failed)
            {
                foreach (var row in list.Result.Rows)
                    if (row.LibraryId.Length > 0 && row.CatalogId.Length > 0)
                        map[row.LibraryId] = row.CatalogId;
            }
        }
        var missing = new List<string>();
        var seenMissing = new HashSet<string>(StringComparer.Ordinal);
        foreach (var id in songIds)
        {
            if (id.StartsWith("i.", StringComparison.Ordinal) && !map.ContainsKey(id) && seenMissing.Add(id))
                missing.Add(id);
        }
        for (var at = 0; at < missing.Count; at += 50)
        {
            var chunk = missing.Skip(at).Take(50).ToArray();
            var reply = await GetAsync("me/library/songs", new Dictionary<string, string>
            {
                ["ids"] = string.Join(",", chunk),
                ["include"] = "catalog",
            }, user: true, cancellationToken).ConfigureAwait(false);
            if (!reply.Ok) continue;
            foreach (var item in reply.DataList())
            {
                var libId = item.TryGetProperty("id", out var idEl) && idEl.ValueKind == JsonValueKind.String ? idEl.GetString() ?? "" : "";
                var catId = CatalogIdOf(item);
                if (libId.Length > 0 && catId.Length > 0) map[libId] = catId;
            }
        }
        var resolved = new List<string>(songIds.Count);
        var resolvedStart = -1;
        for (var i = 0; i < songIds.Count; i++)
        {
            var raw = songIds[i];
            var cat = raw.StartsWith("i.", StringComparison.Ordinal)
                ? (map.TryGetValue(raw, out var found) ? found : "")
                : raw;
            if (cat.Length == 0) continue;
            if (i == clampedStart) resolvedStart = resolved.Count;
            resolved.Add(cat);
        }
        if (resolvedStart < 0) return ([], 0);
        return (resolved, resolvedStart);
    }

    internal static Dictionary<string, object?>? BuildPlayableResource(JsonElement resource, out string? skipReason)
    {
        skipReason = null;
        if (resource.ValueKind != JsonValueKind.Object)
        {
            skipReason = "invalid track data";
            return null;
        }
        var id = resource.TryGetProperty("id", out var idEl) && idEl.ValueKind == JsonValueKind.String ? idEl.GetString() ?? "" : "";
        var type = resource.TryGetProperty("type", out var typeEl) && typeEl.ValueKind == JsonValueKind.String ? typeEl.GetString() ?? "" : "";
        if (id.Length == 0 || type.Length == 0)
        {
            skipReason = "missing track identifier";
            return null;
        }
        if (!resource.TryGetProperty("attributes", out var attrs) || attrs.ValueKind != JsonValueKind.Object)
        {
            skipReason = "missing track attributes";
            return null;
        }
        if (!attrs.TryGetProperty("playParams", out var ppEl) || ppEl.ValueKind != JsonValueKind.Object)
        {
            skipReason = "missing playParams (not available to stream)";
            return null;
        }
        var playParams = new Dictionary<string, object?>(StringComparer.Ordinal);
        foreach (var prop in ppEl.EnumerateObject())
        {
            playParams[prop.Name] = prop.Value.ValueKind switch
            {
                JsonValueKind.String => prop.Value.GetString(),
                JsonValueKind.True => true,
                JsonValueKind.False => false,
                JsonValueKind.Number => prop.Value.TryGetInt64(out var n) ? n : prop.Value.GetDouble(),
                _ => null,
            };
        }
        if (!playParams.TryGetValue("id", out var ppId) || ppId is not string ppIdText || ppIdText.Length == 0)
            playParams["id"] = id;
        var isLibrary = type.StartsWith("library-", StringComparison.Ordinal) || id.StartsWith("i.", StringComparison.Ordinal);
        if (isLibrary && !playParams.ContainsKey("isLibrary"))
            playParams["isLibrary"] = true;
        if (!playParams.ContainsKey("kind"))
            playParams["kind"] = type.Contains("music-video", StringComparison.Ordinal) ? "musicVideo" : "song";
        var catalogId = CatalogIdOf(resource);
        if (catalogId.Length > 0 && (!playParams.TryGetValue("catalogId", out var existingCat) || existingCat is not string ec || ec.Length == 0))
            playParams["catalogId"] = catalogId;

        var minAttrs = new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["playParams"] = playParams,
        };
        if (attrs.TryGetProperty("name", out var nameEl) && nameEl.ValueKind == JsonValueKind.String)
            minAttrs["name"] = nameEl.GetString();
        if (attrs.TryGetProperty("artistName", out var artistEl) && artistEl.ValueKind == JsonValueKind.String)
            minAttrs["artistName"] = artistEl.GetString();
        if (attrs.TryGetProperty("albumName", out var albumEl) && albumEl.ValueKind == JsonValueKind.String)
            minAttrs["albumName"] = albumEl.GetString();
        if (attrs.TryGetProperty("durationInMillis", out var durEl) && durEl.ValueKind == JsonValueKind.Number && durEl.TryGetInt64(out var dur))
            minAttrs["durationInMillis"] = dur;
        if (attrs.TryGetProperty("contentRating", out var ratingEl) && ratingEl.ValueKind == JsonValueKind.String)
            minAttrs["contentRating"] = ratingEl.GetString();
        if (attrs.TryGetProperty("artwork", out var artEl) && artEl.ValueKind == JsonValueKind.Object
            && artEl.TryGetProperty("url", out var artUrlEl) && artUrlEl.ValueKind == JsonValueKind.String)
        {
            minAttrs["artwork"] = new Dictionary<string, object?> { ["url"] = artUrlEl.GetString() };
        }
        return new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["id"] = id,
            ["type"] = type,
            ["attributes"] = minAttrs,
        };
    }

    internal async Task<PlayQueuePlan> ResolveOrderedLibrarySongsForPlayAsync(
        string? query,
        string? uri,
        long index,
        CancellationToken cancellationToken)
    {
        var (sort, filter) = AppleMusicDtos.SongsQuery(query);
        var read = await AllLibrarySongsAsync(cancellationToken).ConfigureAwait(false);
        if (read.Failed) return new([], 0, [], -1, null, null, 0);
        var all = read.Rows;
        var hasAdded = all.Any(row => row.Added > 0);
        var effectiveSort = sort == "added" && !hasAdded ? "title" : sort;
        var list = filter.Length > 0
            ? all.Where(row => row.Title.Contains(filter, StringComparison.OrdinalIgnoreCase)
                || row.Artist.Contains(filter, StringComparison.OrdinalIgnoreCase)
                || row.Album.Contains(filter, StringComparison.OrdinalIgnoreCase)).ToList()
            : all.ToList();
        int Compare(string a, string b) => string.Compare(a, b, StringComparison.OrdinalIgnoreCase);
        list.Sort((x, y) => effectiveSort switch
        {
            "added" => y.Added.CompareTo(x.Added),
            "artist" => Compare(x.Artist, y.Artist) is var c && c != 0 ? c : Compare(x.Album, y.Album) is var d && d != 0 ? d : Compare(x.Title, y.Title),
            "album" => Compare(x.Album, y.Album) is var c && c != 0 ? c : Compare(x.Title, y.Title),
            _ => Compare(x.Title, y.Title),
        });
        if (list.Count == 0) return new([], 0, [], -1, null, null, 0);
        var at = (int)Math.Clamp(index, 0, list.Count - 1);
        if (uri is not null && list[at].Track["uri"] as string != uri)
        {
            at = list.FindIndex(row => row.Track["uri"] as string == uri);
            if (at < 0) return new([], 0, [], -1, null, "The song list changed. Refresh it and choose the song again.", 0);
        }
        var targetRow = list[at];
        if (uri is not null && targetRow.PlayResource is null)
        {
            var name = targetRow.Title.Length > 0 ? $"\"{targetRow.Title}\"" : "This library song";
            AppLog.Warn("Apple Music: the selected library song is unavailable.");
            return new([], 0, [], -1, targetRow.Title, $"{name} isn't available to stream on Apple Music.", 1);
        }
        var from = Math.Max(0, at - 50);
        var window = list.Skip(from).Take(300).ToList();
        var items = new List<Dictionary<string, object?>>(window.Count);
        var catalogIds = new List<string>(window.Count);
        var startWith = -1;
        var catalogStartWith = -1;
        var skipped = 0;
        for (var i = 0; i < window.Count; i++)
        {
            var row = window[i];
            var isTarget = (from + i) == at;
            if (row.PlayResource is null)
            {
                skipped++;
                continue;
            }
            if (isTarget) startWith = items.Count;
            items.Add(row.PlayResource);
            var cat = row.CatalogId.Length > 0 ? row.CatalogId : (!row.LibraryId.StartsWith("i.", StringComparison.Ordinal) ? row.LibraryId : "");
            if (cat.Length > 0)
            {
                if (isTarget) catalogStartWith = catalogIds.Count;
                catalogIds.Add(cat);
            }
        }
        if (items.Count == 0)
            return new([], 0, [], -1, targetRow.Title, "None of these library songs are available to stream on Apple Music.", skipped);
        return new(items, startWith >= 0 ? startWith : 0, catalogIds, catalogStartWith, targetRow.Title, null, skipped);
    }

    internal async Task<PlayQueuePlan> ResolveSingleLibrarySongForPlayAsync(string librarySongId, CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        if (EffectiveUserToken() is null) return new([], 0, [], -1, null, null, 0);
        lock (_gate)
        {
            if (_librarySongs is { List: { IsCompletedSuccessfully: true } list } && !list.Result.Failed)
            {
                var cached = list.Result.Rows.FirstOrDefault(r => r.LibraryId == librarySongId);
                if (cached is not null)
                {
                    if (cached.PlayResource is null)
                    {
                        var name = cached.Title.Length > 0 ? $"\"{cached.Title}\"" : "This library song";
                        return new([], 0, [], -1, cached.Title, $"{name} isn't available to stream on Apple Music.", 1);
                    }
                    var cat = cached.CatalogId.Length > 0 ? new List<string> { cached.CatalogId } : [];
                    return new([cached.PlayResource], 0, cat, cat.Count > 0 ? 0 : -1, cached.Title, null, 0);
                }
            }
        }
        var reply = await GetAsync("me/library/songs", new Dictionary<string, string>
        {
            ["ids"] = librarySongId,
            ["include"] = "catalog",
        }, user: true, cancellationToken).ConfigureAwait(false);
        if (!reply.Ok) return new([], 0, [], -1, null, null, 0);
        var item = reply.DataList().FirstOrDefault();
        if (item.ValueKind != JsonValueKind.Object) return new([], 0, [], -1, null, null, 0);
        var title = item.TryGetProperty("attributes", out var attrs) && attrs.ValueKind == JsonValueKind.Object
            && attrs.TryGetProperty("name", out var n) && n.ValueKind == JsonValueKind.String ? n.GetString() ?? "" : "";
        var playRes = BuildPlayableResource(item, out var skipReason);
        if (playRes is null)
        {
            var name = title.Length > 0 ? $"\"{title}\"" : "This library song";
            AppLog.Warn("Apple Music: the selected library song is unavailable.");
            return new([], 0, [], -1, title, $"{name} isn't available to stream on Apple Music.", 1);
        }
        var catId = CatalogIdOf(item);
        var cats = catId.Length > 0 ? new List<string> { catId } : [];
        return new([playRes], 0, cats, cats.Count > 0 ? 0 : -1, title, null, 0);
    }

    internal async Task<PlayQueuePlan> ResolveContainerForPlayAsync(
        AppleMusicDtos.ParsedUri container,
        string? trackUri,
        int index,
        CancellationToken cancellationToken)
    {
        var type = container.Type.Replace("library-", "", StringComparison.Ordinal);
        if (type is not ("albums" or "playlists")) return new([], 0, [], -1, null, null, 0);
        cancellationToken.ThrowIfCancellationRequested();
        var parsedTarget = AppleMusicDtos.Parse(trackUri);
        var cached = ReadPlayPage(container, parsedTarget, index);
        var allItems = cached ?? [];
        for (var page = 0; cached is null && page < 3; page++)
        {
            var reply = await GetAsync($"me/library/{type}/{Uri.EscapeDataString(container.Id)}/tracks", new Dictionary<string, string>
            {
                ["include"] = "catalog",
                ["limit"] = "100",
                ["offset"] = (page * 100).ToString(System.Globalization.CultureInfo.InvariantCulture),
            }, user: true, cancellationToken).ConfigureAwait(false);
            if (!reply.Ok)
            {
                if (page == 0 && parsedTarget is not null)
                    return new([], 0, [], -1, null, "Couldn’t check the song list. Refresh and try again.", 0);
                if (page == 0) return new([], 0, [], -1, null, null, 0);
                break;
            }
            allItems.AddRange(reply.DataList());
            if (reply.Next is null) break;
        }
        var selected = Math.Max(0, index);
        if (parsedTarget is not null)
        {
            bool Matches(JsonElement row) => Text(row, "id") == parsedTarget.Id ||
                (parsedTarget.Type == "songs" && CatalogIdOf(row) == parsedTarget.Id);
            if (selected >= allItems.Count || !Matches(allItems[selected]))
                selected = allItems.FindIndex(Matches);
            if (selected < 0)
                return new([], 0, [], -1, null, "This song is no longer in the list. Refresh and try again.", 0);
        }
        if (allItems.Count == 0) return new([], 0, [], -1, null, null, 0);
        var items = new List<Dictionary<string, object?>>(allItems.Count);
        var catalogIds = new List<string>(allItems.Count);
        var startWith = -1;
        var catalogStartWith = -1;
        string? targetTitle = null;
        var skipped = 0;
        for (var i = 0; i < allItems.Count; i++)
        {
            var raw = allItems[i];
            var rawId = raw.TryGetProperty("id", out var idEl) && idEl.ValueKind == JsonValueKind.String ? idEl.GetString() ?? "" : "";
            var title = raw.TryGetProperty("attributes", out var attrs) && attrs.ValueKind == JsonValueKind.Object
                && attrs.TryGetProperty("name", out var n) && n.ValueKind == JsonValueKind.String ? n.GetString() ?? "" : "";
            var isTarget = i == selected;
            if (isTarget) targetTitle = title;
            var playRes = BuildPlayableResource(raw, out var skipReason);
            if (playRes is null)
            {
                skipped++;
                if (parsedTarget is not null && isTarget)
                {
                    var name = title.Length > 0 ? $"\"{title}\"" : "This song";
                    return new([], 0, [], -1, title, $"{name} isn't available to stream on Apple Music.", skipped);
                }
                continue;
            }
            if (isTarget) startWith = items.Count;
            items.Add(playRes);
            var catId = CatalogIdOf(raw);
            if (catId.Length == 0 && !rawId.StartsWith("i.", StringComparison.Ordinal)) catId = rawId;
            if (catId.Length > 0)
            {
                if (isTarget) catalogStartWith = catalogIds.Count;
                catalogIds.Add(catId);
            }
        }
        if (items.Count == 0)
        {
            var noun = type == "albums" ? "album" : "playlist";
            return new([], 0, [], -1, targetTitle, $"None of the songs in this {noun} are available to stream on Apple Music.", skipped);
        }
        return new(items, startWith >= 0 ? startWith : 0, catalogIds, catalogStartWith, targetTitle, null, skipped);
    }

    internal async Task<List<Dictionary<string, object?>>> CatalogArtistsAsync(string type, string id, CancellationToken cancellationToken)
    {
        var key = type + ":" + id;
        lock (_gate)
        {
            if (_catalogArtists.TryGetValue(key, out var kept)) return kept;
        }
        var storefront = await StorefrontAsync(cancellationToken).ConfigureAwait(false);
        var reply = await GetAsync($"catalog/{Uri.EscapeDataString(storefront)}/{Uri.EscapeDataString(type)}/{Uri.EscapeDataString(id)}", new Dictionary<string, string> { ["include"] = "artists" }, user: false, cancellationToken).ConfigureAwait(false);
        if (!reply.Ok) return [];
        var track = AppleMusicDtos.Track(reply.DataList().FirstOrDefault(), null, null);
        var artists = track is not null && track["artists"] is List<Dictionary<string, object?>> found ? found : [];
        lock (_gate)
        {
            if (_catalogArtists.Count > 200) _catalogArtists.Clear();
            _catalogArtists[key] = artists;
        }
        return artists;
    }

    internal async Task<Dictionary<string, object?>> HomeAsync(CancellationToken cancellationToken)
    {
        var storefront = await StorefrontAsync(cancellationToken).ConfigureAwait(false);
        var sections = new List<Dictionary<string, object?>>();
        var seen = new HashSet<string>(StringComparer.Ordinal);
        if (SignedIn)
        {
            var recsTask = RecommendationsRawAsync(cancellationToken);
            var recentTask = GetAsync("me/recent/played", new Dictionary<string, string>
            {
                ["limit"] = "10",
                ["types"] = "albums,library-albums,playlists,library-playlists,stations,artists",
            }, user: true, cancellationToken);
            var heavyTask = GetAsync("me/history/heavy-rotation", new Dictionary<string, string> { ["limit"] = "10" }, user: true, cancellationToken);
            await Task.WhenAll(recsTask, recentTask, heavyTask).ConfigureAwait(false);

            foreach (var (title, cards) in UnpackRecommendations(await recsTask.ConfigureAwait(false)))
                AddUniqueSection(sections, seen, title, cards, limit: 12);

            var heavyReply = await heavyTask.ConfigureAwait(false);
            if (heavyReply.Ok)
                AddUniqueSection(sections, seen, "Heavy rotation", AppleMusicDtos.Cards(heavyReply.DataList()), limit: 12);

            var recentReply = await recentTask.ConfigureAwait(false);
            if (recentReply.Ok)
                AddUniqueSection(sections, seen, "Recently played", AppleMusicDtos.Cards(recentReply.DataList()), limit: 12);

            if (sections.Count > 0)
            {
                var capped = sections.Take(16).ToList();
                var dup = RecordAndCheckDuplicate("home", capped, "browse", "radio");
                return new() { ["sections"] = capped, ["duplicate"] = dup };
            }
            var fallback = await ChartSectionsAsync(storefront, cancellationToken, includeGlobalAndCity: false, seen).ConfigureAwait(false);
            if (fallback.Count > 0)
            {
                RecordAndCheckDuplicate("home", fallback);
                return new() { ["sections"] = fallback, ["duplicate"] = true };
            }
            return Error("Apple Music home was refused.");
        }
        var charts = await ChartSectionsAsync(storefront, cancellationToken, includeGlobalAndCity: false, seen).ConfigureAwait(false);
        if (charts.Count == 0) return Error("Apple Music home was refused.");
        RecordAndCheckDuplicate("home", charts);
        return new() { ["sections"] = charts, ["duplicate"] = true };
    }

    private static JsonElement JsonString(string value)
    {
        using var doc = JsonDocument.Parse(JsonSerializer.Serialize(value));
        return doc.RootElement.Clone();
    }

    private static bool IsNewOrReplayTitle(string title) =>
        title.Contains("New", StringComparison.OrdinalIgnoreCase)
        || title.Contains("Replay", StringComparison.OrdinalIgnoreCase)
        || title.Contains("Fresh", StringComparison.OrdinalIgnoreCase);

    private static bool IsEditorialNewPlaylist(JsonElement resource)
    {
        if (resource.ValueKind != JsonValueKind.Object
            || !resource.TryGetProperty("attributes", out var attrs) || attrs.ValueKind != JsonValueKind.Object)
            return false;
        var curator = attrs.TryGetProperty("curatorName", out var c) && c.ValueKind == JsonValueKind.String ? c.GetString() ?? "" : "";
        var name = attrs.TryGetProperty("name", out var n) && n.ValueKind == JsonValueKind.String ? n.GetString() ?? "" : "";
        if (name.Length == 0) return false;
        return curator.StartsWith("Apple Music", StringComparison.OrdinalIgnoreCase);
    }

    internal async Task<Dictionary<string, object?>> BrowseAsync(CancellationToken cancellationToken)
    {
        var storefront = await StorefrontAsync(cancellationToken).ConfigureAwait(false);
        var sections = new List<Dictionary<string, object?>>();
        var seen = new HashSet<string>(StringComparer.Ordinal);

        var recsTask = SignedIn ? RecommendationsRawAsync(cancellationToken) : Task.FromResult(new List<JsonElement>());
        var newTerms = new[] { "New Music Daily", "New in Pop", "New in Hip-Hop", "Apple Music" };
        var newTasks = newTerms.Select(term => GetAsync($"catalog/{Uri.EscapeDataString(storefront)}/search", new Dictionary<string, string>
        {
            ["term"] = term,
            ["types"] = "playlists",
            ["limit"] = "8",
            ["omit[resource]"] = "autos",
        }, user: false, cancellationToken)).ToArray();
        var chartsTask = ChartSectionsAsync(storefront, cancellationToken, includeGlobalAndCity: true);

        await Task.WhenAll(newTasks.Cast<Task>().Append(recsTask).Append(chartsTask)).ConfigureAwait(false);

        foreach (var (title, cards) in UnpackRecommendations(await recsTask.ConfigureAwait(false)))
        {
            if (IsNewOrReplayTitle(title))
                AddUniqueSection(sections, seen, title, cards, limit: 12);
        }

        var editorialNew = new List<Dictionary<string, object?>>();
        foreach (var task in newTasks)
        {
            var reply = await task.ConfigureAwait(false);
            if (!reply.Ok || reply.Data is not { } data || !data.TryGetProperty("results", out var results)
                || results.ValueKind != JsonValueKind.Object || !results.TryGetProperty("playlists", out var found)
                || found.ValueKind != JsonValueKind.Object || !found.TryGetProperty("data", out var list) || list.ValueKind != JsonValueKind.Array)
                continue;
            foreach (var item in list.EnumerateArray())
            {
                if (!IsEditorialNewPlaylist(item)) continue;
                if (AppleMusicDtos.Card(item) is { } card) editorialNew.Add(card);
            }
        }
        AddUniqueSection(sections, seen, "New releases & mixes", editorialNew, limit: 16);

        foreach (var chartSection in await chartsTask.ConfigureAwait(false))
        {
            var chartTitle = chartSection.TryGetValue("title", out var t) && t is string ts ? ts : "";
            if (chartSection.TryGetValue("items", out var itemsObj) && itemsObj is List<Dictionary<string, object?>> items)
                AddUniqueSection(sections, seen, chartTitle, items, limit: 20);
        }

        if (sections.Count == 0) return Error("Apple Music browse was refused.");
        var capped = sections.Take(16).ToList();
        var dup = RecordAndCheckDuplicate("browse", capped, "home", "radio");
        return new() { ["sections"] = capped, ["duplicate"] = dup };
    }

    private static Dictionary<string, object?>? CreateStationCard(JsonElement resource)
    {
        if (resource.ValueKind != JsonValueKind.Object
            || !resource.TryGetProperty("attributes", out var attrs) || attrs.ValueKind != JsonValueKind.Object)
            return null;
        var type = resource.TryGetProperty("type", out var typeEl) && typeEl.ValueKind == JsonValueKind.String ? typeEl.GetString() ?? "" : "";
        var id = resource.TryGetProperty("id", out var idEl) && idEl.ValueKind == JsonValueKind.String ? idEl.GetString() ?? "" : "";
        if (type.StartsWith("library-", StringComparison.Ordinal)) id = CatalogIdOf(resource);
        if (id.Length == 0 || id.StartsWith("i.", StringComparison.Ordinal) || id.StartsWith("l.", StringComparison.Ordinal) || id.StartsWith("p.", StringComparison.Ordinal))
            return null;
        var name = attrs.TryGetProperty("name", out var nameEl) && nameEl.ValueKind == JsonValueKind.String ? nameEl.GetString() ?? "" : "";
        if (name.Length == 0) return null;
        var artist = attrs.TryGetProperty("artistName", out var artEl) && artEl.ValueKind == JsonValueKind.String ? artEl.GetString() ?? "" : "";
        var image = attrs.TryGetProperty("artwork", out var artworkEl) ? AppleMusicDtos.Artwork(artworkEl) : "";
        return new Dictionary<string, object?>
        {
            ["uri"] = "am:song-station:" + id,
            ["kind"] = "station",
            ["title"] = name + " Station",
            ["subtitle"] = artist.Length > 0 ? "Create station · " + artist : "Create station",
            ["image"] = image,
            ["url"] = "",
            ["pinned"] = false,
            ["owned"] = false,
        };
    }

    internal async Task<Dictionary<string, object?>> RadioAsync(CancellationToken cancellationToken)
    {
        var storefront = await StorefrontAsync(cancellationToken).ConfigureAwait(false);
        var sections = new List<Dictionary<string, object?>>();
        var seen = new HashSet<string>(StringComparer.Ordinal);

        var liveTask = GetAsync($"catalog/{Uri.EscapeDataString(storefront)}/stations", new Dictionary<string, string>
        {
            ["filter[featured]"] = "apple-music-live-radio",
            ["limit"] = "25",
            ["omit[resource]"] = "autos",
        }, user: false, cancellationToken);
        var genresTask = GetAsync($"catalog/{Uri.EscapeDataString(storefront)}/station-genres", new Dictionary<string, string>
        {
            ["limit"] = "25",
        }, user: false, cancellationToken);
        var personalTask = SignedIn
            ? GetAsync($"catalog/{Uri.EscapeDataString(storefront)}/stations", new Dictionary<string, string>
            {
                ["filter[identity]"] = "personal",
            }, user: true, cancellationToken)
            : Task.FromResult(new Reply(0, null));
        var recentStationsTask = SignedIn
            ? GetAsync("me/recent/radio-stations", new Dictionary<string, string> { ["limit"] = "10" }, user: true, cancellationToken)
            : Task.FromResult(new Reply(0, null));
        var seedTask = SignedIn
            ? GetAsync("me/recent/played/tracks", new Dictionary<string, string> { ["types"] = "songs,library-songs", ["limit"] = "12" }, user: true, cancellationToken)
            : Task.FromResult(new Reply(0, null));

        await Task.WhenAll(liveTask, genresTask, personalTask, recentStationsTask, seedTask).ConfigureAwait(false);

        var liveReply = await liveTask.ConfigureAwait(false);
        if (liveReply.Ok)
            AddUniqueSection(sections, seen, "Live radio", AppleMusicDtos.Cards(liveReply.DataList()), limit: 16);

        var recentAndPersonal = new List<Dictionary<string, object?>>();
        var personalReply = await personalTask.ConfigureAwait(false);
        if (personalReply.Ok) recentAndPersonal.AddRange(AppleMusicDtos.Cards(personalReply.DataList()));
        var recentReply = await recentStationsTask.ConfigureAwait(false);
        if (recentReply.Ok) recentAndPersonal.AddRange(AppleMusicDtos.Cards(recentReply.DataList()));
        AddUniqueSection(sections, seen, "Recently played stations", recentAndPersonal, limit: 12);

        var seedReply = await seedTask.ConfigureAwait(false);
        if (seedReply.Ok)
        {
            var seedCards = new List<Dictionary<string, object?>>();
            foreach (var track in seedReply.DataList())
                if (CreateStationCard(track) is { } card) seedCards.Add(card);
            AddUniqueSection(sections, seen, "Create a station", seedCards, limit: 10);
        }

        var genresReply = await genresTask.ConfigureAwait(false);
        if (genresReply.Ok)
        {
            var preferred = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
            {
                "Pop", "Hip-Hop", "Hip-Hop/Rap", "Rock", "Electronic", "Alternative", "R&B", "Country", "Dance", "Jazz",
            };
            var allGenres = genresReply.DataList()
                .Select(g => (
                    Id: g.TryGetProperty("id", out var idEl) && idEl.ValueKind == JsonValueKind.String ? idEl.GetString() ?? "" : "",
                    Name: g.TryGetProperty("attributes", out var a) && a.ValueKind == JsonValueKind.Object && a.TryGetProperty("name", out var n) && n.ValueKind == JsonValueKind.String ? n.GetString() ?? "" : ""))
                .Where(g => g.Id.Length > 0 && g.Name.Length > 0)
                .ToList();
            var chosen = allGenres.Where(g => preferred.Contains(g.Name))
                .Concat(allGenres.Where(g => !preferred.Contains(g.Name)))
                .Take(6)
                .ToList();
            var genreTasks = chosen.Select(async g => (
                g.Name,
                Reply: await GetAsync($"catalog/{Uri.EscapeDataString(storefront)}/station-genres/{Uri.EscapeDataString(g.Id)}/stations",
                    new Dictionary<string, string> { ["limit"] = "10", ["omit[resource]"] = "autos" }, user: false, cancellationToken).ConfigureAwait(false)));
            foreach (var (genreName, reply) in await Task.WhenAll(genreTasks).ConfigureAwait(false))
            {
                if (!reply.Ok) continue;
                AddUniqueSection(sections, seen, genreName + " stations", AppleMusicDtos.Cards(reply.DataList()), limit: 10);
            }
        }

        if (sections.Count == 0) return Error("Apple Music radio was refused.");
        var capped = sections.Take(24).ToList();
        var dup = RecordAndCheckDuplicate("radio", capped, "home", "browse");
        return new() { ["sections"] = capped, ["duplicate"] = dup };
    }

    internal async Task<Dictionary<string, object?>> RecentAsync(CancellationToken cancellationToken)
    {
        if (!SignedIn) return new() { ["items"] = new List<Dictionary<string, object?>>() };
        var reply = await GetAsync("me/recent/played", new Dictionary<string, string>
        {
            ["limit"] = "10",
            ["types"] = "albums,library-albums,playlists,library-playlists,stations,artists",
        }, user: true, cancellationToken).ConfigureAwait(false);
        if (!reply.Ok) return Error("Apple Music recent plays were refused.");
        return new() { ["items"] = AppleMusicDtos.Cards(reply.DataList()).Take(8).ToList() };
    }

    internal async Task<Dictionary<string, object?>> HistoryAsync(CancellationToken cancellationToken)
    {
        if (!SignedIn) return new() { ["tracks"] = new List<Dictionary<string, object?>>() };
        var reply = await GetAsync("me/recent/played/tracks", new Dictionary<string, string>
        {
            ["types"] = "songs,library-songs",
            ["limit"] = "30",
        }, user: true, cancellationToken).ConfigureAwait(false);
        return reply.Ok ? new() { ["tracks"] = AppleMusicDtos.Tracks(reply.DataList()) } : Error("Apple Music history was refused.");
    }

    internal async Task<Dictionary<string, object?>> SearchAsync(string? term, CancellationToken cancellationToken)
    {
        var queryText = AppleMusicDtos.Text(JsonString(term ?? ""), 200).Trim();
        if (queryText.Length == 0)
            return new()
            {
                ["tracks"] = new List<Dictionary<string, object?>>(), ["artists"] = new List<Dictionary<string, object?>>(),
                ["albums"] = new List<Dictionary<string, object?>>(), ["playlists"] = new List<Dictionary<string, object?>>(),
            };
        var storefront = await StorefrontAsync(cancellationToken).ConfigureAwait(false);
        var reply = await GetAsync($"catalog/{Uri.EscapeDataString(storefront)}/search", new Dictionary<string, string>
        {
            ["term"] = queryText,
            ["types"] = "songs,albums,artists,playlists,stations,music-videos",
            ["limit"] = "25",
            ["with"] = "topResults",
            ["include[songs]"] = "artists,albums",
            ["omit[resource]"] = "autos",
        }, user: false, cancellationToken).ConfigureAwait(false);
        if (!reply.Ok || reply.Data is not { } data || !data.TryGetProperty("results", out var results) || results.ValueKind != JsonValueKind.Object)
            return Error("Apple Music search was refused.");
        List<JsonElement> Named(string name) =>
            results.TryGetProperty(name, out var entry) && entry.ValueKind == JsonValueKind.Object
            && entry.TryGetProperty("data", out var rows) && rows.ValueKind == JsonValueKind.Array
                ? [.. rows.EnumerateArray()] : [];
        return new()
        {
            ["top"] = AppleMusicDtos.Cards(Named("topResults").Count > 0 ? Named("topResults") : Named("top")).Take(1).ToList(),
            ["tracks"] = AppleMusicDtos.Tracks(Named("songs")),
            ["artists"] = AppleMusicDtos.Cards(Named("artists")),
            ["albums"] = AppleMusicDtos.Cards(Named("albums")),
            ["playlists"] = AppleMusicDtos.Cards(Named("playlists")),
            ["stations"] = AppleMusicDtos.Cards(Named("stations")),
            ["videos"] = AppleMusicDtos.Cards(Named("music-videos")),
        };
    }

    private static List<Dictionary<string, object?>> SortsOf(JsonElement? meta)
    {
        var sorts = new List<Dictionary<string, object?>>();
        if (meta is not { ValueKind: JsonValueKind.Object } found || !found.TryGetProperty("sorts", out var list) || list.ValueKind != JsonValueKind.Array)
            return sorts;
        foreach (var sort in list.EnumerateArray())
        {
            string id, name;
            if (sort.ValueKind == JsonValueKind.String)
            {
                id = AppleMusicDtos.Text(sort, 40);
                name = id;
            }
            else if (sort.ValueKind == JsonValueKind.Object)
            {
                id = AppleMusicDtos.Text(sort.TryGetProperty("name", out var n) ? n : null, 40);
                name = AppleMusicDtos.Text(sort.TryGetProperty("displayName", out var d) ? d : sort.TryGetProperty("name", out var n2) ? n2 : null, 60);
            }
            else continue;
            if (id.Length > 0 && id.All(c => char.IsAsciiLetterOrDigit(c) || c is '_' or '.' or ':' or '-') && name.Length > 0)
                sorts.Add(new() { ["id"] = id, ["name"] = name });
        }
        return sorts;
    }

    private static JsonElement? MetaOf(Reply reply) =>
        reply.Data is { } data && data.TryGetProperty("meta", out var meta) && meta.ValueKind == JsonValueKind.Object ? meta : null;

    private async Task<(List<JsonElement> Items, JsonElement? Meta, bool Failed, bool Truncated)> AllAsync(
        string path, Dictionary<string, string> parameters, int pages, int size, CancellationToken cancellationToken)
    {
        var items = new List<JsonElement>();
        JsonElement? meta = null;
        var failed = false;
        var truncated = false;
        for (var page = 0; page < pages; page++)
        {
            var query = new Dictionary<string, string>(parameters)
            {
                ["limit"] = size.ToString(System.Globalization.CultureInfo.InvariantCulture),
                ["offset"] = (page * size).ToString(System.Globalization.CultureInfo.InvariantCulture),
            };
            var reply = await GetAsync(path, query, user: true, cancellationToken).ConfigureAwait(false);
            if (!reply.Ok) { failed = items.Count == 0; truncated = truncated || items.Count > 0; break; }
            meta ??= MetaOf(reply);
            items.AddRange(reply.DataList());
            if (reply.Next is null) break;
            if (page == pages - 1) truncated = true;
        }
        return (items, meta, failed, truncated);
    }

    internal async Task<Dictionary<string, object?>> LibraryAsync(string? uri, string? query, CancellationToken cancellationToken)
    {
        var filters = new List<Dictionary<string, object?>>
        {
            new() { ["id"] = "playlists", ["name"] = "Playlists" },
            new() { ["id"] = "albums", ["name"] = "Albums" },
            new() { ["id"] = "artists", ["name"] = "Artists" },
            new() { ["id"] = "recent", ["name"] = "Recently added" },
            new() { ["id"] = "madeforyou", ["name"] = "Made for you" },
            new() { ["id"] = "videos", ["name"] = "Music videos" },
        };
        var parts = (query ?? "").Split('|');
        var filter = parts.Length > 0 && parts[0].Length > 0 ? AppleMusicDtos.Text(JsonString(parts[0]), 60) : "playlists";
        var sort = parts.Length > 1 ? parts[1] : "";
        var result = new Dictionary<string, object?>
        {
            ["items"] = new List<Dictionary<string, object?>>(),
            ["filters"] = filters,
            ["filter"] = filter == "playlists" ? "" : filter,
            ["sorts"] = new List<Dictionary<string, object?>>(),
            ["sort"] = "",
            ["folder"] = null,
        };
        if (!SignedIn) return result;
        var folder = AppleMusicDtos.Parse(uri);
        Dictionary<string, string> Sorted(Dictionary<string, string> parameters)
        {
            parameters["meta"] = "sorts";
            if (sort.Length > 0) parameters["sort"] = sort;
            return parameters;
        }
        (List<JsonElement> Items, JsonElement? Meta, bool Failed, bool Truncated) read;
        if (filter == "playlists")
        {
            var id = folder is { Type: "library-playlist-folders" } f ? f.Id : "p.playlistsroot";
            read = await AllAsync($"me/library/playlist-folders/{Uri.EscapeDataString(id)}/children",
                new() { ["include[library-playlists]"] = "catalog" }, 3, 100, cancellationToken).ConfigureAwait(false);
            if (read.Failed && id == "p.playlistsroot")
                read = await AllAsync("me/library/playlists", new() { ["include"] = "catalog" }, 3, 100, cancellationToken).ConfigureAwait(false);
        }
        else if (filter == "albums") read = await AllAsync("me/library/albums", Sorted(new() { ["include"] = "catalog" }), 5, 100, cancellationToken).ConfigureAwait(false);
        else if (filter == "recent") read = await AllAsync("me/library/recently-added", new() { ["include"] = "catalog" }, 4, 25, cancellationToken).ConfigureAwait(false);
        else if (filter == "madeforyou") read = await AllAsync("me/library/playlists", new() { ["filter[featured]"] = "made-for-you", ["include[library-playlists]"] = "catalog" }, 1, 100, cancellationToken).ConfigureAwait(false);
        else if (filter == "videos") read = await AllAsync("me/library/music-videos", Sorted(new() { ["include"] = "catalog" }), 3, 100, cancellationToken).ConfigureAwait(false);
        else read = await AllAsync("me/library/artists", Sorted(new() { ["include"] = "catalog" }), 5, 100, cancellationToken).ConfigureAwait(false);
        if (read.Failed) return Error("Apple Music could not load your library.");
        var cards = AppleMusicDtos.Cards(read.Items);
        result["items"] = cards.Take(500).ToList();
        if (read.Truncated || cards.Count > 500) result["truncated"] = true;
        result["sorts"] = SortsOf(read.Meta);
        result["sort"] = read.Meta is { } meta && meta.TryGetProperty("currentSort", out var current) && current.ValueKind == JsonValueKind.String
            ? AppleMusicDtos.Text(current, 40) : sort;
        if (filter.Length > 0 && result["sort"] is string { Length: 0 }) result["sort"] = sort;
        if (folder is { Type: "library-playlist-folders" }) result["folder"] = new Dictionary<string, object?> { ["uri"] = uri, ["title"] = "", ["parent"] = "" };
        return result;
    }

    internal async Task<Dictionary<string, object?>> PlaylistsAsync(CancellationToken cancellationToken)
    {
        if (!SignedIn) return new() { ["items"] = new List<Dictionary<string, object?>>() };
        var reply = await GetAsync("me/library/playlists", new Dictionary<string, string> { ["limit"] = "100" }, user: true, cancellationToken).ConfigureAwait(false);
        if (!reply.Ok) return Error("Apple Music playlists were refused.");
        var items = new List<Dictionary<string, object?>>();
        foreach (var resource in reply.DataList())
        {
            var canEdit = resource.TryGetProperty("attributes", out var attrs) && attrs.ValueKind == JsonValueKind.Object
                && attrs.TryGetProperty("canEdit", out var editable) && editable.ValueKind == JsonValueKind.True;
            if (canEdit && AppleMusicDtos.Card(resource) is { } card) items.Add(card);
        }
        return new() { ["items"] = items };
    }

    private Task<LibraryRead> AllLibrarySongsAsync(CancellationToken cancellationToken)
    {
        var hash = EffectiveUserToken() is { } token ? HashUser(token) : null;
        Task<LibraryRead> flight;
        lock (_gate)
        {
            if (_librarySongs is { } kept && kept.Hash == hash && DateTimeOffset.UtcNow - kept.At < TimeSpan.FromMinutes(5)
                && !(kept.List.IsCompletedSuccessfully && kept.List.Result.Failed) && !kept.List.IsFaulted) flight = kept.List;
            else
            {
                flight = ReadAllLibrarySongsAsync(CancellationToken.None);
                _librarySongs = (DateTimeOffset.UtcNow, hash, flight);
                var shared = flight;
                _ = flight.ContinueWith(done => BackgroundGuard.Run(() =>
                {
                    if (done.IsFaulted || done.IsCompletedSuccessfully && done.Result.Failed)
                        lock (_gate) { if (ReferenceEquals(_librarySongs?.List, shared)) _librarySongs = null; }
                }), TaskScheduler.Default);
            }
        }
        return flight.WaitAsync(cancellationToken);
    }

    private async Task<LibraryRead> ReadAllLibrarySongsAsync(CancellationToken cancellationToken)
    {
        var parameters = new Dictionary<string, string>
        {
            ["include"] = "catalog",
            ["include[library-songs]"] = "catalog",
            ["limit"] = "100",
        };
        var rows = new List<SongRow>();
        void AddRows(IEnumerable<JsonElement> resources)
        {
            foreach (var resource in resources)
            {
                if (AppleMusicDtos.Track(resource, null, null) is not { } track) continue;
                var added = resource.TryGetProperty("attributes", out var attrs) && attrs.ValueKind == JsonValueKind.Object
                    && attrs.TryGetProperty("dateAdded", out var date) && date.ValueKind == JsonValueKind.String
                    && DateTime.TryParse(date.GetString(), System.Globalization.CultureInfo.InvariantCulture, System.Globalization.DateTimeStyles.None, out var when)
                    ? new DateTimeOffset(when).ToUnixTimeMilliseconds() : 0;
                var libId = resource.TryGetProperty("id", out var rid) && rid.ValueKind == JsonValueKind.String ? rid.GetString() ?? "" : "";
                var playResource = BuildPlayableResource(resource, out var skipReason);
                rows.Add(new SongRow
                {
                    Track = track,
                    Added = added,
                    Title = track["title"] as string ?? "",
                    Artist = track["artists"] is List<Dictionary<string, object?>> artists && artists.Count > 0 ? artists[0]["name"] as string ?? "" : "",
                    Album = track["album"] is Dictionary<string, object?> album ? album["name"] as string ?? "" : "",
                    LibraryId = libId,
                    CatalogId = CatalogIdOf(resource),
                    PlayResource = playResource,
                    SkipReason = skipReason,
                });
            }
        }
        var first = await GetAsync("me/library/songs", parameters, user: true, cancellationToken).ConfigureAwait(false);
        if (!first.Ok) return new LibraryRead(rows, true, false);
        AddRows(first.DataList());
        var total = first.MetaTotal ?? 0;
        if (total > 0)
        {
            var offsets = new List<int>();
            for (var offset = 100; offset < Math.Min(total, 20000); offset += 100) offsets.Add(offset);
            for (var at = 0; at < offsets.Count; at += 6)
            {
                var batch = offsets.Skip(at).Take(6).Select(async offset =>
                {
                    var query = new Dictionary<string, string>(parameters) { ["offset"] = offset.ToString(System.Globalization.CultureInfo.InvariantCulture) };
                    var reply = await GetAsync("me/library/songs", query, user: true, cancellationToken).ConfigureAwait(false);
                    return reply.Ok ? reply.DataList() : null;
                });
                foreach (var page in await Task.WhenAll(batch).ConfigureAwait(false))
                {
                    if (page is null) return new LibraryRead(rows, true, total > 20000);
                    AddRows(page);
                }
            }
        }
        else
        {
            var offset = 100;
            var next = first.Next;
            while (next is not null && offset <= 20000)
            {
                var query = new Dictionary<string, string>(parameters) { ["offset"] = offset.ToString(System.Globalization.CultureInfo.InvariantCulture) };
                var reply = await GetAsync("me/library/songs", query, user: true, cancellationToken).ConfigureAwait(false);
                if (!reply.Ok) return new LibraryRead(rows, true, false);
                AddRows(reply.DataList());
                next = reply.Next;
                offset += 100;
            }
            if (next is not null) return new LibraryRead(rows, false, true);
        }
        return new LibraryRead(rows, false, total > 20000);
    }

    private void InvalidateLibrarySongs()
    {
        lock (_gate) _librarySongs = null;
    }

    internal async Task<Dictionary<string, object?>> SongsAsync(string? query, long offset, CancellationToken cancellationToken)
    {
        if (!SignedIn)
            return new() { ["contextUri"] = "am:library-songs:all", ["tracks"] = new List<Dictionary<string, object?>>(), ["offset"] = offset, ["total"] = 0 };
        var (sort, filter) = AppleMusicDtos.SongsQuery(query);
        var read = await AllLibrarySongsAsync(cancellationToken).ConfigureAwait(false);
        if (read.Failed) return Error("Apple Music could not load your library.");
        var all = read.Rows;
        var hasAdded = all.Any(row => row.Added > 0);
        var effectiveSort = sort == "added" && !hasAdded ? "title" : sort;
        var list = filter.Length > 0
            ? all.Where(row => row.Title.Contains(filter, StringComparison.OrdinalIgnoreCase)
                || row.Artist.Contains(filter, StringComparison.OrdinalIgnoreCase)
                || row.Album.Contains(filter, StringComparison.OrdinalIgnoreCase)).ToList()
            : all.ToList();
        int Compare(string a, string b) => string.Compare(a, b, StringComparison.OrdinalIgnoreCase);
        list.Sort((x, y) => effectiveSort switch
        {
            "added" => y.Added.CompareTo(x.Added),
            "artist" => Compare(x.Artist, y.Artist) is var c && c != 0 ? c : Compare(x.Album, y.Album) is var d && d != 0 ? d : Compare(x.Title, y.Title),
            "album" => Compare(x.Album, y.Album) is var c && c != 0 ? c : Compare(x.Title, y.Title),
            _ => Compare(x.Title, y.Title),
        });
        var sorts = new List<Dictionary<string, object?>>();
        if (hasAdded) sorts.Add(new() { ["id"] = "added", ["name"] = "Date added" });
        sorts.AddRange([
            new() { ["id"] = "title", ["name"] = "Title" },
            new() { ["id"] = "artist", ["name"] = "Artist" },
            new() { ["id"] = "album", ["name"] = "Album" },
        ]);
        var from = (int)Math.Clamp(offset, 0, int.MaxValue);
        return new()
        {
            ["contextUri"] = "am:library-songs:all",
            ["tracks"] = list.Skip(from).Take(200).Select(row => row.Track).ToList(),
            ["offset"] = offset,
            ["total"] = list.Count,
            ["sorts"] = sorts,
            ["sort"] = effectiveSort,
            ["truncated"] = read.Truncated,
        };
    }

    internal async Task<(List<string> Ids, int StartWith)> OrderedSongIdsAsync(string? query, string? uri, long index, CancellationToken cancellationToken)
    {
        var (sort, filter) = AppleMusicDtos.SongsQuery(query);
        var read = await AllLibrarySongsAsync(cancellationToken).ConfigureAwait(false);
        if (read.Failed) return ([], 0);
        var all = read.Rows;
        var hasAdded = all.Any(row => row.Added > 0);
        var effectiveSort = sort == "added" && !hasAdded ? "title" : sort;
        var list = filter.Length > 0
            ? all.Where(row => row.Title.Contains(filter, StringComparison.OrdinalIgnoreCase)
                || row.Artist.Contains(filter, StringComparison.OrdinalIgnoreCase)
                || row.Album.Contains(filter, StringComparison.OrdinalIgnoreCase)).ToList()
            : all.ToList();
        int Compare(string a, string b) => string.Compare(a, b, StringComparison.OrdinalIgnoreCase);
        list.Sort((x, y) => effectiveSort switch
        {
            "added" => y.Added.CompareTo(x.Added),
            "artist" => Compare(x.Artist, y.Artist) is var c && c != 0 ? c : Compare(x.Album, y.Album) is var d && d != 0 ? d : Compare(x.Title, y.Title),
            "album" => Compare(x.Album, y.Album) is var c && c != 0 ? c : Compare(x.Title, y.Title),
            _ => Compare(x.Title, y.Title),
        });
        var at = (int)Math.Clamp(index, 0, int.MaxValue);
        if (uri is not null && (at >= list.Count || list[at].Track["uri"] as string != uri))
        {
            at = 0;
            for (var i = 0; i < list.Count; i++)
                if (list[i].Track["uri"] as string == uri) { at = i; break; }
        }
        var from = Math.Max(0, at - 50);
        var ids = new List<string>();
        foreach (var row in list.Skip(from).Take(300))
            if (row.Track["uri"] is string rowUri && AppleMusicDtos.Parse(rowUri) is { } parsed) ids.Add(parsed.Id);
        return (ids, Math.Min(at - from, Math.Max(0, ids.Count - 1)));
    }

    private static int PageOf(int count, bool hasNext, long offset) => (int)(offset + count + (hasNext ? 100 : 0));

    private async Task<Dictionary<string, object?>> ArtistPageAsync(string id, CancellationToken cancellationToken)
    {
        var storefront = await StorefrontAsync(cancellationToken).ConfigureAwait(false);
        var main = await GetAsync($"catalog/{Uri.EscapeDataString(storefront)}/artists/{Uri.EscapeDataString(id)}", new Dictionary<string, string>
        {
            ["views"] = "top-songs",
            ["extend"] = "bornOrFormed,origin",
            ["include[songs]"] = "artists,albums",
        }, user: false, cancellationToken).ConfigureAwait(false);
        if (!main.Ok) return Error("Apple Music could not load this artist.");
        var artist = main.DataList().FirstOrDefault();
        if (artist.ValueKind != JsonValueKind.Object) return Error("This artist was not found.");
        var viewNames = new Dictionary<string, string>
        {
            ["latest-release"] = "Latest release",
            ["full-albums"] = "Albums",
            ["singles"] = "Singles and EPs",
            ["top-music-videos"] = "Music videos",
            ["featured-playlists"] = "Playlists",
            ["live-albums"] = "Live albums",
            ["compilation-albums"] = "Compilations",
            ["appears-on-albums"] = "Appears on",
            ["similar-artists"] = "Similar artists",
        };
        var more = await GetAsync($"catalog/{Uri.EscapeDataString(storefront)}/artists/{Uri.EscapeDataString(id)}", new Dictionary<string, string>
        {
            ["views"] = string.Join(",", viewNames.Keys),
            ["omit[resource]"] = "autos",
        }, user: false, cancellationToken).ConfigureAwait(false);
        var shelfSource = more.Ok ? more.DataList().FirstOrDefault() : default;
        var sections = new List<Dictionary<string, object?>>();
        if (shelfSource.ValueKind == JsonValueKind.Object && shelfSource.TryGetProperty("views", out var views) && views.ValueKind == JsonValueKind.Object)
        {
            foreach (var (name, title) in viewNames)
            {
                if (views.TryGetProperty(name, out var view) && view.ValueKind == JsonValueKind.Object
                    && view.TryGetProperty("data", out var rows) && rows.ValueKind == JsonValueKind.Array
                    && AppleMusicDtos.Shelf(title, rows.EnumerateArray()) is { } shelf)
                    sections.Add(shelf);
            }
        }
        var top = new List<Dictionary<string, object?>>();
        if (artist.TryGetProperty("views", out var topViews) && topViews.ValueKind == JsonValueKind.Object
            && topViews.TryGetProperty("top-songs", out var topSongs) && topSongs.ValueKind == JsonValueKind.Object
            && topSongs.TryGetProperty("data", out var topData) && topData.ValueKind == JsonValueKind.Array)
            top = AppleMusicDtos.Tracks(topData.EnumerateArray()).Take(20).ToList();
        var header = AppleMusicDtos.Header(artist, wide: true);
        var attrs = artist.TryGetProperty("attributes", out var found) ? found : default;
        var facts = new List<string>();
        if (attrs.ValueKind == JsonValueKind.Object)
        {
            if (Text(attrs is { } a ? a : default, "origin") is { Length: > 0 } origin) facts.Add("From " + AppleMusicDtos.Text(JsonString(origin), 120));
            if (attrs.TryGetProperty("bornOrFormed", out var born) && born.ValueKind == JsonValueKind.String && AppleMusicDtos.DateText(born.GetString()) is { Length: > 0 } bornText)
                facts.Add((attrs.TryGetProperty("isGroup", out var group) && group.ValueKind == JsonValueKind.True ? "Formed " : "Born ") + bornText);
            if (attrs.TryGetProperty("genreNames", out var genres) && genres.ValueKind == JsonValueKind.Array)
            {
                var names = genres.EnumerateArray().Select(g => g.ValueKind == JsonValueKind.String ? g.GetString() ?? "" : "").Where(g => g.Length > 0).ToList();
                if (names.Count > 0) facts.Add("Genre " + string.Join(", ", names));
            }
        }
        header["facts"] = facts;
        header["station"] = "am:stations:ra." + AppleMusicDtos.Text(JsonString(id), 100);
        var mine = SignedIn ? await PersonalAsync("artists", id, cancellationToken).ConfigureAwait(false) : new Personal(false, false, false, "");
        await RateAsync(top, cancellationToken).ConfigureAwait(false);
        header["saved"] = mine.Favorite;
        return new()
        {
            ["header"] = header,
            ["contextUri"] = "am:artists:" + id,
            ["tracks"] = top,
            ["offset"] = 0,
            ["total"] = top.Count,
            ["sections"] = sections,
        };
    }

    internal async Task<Dictionary<string, object?>> PageAsync(string kind, string uri, long offset, CancellationToken cancellationToken)
    {
        var parsed = AppleMusicDtos.Parse(uri);
        if (parsed is null) return Error("Unknown page.");
        var storefront = await StorefrontAsync(cancellationToken).ConfigureAwait(false);
        var typeNoLibrary = parsed.Type.Replace("library-", "", StringComparison.Ordinal);
        var basePath = parsed.Library ? $"me/library/{typeNoLibrary}/{Uri.EscapeDataString(parsed.Id)}" : $"catalog/{Uri.EscapeDataString(storefront)}/{parsed.Type}/{Uri.EscapeDataString(parsed.Id)}";
        if (kind == "artist")
        {
            var artistId = parsed.Id;
            if (parsed.Library)
            {
                artistId = await CatalogTwinIdAsync(parsed, cancellationToken).ConfigureAwait(false);
                if (artistId.Length == 0) return Error("This artist was not found.");
            }
            return await ArtistPageAsync(artistId, cancellationToken).ConfigureAwait(false);
        }
        if (offset > 0)
        {
            var reply = await GetAsync(basePath + "/tracks", new Dictionary<string, string>
            {
                ["include[songs]"] = "artists,albums",
                ["include[library-songs]"] = "catalog",
                ["offset"] = offset.ToString(System.Globalization.CultureInfo.InvariantCulture),
                ["limit"] = "100",
            }, user: parsed.Library, cancellationToken).ConfigureAwait(false);
            if (reply.Status == 404)
                return new() { ["header"] = null, ["contextUri"] = uri, ["tracks"] = new List<Dictionary<string, object?>>(), ["offset"] = offset, ["total"] = offset };
            if (!reply.Ok) return Error("Apple Music could not load this page.");
            var list = AppleMusicDtos.Tracks(reply.DataList());
            await RateAsync(list, cancellationToken).ConfigureAwait(false);
            return new()
            {
                ["header"] = null,
                ["contextUri"] = uri,
                ["tracks"] = list,
                ["offset"] = offset,
                ["total"] = PageOf(list.Count, reply.Next is not null, offset),
            };
        }
        var parameters = new Dictionary<string, string>
        {
            ["include[songs]"] = "artists,albums",
            ["include[library-songs]"] = "catalog",
            ["include"] = parsed.Library ? "tracks,catalog" : "tracks,artists",
        };
        var mineTask = SignedIn && !parsed.Library ? PersonalAsync(parsed.Type, parsed.Id, cancellationToken) : null;
        long playRevision;
        lock (_gate)
        {
            if (parsed.Library) ForgetPlayPageLocked();
            playRevision = _playRevision;
        }
        var replyMain = await GetAsync(basePath, parameters, user: parsed.Library, cancellationToken).ConfigureAwait(false);
        if (!replyMain.Ok) return Error("Apple Music could not load this page.");
        var resource = replyMain.DataList().FirstOrDefault();
        if (resource.ValueKind != JsonValueKind.Object) return Error("This page was not found.");
        var header = AppleMusicDtos.Header(resource, wide: false);
        var attrs = resource.TryGetProperty("attributes", out var foundAttrs) ? foundAttrs : default;
        var trackResources = AppleMusicDtos.Rel(resource, "tracks");
        var tracksNext = resource.TryGetProperty("relationships", out var rels) && rels.ValueKind == JsonValueKind.Object
            && rels.TryGetProperty("tracks", out var tracksRel) && tracksRel.ValueKind == JsonValueKind.Object
            && tracksRel.TryGetProperty("next", out var nextEl) && nextEl.ValueKind == JsonValueKind.String;
        var fallbackImage = (header["image"] as string ?? "").Replace("544x544", "240x240");
        var listTracks = AppleMusicDtos.Tracks(trackResources, fallbackImage,
            kind == "album" ? (uri, header["title"] as string ?? "") : null);
        var sections = new List<Dictionary<string, object?>>();
        if (kind == "album")
        {
            var byArtist = AppleMusicDtos.Rel(resource, "artists").FirstOrDefault();
            if (byArtist.ValueKind == JsonValueKind.Object)
            {
                var artistName = byArtist.TryGetProperty("attributes", out var aa) && aa.ValueKind == JsonValueKind.Object
                    && aa.TryGetProperty("name", out var an) && an.ValueKind == JsonValueKind.String ? an.GetString() ?? "" : "";
                header["artists"] = new List<Dictionary<string, object?>>
                {
                    new() { ["uri"] = "am:" + Text(byArtist, "type") + ":" + Text(byArtist, "id"), ["name"] = AppleMusicDtos.Text(JsonString(artistName), 120) },
                };
            }
            var count = attrs.ValueKind == JsonValueKind.Object && attrs.TryGetProperty("trackCount", out var trackCount) && trackCount.ValueKind == JsonValueKind.Number ? trackCount.GetInt64() : listTracks.Count;
            var length = listTracks.Sum(track => track["durationMs"] is long ms ? ms : 0);
            var facts = new List<string>();
            if (attrs.ValueKind == JsonValueKind.Object)
            {
                if (attrs.TryGetProperty("releaseDate", out var released) && released.ValueKind == JsonValueKind.String && AppleMusicDtos.DateText(released.GetString()) is { Length: > 0 } releasedText) facts.Add(releasedText);
                facts.Add(count + (count == 1 ? " song" : " songs") + (length > 0 ? ", " + AppleMusicDtos.Minutes(length) : ""));
                if (Text(attrs, "recordLabel") is { Length: > 0 } label) facts.Add(AppleMusicDtos.Text(JsonString(label), 160));
                if (Text(attrs, "copyright") is { Length: > 0 } copyright) facts.Add(AppleMusicDtos.Text(JsonString(copyright), 200));
            }
            header["facts"] = facts;
            var catalogId = parsed.Library ? AppleMusicDtos.CatalogOf(resource) is { } twin && twin.TryGetProperty("id", out var tid) && tid.ValueKind == JsonValueKind.String ? tid.GetString() ?? "" : "" : parsed.Id;
            if (catalogId.Length > 0)
            {
                var extra = await GetAsync($"catalog/{Uri.EscapeDataString(storefront)}/albums/{Uri.EscapeDataString(catalogId)}", new Dictionary<string, string>
                {
                    ["views"] = "more-by-artist,other-versions,you-might-also-like",
                    ["omit[resource]"] = "autos",
                }, user: false, cancellationToken).ConfigureAwait(false);
                if (extra.Ok)
                {
                    var views = extra.DataList().FirstOrDefault();
                    if (views.ValueKind == JsonValueKind.Object && views.TryGetProperty("views", out var viewMap) && viewMap.ValueKind == JsonValueKind.Object)
                    {
                        var byName = header["artists"] is List<Dictionary<string, object?>> headerArtists && headerArtists.Count > 0
                            ? "More by " + (headerArtists[0]["name"] as string ?? "") : "More by this artist";
                        foreach (var (viewName, title) in new[] { ("more-by-artist", byName), ("other-versions", "Other versions"), ("you-might-also-like", "You might also like") })
                        {
                            if (viewMap.TryGetProperty(viewName, out var view) && view.ValueKind == JsonValueKind.Object
                                && view.TryGetProperty("data", out var rows) && rows.ValueKind == JsonValueKind.Array
                                && AppleMusicDtos.Shelf(title, rows.EnumerateArray()) is { } shelf)
                                sections.Add(shelf);
                        }
                    }
                }
            }
        }
        else if (kind == "playlist")
        {
            var facts = new List<string>();
            if (attrs.ValueKind == JsonValueKind.Object)
            {
                if (attrs.TryGetProperty("lastModifiedDate", out var updated) && updated.ValueKind == JsonValueKind.String && AppleMusicDtos.DateText(updated.GetString()) is { Length: > 0 } updatedText)
                    facts.Add("Updated " + updatedText);
                var songs = attrs.TryGetProperty("trackCount", out var trackCount) && trackCount.ValueKind == JsonValueKind.Number ? trackCount.GetInt64() : listTracks.Count;
                if (songs > 0) facts.Add(songs + (songs == 1 ? " song" : " songs"));
            }
            header["facts"] = facts;
        }
        header["editable"] = parsed.Type == "library-playlists" && attrs.ValueKind == JsonValueKind.Object
            && attrs.TryGetProperty("canEdit", out var canEdit) && canEdit.ValueKind == JsonValueKind.True;
        var trackCountTotal = attrs.ValueKind == JsonValueKind.Object && attrs.TryGetProperty("trackCount", out var tc) && tc.ValueKind == JsonValueKind.Number ? tc.GetInt64() : 0;
        var total = Math.Max(trackCountTotal, PageOf(listTracks.Count, tracksNext, 0));
        if (parsed.Library && !tracksNext && trackResources.Count is > 0 and <= 100 && trackCountTotal <= trackResources.Count &&
            trackResources.All(t => t.ValueKind == JsonValueKind.Object && t.TryGetProperty("attributes", out var a) &&
                a.ValueKind == JsonValueKind.Object && a.TryGetProperty("playParams", out var pp) && pp.ValueKind == JsonValueKind.Object))
        {
            lock (_gate)
            {
                if (_playRevision == playRevision && _accountHash is not null)
                    _playPage = new(parsed, DateTimeOffset.UtcNow, trackResources);
            }
        }
        var output = new Dictionary<string, object?>
        {
            ["header"] = header,
            ["contextUri"] = uri,
            ["tracks"] = listTracks,
            ["offset"] = 0,
            ["total"] = total,
            ["sections"] = sections,
        };
        if (RateLater(uri, listTracks)) output["rating"] = "pending";
        var mine = mineTask is not null ? await mineTask.ConfigureAwait(false) : null;
        header["saved"] = parsed.Library || (mine?.InLibrary ?? false);
        return output;
    }

    private async Task<bool> LibraryToggleAsync(AppleMusicDtos.ParsedUri parsed, bool on, CancellationToken cancellationToken)
    {
        InvalidateLibrarySongs();
        if (on)
        {
            if (parsed.Library) return true;
            var added = await SendAsync(HttpMethod.Post, "me/library",
                new Dictionary<string, string> { ["representation"] = "ids", [$"ids[{parsed.Type}]"] = parsed.Id }, null, cancellationToken).ConfigureAwait(false);
            if (added) InvalidatePersonal("am:" + parsed.Type + ":" + parsed.Id);
            return added;
        }
        var libraryId = parsed.Library ? parsed.Id : (await PersonalAsync(parsed.Type, parsed.Id, cancellationToken).ConfigureAwait(false)).LibraryId;
        if (libraryId.Length == 0) return false;
        var type = parsed.Type.Replace("library-", "", StringComparison.Ordinal);
        var removed = await SendAsync(HttpMethod.Delete, $"me/library/{type}/{Uri.EscapeDataString(libraryId)}", null, null, cancellationToken).ConfigureAwait(false);
        if (removed) InvalidatePersonal("am:" + parsed.Type + ":" + parsed.Id);
        return removed;
    }

    internal async Task<bool> WriteAsync(string action, string? uri, string? context, bool? on, string? uid, string? text, CancellationToken cancellationToken)
    {
        if (!SignedIn || uri is null && action is not ("createPlaylist")) return false;
        lock (_gate) ForgetPlayPageLocked();
        var parsed = AppleMusicDtos.Parse(uri);
        switch (action)
        {
            case "like":
            {
                if (parsed is null) return false;
                if (parsed.Type.EndsWith("albums", StringComparison.Ordinal))
                    return await LibraryToggleAsync(parsed, on == true, cancellationToken).ConfigureAwait(false);
                var query = new Dictionary<string, string> { [$"ids[{parsed.Type}]"] = parsed.Id };
                var ok = await SendAsync(on == true ? HttpMethod.Post : HttpMethod.Delete, "me/favorites", query, null, cancellationToken).ConfigureAwait(false);
                if (ok && uri is not null) NoteFavorite(uri, on == true);
                return ok;
            }
            case "suggestLess":
            {
                if (parsed is null) return false;
                var path = $"me/ratings/{parsed.Type}/{Uri.EscapeDataString(parsed.Id)}";
                if (on == true)
                {
                    var less = await SendAsync(HttpMethod.Put, path, null, Json(new { attributes = new { value = -1 }, type = "rating" }), cancellationToken).ConfigureAwait(false);
                    if (less && uri is not null) NoteFavorite(uri, false);
                    return less;
                }
                return await SendAsync(HttpMethod.Delete, path, null, null, cancellationToken).ConfigureAwait(false);
            }
            case "library":
                return parsed is not null && await LibraryToggleAsync(parsed, on == true, cancellationToken).ConfigureAwait(false);
            case "addToPlaylist":
            {
                var list = AppleMusicDtos.Parse(context);
                if (parsed is null || !parsed.Type.EndsWith("songs", StringComparison.Ordinal) || list is not { Type: "library-playlists" }) return false;
                return await SendAsync(HttpMethod.Post, $"me/library/playlists/{Uri.EscapeDataString(list.Id)}/tracks",
                    new Dictionary<string, string> { ["representation"] = "resources" },
                    Json(new { data = new[] { new { id = parsed.Id, type = parsed.Type } } }), cancellationToken).ConfigureAwait(false);
            }
            case "removeFromPlaylist":
            {
                var list = AppleMusicDtos.Parse(context);
                if (list is not { Type: "library-playlists" } || string.IsNullOrEmpty(uid)) return false;
                return await SendAsync(HttpMethod.Delete, $"me/library/playlists/{Uri.EscapeDataString(list.Id)}/tracks",
                    new Dictionary<string, string> { ["ids[library-songs]"] = uid, ["mode"] = "all" }, null, cancellationToken).ConfigureAwait(false);
            }
            case "createPlaylist":
            {
                JsonElement bodyDoc;
                try { using var doc = JsonDocument.Parse(text ?? "{}"); bodyDoc = doc.RootElement.Clone(); }
                catch (JsonException) { return false; }
                var name = bodyDoc.ValueKind == JsonValueKind.Object && bodyDoc.TryGetProperty("name", out var n) && n.ValueKind == JsonValueKind.String ? n.GetString() ?? "" : "";
                var description = bodyDoc.ValueKind == JsonValueKind.Object && bodyDoc.TryGetProperty("description", out var d) && d.ValueKind == JsonValueKind.String ? d.GetString() ?? "" : "";
                name = AppleMusicDtos.Text(JsonString(name), 200).Trim();
                if (name.Length == 0) return false;
                object payload;
                if (parsed is not null && parsed.Type.EndsWith("songs", StringComparison.Ordinal))
                    payload = new { attributes = new { name, description = AppleMusicDtos.Text(JsonString(description), 1000) }, relationships = new { tracks = new { data = new[] { new { id = parsed.Id, type = parsed.Type } } } } };
                else
                    payload = new { attributes = new { name, description = AppleMusicDtos.Text(JsonString(description), 1000) } };
                return await SendAsync(HttpMethod.Post, "me/library/playlists", null, Json(payload), cancellationToken).ConfigureAwait(false);
            }
            case "editPlaylist":
            {
                var list = AppleMusicDtos.Parse(context);
                if (list is not { Type: "library-playlists" }) return false;
                JsonElement bodyDoc;
                try { using var doc = JsonDocument.Parse(text ?? "{}"); bodyDoc = doc.RootElement.Clone(); }
                catch (JsonException) { return false; }
                var name = bodyDoc.ValueKind == JsonValueKind.Object && bodyDoc.TryGetProperty("name", out var n) && n.ValueKind == JsonValueKind.String ? n.GetString() ?? "" : "";
                var description = bodyDoc.ValueKind == JsonValueKind.Object && bodyDoc.TryGetProperty("description", out var d) && d.ValueKind == JsonValueKind.String ? d.GetString() ?? "" : "";
                name = AppleMusicDtos.Text(JsonString(name), 200).Trim();
                if (name.Length == 0) return false;
                return await SendAsync(HttpMethod.Patch, $"me/library/playlists/{Uri.EscapeDataString(list.Id)}", null,
                    Json(new { attributes = new { name, description = AppleMusicDtos.Text(JsonString(description), 1000) } }), cancellationToken).ConfigureAwait(false);
            }
            case "deletePlaylist":
            {
                var list = AppleMusicDtos.Parse(context);
                return list is { Type: "library-playlists" }
                    && await SendAsync(HttpMethod.Delete, $"me/library/playlists/{Uri.EscapeDataString(list.Id)}", null, null, cancellationToken).ConfigureAwait(false);
            }
            case "movePlaylistTrack":
            {
                var list = AppleMusicDtos.Parse(context);
                if (list is not { Type: "library-playlists" } || string.IsNullOrEmpty(uid)) return false;
                JsonElement bodyDoc;
                try { using var doc = JsonDocument.Parse(text ?? "{}"); bodyDoc = doc.RootElement.Clone(); }
                catch (JsonException) { return false; }
                var from = bodyDoc.ValueKind == JsonValueKind.Object && bodyDoc.TryGetProperty("from", out var f) && f.ValueKind == JsonValueKind.Number ? f.GetInt32() : -1;
                var to = bodyDoc.ValueKind == JsonValueKind.Object && bodyDoc.TryGetProperty("to", out var t) && t.ValueKind == JsonValueKind.Number ? t.GetInt32() : -1;
                if (from < 0 || to < 0) return false;
                var ids = await PlaylistTrackIdsAsync(list.Id, cancellationToken).ConfigureAwait(false);
                if (ids is null || from >= ids.Count || ids[from].Id != uid || to >= ids.Count) return false;
                var moved = ids[from];
                ids.RemoveAt(from);
                ids.Insert(to, moved);
                return await SendAsync(HttpMethod.Put, $"me/library/playlists/{Uri.EscapeDataString(list.Id)}/tracks", null,
                    Json(new { data = ids.Select(item => new { id = item.Id, type = item.Type }).ToArray() }), cancellationToken).ConfigureAwait(false);
            }
            default:
                return false;
        }
    }

    private sealed record PlaylistTrackRef(string Id, string Type);

    private async Task<List<PlaylistTrackRef>?> PlaylistTrackIdsAsync(string playlistId, CancellationToken cancellationToken)
    {
        var ids = new List<PlaylistTrackRef>();
        long? total = null;
        for (var offset = 0; ; offset += 100)
        {
            var reply = await GetAsync($"me/library/playlists/{Uri.EscapeDataString(playlistId)}/tracks",
                new Dictionary<string, string> { ["limit"] = "100", ["offset"] = offset.ToString(System.Globalization.CultureInfo.InvariantCulture) },
                user: true, cancellationToken).ConfigureAwait(false);
            if (!reply.Ok) return null;
            total ??= reply.MetaTotal;
            foreach (var resource in reply.DataList())
            {
                if (resource.ValueKind != JsonValueKind.Object) return null;
                var trackId = Text(resource, "id");
                var trackType = Text(resource, "type");
                if (trackId.Length == 0 || trackType.Length == 0) return null;
                ids.Add(new(trackId, trackType));
            }
            if (reply.Next is null) break;
            if (offset >= 5000) return null;
        }
        return total is { } expected && ids.Count != expected ? null : ids;
    }
}
