using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace ExoLauncher.Services.DiscordHost;

internal sealed record DiscordToken(string Access, string Refresh, long ExpiresAtMs);

internal interface IDiscordTokenStore
{
    DiscordToken? Read();
    void Save(DiscordToken token);
    void Clear();
}

internal sealed class DiscordTokenFile : IDiscordTokenStore
{
    internal const string FileName = "discord-voice.bin";
    private static readonly Lock Gate = new();

    private static string StorePath => Path.Combine(PathHelper.AppDataDir, FileName);

    public DiscordToken? Read()
    {
        lock (Gate)
        {
            try
            {
                if (!File.Exists(StorePath)) return null;
                var bytes = ExoDpapi.Unprotect(File.ReadAllBytes(StorePath));
                try
                {
                    using var doc = JsonDocument.Parse(bytes);
                    var root = doc.RootElement;
                    return DiscordIpc.Text(root, "access") is { Length: > 0 } access &&
                        root.TryGetProperty("expiresAtMs", out var expires) && expires.TryGetInt64(out var expiresAtMs)
                        ? new DiscordToken(access, DiscordIpc.Text(root, "refresh") ?? "", expiresAtMs)
                        : null;
                }
                finally { CryptographicOperations.ZeroMemory(bytes); }
            }
            catch (Exception ex)
            {
                AppLog.Warn("Discord link could not be read: " + ex.GetType().Name);
                return null;
            }
        }
    }

    public void Save(DiscordToken token)
    {
        lock (Gate)
        {
            var bytes = Encoding.UTF8.GetBytes(new JsonObject
            {
                ["access"] = token.Access,
                ["refresh"] = token.Refresh,
                ["expiresAtMs"] = token.ExpiresAtMs,
            }.ToJsonString());
            try
            {
                Directory.CreateDirectory(PathHelper.AppDataDir);
                var tmp = StorePath + ".tmp";
                File.WriteAllBytes(tmp, ExoDpapi.Protect(bytes));
                try { SecretFileAcl.RestrictToCurrentUser(tmp); }
                catch (Exception aclEx) { AppLog.Debug("Discord link ACL: " + aclEx.GetType().Name); }
                File.Move(tmp, StorePath, overwrite: true);
            }
            catch (Exception ex)
            {
                AppLog.Warn("Discord link could not be saved: " + ex.GetType().Name);
            }
            finally { CryptographicOperations.ZeroMemory(bytes); }
        }
    }

    public void Clear()
    {
        lock (Gate)
        {
            try { DeletionGate.DeleteFile(StorePath); }
            catch (Exception ex) { AppLog.Warn("Discord link could not be removed: " + ex.GetType().Name); }
        }
    }
}

internal sealed class DiscordVoiceLink : IAsyncDisposable
{
    internal const string ClientId = "1542953673951547412";
    internal const string RedirectUri = "http://127.0.0.1/callback";
    internal const string TokenUrl = "https://discord.com/api/v10/oauth2/token";
    private const string NotificationScope = "rpc.notifications.read";
    private static readonly string[] Scopes = ["rpc", "rpc.voice.read", "rpc.voice.write", NotificationScope];
    private static readonly string[] ChannelEvents = ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE", "SPEAKING_START", "SPEAKING_STOP"];
    private static readonly TimeSpan CommandTimeout = TimeSpan.FromSeconds(10);
    private static readonly TimeSpan ApprovalTimeout = TimeSpan.FromMinutes(3);
    private static readonly TimeSpan PollEvery = TimeSpan.FromSeconds(5);

    private readonly HttpClient _http;
    private readonly IDiscordTokenStore _tokens;
    private readonly string _pipePrefix;
    private readonly Func<long> _nowMs;
    private readonly Action<string> _log;
    private readonly SemaphoreSlim _gate = new(1, 1);
    private readonly Lock _stateGate = new();
    private readonly CancellationTokenSource _stop = new();
    private Task _poll = Task.CompletedTask;
    private DiscordIpc? _ipc;
    private DiscordVoiceState _state = DiscordVoiceState.Off;
    private readonly Dictionary<string, string> _guilds = new(StringComparer.Ordinal);
    private readonly DiscordNotifications _notifications = new();
    private bool _notificationsGranted;
    private int _linkPending;
    private string? _self;
    private DiscordCall? _call;
    private Timer? _speakingTimer;
    private bool _speakingPending;
    private string? _lastLog;

