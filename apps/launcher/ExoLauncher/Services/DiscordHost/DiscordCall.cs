using System.Text.Json;
using System.Text.Json.Serialization;
using static ExoLauncher.Services.DiscordHost.DiscordIpc;

namespace ExoLauncher.Services.DiscordHost;

internal sealed record DiscordVoiceState(string Link, bool InCall, bool Mute, bool Deaf)
{
    internal static readonly DiscordVoiceState Off = new("off", false, false, false);

    internal bool Ready => Link == "ready";

    [JsonIgnore(Condition = JsonIgnoreCondition.Never)]
    public DiscordCallChannel? Channel { get; init; }

    public DiscordCallPerson[] People { get; init; } = [];

    public bool Notifications { get; init; }
}

internal sealed record DiscordCallChannel(string Id, string Name, string Guild);

internal sealed record DiscordCallPerson(string Id, string Name, string Avatar, bool Speaking, bool Mute, bool Deaf);

internal sealed class DiscordCall
{
    internal const string Cdn = "https://cdn.discordapp.com/";
    private const int MaxVisible = 12;
    private readonly string? _self;
    private readonly string _name;
    private readonly List<Member> _members = [];

    internal string Id { get; }
    internal string? GuildId { get; }
    internal string Guild { get; set; } = "";

    internal DiscordCall(string id, JsonElement channel, string? self)
    {
        Id = id;
        _self = self;
        _name = Text(channel, "name") ?? "";
        GuildId = Text(channel, "guild_id");
        if (Field(channel, "voice_states") is { ValueKind: JsonValueKind.Array } states)
            foreach (var entry in states.EnumerateArray()) Apply("VOICE_STATE_CREATE", entry);
    }

    internal DiscordVoiceState Snapshot(DiscordVoiceState state)
    {
        var name = _name;
        if (string.IsNullOrEmpty(GuildId) && string.IsNullOrWhiteSpace(name))
            name = string.Join(", ", _members.Where(m => m.Id != _self).Select(m => m.Name));
        var channel = new DiscordCallChannel(Id, name, Guild);
        var people = _members.Take(MaxVisible).Select(m => m.Person).ToArray();
        if (state.Channel == channel && state.People.SequenceEqual(people)) return state;
        return state with { InCall = true, Channel = channel, People = people };
    }

    internal bool Apply(string evt, JsonElement data)
    {
        var user = Field(data, "user");
        var voice = Field(data, "voice_state");
        if ((Text(data, "channel_id") ?? Text(voice, "channel_id")) is { } channel && channel != Id) return false;
        var id = Text(user, "id") ?? Text(data, "user_id") ?? Text(voice, "user_id");
        if (string.IsNullOrEmpty(id)) return false;
        var index = _members.FindIndex(m => m.Id == id);
        var previous = index < 0 ? null : _members[index];
        Member next;
        switch (evt)
        {
            case "VOICE_STATE_DELETE":
                if (index < 0) return false;
                _members.RemoveAt(index);
                return true;
            case "SPEAKING_START":
            case "SPEAKING_STOP":
                if (previous is null) return false;
                next = previous with { Speaking = evt == "SPEAKING_START" };
                break;
            case "VOICE_STATE_CREATE":
            case "VOICE_STATE_UPDATE":
                next = (previous ?? new Member(id)).Update(data, user, voice);
                break;
            default:
                return false;
        }
        if (next == previous) return false;
        if (index >= 0) _members[index] = next;
        else if (id == _self) _members.Insert(0, next);
        else _members.Add(next);
        return true;
    }

    private sealed record Member(string Id)
    {
        private string? Nick { get; init; }
        private string? GlobalName { get; init; }
        private string Username { get; init; } = "";
        private string? Hash { get; init; }
        private bool SelfMute { get; init; }
        private bool Mute { get; init; }
        private bool SelfDeaf { get; init; }
        private bool Deaf { get; init; }
        internal bool Speaking { get; init; }

        internal string Name => Nick ?? GlobalName ?? Username;

        internal DiscordCallPerson Person
        {
            get
            {
                ulong.TryParse(Id, out var snowflake);
                var avatar = string.IsNullOrEmpty(Hash)
                    ? $"{Cdn}embed/avatars/{(snowflake >> 22) % 6}.png"
                    : $"{Cdn}avatars/{Id}/{Hash}.png?size=64";
                return new(Id, Name, avatar, Speaking, SelfMute || Mute, SelfDeaf || Deaf);
            }
        }

        internal Member Update(JsonElement data, JsonElement user, JsonElement voice) => this with
        {
            Nick = UpdatedText(data, "nick", Nick),
            GlobalName = UpdatedText(user, "global_name", GlobalName),
            Username = Text(user, "username") ?? Username,
            Hash = UpdatedText(user, "avatar", Hash),
            Speaking = Flag(data, "speaking", Speaking),
            SelfMute = Flag(voice, "self_mute", Flag(data, "self_mute", SelfMute)),
            Mute = Flag(voice, "mute", Flag(data, "mute", Mute)),
            SelfDeaf = Flag(voice, "self_deaf", Flag(data, "self_deaf", SelfDeaf)),
            Deaf = Flag(voice, "deaf", Flag(data, "deaf", Deaf)),
        };

        private static string? UpdatedText(JsonElement data, string key, string? previous) =>
            Field(data, key).ValueKind == JsonValueKind.Undefined ? previous : Text(data, key);
    }
}