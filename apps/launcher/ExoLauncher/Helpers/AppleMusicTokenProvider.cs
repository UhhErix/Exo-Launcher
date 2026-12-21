using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace ExoLauncher.Helpers;

internal static class AppleMusicTokenProvider
{
    internal static readonly Uri Endpoint = new("https://covers.getexo.app/v1/apple-music/token");

    internal const string KeyFileVariable = "EXO_APPLE_MUSIC_KEY_FILE";

    internal const string KeyIdVariable = "EXO_APPLE_MUSIC_KEY_ID";

    internal const string TeamIdVariable = "EXO_APPLE_MUSIC_TEAM_ID";

    internal const string EngineVariable = "EXO_APPLE_MUSIC_ENGINE";

    internal const string DefaultTeamId = "J6QXGN78PM";
    internal const string DefaultKeyId = "AK42T47AQ7";

    internal static readonly TimeSpan TokenLifetime = TimeSpan.FromHours(6);
    internal static readonly TimeSpan SafetyMargin = TimeSpan.FromHours(1);
    private static readonly TimeSpan FailureBackoff = TimeSpan.FromMinutes(1);
    private static readonly TimeSpan LongestBackoff = TimeSpan.FromMinutes(15);

    private static readonly HttpClient Http = ExoHttp.Create(TimeSpan.FromSeconds(15));
    private static HttpClient _http = Http;
    internal static Func<DateTimeOffset> Clock = () => DateTimeOffset.UtcNow;
    private static readonly Lock Gate = new();
    private static (string Token, DateTimeOffset IssuedAt, DateTimeOffset ExpiresAt)? _cached;

    private static TimeSpan MarginFor(DateTimeOffset issuedAt, DateTimeOffset expiresAt)
    {
        var lifetime = expiresAt - issuedAt;
        if (lifetime <= TimeSpan.Zero) return TimeSpan.Zero;
        var third = TimeSpan.FromTicks(lifetime.Ticks / 3);
        return third < SafetyMargin ? third : SafetyMargin;
    }
    private static DateTimeOffset _retryAfter = DateTimeOffset.MinValue;
    private static Task<(string Token, DateTimeOffset ExpiresAt)?>? _flight;
    private static string? _lastSource;
    private static string? _lastFailureReason;
    private static string? _loggedSource;

    internal static string? LastSource { get { lock (Gate) return _lastSource; } }
    internal static string? LastFailureReason { get { lock (Gate) return _lastFailureReason; } }

    internal static bool LocalKeyArmed(string? keyFile)
    {
        if (string.IsNullOrWhiteSpace(keyFile)) return false;
        var path = keyFile.Trim();
        var root = Path.GetPathRoot(path);
        return root is { Length: 2 or 3 } && char.IsLetter(root[0]) && root[1] == ':' && (root.Length == 2 || root[2] is '\\' or '/') && Path.IsPathFullyQualified(path) && File.Exists(path);
    }

    internal static bool WebForced(string? engine) => string.Equals(engine?.Trim(), "web", StringComparison.OrdinalIgnoreCase);

    internal static async Task<string?> GetAsync(CancellationToken cancellationToken) =>
        (await GetWithExpiryAsync(cancellationToken).ConfigureAwait(false))?.Token;

    internal static async Task<string?> RefreshAsync(CancellationToken cancellationToken)
    {
        lock (Gate) _cached = null;
        return await GetAsync(cancellationToken).ConfigureAwait(false);
    }

    internal static async Task<(string Token, DateTimeOffset ExpiresAt)?> GetWithExpiryAsync(CancellationToken cancellationToken)
    {
        var now = Clock();
        Task<(string Token, DateTimeOffset ExpiresAt)?> flight;
        lock (Gate)
        {
            if (_cached is { } hit && hit.ExpiresAt - now > MarginFor(hit.IssuedAt, hit.ExpiresAt))
                return (hit.Token, hit.ExpiresAt);
            if (now < _retryAfter)
                return _cached is { } stale && stale.ExpiresAt > now ? (stale.Token, stale.ExpiresAt) : null;
            _flight ??= FetchAsync(now);
            flight = _flight;
        }
        try
        {
            var fetched = await flight.WaitAsync(cancellationToken).ConfigureAwait(false);
            return fetched ?? _cachedSnapshot();
        }
        finally
        {
            lock (Gate)
            {
                if (flight.IsCompleted && ReferenceEquals(_flight, flight)) _flight = null;
            }
        }
    }

