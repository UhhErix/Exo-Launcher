using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using ExoLauncher.Adapters;

namespace ExoLauncher.Services.SteamSignIn;

/// <summary>The account's saved tokens, as the library calls need them. Never sent to the UI.</summary>
internal sealed record SteamAccountTokens(string AccountName, ulong SteamId, string RefreshToken, string AccessToken, long AccessExpiresAt, long Generation = 0, Guid LibrarySession = default);

/// <summary>Where the saved tokens live: DPAPI-wrapped on this PC (<see cref="StoreSecretVault"/>), or memory in tests.</summary>
internal interface ISteamTokenVault
{
    string? Read();

    /// <summary>Stores the JSON, or clears it when <paramref name="json"/> is null.</summary>
    bool Write(string? json);
}

internal sealed class StoreSecretVault : ISteamTokenVault
{
    internal const string FileName = "steam-account.bin";

    private static byte[]? _lastBlobHash;
    private static Guid _lastIdentity;

    internal static Guid? Identity() => StoreSecretStore.ReadProtectedIdentity(FileName, static blob =>
    {
        var hash = SHA256.HashData(blob);
        if (hash.AsSpan().SequenceEqual(_lastBlobHash)) return _lastIdentity;
        var clear = ExoDpapi.Unprotect(blob);
        try
        {
            var legacySession = new Guid(hash.AsSpan(0, 16));
            var session = SteamSignInService.ReadSession(clear, legacySession);
            if (session is not { } id) return null;
            _lastIdentity = id;
            _lastBlobHash = hash;
            return id;
        }
        finally { CryptographicOperations.ZeroMemory(clear); }
    });

    public string? Read() => StoreSecretStore.TryRead(FileName, static text => text);

    public bool Write(string? json) => StoreSecretStore.Save(FileName, json, static text => text);
}

