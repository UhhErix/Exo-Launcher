using System.Text.Json;
using ExoLauncher.Models;
using ExoLauncher.Services;
using TitleMap = ExoLauncher.Services.CoverArtService.SteamTitleMap;

namespace ExoLauncher.Tests;

public sealed class SteamArtworkTitleTests : IDisposable
{
    private readonly string _dir = Directory.CreateDirectory(Path.Combine(Path.GetTempPath(), "exo-titles-" + Guid.NewGuid().ToString("N"))).FullName;
    private string FileName => Path.Combine(_dir, "title-steam-map.json");

    public void Dispose() => DeletionGate.DeleteDirectory(_dir, recursive: true);

    private static GameEntry Game(string id, string title) => new() { Id = "local:title-test-" + id, Title = title, Store = StoreKind.Local };
    private static string Binding(GameEntry game) => CoverArtService.GameTitleBindingKey(game.Id);
    private static string Key(GameEntry game) => CoverArtService.NormalizedTitleBinding(game.Title);
    private Dictionary<string, string> Saved() => JsonSerializer.Deserialize<Dictionary<string, string>>(File.ReadAllBytes(FileName))!;

    [Fact]
    public void CamelAndDigitBoundariesAreStableAcrossLetterCategories()
    {
        const string symbols = "aAZz0١９åÄKΣςİı東界Ⅳ -_™\u0301\ud800\udfff";
        foreach (var left in symbols)
        foreach (var right in symbols)
        {
            var joined = string.Concat(left, right);
            var split = CoverArtService.SplitCamelTitle(joined);
            var gap = (char.IsLower(left) && char.IsUpper(right)) ||
                      (char.IsDigit(left) && char.IsLetter(right)) ||
                      (char.IsLetter(left) && char.IsDigit(right));
            Assert.Equal(gap ? left + " " + right : joined, split);
            Assert.Equal(split, CoverArtService.SplitCamelTitle(split));
        }
    }

    [Fact]
    public void BindingsPreserveTitleWordsAcrossEditionLabelsAndStoreSuffixes()
    {
        string[] suffixes = ["", " (Steam)", " (Epic)", " (GOG)", " - Deluxe Edition", " Remastered", " Game of the Year", " Legendary Edition"];
        foreach (var suffix in suffixes)
        foreach (var (title, expected) in new[]
        {
            ("ForzaHorizon5", "forza horizon 5"),
            ("  Halo™Infinite  ", "halo infinite"),
            ("Baldur’s  Gate3", "baldurs gate 3"),
            ("Pokémon®Legends", "pokémon legends"),
            ("夜7駅", "夜 7 駅"),
        })
            Assert.Equal(expected, CoverArtService.NormalizedTitleBinding(title + suffix));
    }

    [Fact]
    public void RepeatedTitleBindingsAvoidPerLookupTablesAndCharacterLists()
    {
        string[] titles = ["ForzaHorizon5", "The Outer Worlds", "Baldur’s Gate 3", "Portal 2 (Steam)",
            "HaloInfinite", "The Witcher 3 - Game of the Year Edition", "Stardew Valley", "The Last of Us™ Part I"];
        foreach (var title in titles) Assert.NotEmpty(CoverArtService.NormalizedTitleBinding(title));
        var before = GC.GetAllocatedBytesForCurrentThread();
        var chars = 0;
        for (var i = 0; i < 32; i++)
            foreach (var title in titles) chars += CoverArtService.NormalizedTitleBinding(title).Length;
        var allocated = GC.GetAllocatedBytesForCurrentThread() - before;
        Assert.True(chars > 0);
        Assert.InRange(allocated, 0, 96 * 1024);
    }

    [Fact]
    public void MaintenanceBeforeFirstLookupAndUnchangedSavesLeaveTheFileAlone()
    {
        var game = Game("known", "Zzyq Known");
        var initial = JsonSerializer.Serialize(new Dictionary<string, string>
        {
            [game.Id] = "123456", [Binding(game)] = Key(game),
        });
        File.WriteAllText(FileName, initial);
        File.SetLastWriteTimeUtc(FileName, new DateTime(2023, 1, 1, 0, 0, 0, DateTimeKind.Utc));
        var stamp = File.GetLastWriteTimeUtc(FileName);
        var map = new TitleMap(FileName);
        map.Save();
        Assert.Equal(initial, File.ReadAllText(FileName));
        for (var i = 0; i < 20; i++)
        {
            Assert.Equal("123456", map.Find(game, [Key(game)]));
            map.Bind(game, "123456");
            map.Save();
        }
        Assert.Equal(stamp, File.GetLastWriteTimeUtc(FileName));
        Assert.Equal(initial, File.ReadAllText(FileName));
    }

