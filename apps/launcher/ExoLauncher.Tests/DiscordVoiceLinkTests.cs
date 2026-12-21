using System.Buffers.Binary;
using System.Collections.Concurrent;
using System.IO.Pipes;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json.Nodes;
using ExoLauncher.Services;
using ExoLauncher.Services.DiscordHost;

namespace ExoLauncher.Tests;

public sealed class DiscordVoiceLinkTests
{
    private static readonly DiscordToken Saved = new("good-token", "r0", DateTimeOffset.UtcNow.AddDays(7).ToUnixTimeMilliseconds());

    private sealed class BlockedWrite : MemoryStream
    {
        public override ValueTask WriteAsync(ReadOnlyMemory<byte> buffer, CancellationToken cancellationToken = default) =>
            new(Task.Delay(Timeout.Infinite, cancellationToken));
    }

    [Fact]
    public async Task CommandDeadlineIncludesWritingTheFrameAndRetiresAnInterruptedPipe()
    {
        using var stop = CancellationTokenSource.CreateLinkedTokenSource(TestContext.Current.CancellationToken);
        stop.CancelAfter(TimeSpan.FromSeconds(3));
        await using var ipc = new DiscordIpc(new BlockedWrite());
        await Assert.ThrowsAsync<TimeoutException>(() =>
            ipc.SendAsync("SUBSCRIBE", null, TimeSpan.FromMilliseconds(100), stop.Token, "NOTIFICATION_CREATE"));
        Assert.False(ipc.IsOpen);
    }

    [Fact]
    public async Task WithoutALinkTheControlsWaitForApproval()
    {
        await using var discord = new FakeDiscord();
        await using var link = Link(discord, new MemoryTokens(), new TokenEndpoint());

        var state = await link.ConnectAsync(TestContext.Current.CancellationToken);

        Assert.Equal("unlinked", state.Link);
        Assert.False(state.Notifications);
        var data = JsonNode.Parse(ExoBridgeProtocol.SerializeEvent("discord.host.voice", state))!["data"]!;
        Assert.False((bool)data["notifications"]!);
        Assert.DoesNotContain("AUTHORIZE", discord.Commands);
    }

    [Fact]
    public async Task LinkingAsksDiscordOnceThenReadsTheCallAndItsMuteState()
    {
        await using var discord = new FakeDiscord { Mute = true };
        var tokens = new MemoryTokens();
        var endpoint = new TokenEndpoint();
        await using var link = Link(discord, tokens, endpoint);

        var state = await link.LinkAsync(TestContext.Current.CancellationToken);

        var wire = JsonNode.Parse(ExoBridgeProtocol.SerializeResponse("a", true, new { voice = state }, null))!;
        Assert.True(JsonNode.DeepEquals(wire["result"]!["voice"], JsonNode.Parse("""
            {"link":"ready","inCall":true,"mute":true,"deaf":false,"notifications":true,"channel":{"id":"123","name":"General","guild":""},"people":[]}
            """)));
        var authorize = discord.Received.Single(m => (string?)m["cmd"] == "AUTHORIZE");
        Assert.Equal(DiscordVoiceLink.ClientId, (string?)authorize["args"]!["client_id"]);
        Assert.Equal(["rpc", "rpc.voice.read", "rpc.voice.write", "rpc.notifications.read"], authorize["args"]!["scopes"]!.AsArray().Select(s => (string?)s));
        Assert.Equal("S256", (string?)authorize["args"]!["code_challenge_method"]);
        var exchange = Assert.Single(endpoint.Forms);
        Assert.Equal("authorization_code", exchange["grant_type"]);
        Assert.Equal("the-code", exchange["code"]);
        Assert.Equal(DiscordVoiceLink.RedirectUri, exchange["redirect_uri"]);
        Assert.False(exchange.ContainsKey("client_secret"));
        var challenge = Base64Url(SHA256.HashData(Encoding.ASCII.GetBytes(exchange["code_verifier"])));
        Assert.Equal(challenge, (string?)authorize["args"]!["code_challenge"]);
        Assert.Equal("good-token", (string?)discord.Received.Single(m => (string?)m["cmd"] == "AUTHENTICATE")["args"]!["access_token"]);
        Assert.Equal("good-token", tokens.Saved?.Access);
    }

    [Fact]
    public async Task ASavedLinkSignsInWithoutAskingAgain()
    {
        await using var discord = new FakeDiscord();
        await using var link = Link(discord, new MemoryTokens { Saved = Saved }, new TokenEndpoint());

        var state = await link.ConnectAsync(TestContext.Current.CancellationToken);

        Assert.True(state.Ready);
        Assert.True(state.InCall);
        Assert.DoesNotContain("AUTHORIZE", discord.Commands);
        Assert.Contains("VOICE_SETTINGS_UPDATE", discord.Received.Where(m => (string?)m["cmd"] == "SUBSCRIBE").Select(m => (string?)m["evt"]));
        Assert.Contains("VOICE_CHANNEL_SELECT", discord.Received.Where(m => (string?)m["cmd"] == "SUBSCRIBE").Select(m => (string?)m["evt"]));
    }

    [Fact]
    public async Task LinkingUsesASavedLinkBeforeAskingAgain()
    {
        await using var discord = new FakeDiscord();
        var tokens = new MemoryTokens();
        await using var link = Link(discord, tokens, new TokenEndpoint());
        await link.ConnectAsync(TestContext.Current.CancellationToken);
        tokens.Saved = Saved;

        var state = await link.LinkAsync(TestContext.Current.CancellationToken);

        Assert.True(state.Ready);
        Assert.DoesNotContain("AUTHORIZE", discord.Commands);
    }