    private static (string Token, DateTimeOffset ExpiresAt)? _cachedSnapshot()
    {
        lock (Gate) return _cached is { } hit && hit.ExpiresAt > Clock() ? (hit.Token, hit.ExpiresAt) : null;
    }

    private static void RecordSource(string source, string logMessage)
    {
        bool shouldLog;
        lock (Gate)
        {
            _lastSource = source;
            _lastFailureReason = null;
            shouldLog = _loggedSource != source;
            _loggedSource = source;
        }
        if (shouldLog) AppLog.Info(logMessage);
    }

    private static async Task<(string Token, DateTimeOffset ExpiresAt)?> FetchAsync(DateTimeOffset now)
    {
        var keyFile = Environment.GetEnvironmentVariable(KeyFileVariable);
        if (LocalKeyArmed(keyFile))
        {
            try
            {
                var pem = File.ReadAllText(keyFile!.Trim());
                var teamId = Environment.GetEnvironmentVariable(TeamIdVariable) is { Length: > 0 } teamValue ? teamValue : DefaultTeamId;
                var keyId = Environment.GetEnvironmentVariable(KeyIdVariable) is { Length: > 0 } keyValue ? keyValue : DefaultKeyId;
                var minted = MintLocalToken(pem, teamId, keyId, now);
                lock (Gate) _cached = (minted.Token, now, minted.ExpiresAt);
                RecordSource("local", $"Apple Music: developer token minted from local key ({KeyFileVariable}; lifetime {(int)TokenLifetime.TotalHours}h).");
                return minted;
            }
            catch (Exception ex)
            {
                var reason = $"local key ({KeyFileVariable}) could not mint a token ({ex.GetType().Name})";
                AppLog.Warn("Apple Music: " + reason + ".");
                NoteFailure(now, null, reason);
                return null;
            }
        }
        if (!string.IsNullOrWhiteSpace(keyFile))
            AppLog.Warn($"Apple Music: {KeyFileVariable} is set but the file is missing or not a full drive path; trying hosted token endpoint.");

        try
        {
            using var request = new HttpRequestMessage(HttpMethod.Get, Endpoint);
            request.Headers.TryAddWithoutValidation("x-exo-apple-music-token", "1");
            request.Headers.UserAgent.ParseAdd("ExoLauncher (Apple Music token)");
            using var reply = await _http.SendAsync(request, CancellationToken.None).ConfigureAwait(false);
            var body = reply.Content is null ? null : await ExoHttp.ReadBodyLimitedAsync(reply.Content, 8192, CancellationToken.None).ConfigureAwait(false);
            if (!reply.IsSuccessStatusCode)
            {
                var reason = $"hosted token endpoint ({Endpoint.Host}) returned HTTP {(int)reply.StatusCode}";
                AppLog.Warn("Apple Music: " + reason + ".");
                NoteFailure(now, reply.Headers.RetryAfter?.Delta, reason);
                return null;
            }
            if (body is null || ParseTokenReply(body) is not { } parsed)
            {
                var reason = $"hosted token endpoint ({Endpoint.Host}) returned an invalid token reply";
                AppLog.Warn("Apple Music: " + reason + ".");
                NoteFailure(now, reply.Headers.RetryAfter?.Delta, reason);
                return null;
            }
            lock (Gate) _cached = (parsed.Token, now, parsed.ExpiresAt);
            RecordSource("hosted", $"Apple Music: developer token fetched from hosted endpoint ({Endpoint.Host}).");
            return parsed;
        }
        catch (OperationCanceledException)
        {
            var reason = $"hosted token endpoint ({Endpoint.Host}) did not answer in time";
            AppLog.Warn("Apple Music: " + reason + ".");
            NoteFailure(now, null, reason);
            return null;
        }
        catch (Exception ex)
        {
            var reason = $"hosted token endpoint ({Endpoint.Host}) failed ({ex.GetType().Name})";
            AppLog.Warn("Apple Music: " + reason + ".");
            NoteFailure(now, null, reason);
            return null;
        }
    }

