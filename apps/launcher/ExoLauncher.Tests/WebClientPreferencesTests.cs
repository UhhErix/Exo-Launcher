using System.Text.Json;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// web-client-preferences.json read through the real WebClientPreferences.
/// Ways it could fail: a music service saved before Cider was removed reads
/// back as "cider", which no room hosts any more, so the Music room and the
/// startup prewarm silently do nothing; the move rewrites other services or
/// drops the permission choices beside it; a file from when Exo could use the
/// Spotify app still holds spotifyApp, and that must not stop it loading.
/// </summary>
public sealed class WebClientPreferencesTests : IDisposable
{
    [Fact]
    public async Task AppleLyricsWorkByDefaultAndRespectOptOutAcrossReloadsAndRevocation()
    {
        const string uri = "am:songs:123";
        var reads = 0;
        var sends = 0;
        Task<JsonElement?> Current()
        {
            reads++;
            return Task.FromResult<JsonElement?>(JsonSerializer.SerializeToElement(new
            {
                song = new { title = "Song", artists = new[] { "Singer" }, durationMs = 180000 }
            }));
        }
        Task<SyncedLyrics.Lyrics?> Find(SyncedLyrics.Song song)
        {
            sends++;
            Assert.Equal(180, song.Seconds);
            return Task.FromResult<SyncedLyrics.Lyrics?>(new([new(720, "Line")], true));
        }
        void Set(string value) => WebClientPreferences.Save(JsonSerializer.SerializeToElement(new { appleLyrics = value }));
        Assert.Equal("allow", WebClientPreferences.Reload().AppleLyrics);
        Write("""{"appleLyrics":"ask","musicService":"apple","notifications":"block"}""");
        Assert.Equal("allow", WebClientPreferences.Reload().AppleLyrics);
        Assert.Null(await MusicEngineService.AppleLyricsLookupAsync(uri, null, Current, Find));
        Assert.Null(await MusicEngineService.AppleLyricsLookupAsync("am:albums:123", "lrclib", Current, Find));
        Assert.Equal(0, reads);
        var answer = await MusicEngineService.AppleLyricsLookupAsync(uri, "lrclib", Current, Find);
        var data = JsonSerializer.SerializeToElement(answer).GetProperty("data");
        Assert.True(data.GetProperty("synced").GetBoolean());
        Assert.Equal(720, data.GetProperty("lines")[0].GetProperty("start").GetInt32());
        Assert.Null(await MusicEngineService.AppleLyricsLookupAsync(uri, "lrclib", () =>
        {
            Set("block");
            return Current();
        }, Find));
        Assert.Equal(1, sends);
        Assert.Equal("block", WebClientPreferences.Reload().AppleLyrics);
        Assert.Equal("block", WebClientPreferences.Read().Notifications);
        var before = reads;
        Assert.Null(await MusicEngineService.AppleLyricsLookupAsync(uri, "lrclib", Current, Find));
        Assert.Equal(before, reads);
        Assert.Equal(1, sends);
        Set("allow");
        Assert.NotNull(await MusicEngineService.AppleLyricsLookupAsync(uri, "lrclib", Current, Find));
        Assert.Equal(2, sends);
    }

    [Fact]
    public async Task AcrossAlbumSearchRechecksTheCurrentSongAndOptOutAndSkipsInstrumentals()
    {
        void Set(string value) => WebClientPreferences.Save(JsonSerializer.SerializeToElement(new { appleLyrics = value }));
        Set("allow");
        var sends = 0;
        var reads = 0;
        var change = false;
        var block = false;
        Task<JsonElement?> Current()
        {
            if (++reads == 2 && block) Set("block");
            return Task.FromResult<JsonElement?>(JsonSerializer.SerializeToElement(new
            {
                song = new { title = change && reads == 2 ? "Next" : "Song", artists = new[] { "Singer" }, durationMs = 180000 }
            }));
        }
        Task<object?> Run(bool miss)
        {
            reads = 0;
            return MusicEngineService.AppleLyricsLookupAsync("am:songs:123", "lrclib", Current,
                _ => Task.FromResult<SyncedLyrics.Lyrics?>(new([], false, miss)), _ =>
                {
                    sends++;
                    return Task.FromResult<SyncedLyrics.Lyrics?>(new([new(123, "Line")], true));
                });
        }
        Assert.NotNull(await Run(false));
        Assert.Equal(0, sends);
        change = true;
        Assert.Null(await Run(true));
        change = false;
        block = true;
        Assert.Null(await Run(true));
        Assert.Equal(0, sends);
        block = false;
        Set("allow");
        Assert.NotNull(await Run(true));
        Assert.Equal(1, sends);
    }