    [Fact]
    public async Task MuteAndDeafenChangeDiscordAndComeBackAsTheNewState()
    {
        await using var discord = new FakeDiscord();
        await using var link = Link(discord, new MemoryTokens { Saved = Saved }, new TokenEndpoint());
        await link.ConnectAsync(TestContext.Current.CancellationToken);

        var muted = await link.SetAsync(mute: true, deaf: null, TestContext.Current.CancellationToken);
        Assert.True(discord.Mute);
        Assert.True(muted.Mute);

        var deafened = await link.SetAsync(mute: null, deaf: true, TestContext.Current.CancellationToken);
        Assert.True(discord.Deaf);
        Assert.True(deafened.Deaf);
    }

    [Fact]
    public async Task AChangeMadeInDiscordShowsInExo()
    {
        await using var discord = new FakeDiscord();
        await using var link = Link(discord, new MemoryTokens { Saved = Saved }, new TokenEndpoint());
        await link.ConnectAsync(TestContext.Current.CancellationToken);

        var seen = WaitFor(link, state => state.Mute && state.Deaf);
        await discord.PushSettingsAsync(mute: true, deaf: true);

        Assert.True((await seen).Mute);
    }

    [Fact]
    public async Task LeaveEndsTheCall()
    {
        await using var discord = new FakeDiscord();
        await using var link = Link(discord, new MemoryTokens { Saved = Saved }, new TokenEndpoint());
        await link.ConnectAsync(TestContext.Current.CancellationToken);

        var state = await link.LeaveAsync(TestContext.Current.CancellationToken);

        Assert.False(state.InCall);
        Assert.True(state.Notifications);
        Assert.Null(discord.Channel);
        Assert.Null(state.Channel);
        Assert.Empty(state.People);
        Assert.Equal(5, discord.ChannelCommands("UNSUBSCRIBE", "123").Length);
        var leave = discord.Received.Single(m => (string?)m["cmd"] == "SELECT_VOICE_CHANNEL");
        Assert.Null(leave["args"]!["channel_id"]);
    }

    [Fact]
    public async Task OpeningAMessageAsksDiscordForItsConversation()
    {
        await using var discord = new FakeDiscord();
        await using var link = Link(discord, new MemoryTokens { Saved = Saved }, new TokenEndpoint());
        await link.ConnectAsync(TestContext.Current.CancellationToken);

        await link.ShowChannelAsync("1234567890123456789", TestContext.Current.CancellationToken);

        Assert.Equal("1234567890123456789", discord.TextChannel);
        var asked = discord.Received.Single(m => (string?)m["cmd"] == "SELECT_TEXT_CHANNEL");
        Assert.Equal("1234567890123456789", (string?)asked["args"]!["channel_id"]);
        Assert.DoesNotContain(discord.Received, m => (string?)m["cmd"] == "SELECT_VOICE_CHANNEL");

        foreach (var bad in new[] { "", "c", "12345", "1234567890123456789012", "123456789012345678a", "../1234567890123456" })
            await Assert.ThrowsAsync<ArgumentException>(() => link.ShowChannelAsync(bad, TestContext.Current.CancellationToken));
        Assert.Single(discord.Received, m => (string?)m["cmd"] == "SELECT_TEXT_CHANNEL");
    }

    [Fact]
    public async Task AConversationCannotBeOpenedBeforeDiscordIsLinked()
    {
        await using var discord = new FakeDiscord();
        await using var link = Link(discord, new MemoryTokens(), new TokenEndpoint());
        await link.ConnectAsync(TestContext.Current.CancellationToken);

        await Assert.ThrowsAsync<InvalidOperationException>(() =>
            link.ShowChannelAsync("1234567890123456789", TestContext.Current.CancellationToken));
        Assert.DoesNotContain(discord.Received, m => (string?)m["cmd"] == "SELECT_TEXT_CHANNEL");
    }

    [Fact]
    public async Task ARefusedApprovalLeavesExoUnlinkedAndSavesNothing()
    {
        await using var discord = new FakeDiscord { Approve = false };
        var tokens = new MemoryTokens();
        var endpoint = new TokenEndpoint();
        await using var link = Link(discord, tokens, endpoint);

        var state = await link.LinkAsync(TestContext.Current.CancellationToken);

        Assert.Equal("unlinked", state.Link);
        Assert.Null(tokens.Saved);
        Assert.Empty(endpoint.Forms);
    }