    internal event Action<DiscordVoiceState>? Changed;
    internal event Action<DiscordNotification>? Notification;

    internal DiscordVoiceLink(HttpClient http, IDiscordTokenStore tokens, string pipePrefix = DiscordIpc.PipePrefix, Func<long>? nowMs = null, Action<string>? log = null)
    {
        _http = http;
        _tokens = tokens;
        _log = log ?? AppLog.Info;
        _pipePrefix = pipePrefix;
        _nowMs = nowMs ?? (() => DateTimeOffset.UtcNow.ToUnixTimeMilliseconds());
    }

    internal DiscordVoiceState State
    {
        get { lock (_stateGate) return _state; }
    }

    internal void Start()
    {
        _poll = Task.Run(() => BackgroundGuard.RunAsync(PollAsync), CancellationToken.None);
    }

    private async Task PollAsync()
    {
        using var timer = new PeriodicTimer(PollEvery);
        try
        {
            do
            {
                if (_ipc is { IsOpen: true } || !await _gate.WaitAsync(0).ConfigureAwait(false)) continue;
                try { await ConnectLockedAsync(_stop.Token).ConfigureAwait(false); }
                catch (Exception ex) when (ex is IOException or HttpRequestException or TimeoutException or DiscordIpcException or JsonException)
                {
                    LogOnce("Discord voice link: " + ex.GetType().Name);
                }
                finally { _gate.Release(); }
            }
            while (await timer.WaitForNextTickAsync(_stop.Token).ConfigureAwait(false));
        }
        catch (OperationCanceledException) when (_stop.IsCancellationRequested) { }
    }

    internal async Task<DiscordVoiceState> ConnectAsync(CancellationToken ct)
    {
        await _gate.WaitAsync(ct).ConfigureAwait(false);
        try { await ConnectLockedAsync(ct).ConfigureAwait(false); }
        finally { _gate.Release(); }
        return State;
    }

    private async Task ConnectLockedAsync(CancellationToken ct)
    {
        if (_ipc is { IsOpen: true }) return;
        if (_ipc is { } stale)
        {
            _ipc = null;
            await stale.DisposeAsync().ConfigureAwait(false);
        }
        DiscordIpc? ipc;
        try
        {
            ipc = await DiscordIpc.ConnectAsync(ClientId, _pipePrefix, ct).ConfigureAwait(false);
        }
        catch (DiscordIpcException ex)
        {
            LogOnce($"Discord refused Exo's connection: {ex.Code}");
            ipc = null;
        }
        if (ipc is null)
        {
            Update(_ => DiscordVoiceState.Off);
            return;
        }
        _guilds.Clear();
        _notificationsGranted = false;
        ipc.Dispatched += (evt, data) => OnDispatched(ipc, evt, data);
        ipc.Closed += _ => OnClosed(ipc);
        _ipc = ipc;
        Update(_ =>
        {
            _call = null;
            return DiscordVoiceState.Off with { Link = "unlinked" };
        });
        if (_tokens.Read() is { } token && await AuthenticateLockedAsync(ipc, token, ct).ConfigureAwait(false))
            await SyncLockedAsync(ipc, ct).ConfigureAwait(false);
    }