    [Fact]
    public async Task AppleLyricsDistinguishMissingLyricsFromOfflineAndDropAnAnswerAfterRevocation()
    {
        void Set(string value) => WebClientPreferences.Save(JsonSerializer.SerializeToElement(new { appleLyrics = value }));
        Set("allow");
        Task<JsonElement?> Current() => Task.FromResult<JsonElement?>(JsonSerializer.SerializeToElement(new
        {
            song = new { title = "Song", artists = new[] { "Singer" }, durationMs = 135000 }
        }));
        async Task<JsonElement> Request(SyncedLyrics.Lyrics? lyrics) => JsonSerializer.SerializeToElement(
            await MusicEngineService.AppleLyricsLookupAsync("am:songs:123", "lrclib", Current, _ => Task.FromResult(lyrics)));
        var missing = await Request(new([], false));
        Assert.True(missing.GetProperty("ok").GetBoolean());
        Assert.Empty(missing.GetProperty("data").GetProperty("lines").EnumerateArray());
        var offline = await Request(null);
        Assert.False(offline.GetProperty("ok").GetBoolean());
        Assert.Null(await MusicEngineService.AppleLyricsLookupAsync("am:songs:123", "lrclib", Current, _ =>
        {
            Set("block");
            return Task.FromResult<SyncedLyrics.Lyrics?>(new([new(100, "Line")], true));
        }));
    }

    private readonly string? _prior = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "exo-webprefs-" + Guid.NewGuid().ToString("N"));

    public WebClientPreferencesTests()
    {
        Directory.CreateDirectory(_dir);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _dir);
    }

    public void Dispose()
    {
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _prior);
        try { DeletionGate.DeleteDirectory(_dir, true); } catch { }
    }

    private static void Write(string json) =>
        File.WriteAllText(Path.Combine(PathHelper.AppDataDir, "web-client-preferences.json"), json);

    [Fact]
    public void A_saved_Cider_choice_reads_as_Apple_Music()
    {
        Write("""{"musicService":"cider","microphone":"allow"}""");
        var options = WebClientPreferences.Reload();
        Assert.Equal("apple", options.MusicService);
        Assert.Equal("allow", options.Microphone);
        Assert.False(MusicWebPolicy.IsService("cider"));
    }

    [Fact]
    public void A_file_saved_with_the_old_Spotify_app_choice_still_loads()
    {
        Write("""{"musicService":"spotify","spotifyApp":true,"microphone":"block"}""");
        var options = WebClientPreferences.Reload();
        Assert.Equal("spotify", options.MusicService);
        Assert.Equal("block", options.Microphone);
    }

    [Theory]
    [InlineData("spotify")]
    [InlineData("apple")]
    [InlineData("youtube")]
    public void Other_services_read_back_unchanged(string service)
    {
        Write("{\"musicService\":\"" + service + "\"}");
        Assert.Equal(service, WebClientPreferences.Reload().MusicService);
    }

    [Theory]
    [InlineData(null, null, "spotify")]
    [InlineData("", null, "spotify")]
    [InlineData("unknown", null, "spotify")]
    [InlineData("spotify", "spotify", "spotify")]
    [InlineData("APPLE", "apple", "apple")]
    [InlineData("cider", "apple", "apple")]
    [InlineData("ytmusic", "youtube", "youtube")]
    [InlineData(" YouTube ", "youtube", "youtube")]
    public void Music_service_normalization_and_default_work(string? input, string? expectedNormalized, string expectedEffective)
    {
        Assert.Equal(expectedNormalized, WebClientPreferences.TryNormalizeMusicService(input));
        Assert.Equal(expectedEffective, WebClientPreferences.EffectiveMusicService(input));
    }

    [Fact]
    public void Settings_uiPrefs_projects_effective_music_service_without_mutating_source()
    {
        using var doc = System.Text.Json.JsonDocument.Parse("true");
        var source = new Dictionary<string, System.Text.Json.JsonElement>(StringComparer.Ordinal)
        {
            ["voiceChat"] = doc.RootElement.Clone(),
        };

        var merged = WebClientPreferences.BuildSettingsUiPrefs(source, "apple");

        Assert.False(source.ContainsKey(WebClientPreferences.UiPrefMusicServiceKey));
        Assert.Equal("apple", merged[WebClientPreferences.UiPrefMusicServiceKey].GetString());
        Assert.True(merged["voiceChat"].GetBoolean());
        Assert.Equal("spotify", WebClientPreferences.BuildSettingsUiPrefs(source, null)[WebClientPreferences.UiPrefMusicServiceKey].GetString());
    }

    [Fact]
    public void Extracting_music_service_from_uiPrefs_strips_it_and_keeps_other_prefs()
    {
        using var patch = System.Text.Json.JsonDocument.Parse("""{"exo.musicWebService":"youtube","voiceChat":false}""");
        var (service, remaining) = WebClientPreferences.ExtractMusicServiceFromUiPrefs(patch.RootElement);

        Assert.Equal("youtube", service);
        Assert.Single(remaining);
        Assert.False(remaining["voiceChat"].GetBoolean());
    }

    [Fact]
    public void SaveMusicService_normalizes_and_preserves_permissions()
    {
        Write("""{"microphone":"allow"}""");
        var saved = WebClientPreferences.SaveMusicService("ytmusic");

        Assert.Equal("youtube", saved.MusicService);
        Assert.Equal("allow", saved.Microphone);
        Assert.Equal("youtube", WebClientPreferences.Reload().MusicService);
        Assert.Throws<ArgumentException>(() => WebClientPreferences.SaveMusicService("invalid"));
    }
}