    [Fact]
    public async Task AnExpiredLinkIsRenewedWithItsRefreshToken()
    {
        await using var discord = new FakeDiscord();
        var tokens = new MemoryTokens { Saved = Saved with { Access = "old-token", ExpiresAtMs = DateTimeOffset.UtcNow.AddMinutes(-5).ToUnixTimeMilliseconds() } };
        var endpoint = new TokenEndpoint();
        await using var link = Link(discord, tokens, endpoint);

        var state = await link.ConnectAsync(TestContext.Current.CancellationToken);

        Assert.True(state.Ready);
        var renewal = Assert.Single(endpoint.Forms);
        Assert.Equal("refresh_token", renewal["grant_type"]);
        Assert.Equal("r0", renewal["refresh_token"]);
        Assert.Equal("good-token", tokens.Saved?.Access);
        Assert.Equal("good-token", (string?)discord.Received.Single(m => (string?)m["cmd"] == "AUTHENTICATE")["args"]!["access_token"]);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task ATimeoutOrRateLimitDoesNotForgetTheSavedGrantOrAskForApproval(bool timeout)
    {
        await using var discord = new FakeDiscord();
        var expired = Saved with { ExpiresAtMs = 0 };
        var tokens = new MemoryTokens { Saved = expired };
        var endpoint = new TokenEndpoint { Timeout = timeout, Status = HttpStatusCode.TooManyRequests };
        await using var link = Link(discord, tokens, endpoint);
        var ct = TestContext.Current.CancellationToken;
        if (timeout) await Assert.ThrowsAsync<TimeoutException>(() => link.ConnectAsync(ct));
        else await Assert.ThrowsAsync<HttpRequestException>(() => link.ConnectAsync(ct));
        Assert.Equal(expired, tokens.Saved);
        Assert.False(link.State.Notifications);
        endpoint.Timeout = false;
        endpoint.Status = HttpStatusCode.OK;
        Assert.True((await link.LinkAsync(ct)).Notifications);
        Assert.DoesNotContain("AUTHORIZE", discord.Commands);
    }

    [Fact]
    public async Task ARevokedLinkIsForgottenAndWaitsForApprovalAgain()
    {
        await using var discord = new FakeDiscord();
        var tokens = new MemoryTokens { Saved = Saved with { Access = "revoked-token" } };
        var endpoint = new TokenEndpoint { Status = HttpStatusCode.BadRequest };
        await using var link = Link(discord, tokens, endpoint);

        var state = await link.ConnectAsync(TestContext.Current.CancellationToken);

        Assert.Equal("unlinked", state.Link);
        Assert.Null(tokens.Saved);
    }

    [Fact]
    public async Task WhenDiscordQuitsTheControlsGoAway()
    {
        var discord = new FakeDiscord();
        await using var link = Link(discord, new MemoryTokens { Saved = Saved }, new TokenEndpoint());
        await link.ConnectAsync(TestContext.Current.CancellationToken);

        var gone = WaitFor(link, state => state.Link == "off");
        await discord.DisposeAsync();

        Assert.Equal(DiscordVoiceState.Off, await gone);
        Assert.False(link.State.Notifications);
    }

    [Fact]
    public async Task WithNoDiscordRunningTheLinkIsOff()
    {
        await using var link = new DiscordVoiceLink(ExoHttp.Create(TimeSpan.FromSeconds(5), new TokenEndpoint()), new MemoryTokens(), "exo-test-no-discord-" + Guid.NewGuid().ToString("N")[..10] + "-");

        var state = await link.ConnectAsync(TestContext.Current.CancellationToken);

        Assert.Equal(DiscordVoiceState.Off, state);
    }

    [Fact]
    public async Task ControlsBeforeALinkSayDiscordIsNotLinked()
    {
        await using var discord = new FakeDiscord();
        await using var link = Link(discord, new MemoryTokens(), new TokenEndpoint());
        await link.ConnectAsync(TestContext.Current.CancellationToken);

        await Assert.ThrowsAsync<InvalidOperationException>(() => link.SetAsync(mute: true, deaf: null, TestContext.Current.CancellationToken));
        await Assert.ThrowsAsync<InvalidOperationException>(() => link.LeaveAsync(TestContext.Current.CancellationToken));
        Assert.DoesNotContain("SET_VOICE_SETTINGS", discord.Commands);
    }

    [Fact]
    public async Task GuildCallShowsSelfFirstAndKeepsTheNextElevenInDiscordOrder()
    {
        await using var discord = new FakeDiscord { GuildId = "server-1", ChannelName = "sample-room", Deaf = true };
        discord.People.Add(JsonNode.Parse("""
            {"nick":"sample-nick","user":{"id":"21","username":"sample-user","global_name":"sample-global","avatar":"sample-hash"},
             "voice_state":{"self_mute":true,"deaf":true}}
            """));
        discord.People.Add(JsonNode.Parse("""{"user":{"id":"20971520","username":"other-user","global_name":"other-global"}}"""));
        for (var i = 30; i < 41; i++) discord.People.Add(Person(i.ToString(), "sample-" + i));
        discord.People.Add(JsonNode.Parse("""
            {"user":{"id":"777","username":"sample-self"},"voice_state":{"mute":true,"self_deaf":true}}
            """));
        await using var link = Linked(discord);

        var state = await link.ConnectAsync(TestContext.Current.CancellationToken);

        Assert.Equal(new DiscordCallChannel("123", "sample-room", "sample-server"), state.Channel);
        var lookup = Assert.Single(discord.Received, m => (string?)m["cmd"] == "GET_GUILD");
        Assert.Equal("server-1", (string?)lookup["args"]!["guild_id"]);
        Assert.Equal(["777", "21", "20971520", "30", "31", "32", "33", "34", "35", "36", "37", "38"], state.People.Select(p => p.Id));
        Assert.Equal(new DiscordCallPerson("777", "sample-self", "https://cdn.discordapp.com/embed/avatars/0.png", false, true, true), state.People[0]);
        Assert.Equal(new DiscordCallPerson("21", "sample-nick", "https://cdn.discordapp.com/avatars/21/sample-hash.png?size=64", false, true, true), state.People[1]);
        Assert.Equal(new DiscordCallPerson("20971520", "other-global", "https://cdn.discordapp.com/embed/avatars/5.png", false, false, false), state.People[2]);

        var wire = JsonNode.Parse(ExoBridgeProtocol.SerializeEvent("discord.host.voice", state))!["data"]!;
        Assert.True(JsonNode.DeepEquals(wire["people"]![1], JsonNode.Parse("""
            {"id":"21","name":"sample-nick","avatar":"https://cdn.discordapp.com/avatars/21/sample-hash.png?size=64","speaking":false,"mute":true,"deaf":true}
            """)));
        Assert.True(JsonNode.DeepEquals(wire["channel"], JsonNode.Parse("""{"id":"123","name":"sample-room","guild":"sample-server"}""")));
        Assert.True((bool)wire["notifications"]!);
        Assert.True((bool)wire["deaf"]!);
        Assert.False((bool)wire["mute"]!);

        var replaced = WaitFor(link, s => s.People.LastOrDefault()?.Id == "39");
        await discord.DispatchAsync("VOICE_STATE_DELETE", new JsonObject { ["user_id"] = "21" });
        Assert.Equal(12, (await replaced).People.Length);
    }

    [Fact]
    public async Task UnnamedGroupCallFollowsMembershipAndPartialVoiceStateChanges()
    {
        await using var discord = new FakeDiscord { ChannelName = null };
        discord.People.Add(Person("10", "sample-one"));
        discord.People.Add(Person("777", "sample-self"));
        await using var link = Linked(discord);
        var initial = await link.ConnectAsync(TestContext.Current.CancellationToken);
        Assert.Equal(new DiscordCallChannel("123", "sample-one", ""), initial.Channel);

        var joined = WaitFor(link, s => s.People.Length == 3);
        await discord.DispatchAsync("VOICE_STATE_CREATE", Person("20", "sample-two"));
        Assert.Equal("sample-one, sample-two", (await joined).Channel?.Name);

        var renamed = WaitFor(link, s => s.Channel?.Name == "sample-one, sample-three");
        await discord.DispatchAsync("VOICE_STATE_UPDATE", JsonNode.Parse("""
            {"user_id":"20","nick":"sample-three","self_mute":true,"deaf":true}
            """));
        var person = (await renamed).People[2];
        Assert.True(person.Mute);
        Assert.True(person.Deaf);

        var cleared = WaitFor(link, s => s.People is [_, _, { Mute: false }]);
        await discord.DispatchAsync("VOICE_STATE_UPDATE", JsonNode.Parse("""
            {"user":{"id":"20"},"nick":null,"voice_state":{"self_mute":false}}
            """));
        var changed = await cleared;
        Assert.True(changed.People[2].Deaf);
        Assert.Equal("sample-two", changed.People[2].Name);

        var left = WaitFor(link, s => s.People.Length == 2);
        await discord.DispatchAsync("VOICE_STATE_DELETE", Person("10", "sample-one"));
        Assert.Equal("sample-two", (await left).Channel?.Name);
        Assert.Equal("sample-one", initial.Channel?.Name);
    }

    [Fact]
    public async Task SpeakingBurstsSendOneSnapshotThenAStop()
    {
        await using var discord = new FakeDiscord();
        discord.People.Add(Person("10", "sample-one"));
        discord.People.Add(Person("20", "sample-two"));
        await using var link = Linked(discord);
        await link.ConnectAsync(TestContext.Current.CancellationToken);
        var sent = new ConcurrentQueue<DiscordVoiceState>();
        link.Changed += sent.Enqueue;
        var started = WaitFor(link, s => s.People.All(p => p.Speaking));
        await discord.SpeakingAsync("10", true);
        await discord.SpeakingAsync("10", false);
        await discord.SpeakingAsync("10", true);
        await discord.SpeakingAsync("20", true);
        var speaking = await started;
        Assert.Equal(speaking, Assert.Single(sent));

        var stopped = WaitFor(link, s => !s.People[0].Speaking);
        await discord.SpeakingAsync("10", false);
        Assert.True((await stopped).People[1].Speaking);
        Assert.True(speaking.People[0].Speaking);
        Assert.Equal(2, sent.Count);
    }

    [Fact]
    public async Task ChannelSubscriptionsMoveWithTheCallAndReuseTheGuildName()
    {
        await using var discord = new FakeDiscord { Channel = null, GuildId = "server-1" };
        await using var link = Linked(discord);
        var idle = await link.ConnectAsync(TestContext.Current.CancellationToken);
        Assert.False(idle.InCall);
        Assert.Empty(discord.ChannelCommands("SUBSCRIBE", "123"));
        Assert.Empty(idle.People);
        var reply = JsonNode.Parse(ExoBridgeProtocol.SerializeResponse("a", true, new { voice = idle }, null))!;
        Assert.True(JsonNode.DeepEquals(reply["result"]!["voice"], JsonNode.Parse("""
            {"link":"ready","inCall":false,"mute":false,"deaf":false,"notifications":true,"channel":null,"people":[]}
            """)));

        string[] events = ["SPEAKING_START", "SPEAKING_STOP", "VOICE_STATE_CREATE", "VOICE_STATE_DELETE", "VOICE_STATE_UPDATE"];
        discord.People.Add(Person("10", "sample-one"));
        var joined = WaitFor(link, s => s.Channel?.Guild == "sample-server");
        await discord.SelectAsync("123");
        Assert.True((await joined).InCall);
        Assert.Equal(events, discord.ChannelCommands("SUBSCRIBE", "123"));

        var switched = WaitFor(link, s => s.Channel?.Id == "456");
        discord.ChannelName = "sample-second";
        discord.People.Clear();
        await discord.SelectAsync("456");
        Assert.Equal(new DiscordCallChannel("456", "sample-second", "sample-server"), (await switched).Channel);
        await link.ConnectAsync(TestContext.Current.CancellationToken);
        Assert.Equal(events, discord.ChannelCommands("UNSUBSCRIBE", "123"));
        Assert.Equal(events, discord.ChannelCommands("SUBSCRIBE", "456"));
        Assert.Single(discord.Commands, c => c == "GET_GUILD");

        var stale = Person("10", "sample-one");
        stale["channel_id"] = "123";
        await discord.DispatchAsync("VOICE_STATE_CREATE", stale);
        await discord.PushSettingsAsync(true, false);
        Assert.Empty((await WaitFor(link, s => s.Mute)).People);

        var left = WaitFor(link, s => !s.InCall);
        await discord.SelectAsync(null);
        Assert.Null((await left).Channel);
        await link.ConnectAsync(TestContext.Current.CancellationToken);
        Assert.Equal(events, discord.ChannelCommands("UNSUBSCRIBE", "456"));
        Assert.Empty(link.State.People);
    }

    [Fact]
    public async Task ARefusedSnapshotOnSwitchDropsTheOldRosterAndListensToTheNewChannel()
    {
        await using var discord = new FakeDiscord();
        discord.People.Add(Person("10", "sample-old"));
        await using var link = Linked(discord);
        await link.ConnectAsync(TestContext.Current.CancellationToken);
        discord.RefuseSnapshot = true;
        var switched = WaitFor(link, s => s.Channel?.Id == "456");
        await discord.SelectAsync("456");
        Assert.Empty((await switched).People);

        await link.ConnectAsync(TestContext.Current.CancellationToken);
        Assert.Equal(5, discord.ChannelCommands("SUBSCRIBE", "456").Length);
        var joined = WaitFor(link, s => s.People.Length == 1);
        await discord.DispatchAsync("VOICE_STATE_CREATE", Person("20", "sample-new"));
        Assert.Equal("sample-new", (await joined).Channel?.Name);
    }

    [Fact]
    public async Task OldGrantKeepsVoiceAndRequestsNotificationsOnlyOnExplicitLink()
    {
        await using var discord = new FakeDiscord { Notifications = false };
        await using var link = Linked(discord);
        var notifications = new ConcurrentQueue<DiscordNotification>();
        link.Notification += notifications.Enqueue;
        Assert.True((await link.ConnectAsync(TestContext.Current.CancellationToken)).Ready);
        Assert.False(link.State.Notifications);
        await discord.DispatchAsync("NOTIFICATION_CREATE", Notice());
        await discord.PushSettingsAsync(true, false);
        await WaitFor(link, s => s.Mute);
        Assert.Empty(notifications);
        Assert.DoesNotContain("AUTHORIZE", discord.Commands);
        Assert.DoesNotContain("NOTIFICATION_CREATE", discord.Subscriptions);

        discord.Notifications = true;
        var changes = new ConcurrentQueue<DiscordVoiceState>();
        link.Changed += changes.Enqueue;
        var upgraded = await link.LinkAsync(TestContext.Current.CancellationToken);
        Assert.True(upgraded.Ready);
        Assert.True(upgraded.Notifications);
        Assert.Equal(upgraded, Assert.Single(changes));
        Assert.True(upgraded.Mute);
        Assert.True(upgraded.InCall);
        await link.LinkAsync(TestContext.Current.CancellationToken);
        var prompt = Assert.Single(discord.Received, m => (string?)m["cmd"] == "AUTHORIZE");
        Assert.Contains("rpc.notifications.read", prompt["args"]!["scopes"]!.AsArray().Select(n => (string?)n));
        Assert.Single(discord.Subscriptions, evt => evt == "NOTIFICATION_CREATE");
        Assert.Single(discord.Subscriptions, evt => evt == "VOICE_CHANNEL_SELECT");
    }

    [Fact]
    public async Task RefusedNotificationSubscriptionStaysOffUntilAnExplicitRetrySucceedsWithoutApproval()
    {
        await using var discord = new FakeDiscord { RefuseNotifications = true };
        await using var link = Linked(discord);
        var received = new ConcurrentQueue<DiscordNotification>();
        link.Notification += received.Enqueue;
        var ct = TestContext.Current.CancellationToken;
        var voice = await link.ConnectAsync(ct);
        Assert.True(voice.Ready);
        Assert.False(voice.Notifications);
        var reply = JsonNode.Parse(ExoBridgeProtocol.SerializeResponse("a", true, new { voice }, null))!;
        Assert.False((bool)reply["result"]!["voice"]!["notifications"]!);
        await discord.DispatchAsync("NOTIFICATION_CREATE", Notice());
        await discord.PushSettingsAsync(true, false);
        await WaitFor(link, s => s.Mute);
        Assert.Empty(received);
        Assert.False((await link.ConnectAsync(ct)).Notifications);
        Assert.Single(discord.Subscriptions, evt => evt == "NOTIFICATION_CREATE");

        discord.RefuseNotifications = false;
        var changed = WaitFor(link, s => s.Notifications);
        var retried = await link.LinkAsync(ct);
        Assert.Equal(retried, await changed);
        Assert.True(retried.Mute);
        Assert.Equal(voice.Channel, retried.Channel);
        Assert.DoesNotContain("AUTHORIZE", discord.Commands);
        Assert.Equal(2, discord.Subscriptions.Count(evt => evt == "NOTIFICATION_CREATE"));
        Assert.Single(discord.Subscriptions, evt => evt == "VOICE_CHANNEL_SELECT");
        await discord.DispatchAsync("NOTIFICATION_CREATE", Notice());
        await discord.PushSettingsAsync(false, false);
        await WaitFor(link, s => !s.Mute);
        Assert.Single(received);
    }

    [Fact]
    public async Task DecliningNotificationAccessKeepsTheExistingLinkWithoutRetrying()
    {
        await using var discord = new FakeDiscord { Approve = false, Notifications = false };
        var tokens = new MemoryTokens { Saved = Saved };
        await using var link = Link(discord, tokens, new TokenEndpoint());
        Assert.True((await link.LinkAsync(TestContext.Current.CancellationToken)).Ready);
        await link.ConnectAsync(TestContext.Current.CancellationToken);
        Assert.True((await link.SetAsync(true, null, TestContext.Current.CancellationToken)).Mute);
        Assert.Equal(Saved, tokens.Saved);
        Assert.Single(discord.Commands, cmd => cmd == "AUTHORIZE");
        Assert.DoesNotContain("NOTIFICATION_CREATE", discord.Subscriptions);
    }

    [Fact]
    public async Task PendingUpgradeAllowsMuteAndLeaveAndDoesNotQueueAnotherPrompt()
    {
        await using var discord = new FakeDiscord { Notifications = false, HoldApproval = true };
        await using var link = Linked(discord);
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(TestContext.Current.CancellationToken);
        timeout.CancelAfter(TimeSpan.FromSeconds(5));
        await link.ConnectAsync(timeout.Token);
        var upgrade = link.LinkAsync(timeout.Token);
        var nonce = await discord.Prompt.Task.WaitAsync(timeout.Token);
        var second = link.LinkAsync(timeout.Token);

        Assert.True((await link.SetAsync(true, null, timeout.Token)).Mute);
        Assert.False((await link.LeaveAsync(timeout.Token)).InCall);
        await discord.DeclineAsync(nonce);
        Assert.True((await upgrade).Ready);
        Assert.True((await second).Ready);
        Assert.Single(discord.Commands, cmd => cmd == "AUTHORIZE");
    }

    [Fact]
    public async Task NotificationsUseTheMessageIdAndSuppressOnlyExactRepeatsInsideTwoSeconds()
    {
        await using var discord = new FakeDiscord();
        long now = 100_000;
        await using var link = new DiscordVoiceLink(ExoHttp.Create(TimeSpan.FromSeconds(5), new TokenEndpoint()),
            new MemoryTokens { Saved = Saved }, discord.Prefix, () => Volatile.Read(ref now));
        var received = new ConcurrentQueue<DiscordNotification>();
        link.Notification += received.Enqueue;
        await link.ConnectAsync(TestContext.Current.CancellationToken);
        Assert.Contains("NOTIFICATION_CREATE", discord.Subscriptions);
        await discord.DispatchAsync("NOTIFICATION_CREATE", Notice());
        await discord.PushSettingsAsync(true, false);
        await WaitFor(link, s => s.Mute);
        var first = Assert.Single(received);
        var wire = JsonNode.Parse(ExoBridgeProtocol.SerializeEvent("discord.host.notification", first))!;
        Assert.True(JsonNode.DeepEquals(wire["data"], JsonNode.Parse("""
            {"id":"msg-1","title":"sample-title","body":"sample-body","icon":"https://cdn.discordapp.com/avatars/21/sample.png","channelId":"123","at":100000}
            """)));

        Volatile.Write(ref now, 101_999);
        var edited = Notice();
        edited["body"] = "sample-edit";
        await discord.DispatchAsync("NOTIFICATION_CREATE", edited);
        await discord.DispatchAsync("NOTIFICATION_CREATE", Notice());
        await discord.PushSettingsAsync(false, false);
        await WaitFor(link, s => !s.Mute);
        Assert.Equal(["sample-body", "sample-edit"], received.Select(n => n.Body));

        Volatile.Write(ref now, 102_000);
        await discord.DispatchAsync("NOTIFICATION_CREATE", Notice());
        await discord.PushSettingsAsync(true, false);
        await WaitFor(link, s => s.Mute);
        Assert.Equal([100_000L, 101_999L, 102_000L], received.Select(n => n.At));
    }

    [Fact]
    public async Task IdlessNotificationsAreDeduplicatedBeforeGeneratingIdsAndOnlyDiscordCdnIconsPass()
    {
        await using var discord = new FakeDiscord();
        await using var link = Linked(discord);
        var received = new ConcurrentQueue<DiscordNotification>();
        link.Notification += received.Enqueue;
        await link.ConnectAsync(TestContext.Current.CancellationToken);
        string[] icons = ["https://cdn.discordapp.com.example.org/icon", "http://cdn.discordapp.com/icon", "https://cdn.discordapp.com@example.org/icon", "file:///test.png"];
        for (var i = 0; i < icons.Length; i++)
        {
            var data = Notice();
            data.Remove("message");
            data["icon_url"] = icons[i];
            data["title"] = "sample-" + i;
            await discord.DispatchAsync("NOTIFICATION_CREATE", data.DeepClone());
            await discord.DispatchAsync("NOTIFICATION_CREATE", data);
        }
        await discord.PushSettingsAsync(true, true);
        await WaitFor(link, s => s.Deaf);
        Assert.Equal(icons.Length, received.Select(n => n.Id).Distinct().Count());
        Assert.Equal(icons.Length, received.Count);
        Assert.All(received, n => { Assert.NotEmpty(n.Id); Assert.Empty(n.Icon); });
    }

    [Fact]
    public async Task DiagnosticsContainNoNotificationTextNamesOrAvatars()
    {
        await using var discord = new FakeDiscord { GuildId = "server-1", RefuseGuild = true };
        discord.People.Add(Person("10", "sample-participant"));
        var log = new ConcurrentQueue<string>();
        await using var link = new DiscordVoiceLink(ExoHttp.Create(TimeSpan.FromSeconds(5), new TokenEndpoint()),
            new MemoryTokens { Saved = Saved }, discord.Prefix, log: log.Enqueue);
        var path = Path.Combine(Path.GetTempPath(), $"exo-voice-trace-{Guid.NewGuid():N}.jsonl");
        try
        {
            using (var trace = new RpcTrace(path))
            {
                link.Notification += note => trace.RecordEvent("native", "discord.host.notification", note);
                link.Changed += state => trace.RecordEvent("native", "discord.host.voice", state);
                await link.ConnectAsync(TestContext.Current.CancellationToken);
                await discord.DispatchAsync("NOTIFICATION_CREATE", Notice());
                await discord.PushSettingsAsync(true, false);
                await WaitFor(link, s => s.Mute);
            }
            Assert.NotEmpty(log);
            var diagnostics = File.ReadAllText(path) + string.Join('\n', log);
            Assert.Contains("discord.host.notification", diagnostics);
            Assert.DoesNotContain("sample-title", diagnostics);
            Assert.DoesNotContain("sample-body", diagnostics);
            Assert.DoesNotContain("sample-participant", diagnostics);
            Assert.DoesNotContain("cdn.discordapp.com", diagnostics);
        }
        finally { DeletionGate.DeleteFile(path); }
    }

    private static JsonObject Notice() => new()
    {
        ["message"] = new JsonObject { ["id"] = "msg-1" },
        ["title"] = "sample-title",
        ["body"] = "sample-body",
        ["icon_url"] = "https://cdn.discordapp.com/avatars/21/sample.png",
        ["channel_id"] = "123",
    };

    private static JsonObject Person(string id, string username) =>
        new() { ["user"] = new JsonObject { ["id"] = id, ["username"] = username } };

    private static DiscordVoiceLink Linked(FakeDiscord discord) =>
        Link(discord, new MemoryTokens { Saved = Saved }, new TokenEndpoint());

    private static DiscordVoiceLink Link(FakeDiscord discord, MemoryTokens tokens, TokenEndpoint endpoint) =>
        new(ExoHttp.Create(TimeSpan.FromSeconds(5), endpoint), tokens, discord.Prefix);

    private static async Task<DiscordVoiceState> WaitFor(DiscordVoiceLink link, Func<DiscordVoiceState, bool> wanted)
    {
        var seen = new TaskCompletionSource<DiscordVoiceState>(TaskCreationOptions.RunContinuationsAsynchronously);
        void OnChanged(DiscordVoiceState state)
        {
            if (wanted(state)) seen.TrySetResult(state);
        }
        link.Changed += OnChanged;
        try
        {
            if (wanted(link.State)) return link.State;
            return await seen.Task.WaitAsync(TimeSpan.FromSeconds(5));
        }
        finally
        {
            link.Changed -= OnChanged;
        }
    }

    private static string Base64Url(byte[] bytes) =>
        Convert.ToBase64String(bytes).TrimEnd('=').Replace('+', '-').Replace('/', '_');

    private sealed class MemoryTokens : IDiscordTokenStore
    {
        internal DiscordToken? Saved { get; set; }

        public DiscordToken? Read() => Saved;

        public void Save(DiscordToken token) => Saved = token;

        public void Clear() => Saved = null;
    }

    private sealed class TokenEndpoint : HttpMessageHandler
    {
        internal List<Dictionary<string, string>> Forms { get; } = [];

        internal HttpStatusCode Status { get; set; } = HttpStatusCode.OK;
        internal bool Timeout { get; set; }

        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            Assert.Equal(DiscordVoiceLink.TokenUrl, request.RequestUri!.ToString());
            if (Timeout) throw new TaskCanceledException();
            var text = await request.Content!.ReadAsStringAsync(cancellationToken);
            Forms.Add(text.Split('&').Select(pair => pair.Split('=', 2)).ToDictionary(
                pair => WebUtility.UrlDecode(pair[0]),
                pair => WebUtility.UrlDecode(pair.Length > 1 ? pair[1] : "")));
            var body = Status == HttpStatusCode.OK
                ? """{"access_token":"good-token","refresh_token":"r1","expires_in":604800,"token_type":"Bearer"}"""
                : """{"error":"invalid_grant"}""";
            return new HttpResponseMessage(Status) { Content = new StringContent(body, Encoding.UTF8, "application/json") };
        }
    }