    private static void NoteFailure(DateTimeOffset now, TimeSpan? asked, string reason)
    {
        var length = asked is { } span && span > TimeSpan.Zero
            ? (span > LongestBackoff ? LongestBackoff : span)
            : FailureBackoff;
        lock (Gate)
        {
            _retryAfter = now + length;
            _lastFailureReason = reason;
        }
    }

    internal static void ResetForTests()
    {
        lock (Gate)
        {
            _cached = null;
            _retryAfter = DateTimeOffset.MinValue;
            _flight = null;
            _http = Http;
            _lastSource = null;
            _lastFailureReason = null;
            _loggedSource = null;
            Clock = () => DateTimeOffset.UtcNow;
        }
    }

    internal static void SetHttpForTests(HttpClient? http)
    {
        lock (Gate)
        {
            _http = http ?? Http;
            _cached = null;
            _retryAfter = DateTimeOffset.MinValue;
            _flight = null;
            _lastSource = null;
            _lastFailureReason = null;
            _loggedSource = null;
        }
    }

    internal static (string Token, DateTimeOffset ExpiresAt)? ParseTokenReply(string body)
    {
        try
        {
            using var doc = JsonDocument.Parse(body);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object ||
                !root.TryGetProperty("ok", out var ok) || ok.ValueKind != JsonValueKind.True ||
                !root.TryGetProperty("token", out var token) || token.ValueKind != JsonValueKind.String ||
                !root.TryGetProperty("expiresAt", out var expires) || expires.ValueKind != JsonValueKind.String)
                return null;
            var value = token.GetString();
            if (string.IsNullOrWhiteSpace(value) || value.Length > 4096) return null;
            var parts = value.Split('.');
            if (parts.Length != 3 || parts.Any(part => part.Length == 0 || part.Any(c => !(char.IsAsciiLetterOrDigit(c) || c is '-' or '_')))) return null;
            if (!DateTimeOffset.TryParse(expires.GetString(), System.Globalization.CultureInfo.InvariantCulture,
                    System.Globalization.DateTimeStyles.RoundtripKind, out var expiresAt))
                return null;
            var now = Clock();
            if (expiresAt <= now || expiresAt > now.AddHours(24)) return null;
            return (value, expiresAt);
        }
        catch (JsonException) { return null; }
    }

    internal static (string Token, DateTimeOffset ExpiresAt) MintLocalToken(string pem, string teamId, string keyId, DateTimeOffset now)
    {
        var iat = now.ToUnixTimeSeconds();
        var exp = iat + (long)TokenLifetime.TotalSeconds;
        var head = Base64Url(JsonSerializer.SerializeToUtf8Bytes(new { alg = "ES256", kid = keyId, typ = "JWT" }));
        var body = Base64Url(JsonSerializer.SerializeToUtf8Bytes(new { iss = teamId, iat, exp, origin = new[] { "https://music.exo.local" } }));
        var signingInput = head + "." + body;
        using var ecdsa = ECDsa.Create();
        ecdsa.ImportFromPem(pem);
        var signature = ecdsa.SignData(Encoding.ASCII.GetBytes(signingInput), HashAlgorithmName.SHA256);
        return (signingInput + "." + Base64Url(signature), DateTimeOffset.FromUnixTimeSeconds(exp));
    }

    private static string Base64Url(byte[] bytes) =>
        Convert.ToBase64String(bytes).TrimEnd('=').Replace('+', '-').Replace('/', '_');
}