    internal async Task<DiscordVoiceState> LinkAsync(CancellationToken ct)
    {
        if (Interlocked.Exchange(ref _linkPending, 1) != 0) return State;
        try
        {
            if (await LinkTargetAsync(ct).ConfigureAwait(false) is not { } ipc) return State;
            var verifier = Base64Url(RandomNumberGenerator.GetBytes(32));
            var challenge = Base64Url(SHA256.HashData(Encoding.ASCII.GetBytes(verifier)));
            try
            {
                var scopes = new JsonArray();
                foreach (var scope in Scopes) scopes.Add(scope);
                var granted = await ipc.SendAsync("AUTHORIZE", new JsonObject
                {
                    ["client_id"] = ClientId,
                    ["scopes"] = scopes,
                    ["code_challenge"] = challenge,
                    ["code_challenge_method"] = "S256",
                }, ApprovalTimeout, ct).ConfigureAwait(false);
                if (DiscordIpc.Text(granted, "code") is { } code)
                    await RedeemAsync(ipc, code, verifier, ct).ConfigureAwait(false);
            }
            catch (DiscordIpcException ex)
            {
                LogOnce($"Discord did not link Exo: {ex.Code}");
            }
            catch (TimeoutException)
            {
                LogOnce("Discord's approval prompt timed out");
            }
            finally
            {
                Update(state => state.Link == "linking" && _ipc == ipc
                    ? state with { Link = ipc.IsOpen ? "unlinked" : "off" }
                    : state);
            }
            return State;
        }
        finally { Volatile.Write(ref _linkPending, 0); }
    }