    private sealed class FakeDiscord : IAsyncDisposable
    {
        private readonly CancellationTokenSource _stop = new();
        private readonly NamedPipeServerStream _pipe;
        private readonly SemaphoreSlim _write = new(1, 1);
        private readonly Task _serve;
        private int _disposed;

        internal FakeDiscord()
        {
            Prefix = "exo-test-discord-" + Guid.NewGuid().ToString("N")[..10] + "-";
            _pipe = new NamedPipeServerStream(Prefix + "0", PipeDirection.InOut, 1, PipeTransmissionMode.Byte, PipeOptions.Asynchronous);
            _serve = Task.Run(ServeAsync);
        }

        internal string Prefix { get; }

        internal bool Approve { get; init; } = true;
        internal bool HoldApproval { get; init; }
        internal bool RefuseGuild { get; init; }
        internal bool RefuseSnapshot { get; set; }
        internal bool RefuseNotifications { get; set; }
        internal TaskCompletionSource<string> Prompt { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);

        internal Task DeclineAsync(string nonce) => WriteAsync(1, new JsonObject
        {
            ["cmd"] = "AUTHORIZE", ["evt"] = "ERROR", ["nonce"] = nonce, ["data"] = Refusal(5000, "sample-denial"),
        });

        internal bool Mute { get; set; }