/// <summary>
/// Reads the account's Steam library without a Web API key. QR and password sign-in both save only the refresh
/// and access tokens (<see cref="StoreSecretVault"/>). The password is encrypted for Steam and never logged or stored.
/// Access is renewed with the refresh token before it expires.
/// </summary>
internal sealed class SteamSignInService(SteamWebApi api, ISteamTokenVault vault, Func<DateTimeOffset> clock, byte[] machineId, string deviceName,
    Action? accountChanged = null)
{
    /// <summary>Renew the access token this long before Steam says it ends.</summary>
    internal static readonly TimeSpan RenewWithin = TimeSpan.FromMinutes(10);

    private readonly SemaphoreSlim _renew = new(1, 1);
    private readonly object _gate = new();
    private Attempt? _attempt;
    private long _credentials;

    internal sealed class Client(Func<bool> active)
    {
        private ulong _last;

        internal bool Accept(ulong order)
        {
            if (order <= _last || !active()) return false;
            _last = order;
            return true;
        }

        internal bool Current(ulong order) => _last == order && active();
    }

    internal readonly record struct Request(Client? Source, ulong Order)
    {
        internal bool Accept() => Source?.Accept(Order) ?? true;
        internal bool Current => Source?.Current(Order) ?? true;
    }

    private sealed class Attempt(Client? source)
    {
        internal Client? Source { get; } = source;
        internal PendingSignIn? Pending { get; set; }
    }

    /// <summary>One sign-in in progress. Kept in memory only; a sign-in that ends or is cancelled drops it.</summary>
    private sealed record PendingSignIn(ulong ClientId, byte[] RequestId, ulong SteamId, string AccountName, float Interval, SteamGuardKind? Awaiting);

    /// <summary>What the UI shows next. <c>State</c> is one of waiting, guard, approve, done, expired, failed.</summary>
    internal sealed record SignInStep(string State, string? ChallengeUrl = null, string? Guard = null, string? AccountName = null, string? Message = null, int IntervalSeconds = 5);

    internal sealed record AccountState(bool SignedIn, string? AccountName, ulong SteamId);

    internal AccountState State()
    {
        var tokens = Saved();
        return tokens is null ? new AccountState(false, null, 0) : new AccountState(true, tokens.AccountName, tokens.SteamId);
    }

    internal async Task<SignInStep> BeginQrAsync(CancellationToken ct, Request request = default)
    {
        var attempt = Begin(request, ct);
        if (attempt is null) return Superseded();
        var start = await api.BeginQrAsync(deviceName, machineId, ct).ConfigureAwait(false);
        lock (_gate)
        {
            ct.ThrowIfCancellationRequested();
            if (!ReferenceEquals(_attempt, attempt) || !request.Current) return Superseded();
            if (start.ClientId == 0 || start.RequestId.Length == 0 || !SteamChallenge(start.ChallengeUrl))
            {
                _attempt = null;
                return Failed("Steam couldn’t provide a sign-in code. Try again.");
            }
            attempt.Pending = new PendingSignIn(start.ClientId, start.RequestId, 0, "", start.Interval, null);
            return new SignInStep("waiting", ChallengeUrl: start.ChallengeUrl, IntervalSeconds: Seconds(start.Interval));
        }
    }

    /// <summary>Asks Steam whether the pending sign-in was approved (by QR scan or a phone approval).</summary>
    internal async Task<SignInStep> PollAsync(CancellationToken ct, Request request = default)
    {
        var pending = Pending(request, ct);
        if (pending is null) return Failed("No sign-in is running.");
        if (pending.Awaiting is SteamGuardKind.DeviceCode or SteamGuardKind.EmailCode)
            return Failed("Enter the Steam Guard code.");
        SteamAuthMessages.PollAnswer answer;
        try
        {
            answer = await api.PollAsync(pending.ClientId, pending.RequestId, ct).ConfigureAwait(false);
        }
        catch (SteamAuthException ex) when (ex.EResult is 9 or 26 or 27)
        {
            lock (_gate)
            {
                if (!CurrentLocked(request, pending, ct)) return Superseded();
                _attempt = null;
                return new SignInStep("expired", Message: ex.Message);
            }
        }

        lock (_gate)
        {
            if (!CurrentLocked(request, pending, ct)) return Superseded();
            if (answer.RefreshToken.Length == 0)
            {
                var challenge = answer.NewChallengeUrl.Length > 0 ? answer.NewChallengeUrl : null;
                if (challenge is not null && !SteamChallenge(challenge))
                {
                    _attempt = null;
                    return Failed("Steam couldn’t refresh the sign-in code. Try again.");
                }
                var clientId = answer.NewClientId != 0 ? answer.NewClientId : pending.ClientId;
                _attempt!.Pending = pending with { ClientId = clientId };
                return new SignInStep("waiting", ChallengeUrl: challenge, IntervalSeconds: Seconds(pending.Interval));
            }
        }

        if (!SteamTokenClaims.TryRead(answer.RefreshToken, out var refresh) ||
            (pending.SteamId != 0 && pending.SteamId != refresh.SteamId))
            return RejectTokens(request, pending, ct);
        var access = answer.AccessToken.Length > 0
            ? answer.AccessToken
            : await api.GenerateAccessTokenAsync(answer.RefreshToken, refresh.SteamId, ct).ConfigureAwait(false);
        if (!ValidAccess(access, refresh.SteamId, out var claims)) return RejectTokens(request, pending, ct);
        var name = answer.AccountName.Length > 0 ? answer.AccountName : pending.AccountName;
        lock (_gate)
        {
            if (!CurrentLocked(request, pending, ct)) return Superseded();
            _attempt = null;
            if (!SaveLocked(new SteamAccountTokens(name, refresh.SteamId, answer.RefreshToken, access, claims.ExpiresAt, LibrarySession: Guid.NewGuid())))
                return Failed("Couldn’t save the Steam sign-in on this PC. Try again.");
            _credentials++;
        }
        NotifyAccountChanged();
        return new SignInStep("done", AccountName: name);
    }

    /// <summary>The account name and password sign-in. The password is encrypted for Steam here and dropped.</summary>
    internal async Task<SignInStep> BeginPasswordAsync(string accountName, string password, CancellationToken ct, Request request = default)
    {
        var attempt = Begin(request, ct);
        if (attempt is null) return Superseded();
        var account = accountName.Trim();
        if (account.Length == 0 || password.Length == 0) return Failed("Enter your Steam account name and password.");
        var key = await api.RsaKeyAsync(account, ct).ConfigureAwait(false);
        ct.ThrowIfCancellationRequested();
        lock (_gate)
            if (!ReferenceEquals(_attempt, attempt) || !request.Current) return Superseded();
        var encrypted = SteamPasswordCrypto.Encrypt(key.Modulus, key.Exponent, password);
        var start = await api.BeginCredentialsAsync(deviceName, account, encrypted, key.Timestamp, machineId, "", ct).ConfigureAwait(false);
        var awaiting = start.Confirmations.Select(c => c.Kind).FirstOrDefault(k => k is SteamGuardKind.DeviceCode or SteamGuardKind.EmailCode or SteamGuardKind.DeviceConfirmation);
        lock (_gate)
        {
            ct.ThrowIfCancellationRequested();
            if (!ReferenceEquals(_attempt, attempt) || !request.Current) return Superseded();
            if (start.ClientId == 0 || start.RequestId.Length == 0 || start.SteamId == 0)
            {
                _attempt = null;
                return Failed("Steam couldn’t confirm this account. Sign in again.");
            }
            attempt.Pending = new PendingSignIn(start.ClientId, start.RequestId, start.SteamId, account, start.Interval, awaiting == 0 ? null : awaiting);
        }
        return awaiting switch
        {
            SteamGuardKind.DeviceCode or SteamGuardKind.EmailCode => new SignInStep("guard", Guard: awaiting.ToString(), AccountName: account, IntervalSeconds: Seconds(start.Interval)),
            SteamGuardKind.DeviceConfirmation => new SignInStep("approve", AccountName: account, IntervalSeconds: Seconds(start.Interval)),
            _ => new SignInStep("waiting", AccountName: account, IntervalSeconds: Seconds(start.Interval)),
        };
    }

    /// <summary>Sends the Steam Guard code the user typed for the pending password sign-in.</summary>
    internal async Task<SignInStep> SubmitGuardAsync(string code, CancellationToken ct, Request request = default)
    {
        var pending = Pending(request, ct);
        if (pending is null || pending.Awaiting is not (SteamGuardKind.DeviceCode or SteamGuardKind.EmailCode))
            return Failed("No Steam Guard code is needed right now.");
        if (code.Trim().Length == 0) return Failed("Enter the Steam Guard code.");
        await api.SubmitGuardCodeAsync(pending.ClientId, pending.SteamId, code, pending.Awaiting.Value, ct).ConfigureAwait(false);
        lock (_gate)
        {
            if (!CurrentLocked(request, pending, ct)) return Superseded();
            _attempt!.Pending = pending with { Awaiting = null };
        }
        return new SignInStep("waiting", AccountName: pending.AccountName, IntervalSeconds: Seconds(pending.Interval));
    }

    internal bool Cancel(Request request = default)
    {
        lock (_gate)
        {
            if (!request.Accept()) return false;
            if (ReferenceEquals(_attempt?.Source, request.Source)) _attempt = null;
            return true;
        }
    }

    internal void Retire(Client client)
    {
        lock (_gate)
            if (ReferenceEquals(_attempt?.Source, client)) _attempt = null;
    }

    /// <summary>Forgets the tokens here and asks Steam to end the saved sign-in. Local removal happens even when Steam can't be reached.</summary>
    internal async Task<bool> SignOutAsync(CancellationToken ct, Request request = default)
    {
        SteamAccountTokens? saved;
        bool cleared, inactive;
        lock (_gate)
        {
            ct.ThrowIfCancellationRequested();
            if (!request.Accept()) return false;
            _attempt = null;
            saved = Saved();
            cleared = ClearLocked(out inactive);
        }
        if (inactive) NotifyAccountChanged();
        if (saved is not null)
        {
            try { await api.RevokeAsync(saved.RefreshToken, saved.AccessToken, ct).ConfigureAwait(false); }
            catch (Exception ex) when (ex is HttpRequestException or OperationCanceledException or SteamAuthException)
            {
                AppLog.Debug("Steam sign-out was not confirmed: " + ex.GetType().Name);
            }
        }
        return cleared;
    }

    /// <summary>The saved sign-in with a fresh access token, or null when none is saved or Steam no longer accepts it (then the tokens are cleared).</summary>
    internal async Task<SteamAccountTokens?> FreshTokensAsync(CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        var initial = Saved();
        if (initial is null || initial.AccessExpiresAt > clock().Add(RenewWithin).ToUnixTimeSeconds()) return initial;
        await _renew.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            var saved = Saved();
            if (saved is null || saved.Generation != initial.Generation || saved.LibrarySession != initial.LibrarySession ||
                saved.RefreshToken != initial.RefreshToken) return null;
            if (saved.AccessExpiresAt > clock().Add(RenewWithin).ToUnixTimeSeconds()) return saved;
            string access;
            try { access = await api.GenerateAccessTokenAsync(saved.RefreshToken, saved.SteamId, ct).ConfigureAwait(false); }
            catch (SteamAuthException ex) when (ex.EResult is 0 or 9 or 26 or 27)
            {
                // A missing session or unreadable response is not proof of revocation.
                var inactive = false;
                lock (_gate)
                {
                    ct.ThrowIfCancellationRequested();
                    if (ex.EResult is 26 or 27 && Saved() == saved)
                        ClearLocked(out inactive);
                }
                if (inactive) NotifyAccountChanged();
                return null;
            }
            if (!ValidAccess(access, saved.SteamId, out var claims)) return null;
            var renewed = saved with { AccessToken = access, AccessExpiresAt = claims.ExpiresAt };
            lock (_gate)
            {
                ct.ThrowIfCancellationRequested();
                if (Saved() != saved) return null;
                SaveLocked(renewed);
                return renewed;
            }
        }
        finally
        {
            _renew.Release();
        }
    }

    private bool ClearLocked(out bool inactive)
    {
        _credentials++;
        var deleted = vault.Write(null);
        // A pending deletion already hides the saved account, even while another process holds the file.
        inactive = deleted || Saved() is null;
        return deleted;
    }

    private void NotifyAccountChanged()
    {
        SteamCommunityGames.InvalidateOwnedGames(signInChanged: true);
        if (accountChanged is not null) BackgroundGuard.Run(accountChanged);
    }

    internal bool IsCurrent(SteamAccountTokens tokens)
    {
        lock (_gate) return tokens.Generation == _credentials &&
            (vault is not StoreSecretVault || StoreSecretVault.Identity() == tokens.LibrarySession);
    }

    /// <summary>
    /// The owned games and the account's Steam Family shares, with Exo's own Steam sign-in; null without one for
    /// <paramref name="steamId"/>.
    /// </summary>
    internal async Task<(SteamCommunityGames.OwnedGamesResult Owned, SteamFamilyLibrary.Shares? Family)?> LibraryAsync(ulong steamId, CancellationToken ct)
    {
        var tokens = await FreshTokensAsync(ct).ConfigureAwait(false);
        if (tokens is null || tokens.SteamId != steamId) return null;
        var library = await LibraryWithTokenAsync(api, tokens.AccessToken, steamId, ct).ConfigureAwait(false);
        return IsCurrent(tokens) ? library : null;
    }

    /// <summary>
    /// The owned games and the Family shares with any access token for <paramref name="steamId"/> (Exo's sign-in, or
    /// the Steam website's). Family: <see cref="SteamFamilyLibrary.Shares.None"/> in no family (it clears what was
    /// remembered); null when Steam did not answer (what was remembered stands).
    /// </summary>
    internal static async Task<(SteamCommunityGames.OwnedGamesResult Owned, SteamFamilyLibrary.Shares? Family)> LibraryWithTokenAsync(
        SteamWebApi api, string accessToken, ulong steamId, CancellationToken ct)
    {
        var ownedTask = api.OwnedGamesAsync(accessToken, steamId, ct);
        var group = await api.FamilyGroupAsync(accessToken, steamId, ct).ConfigureAwait(false);
        SteamFamilyLibrary.Shares? family = group switch
        {
            null => null,
            0 => SteamFamilyLibrary.Shares.None,
            _ => await api.FamilySharedAppsAsync(accessToken, group.Value, steamId, ct).ConfigureAwait(false) is { } apps
                ? new SteamFamilyLibrary.Shares(group.Value, apps)
                : null,
        };
        return (await ownedTask.ConfigureAwait(false), family);
    }

    private Attempt? Begin(Request request, CancellationToken ct)
    {
        lock (_gate)
        {
            ct.ThrowIfCancellationRequested();
            if (!request.Accept()) return null;
            return _attempt = new Attempt(request.Source);
        }
    }

    private PendingSignIn? Pending(Request request, CancellationToken ct)
    {
        lock (_gate)
        {
            ct.ThrowIfCancellationRequested();
            return request.Accept() && ReferenceEquals(_attempt?.Source, request.Source) ? _attempt?.Pending : null;
        }
    }

    private bool CurrentLocked(Request request, PendingSignIn pending, CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        return request.Current && ReferenceEquals(_attempt?.Pending, pending);
    }

    private SignInStep RejectTokens(Request request, PendingSignIn pending, CancellationToken ct)
    {
        lock (_gate)
        {
            if (!CurrentLocked(request, pending, ct)) return Superseded();
            _attempt = null;
            return Failed("Steam couldn’t confirm this account. Sign in again.");
        }
    }

    private bool ValidAccess(string token, ulong steamId, out SteamTokenClaims claims) =>
        SteamTokenClaims.TryRead(token, out claims) && claims.SteamId == steamId && claims.ExpiresAt > clock().ToUnixTimeSeconds();

    private static SignInStep Superseded() => Failed("This sign-in is no longer active.");

    private SteamAccountTokens? Saved()
    {
        lock (_gate)
        {
            var legacy = Guid.Empty;
            var json = vault is StoreSecretVault
                ? StoreSecretStore.TryReadWithIdentity(StoreSecretVault.FileName, out legacy)
                : vault.Read();
            if (string.IsNullOrWhiteSpace(json)) return null;
            try { return ParseTokens(JsonSerializer.Deserialize<SavedJson>(json), _credentials, legacy); }
            catch (JsonException) { return null; }
        }
    }

    internal static Guid? ReadSession(ReadOnlySpan<byte> json, Guid legacy)
    {
        try { return ParseTokens(JsonSerializer.Deserialize<SavedJson>(json), 0, legacy)?.LibrarySession; }
        catch (JsonException) { return null; }
    }

    private static SteamAccountTokens? ParseTokens(SavedJson? doc, long generation, Guid legacy)
    {
        if (doc is null || string.IsNullOrEmpty(doc.Refresh) || string.IsNullOrEmpty(doc.Access) || doc.LibrarySession == Guid.Empty)
            return null;
        if (!ulong.TryParse(doc.SteamId, NumberStyles.None, CultureInfo.InvariantCulture, out var steamId) ||
            !SteamTokenClaims.TryRead(doc.Refresh, out var refresh) || refresh.SteamId != steamId ||
            !SteamTokenClaims.TryRead(doc.Access, out var access) || access.SteamId != steamId) return null;
        return new SteamAccountTokens(doc.Account ?? "", steamId, doc.Refresh, doc.Access, access.ExpiresAt, generation,
            doc.LibrarySession ?? legacy);
    }

    private bool SaveLocked(SteamAccountTokens tokens)
    {
        var json = JsonSerializer.Serialize(new SavedJson(tokens.AccountName, tokens.SteamId.ToString(CultureInfo.InvariantCulture),
            tokens.RefreshToken, tokens.AccessToken, tokens.LibrarySession == Guid.Empty ? Guid.NewGuid() : tokens.LibrarySession));
        if (vault.Write(json)) return true;
        AppLog.Warn("Steam sign-in could not be saved on this PC.");
        return false;
    }

    private sealed record SavedJson(string? Account, string? SteamId, string? Refresh, string? Access, Guid? LibrarySession = null)
    {
        public SavedJson() : this(null, null, null, null) { }
    }

    private static SignInStep Failed(string message) => new("failed", Message: message);

    private static bool SteamChallenge(string url) =>
        url.Length <= 2048 && Uri.TryCreate(url, UriKind.Absolute, out var uri) &&
        uri.Scheme == Uri.UriSchemeHttps && uri.IsDefaultPort && uri.UserInfo.Length == 0 &&
        uri.IdnHost == "s.team" && uri.AbsolutePath.StartsWith("/q/", StringComparison.Ordinal);

    private static int Seconds(float interval) => interval is > 0 and <= 60 ? (int)Math.Ceiling(interval) : 5;

    /// <summary>The Steam sign-in's own machine id: stable for this PC and Windows user, so Steam sees one device.</summary>
    internal static byte[] MachineIdFor(string machineName, string userName) =>
        SHA256.HashData(Encoding.UTF8.GetBytes("exo-steam-device\0" + machineName + "\0" + userName)).AsSpan(0, 16).ToArray();
}

