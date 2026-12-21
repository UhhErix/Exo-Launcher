using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[Collection(AppleMusicTokenState.Name)]
public sealed class AppleMusicApiLiveTests
{
    [Fact]
    public async Task PublicFixtureHasTimedLyricsWithoutAnAppleAccount()
    {
        if (Environment.GetEnvironmentVariable("EXO_LRCLIB_LIVE") != "1")
        {
            Assert.Skip("Live public lyrics check requires EXO_LRCLIB_LIVE=1.");
            return;
        }
        var lyrics = await SyncedLyrics.FindAsync(new("Hello", "Adele", "25", 295));
        Assert.NotNull(lyrics);
        Assert.True(lyrics.Synced);
        Assert.Contains(lyrics.Lines, line => line.Start > 0 && line.Text.Length > 0);
        var alternate = await SyncedLyrics.SearchAsync(new("Hello", "Adele", "Different edition", 295));
        Assert.NotNull(alternate);
        Assert.True(alternate.Synced);
        Assert.Contains(alternate.Lines, line => line.Start > 0 && line.Text.Length > 0);
    }

    [Fact]
    public async Task CatalogueAnswersInTheRoomsShapes()
    {
        if (Environment.GetEnvironmentVariable("EXO_APPLE_MUSIC_LIVE") != "1" ||
            !AppleMusicTokenProvider.LocalKeyArmed(Environment.GetEnvironmentVariable(AppleMusicTokenProvider.KeyFileVariable)))
        {
            Assert.Skip("Live Apple Music checks need EXO_APPLE_MUSIC_LIVE=1 and EXO_APPLE_MUSIC_KEY_FILE on this PC.");
            return;
        }
        AppleMusicTokenProvider.ResetForTests();
        using var client = new AppleMusicApiClient(
            () => AppleMusicTokenProvider.GetAsync(CancellationToken.None),
            () => AppleMusicUserToken.Read());
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(60));

        var search = await client.SearchAsync("adele", timeout.Token);
        Assert.False(search.ContainsKey("error"), "catalogue search was refused");
        var tracks = Assert.IsType<List<Dictionary<string, object?>>>(search["tracks"]);
        Assert.NotEmpty(tracks);
        Assert.StartsWith("am:songs:", (string)tracks[0]["uri"]!);
        Assert.False(string.IsNullOrWhiteSpace((string)tracks[0]["title"]!));

        var browse = await client.BrowseAsync(timeout.Token);
        Assert.False(browse.ContainsKey("error"), "browse was refused");
        var sections = Assert.IsType<List<Dictionary<string, object?>>>(browse["sections"]);
        Assert.NotEmpty(sections);
        Assert.Contains(sections, s => string.Equals((string)s["title"]!, "New releases & mixes", StringComparison.Ordinal));
        Assert.False((bool)browse["duplicate"]!);

        var radio = await client.RadioAsync(timeout.Token);
        Assert.False(radio.ContainsKey("error"), "radio was refused");
        var radioSections = Assert.IsType<List<Dictionary<string, object?>>>(radio["sections"]);
        Assert.Contains(radioSections, s => string.Equals((string)s["title"]!, "Live radio", StringComparison.Ordinal));
        Assert.Contains(radioSections, s => ((string)s["title"]!).EndsWith(" stations", StringComparison.Ordinal));
        Assert.False((bool)radio["duplicate"]!);

        var artists = Assert.IsType<List<Dictionary<string, object?>>>(search["artists"]);
        if (artists.Count > 0)
        {
            var page = await client.PageAsync("artist", (string)artists[0]["uri"]!, 0, timeout.Token);
            Assert.False(page.ContainsKey("error"), "artist page was refused");
            Assert.IsType<Dictionary<string, object?>>(page["header"]);
        }
    }
}