    [Theory]
    [InlineData("123456", "123456")]
    [InlineData("234567", "234567")]
    [InlineData(null, null)]
    public void ALegacyIdNeedsItsTitleToConfirmIt(string? alias, string? expected)
    {
        var game = Game("legacy", "Zzyq Legacy");
        var data = new Dictionary<string, object?> { ["broken"] = 42, [game.Id] = "123456", [Key(game)] = alias };
        File.WriteAllText(FileName, JsonSerializer.Serialize(data));
        var map = new TitleMap(FileName);
        Assert.Equal(expected, map.Find(game, [Key(game)]));
        map.Save();
        var saved = Saved();
        Assert.Equal(expected, saved.GetValueOrDefault(game.Id));
        Assert.Equal(expected is null ? null : Key(game), saved.GetValueOrDefault(Binding(game)));
        Assert.Equal(expected, new TitleMap(FileName).Find(game, [Key(game)]));
    }

    [Fact]
    public void RenamingTheSameIdCannotCarryItsPreviousArtworkAssociation()
    {
        var map = new TitleMap(FileName);
        var game = Game("rename", "Zzyq One");
        var renamed = Game("rename", "Zzyq Two");
        map.Bind(game, "123456");
        map.Save();
        Assert.Null(map.Find(renamed, [Key(renamed)]));
        map.Save();
        Assert.DoesNotContain(game.Id, Saved());
        Assert.DoesNotContain(Binding(game), Saved());
    }

    [Fact]
    public void AReadOrWriteConflictNeverDiscardsAnExistingMappingOrAnUnsavedOne()
    {
        var first = Game("first", "Zzyq First");
        var other = Game("other", "Zzyq Other");
        var prior = new TitleMap(FileName);
        prior.Bind(first, "123456");
        prior.Save();
        var map = new TitleMap(FileName);
        using (File.Open(FileName, FileMode.Open, FileAccess.Read, FileShare.None))
        {
            map.Bind(other, "234567");
            map.Save();
        }
        Assert.Equal("123456", map.Find(first, [Key(first)]));
        using (File.Open(FileName, FileMode.Open, FileAccess.Read, FileShare.Read)) map.Save();
        map.Save();
        var next = new TitleMap(FileName);
        Assert.Equal("123456", next.Find(first, [Key(first)]));
        Assert.Equal("234567", next.Find(other, [Key(other)]));
    }

    [Fact]
    public void MissesExpireInTheRunningHostAndCanBeExplicitlyClearedAcrossAliases()
    {
        var now = DateTimeOffset.FromUnixTimeSeconds(DateTimeOffset.UtcNow.ToUnixTimeSeconds());
        string[] keys = ["zzyqmissing", "zzyq missing"];
        var map = new TitleMap(FileName);
        map.RememberMiss(keys[1], now);
        map.Save();
        foreach (var session in new[] { map, new TitleMap(FileName) })
        {
            Assert.True(session.Suppressed(keys, now));
            Assert.True(session.Suppressed(keys, now + CoverArtService.NegativeTitleMapTtl - TimeSpan.FromSeconds(1)));
            Assert.False(session.Suppressed(keys, now + CoverArtService.NegativeTitleMapTtl));
            Assert.False(session.Suppressed(keys, now - TimeSpan.FromSeconds(1)));
        }
        map.RememberMiss(keys[0], now);
        map.ForgetMiss(keys);
        map.Save();
        Assert.False(new TitleMap(FileName).Suppressed(keys, now));
    }

    [Fact]
    public void CachePressureCanOnlyEvictWholeBindings()
    {
        var map = new TitleMap(FileName);
        for (var i = 0; i < 2 * CoverArtService.CacheEntryCap; i++)
            map.Bind(Game(i.ToString(), "Zzyq Binding " + i), (i + 1).ToString());
        map.Save();
        var saved = Saved();
        var rows = saved.Where(row => row.Key.StartsWith("local:", StringComparison.Ordinal)).ToArray();
        Assert.InRange(rows.Length, 1, CoverArtService.CacheEntryCap);
        Assert.Equal(rows.Length, saved.Count(row => row.Key.StartsWith("@title:", StringComparison.Ordinal)));
        foreach (var (id, value) in rows)
            Assert.Equal("zzyq binding " + (int.Parse(value) - 1), saved[CoverArtService.GameTitleBindingKey(id)]);
    }

    [Fact]
    public async Task ConcurrentChangesAndSavesKeepIdsPairedWithTheirOwnTitles()
    {
        var map = new TitleMap(FileName);
        var ct = TestContext.Current.CancellationToken;
        var games = new[] { Game("shared", "Zzyq North"), Game("shared", "Zzyq South") };
        var workers = games.Select((game, index) => Task.Run(() =>
        {
            for (var round = 0; round < 40; round++)
            {
                map.Bind(game, (index + 1).ToString());
                map.Save();
                using var stream = new FileStream(FileName, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
                var saved = JsonSerializer.Deserialize<Dictionary<string, string>>(stream)!;
                Assert.Equal(Key(games[int.Parse(saved[game.Id]) - 1]), saved[Binding(game)]);
            }
        }, ct));
        await Task.WhenAll(workers);
        map.Save();
        var last = Saved();
        var winner = games[int.Parse(last[games[0].Id]) - 1];
        Assert.Equal(last[winner.Id], new TitleMap(FileName).Find(winner, [Key(winner)]));
    }
}