/// <summary>The claims Exo reads from a Steam token: the account's SteamID64 (<c>sub</c>) and when it ends (<c>exp</c>). Not verified; Steam is the one that accepts it.</summary>
internal readonly record struct SteamTokenClaims(ulong SteamId, long ExpiresAt)
{
    internal static bool TryRead(string jwt, out SteamTokenClaims claims)
    {
        try
        {
            claims = Parse(jwt);
            return claims.SteamId > SteamLoginUsers.SteamId64Base && claims.SteamId - SteamLoginUsers.SteamId64Base <= uint.MaxValue;
        }
        catch (Exception ex) when (ex is JsonException or FormatException)
        {
            claims = default;
            return false;
        }
    }

    internal static SteamTokenClaims Parse(string jwt)
    {
        var parts = jwt.Split('.');
        if (parts.Length != 3 || parts[1].Length > 65536) throw new FormatException("token");
        var payload = parts[1].Replace('-', '+').Replace('_', '/');
        payload = payload.PadRight(payload.Length + (4 - payload.Length % 4) % 4, '=');
        using var doc = JsonDocument.Parse(Convert.FromBase64String(payload));
        var root = doc.RootElement;
        if (root.ValueKind != JsonValueKind.Object) throw new FormatException("token");
        ulong? steamId = null;
        long? expires = null;
        foreach (var field in root.EnumerateObject())
        {
            if (field.NameEquals("sub"))
            {
                var sub = field.Value;
                if (steamId is not null || sub.ValueKind is not (JsonValueKind.String or JsonValueKind.Number) ||
                    !ulong.TryParse(sub.ToString(), NumberStyles.None, CultureInfo.InvariantCulture, out var id))
                    throw new FormatException("token");
                steamId = id;
            }
            if (field.NameEquals("exp"))
            {
                if (expires is not null || field.Value.ValueKind != JsonValueKind.Number || !field.Value.TryGetInt64(out var value))
                    throw new FormatException("token");
                expires = value;
            }
        }
        return new SteamTokenClaims(steamId ?? throw new FormatException("token"), expires ?? 0);
    }
}

/// <summary>The RSA step of Steam's password sign-in: PKCS#1 v1.5, as Steam's client does it (Irori auth.rs encrypt_password).</summary>
internal static class SteamPasswordCrypto
{
    internal static string Encrypt(string modulusHex, string exponentHex, string password)
    {
        var parameters = new RSAParameters
        {
            Modulus = Hex(modulusHex),
            Exponent = Hex(exponentHex),
        };
        using var rsa = RSA.Create(parameters);
        return Convert.ToBase64String(rsa.Encrypt(Encoding.UTF8.GetBytes(password), RSAEncryptionPadding.Pkcs1));
    }

    private static byte[] Hex(string text)
    {
        var clean = text.Trim();
        if (clean.Length % 2 == 1) clean = "0" + clean;
        return Convert.FromHexString(clean);
    }
}