        internal bool Deaf { get; set; }

        internal string? Channel { get; set; } = "123";
        internal string? TextChannel { get; private set; }
        internal string? ChannelName { get; set; } = "General";
        internal string? GuildId { get; init; }
        internal bool Notifications { get; set; } = true;
        internal JsonArray People { get; } = [];

        internal IEnumerable<string?> Subscriptions =>
            Received.Where(m => (string?)m["cmd"] == "SUBSCRIBE").Select(m => (string?)m["evt"]);

        internal string?[] ChannelCommands(string cmd, string id) =>
            Received.Where(m => (string?)m["cmd"] == cmd && (string?)m["args"]?["channel_id"] == id)
                .Select(m => (string?)m["evt"]).Order(StringComparer.Ordinal).ToArray();

        internal Task SelectAsync(string? id)
        {
            Channel = id;
            return DispatchAsync("VOICE_CHANNEL_SELECT", new JsonObject { ["channel_id"] = id });
        }

        internal Task SpeakingAsync(string id, bool speaking) =>
            DispatchAsync(speaking ? "SPEAKING_START" : "SPEAKING_STOP", new JsonObject { ["user_id"] = id });

        internal ConcurrentQueue<JsonNode> Received { get; } = new();

        internal IEnumerable<string> Commands => Received.Select(m => (string?)m["cmd"]).OfType<string>();