    private async Task<DiscordIpc?> LinkTargetAsync(CancellationToken ct)
    {
        await _gate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            var retrySubscription = _ipc is { IsOpen: true } && State.Ready && _notificationsGranted;
            await ConnectLockedAsync(ct).ConfigureAwait(false);
            if (_ipc is not { IsOpen: true } ipc) return null;
            if (!State.Ready && _tokens.Read() is { } saved && await AuthenticateLockedAsync(ipc, saved, ct).ConfigureAwait(false))
                await SyncLockedAsync(ipc, ct).ConfigureAwait(false);
            if (State.Ready && _notificationsGranted)
            {
                if (retrySubscription && !State.Notifications) await SyncLockedAsync(ipc, ct).ConfigureAwait(false);
                return null;
            }
            if (!State.Ready) Update(state => state with { Link = "linking" });
            return ipc;
        }
        finally { _gate.Release(); }
    }

    private async Task RedeemAsync(DiscordIpc ipc, string code, string verifier, CancellationToken ct)
    {
        await _gate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            if (_ipc != ipc || !ipc.IsOpen) return;
            var token = await TokenAsync(
                [
                    new("client_id", ClientId),
                    new("grant_type", "authorization_code"),
                    new("code", code),
                    new("redirect_uri", RedirectUri),
                    new("code_verifier", verifier),
                ], ct).ConfigureAwait(false);
            if (token is not null && await AuthenticateLockedAsync(ipc, token, ct).ConfigureAwait(false))
                await SyncLockedAsync(ipc, ct).ConfigureAwait(false);
        }
        finally { _gate.Release(); }
    }

    internal async Task<DiscordVoiceState> SetAsync(bool? mute, bool? deaf, CancellationToken ct)
    {
        await _gate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            if (_ipc is not { IsOpen: true } ipc || !State.Ready) throw new InvalidOperationException("Discord isn't linked");
            var args = new JsonObject();
            if (mute is { } m) args["mute"] = m;
            if (deaf is { } d) args["deaf"] = d;
            var settings = await ipc.SendAsync("SET_VOICE_SETTINGS", args, CommandTimeout, ct).ConfigureAwait(false);
            Update(state => state with { Mute = DiscordIpc.Flag(settings, "mute", mute ?? state.Mute), Deaf = DiscordIpc.Flag(settings, "deaf", deaf ?? state.Deaf) });
            return State;
        }
        finally { _gate.Release(); }
    }

    internal async Task<DiscordVoiceState> LeaveAsync(CancellationToken ct)
    {
        await _gate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            if (_ipc is not { IsOpen: true } ipc || !State.Ready) throw new InvalidOperationException("Discord isn't linked");
            await ipc.SendAsync("SELECT_VOICE_CHANNEL", new JsonObject { ["channel_id"] = null, ["force"] = true }, CommandTimeout, ct).ConfigureAwait(false);
            await SwitchLockedAsync(ipc, null, ct).ConfigureAwait(false);
            return State;
        }
        finally { _gate.Release(); }
    }

    internal async Task ShowChannelAsync(string channelId, CancellationToken ct)
    {
        if (!DiscordNotifications.IsChannelId(channelId)) throw new ArgumentException("Not a Discord conversation.", nameof(channelId));
        await _gate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            if (_ipc is not { IsOpen: true } ipc || !State.Ready) throw new InvalidOperationException("Discord isn't linked");
            await ipc.SendAsync("SELECT_TEXT_CHANNEL", new JsonObject { ["channel_id"] = channelId }, CommandTimeout, ct).ConfigureAwait(false);
        }
        finally { _gate.Release(); }
    }

    private async Task<bool> AuthenticateLockedAsync(DiscordIpc ipc, DiscordToken token, CancellationToken ct)
    {
        if (token.ExpiresAtMs - _nowMs() < 60_000)
        {
            if (await RefreshAsync(token, ct).ConfigureAwait(false) is not { } fresh) return false;
            token = fresh;
        }
        try
        {
            await SignInAsync(ipc, token, ct).ConfigureAwait(false);
            return true;
        }
        catch (DiscordIpcException ex)
        {
            LogOnce($"Discord did not accept Exo's sign-in: {ex.Code}");
        }
        if (await RefreshAsync(token, ct).ConfigureAwait(false) is not { } renewed) return false;
        try
        {
            await SignInAsync(ipc, renewed, ct).ConfigureAwait(false);
            return true;
        }
        catch (DiscordIpcException)
        {
            _tokens.Clear();
            return false;
        }
    }

    private async Task<DiscordToken?> RefreshAsync(DiscordToken token, CancellationToken ct)
    {
        if (token.Refresh.Length == 0)
        {
            _tokens.Clear();
            return null;
        }
        var fresh = await TokenAsync(
            [
                new("client_id", ClientId),
                new("grant_type", "refresh_token"),
                new("refresh_token", token.Refresh),
            ], ct).ConfigureAwait(false);
        if (fresh is null) _tokens.Clear();
        return fresh;
    }

    private async Task<DiscordToken?> TokenAsync(KeyValuePair<string, string>[] form, CancellationToken ct)
    {
        using var content = new FormUrlEncodedContent(form);
        using var response = await PostTokenAsync(content, ct).ConfigureAwait(false);
        if ((int)response.StatusCode is 408 or 429 or >= 500)
            throw new HttpRequestException("Discord could not answer the token request", null, response.StatusCode);
        var body = await response.Content.ReadAsStringAsync(ct).ConfigureAwait(false);
        string? access = null;
        string? refresh = null;
        var seconds = 0L;
        try
        {
            using var doc = JsonDocument.Parse(body);
            var root = doc.RootElement;
            access = DiscordIpc.Text(root, "access_token");
            refresh = DiscordIpc.Text(root, "refresh_token");
            seconds = DiscordIpc.Field(root, "expires_in") is { ValueKind: JsonValueKind.Number } expires &&
                expires.TryGetInt64(out var s) ? s : 0;
        }
        catch (JsonException) { }
        if (!response.IsSuccessStatusCode || access is null)
        {
            LogOnce($"Discord token request failed: {(int)response.StatusCode}");
            return null;
        }
        var token = new DiscordToken(access, refresh ?? "", _nowMs() + Math.Max(seconds, 60) * 1000);
        _tokens.Save(token);
        return token;
    }

    private async Task<HttpResponseMessage> PostTokenAsync(HttpContent content, CancellationToken ct)
    {
        try { return await _http.PostAsync(TokenUrl, content, ct).ConfigureAwait(false); }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            throw new TimeoutException("Discord token request timed out");
        }
    }

    private async Task SignInAsync(DiscordIpc ipc, DiscordToken token, CancellationToken ct)
    {
        var auth = await ipc.SendAsync("AUTHENTICATE", new JsonObject { ["access_token"] = token.Access }, CommandTimeout, ct).ConfigureAwait(false);
        _self = DiscordIpc.Text(DiscordIpc.Field(auth, "user"), "id");
        _notificationsGranted = DiscordIpc.Field(auth, "scopes") is { ValueKind: JsonValueKind.Array } scopes &&
            scopes.EnumerateArray().Any(s => s.ValueKind == JsonValueKind.String && s.GetString() == NotificationScope);
    }

    private async Task SyncLockedAsync(DiscordIpc ipc, CancellationToken ct)
    {
        var notifications = _notificationsGranted &&
            await ChangeSubscriptionAsync(ipc, "SUBSCRIBE", "NOTIFICATION_CREATE", null, ct).ConfigureAwait(false);
        if (State.Ready)
        {
            Update(state => state.Ready && ipc.IsOpen ? state with { Notifications = notifications } : state);
            return;
        }

        await ipc.SendAsync("SUBSCRIBE", null, CommandTimeout, ct, evt: "VOICE_SETTINGS_UPDATE").ConfigureAwait(false);
        await ipc.SendAsync("SUBSCRIBE", null, CommandTimeout, ct, evt: "VOICE_CHANNEL_SELECT").ConfigureAwait(false);
        var settings = await ipc.SendAsync("GET_VOICE_SETTINGS", null, CommandTimeout, ct).ConfigureAwait(false);
        var call = await SelectedCallAsync(ipc, ct).ConfigureAwait(false);
        await ShowCallLockedAsync(ipc, call, ct, settings, notifications).ConfigureAwait(false);
    }

    private async Task<bool> ChangeSubscriptionAsync(DiscordIpc ipc, string command, string evt, string? channelId, CancellationToken ct)
    {
        var args = channelId is null ? null : new JsonObject { ["channel_id"] = channelId };
        try
        {
            await ipc.SendAsync(command, args, CommandTimeout, ct, evt).ConfigureAwait(false);
            return true;
        }
        catch (Exception ex) when (ex is DiscordIpcException or TimeoutException)
        {
            LogOnce($"Discord {command} {evt}: {ex.GetType().Name}");
            return false;
        }
    }

    private Task ChannelEventsAsync(DiscordIpc ipc, string command, string id, CancellationToken ct) =>
        Task.WhenAll(ChannelEvents.Select(evt => ChangeSubscriptionAsync(ipc, command, evt, id, ct)));

    private async Task<DiscordCall?> SelectedCallAsync(DiscordIpc ipc, CancellationToken ct, string? selectedId = null)
    {
        try
        {
            var channel = await ipc.SendAsync("GET_SELECTED_VOICE_CHANNEL", null, CommandTimeout, ct).ConfigureAwait(false);
            return DiscordIpc.Text(channel, "id") is { Length: > 0 } id ? new DiscordCall(id, channel, _self) : null;
        }
        catch (Exception ex) when (selectedId is not null && ex is DiscordIpcException or TimeoutException)
        {
            LogOnce("Discord GET_SELECTED_VOICE_CHANNEL: " + ex.GetType().Name);
            return new DiscordCall(selectedId, default, _self);
        }
    }

    private async Task ShowCallLockedAsync(DiscordIpc ipc, DiscordCall? call, CancellationToken ct,
        JsonElement settings = default, bool? notifications = null)
    {
        if (call?.GuildId is { Length: > 0 } guildId && _guilds.TryGetValue(guildId, out var name))
            call.Guild = name;
        Update(state =>
        {
            if (!ipc.IsOpen) return DiscordVoiceState.Off;
            _call = call;
            var ready = state with
            {
                Link = "ready",
                Notifications = notifications ?? state.Notifications,
                Mute = DiscordIpc.Flag(settings, "mute", state.Mute),
                Deaf = DiscordIpc.Flag(settings, "deaf", state.Deaf),
            };
            return call?.Snapshot(ready) ?? ready with { InCall = false, Channel = null, People = [] };
        });
        if (call is null) return;
        await ChannelEventsAsync(ipc, "SUBSCRIBE", call.Id, ct).ConfigureAwait(false);
        if (call.GuildId is not { Length: > 0 } guild || call.Guild.Length > 0) return;
        try
        {
            var server = await ipc.SendAsync("GET_GUILD", new JsonObject { ["guild_id"] = guild }, CommandTimeout, ct).ConfigureAwait(false);
            if (DiscordIpc.Text(server, "name") is not { Length: > 0 } guildName) return;
            _guilds[guild] = guildName;
            Update(state =>
            {
                if (_call != call) return state;
                call.Guild = guildName;
                return call.Snapshot(state);
            });
        }
        catch (Exception ex) when (ex is DiscordIpcException or TimeoutException)
        {
            LogOnce("Discord GET_GUILD: " + ex.GetType().Name);
        }
    }

    private async Task SwitchLockedAsync(DiscordIpc ipc, string? id, CancellationToken ct)
    {
        var previous = State.Channel?.Id;
        if (previous == id) return;
        if (id is null) await ShowCallLockedAsync(ipc, null, ct).ConfigureAwait(false);
        if (previous is not null) await ChannelEventsAsync(ipc, "UNSUBSCRIBE", previous, ct).ConfigureAwait(false);
        if (id is null) return;
        var call = await SelectedCallAsync(ipc, ct, id).ConfigureAwait(false);
        await ShowCallLockedAsync(ipc, call, ct).ConfigureAwait(false);
    }

    private async Task OnSelectedAsync(DiscordIpc ipc, string? id)
    {
        try
        {
            var ct = _stop.Token;
            await _gate.WaitAsync(ct).ConfigureAwait(false);
            try
            {
                if (_ipc == ipc && ipc.IsOpen && State.Ready)
                    await SwitchLockedAsync(ipc, id, ct).ConfigureAwait(false);
            }
            finally { _gate.Release(); }
        }
        catch (OperationCanceledException) when (_stop.IsCancellationRequested) { }
        catch (Exception ex) when (ex is IOException or TimeoutException or DiscordIpcException or ObjectDisposedException)
        {
            LogOnce("Discord voice channel: " + ex.GetType().Name);
        }
    }

    private void OnDispatched(DiscordIpc ipc, string evt, JsonElement data)
    {
        if (_ipc != ipc || _stop.IsCancellationRequested) return;
        if (evt == "NOTIFICATION_CREATE")
        {
            if (State.Notifications && _notifications.Receive(data, _nowMs()) is { } notification)
                Notification?.Invoke(notification);
        }
        else if (evt == "VOICE_SETTINGS_UPDATE")
            Update(state => state.Ready ? state with { Mute = DiscordIpc.Flag(data, "mute", state.Mute), Deaf = DiscordIpc.Flag(data, "deaf", state.Deaf) } : state);
        else if (evt == "VOICE_CHANNEL_SELECT")
            _ = OnSelectedAsync(ipc, DiscordIpc.Text(data, "channel_id"));
        else
            Update(state => _call is { } call && call.Apply(evt, data) ? call.Snapshot(state) : state,
                speaking: evt is "SPEAKING_START" or "SPEAKING_STOP");
    }

    private void OnClosed(DiscordIpc ipc)
    {
        Update(state =>
        {
            if (_ipc != ipc) return state;
            _call = null;
            return DiscordVoiceState.Off;
        });
    }

    private void Update(Func<DiscordVoiceState, DiscordVoiceState> change, bool speaking = false)
    {
        lock (_stateGate)
        {
            var next = change(_state);
            if (next == _state) return;
            _state = next;
            if (speaking)
            {
                if (_speakingPending) return;
                _speakingPending = true;
                _speakingTimer ??= new Timer(_ => BackgroundGuard.Run(FlushSpeaking));
                _speakingTimer.Change(125, Timeout.Infinite);
                return;
            }
            _speakingPending = false;
            Changed?.Invoke(next);
        }
    }

    private void FlushSpeaking()
    {
        lock (_stateGate)
        {
            if (!_speakingPending || _stop.IsCancellationRequested) return;
            _speakingPending = false;
            Changed?.Invoke(_state);
        }
    }

    private void LogOnce(string message)
    {
        if (Interlocked.Exchange(ref _lastLog, message) == message) return;
        _log(message);
    }

    private static string Base64Url(byte[] bytes) =>
        Convert.ToBase64String(bytes).TrimEnd('=').Replace('+', '-').Replace('/', '_');

    public async ValueTask DisposeAsync()
    {
        await _stop.CancelAsync().ConfigureAwait(false);
        try { await _poll.ConfigureAwait(false); }
        catch (OperationCanceledException) { }
        if (Interlocked.Exchange(ref _ipc, null) is { } ipc)
            await ipc.DisposeAsync().ConfigureAwait(false);
        if (_speakingTimer is not null) await _speakingTimer.DisposeAsync().ConfigureAwait(false);
        lock (_stateGate)
        {
            _state = DiscordVoiceState.Off;
            _call = null;
        }
        _stop.Dispose();
        _gate.Dispose();
    }
}