        internal Task PushSettingsAsync(bool mute, bool deaf)
        {
            Mute = mute;
            Deaf = deaf;
            return DispatchAsync("VOICE_SETTINGS_UPDATE", Settings());
        }

        private JsonObject Settings() => new() { ["mute"] = Mute, ["deaf"] = Deaf };

        internal Task DispatchAsync(string evt, JsonNode? data) =>
            WriteAsync(1, new JsonObject { ["cmd"] = "DISPATCH", ["evt"] = evt, ["data"] = data });

        private async Task ServeAsync()
        {
            try
            {
                await _pipe.WaitForConnectionAsync(_stop.Token);
                var (op, _) = await ReadAsync();
                if (op != 0) return;
                await WriteAsync(1, new JsonObject { ["cmd"] = "DISPATCH", ["evt"] = "READY", ["data"] = new JsonObject { ["v"] = 1 } });
                while (!_stop.IsCancellationRequested)
                {
                    var (_, body) = await ReadAsync();
                    var message = JsonNode.Parse(body)!;
                    Received.Enqueue(message);
                    await AnswerAsync(message);
                }
            }
            catch (Exception ex) when (ex is IOException or OperationCanceledException or ObjectDisposedException)
            {
            }
        }

        private async Task AnswerAsync(JsonNode message)
        {
            var cmd = (string?)message["cmd"] ?? "";
            var args = message["args"];
            JsonNode? data = null;
            var refused = false;
            switch (cmd)
            {
                case "AUTHORIZE":
                    if (HoldApproval)
                    {
                        Prompt.TrySetResult((string)message["nonce"]!);
                        return;
                    }
                    refused = !Approve;
                    data = refused ? Refusal(5000, "OAuth2 Error: access_denied") : new JsonObject { ["code"] = "the-code" };
                    break;
                case "AUTHENTICATE":
                    refused = (string?)args?["access_token"] != "good-token";
                    var scopes = new JsonArray("rpc", "rpc.voice.read", "rpc.voice.write");
                    if (Notifications) scopes.Add("rpc.notifications.read");
                    data = refused ? Refusal(4009, "Invalid access token") :
                        new JsonObject { ["scopes"] = scopes, ["user"] = new JsonObject { ["id"] = "777" } };
                    break;
                case "GET_VOICE_SETTINGS":
                    data = Settings();
                    break;
                case "GET_SELECTED_VOICE_CHANNEL":
                    refused = RefuseSnapshot;
                    data = refused ? Refusal(4005, "sample-denial") : Channel is null ? null : new JsonObject
                    {
                        ["id"] = Channel,
                        ["name"] = ChannelName,
                        ["guild_id"] = GuildId,
                        ["voice_states"] = People.DeepClone(),
                    };
                    break;
                case "GET_GUILD":
                    refused = RefuseGuild;
                    data = refused ? Refusal(4002, "sample-body") : new JsonObject { ["id"] = GuildId, ["name"] = "sample-server" };
                    break;
                case "UNSUBSCRIBE":
                case "SUBSCRIBE":
                    refused = RefuseNotifications && (string?)message["evt"] == "NOTIFICATION_CREATE";
                    data = refused ? Refusal(4006, "sample-denial") : new JsonObject { ["evt"] = (string?)message["evt"] };
                    break;
                case "SET_VOICE_SETTINGS":
                    if (args?["mute"] is JsonValue mute) Mute = mute.GetValue<bool>();
                    if (args?["deaf"] is JsonValue deaf) Deaf = deaf.GetValue<bool>();
                    data = Settings();
                    break;
                case "SELECT_VOICE_CHANNEL":
                    Channel = (string?)args?["channel_id"];
                    break;
                case "SELECT_TEXT_CHANNEL":
                    TextChannel = (string?)args?["channel_id"];
                    data = new JsonObject { ["id"] = TextChannel };
                    break;
                default:
                    refused = true;
                    data = Refusal(4000, "Unknown command");
                    break;
            }
            var reply = new JsonObject { ["cmd"] = cmd, ["nonce"] = (string?)message["nonce"], ["data"] = data };
            if (refused) reply["evt"] = "ERROR";
            await WriteAsync(1, reply);
            if (cmd == "SET_VOICE_SETTINGS") await DispatchAsync("VOICE_SETTINGS_UPDATE", Settings());
            if (cmd == "SELECT_VOICE_CHANNEL") await DispatchAsync("VOICE_CHANNEL_SELECT", new JsonObject { ["channel_id"] = Channel });
        }

        private static JsonObject Refusal(int code, string message) => new() { ["code"] = code, ["message"] = message };

        private async Task<(int Op, byte[] Body)> ReadAsync()
        {
            var header = new byte[8];
            await _pipe.ReadExactlyAsync(header, _stop.Token);
            var body = new byte[BinaryPrimitives.ReadInt32LittleEndian(header.AsSpan(4))];
            await _pipe.ReadExactlyAsync(body, _stop.Token);
            return (BinaryPrimitives.ReadInt32LittleEndian(header), body);
        }

        private async Task WriteAsync(int op, JsonNode message)
        {
            var body = Encoding.UTF8.GetBytes(message.ToJsonString());
            var frame = new byte[8 + body.Length];
            BinaryPrimitives.WriteInt32LittleEndian(frame, op);
            BinaryPrimitives.WriteInt32LittleEndian(frame.AsSpan(4), body.Length);
            body.CopyTo(frame, 8);
            await _write.WaitAsync();
            try
            {
                await _pipe.WriteAsync(frame, _stop.Token);
                await _pipe.FlushAsync(_stop.Token);
            }
            finally
            {
                _write.Release();
            }
        }

        public async ValueTask DisposeAsync()
        {
            if (Interlocked.Exchange(ref _disposed, 1) != 0) return;
            await _stop.CancelAsync();
            try { await _pipe.DisposeAsync(); }
            catch (IOException) { }
            try { await _serve; }
            catch (Exception ex) when (ex is IOException or OperationCanceledException) { }
            _stop.Dispose();
            _write.Dispose();
        }
    }
}