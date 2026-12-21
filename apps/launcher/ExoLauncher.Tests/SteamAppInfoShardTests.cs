using System.Buffers.Binary;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using ExoLauncher.Adapters;
using ExoLauncher.Models;
using ExoLauncher.Services;
using static ExoLauncher.Services.AntiCheatCheck;

namespace ExoLauncher.Tests;

/// <summary>
/// Ways reading Steam's sharded appinfo (<c>appcache/appinfo/appinfo_XX.vdf</c>, magic 0x0756442A, since November 2026)
/// could fail, on small shards built the way Steam lays them out (no real records):
/// - the old single-file path is still the only one read, so every name, record and anti-cheat word is silently missing;
/// - a stale appinfo.vdf beside the shards wins over them, or a file that only looks like a shard is read;
/// - an index entry longer than usual, an unknown key or value type, or a key table entry Exo doesn't know throws the
///   walk off;
/// - a shard cut short or with a record Steam is still writing (its hash doesn't match) is taken as whole, so an
///   anti-cheat word goes missing instead of "cannot tell";
/// - a header that lies (sizes, counts, shard index) reads past the file;
/// - an app in a later shard is not found, or launch entries lose their per-entry OS and branch;
/// - a cold load that met a shard mid-write keeps the partial name catalog for the whole ten-minute reload window.
/// </summary>
[Collection(SteamTransferCollection.Name)]
public sealed class SteamAppInfoShardTests : IDisposable
{
    private readonly string _root = Directory.CreateTempSubdirectory("exo-shards-").FullName;

    public void Dispose() => DeletionGate.DeleteDirectory(_root, recursive: true);

    private const uint Magic = 0x0756442A;

    /// <summary>Binary KeyValues whose keys are indexes into a shard's key table, added as they are first used.</summary>
    private sealed class Kv(List<string> keys)
    {
        private readonly MemoryStream _s = new();
        private Kv Key(byte kind, string key)
        {
            var at = keys.IndexOf(key);
            if (at < 0) { at = keys.Count; keys.Add(key); }
            _s.WriteByte(kind);
            _s.Write(BitConverter.GetBytes(at));
            return this;
        }
        internal Kv Open(string key) => Key(0, key);
        internal Kv Str(string key, string value) { Key(1, key); _s.Write(Encoding.UTF8.GetBytes(value)); _s.WriteByte(0); return this; }
        internal Kv Int(string key, int value) { Key(2, key); _s.Write(BitConverter.GetBytes(value)); return this; }
        internal Kv U64(string key, ulong value) { Key(7, key); _s.Write(BitConverter.GetBytes(value)); return this; }
        internal Kv Close() { _s.WriteByte(8); return this; }
        internal byte[] Bytes => _s.ToArray();
    }

    /// <summary>
    /// A shard as Steam writes it: the 44-byte header, the index (each entry with <paramref name="more"/> bytes after its
    /// first 16), the shared key table, then each record as a SHA-1 of its key values and the key values.
    /// </summary>
    private static byte[] Shard(uint index, List<string> keys, (uint AppId, byte[] Kv)[] apps, int more = 64)
    {
        var data = new MemoryStream();
        var entries = new MemoryStream();
        foreach (var (appId, kv) in apps)
        {
            var offset = (uint)data.Length;
            data.Write(SHA1.HashData(kv));
            data.Write(kv);
            var head = new byte[16].AsSpan();
            BinaryPrimitives.WriteUInt32LittleEndian(head, appId);
            BinaryPrimitives.WriteUInt32LittleEndian(head[4..], offset);
            BinaryPrimitives.WriteUInt32LittleEndian(head[8..], (uint)(data.Length - offset));
            BinaryPrimitives.WriteUInt32LittleEndian(head[12..], (uint)more);
            entries.Write(head);
            var rest = new byte[more];
            rest[0] = 0x2a; // a change number Exo doesn't read
            entries.Write(rest);
        }
        var table = new MemoryStream();
        foreach (var key in keys) { table.Write(Encoding.UTF8.GetBytes(key)); table.WriteByte(0); }
        var header = new byte[44];
        uint[] fields = [Magic, 1, index, 256, (uint)apps.Length, (uint)entries.Length, (uint)keys.Count, (uint)table.Length, (uint)data.Length];
        for (var i = 0; i < fields.Length; i++) BinaryPrimitives.WriteUInt32LittleEndian(header.AsSpan(i * 4), fields[i]);
        return [.. header, .. entries.ToArray(), .. table.ToArray(), .. data.ToArray()];
    }

    private static byte[] Game(List<string> keys, uint appId, string name, bool vac = false) =>
        new Kv(keys).Open("appinfo").Int("appid", (int)appId).Open("common").Str("name", name).Str("type", "Game")
            .Open("category").Str(vac ? "category_8" : "category_2", "1").Close().Close().Close().Bytes;

    /// <summary>A game with Steam's two Play entries for a game that ships without its anti-cheat for offline play.</summary>
    private static byte[] TwoWayGame(List<string> keys) =>
        new Kv(keys).Open("appinfo").Int("appid", 9100).Open("common").Str("name", "Court Game").Str("type", "Game").Close()
            .Open("config").Str("installdir", "Court Game").Open("launch")
                .Open("0").Str("executable", "start_protected_game.exe").Str("type", "default")
                    .Open("description_loc").Str("english", "Play Court Game").Close().Str("description", "Play Court Game")
                    .Open("config").Str("oslist", "windows").Close().Close()
                .Open("1").Str("executable", "CourtGame.exe").Str("arguments", "-offline").Str("type", "option1")
                    .Open("description_loc").Str("english", "Court Game without anti-cheat (offline only)").Close()
                    .Str("workingdir", "bin").Str("vacmodulefilename", "none")
                    .Open("config").Str("oslist", "windows").Str("BetaKey", "public_test").Str("realm", "Steam").Close().Close()
                .Open("2").Str("type", "none").Str("description", "No program").Close()
            .Close().Close()
            .Open("extended").U64("some_future_id", 1UL << 40).Close()
            .Close().Bytes;

    private void WriteShard(uint index, byte[] bytes)
    {
        var folder = Directory.CreateDirectory(Path.Combine(_root, "appcache", "appinfo")).FullName;
        File.WriteAllBytes(Path.Combine(folder, $"appinfo_{index:x2}.vdf"), bytes);
    }

    private sealed class LibraryPage : IHostTransport
    {
        public event Action<string>? MessageReceived { add { } remove { } }
        public event Action? SessionReset { add { } remove { } }
        private readonly System.Threading.Channels.Channel<JsonElement> _updates =
            System.Threading.Channels.Channel.CreateUnbounded<JsonElement>();

        public void PostJson(string json)
        {
            using var doc = JsonDocument.Parse(json);
            if (doc.RootElement.TryGetProperty("event", out var name) && name.GetString() == "library.updated")
                _updates.Writer.TryWrite(doc.RootElement.GetProperty("data").GetProperty("games")[0].Clone());
        }

        public Task<JsonElement> NextGameAsync() => _updates.Reader.ReadAsync(TestContext.Current.CancellationToken)
            .AsTask().WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);

        public void Detach() { }
        public void Dispose() => _updates.Writer.TryComplete();
    }

    [Fact]
    public async Task LibraryPageReceivesAChangedGenreEvenWhenTheTagCountIsUnchanged()
    {
        var oldDir = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _root);
        try
        {
            var game = new GameEntry
            {
                Id = "steam:9100007", Store = StoreKind.Steam, LaunchTarget = "9100007",
                Title = "Silver Path", Installed = true, Owned = true,
            };
            LibraryDiskCache.Save([game], new Dictionary<string, string?>());
            var services = new AppServices(new AppUpdateService(), adapters: []);
            using var page = new LibraryPage();
            var bridge = new WebHostBridge(services, () => throw new InvalidOperationException(), new NoopFpsPlatform());
            bridge.Attach(page);
            try
            {
                await services.Library.WarmFromDiskAsync();
                services.Library.RefreshCovers();
                string? previous = null;
                foreach (var (genre, expected) in new[] { ("1", "action"), ("9", "racing") })
                {
                    var keys = new List<string>();
                    var kv = new Kv(keys).Open("appinfo").Open("common").Str("type", "Game").Str("name", game.Title)
                        .Open("genres").Str("0", genre).Close().Close().Close().Bytes;
                    WriteShard(1, Shard(1, keys, [(9100007, kv)]));
                    SteamAppInfoNames.Load(_root);
                    SteamAppInfoNames.RetainOnly(new HashSet<string> { game.LaunchTarget });
                    bridge.OnLibraryUpdated();
                    var row = await page.NextGameAsync();
                    var card = string.Join(';', row.EnumerateObject().Where(p => p.Name != "tags"));
                    if (previous is not null) Assert.Equal(previous, card);
                    previous = card;
                    Assert.Equal(game.Title, row.GetProperty("title").GetString());
                    Assert.Equal(expected, Assert.Single(row.GetProperty("tags").EnumerateArray()).GetString());
                }
            }
            finally
            {
                bridge.Detach();
                services.Shutdown();
            }
        }
        finally { Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, oldDir); }
    }

    [Fact]
    public void LibraryScanAllocationsDoNotGrowWithUnusedSteamMetadata()
    {
        static byte[] Catalog(string payload)
        {
            var keys = new List<string>();
            var apps = Enumerable.Range(1, 219).Select(i =>
            {
                var kv = new Kv(keys).Open("appinfo").Open("common").Str("type", "Game")
                    .Open("associations");
                for (var n = 0; n < 24; n++) kv.Open(n.ToString()).Str("name", payload).Close();
                kv.Close().Str("name", $"Île {i}").Open("genres").Str("0", "1").Close().Close()
                    .Open("depots").Open("100").Open("manifests").Open("public")
                    .Str("gid", payload).Str("size", "1024").Str("download", "900");
                return ((uint)i, kv.Close().Close().Close().Close().Close().Bytes);
            }).ToArray();
            return Shard(1, keys, apps);
        }

        static long Scan(byte[] data)
        {
            var before = GC.GetAllocatedBytesForCurrentThread();
            var names = SteamAppInfoNames.Parse(data);
            var bytes = GC.GetAllocatedBytesForCurrentThread() - before;
            Assert.Equal(219, names.Count);
            Assert.Equal(new SteamAppInfoNames.Entry("Île 219", "Game", "", "action", 1024, 900), names["219"]);
            return bytes;
        }

        var empty = Catalog("");
        var populated = Catalog(new string('x', 128));
        _ = Scan(empty);
        _ = Scan(populated);
        var baseline = Scan(empty);
        var actual = Scan(populated);
        TestContext.Current.TestOutputHelper?.WriteLine($"219 Steam records: empty={baseline}, populated={actual}");
        Assert.Equal(baseline, actual);
        Assert.Equal(actual, Scan(populated));
        Assert.Equal(baseline, Scan(empty));
        Assert.True(actual < 150_000, $"219 Steam records allocated {actual} bytes");
    }

    [Fact]
    public void ReadsNamesTypesAndParentsFromAShard()
    {
        var keys = new List<string>();
        var dlc = new Kv(keys).Open("appinfo").Open("common").Str("name", " Bonus Pack ").Str("type", "DLC").Int("parent", 9100).Close().Close().Bytes;
        var names = SteamAppInfoNames.Parse(Shard(0x12, keys, [(9100, TwoWayGame(keys)), (9101, dlc)]));
        Assert.Equal(new SteamAppInfoNames.Entry("Court Game", "Game", ""), names["9100"]);
        Assert.Equal(new SteamAppInfoNames.Entry("Bonus Pack", "DLC", "9100"), names["9101"]);
    }

    // The Library's search reads genres and modes from here: a genre written as a number or a string, a category set to 0
    // (Steam's way of saying no), an id Exo doesn't know, and a "genres" key outside common must each be read right.
    [Fact]
    public void ReadsGenresAndModesAsThePageWordsThem()
    {
        var keys = new List<string>();
        var racer = new Kv(keys).Open("appinfo").Open("common").Str("name", "Rally").Str("type", "Game")
            .Open("genres").Str("0", "9").Int("1", 1).Str("2", "9999").Close()
            .Open("category").Str("category_2", "1").Str("category_39", "1").Str("category_1", "0").Str("category_77", "1").Close()
            .Close().Open("extended").Open("genres").Str("0", "3").Close().Close().Close().Bytes;
        var plain = new Kv(keys).Open("appinfo").Open("common").Str("name", "Plain").Str("type", "Game").Close().Close().Bytes;
        var names = SteamAppInfoNames.Parse(Shard(0x01, keys, [(500, racer), (501, plain)]));
        Assert.Equal("action,racing,single-player,co-op,local co-op", names["500"].Tags);
        Assert.Equal("", names["501"].Tags);
        Assert.Equal(new SteamAppInfoNames.Entry("Plain", "Game", ""), names["501"]);
    }

    [Fact]
    public void ReadsLaunchEntriesWithUnknownFieldsAndALongerIndexEntry()
    {
        var keys = new List<string>();
        var shard = Shard(0x12, keys, [(9000, Game(keys, 9000, "Other")), (9100, TwoWayGame(keys))], more: 0x44);
        var app = SteamAppInfoNames.ReadApps(shard, new HashSet<uint> { 9100 })[9100];
        Assert.Equal("Court Game", app.Section("common").Value("name"));
        Assert.Equal(
            [
                new SteamAppInfoNames.LaunchEntry("0", "start_protected_game.exe", "", "Play Court Game", "default", "", "windows", ""),
                new SteamAppInfoNames.LaunchEntry("1", "CourtGame.exe", "-offline", "Court Game without anti-cheat (offline only)", "option1", "bin", "windows", "public_test"),
            ],
            SteamAppInfoNames.LaunchEntries(app));
        Assert.Equal((1UL << 40).ToString(System.Globalization.CultureInfo.InvariantCulture), app.Section("extended").Value("some_future_id"));
        Assert.Empty(SteamAppInfoNames.LaunchEntries(SteamKeyValues.Empty));
    }

    [Fact]
    public void EmptyShardsNeverInvalidateTheOtherShardsOrInventAnApp()
    {
        for (uint index = 0; index < 256; index++)
        {
            var empty = Shard(index, [], []);
            Assert.True(SteamAppInfoNames.EachApp(empty, (_, _) => Assert.Fail("An empty shard reported an app")));
            Assert.Empty(SteamAppInfoNames.Parse(empty));
            foreach (var offset in new[] { 16, 20, 24, 28, 32 })
            {
                BinaryPrimitives.WriteUInt32LittleEndian(empty.AsSpan(offset), 1);
                Assert.False(SteamAppInfoNames.EachApp(empty, (_, _) => Assert.Fail("A partial header reported an app")));
                BinaryPrimitives.WriteUInt32LittleEndian(empty.AsSpan(offset), 0);
            }
            Assert.False(SteamAppInfoNames.EachApp(empty[..^1], (_, _) => { }));
            Assert.False(SteamAppInfoNames.EachApp([.. empty, 0], (_, _) => { }));
        }

        var keys = new List<string>();
        WriteShard(0, Shard(0, [], []));
        WriteShard(1, Shard(1, keys, [(1000, Game(keys, 1000, "Shooter", vac: true)), (2000, Game(keys, 2000, "Puzzle"))]));
        WriteShard(255, Shard(255, [], []));
        var steam = new SteamVacFile(() => SteamAppInfoNames.Inspect(_root));
        Assert.Equal(SteamWord.Vac, steam.Word(1000));
        Assert.Equal(SteamWord.None, steam.Word(2000));
        Assert.Equal(SteamWord.CannotTell, steam.Word(3000));
        Assert.Equal(1, steam.Parses);
    }

    [Fact]
    public void AShardCutShortOrMidWriteIsNotWhole()
    {
        var keys = new List<string>();
        var whole = Shard(3, keys, [(1000, Game(keys, 1000, "First", vac: true)), (2000, Game(keys, 2000, "Second"))]);
        Assert.True(SteamAppInfoNames.EachApp(whole, (_, _) => { }));
        foreach (var cut in new[] { 1, 30, whole.Length - 44, whole.Length - 1 })
        {
            Assert.False(SteamAppInfoNames.EachApp(whole[..^cut], (_, _) => { }));
            Assert.Empty(SteamAppInfoNames.Parse(whole[..^cut]));
        }
        // Steam rewriting the second record in place: its hash no longer matches. The first was read, the file isn't whole.
        var torn = (byte[])whole.Clone();
        torn[^3] ^= 0xff;
        var seen = new List<uint>();
        Assert.False(SteamAppInfoNames.EachApp(torn, (id, _) => seen.Add(id)));
        Assert.Equal([1000u], seen);
    }

    [Fact]
    public void AHeaderThatLiesIsRefused()
    {
        var keys = new List<string>();
        var good = Shard(5, keys, [(1000, Game(keys, 1000, "Only"))]);
        Assert.Single(SteamAppInfoNames.Parse(good));
        byte[] With(int at, uint value)
        {
            var copy = (byte[])good.Clone();
            BinaryPrimitives.WriteUInt32LittleEndian(copy.AsSpan(at), value);
            return copy;
        }
        Assert.False(SteamAppInfoNames.EachApp(With(8, 256), (_, _) => { }));           // shard index past the count
        Assert.False(SteamAppInfoNames.EachApp(With(12, 0), (_, _) => { }));            // no shards
        Assert.False(SteamAppInfoNames.EachApp(With(16, 2), (_, _) => { }));            // more apps than the index holds
        Assert.False(SteamAppInfoNames.EachApp(With(20, uint.MaxValue), (_, _) => { })); // sizes past the file
        Assert.False(SteamAppInfoNames.EachApp(With(24, 1_000_001), (_, _) => { }));    // absurd key count
        Assert.False(SteamAppInfoNames.EachApp(With(24, (uint)keys.Count + 1), (_, _) => { })); // a key the table lacks
        Assert.False(SteamAppInfoNames.EachApp(With(44 + 12, 0x10000), (_, _) => { })); // an entry running past the index
        Assert.False(SteamAppInfoNames.EachApp(With(44 + 8, 4), (_, _) => { }));        // a record too short for its hash
        Assert.False(SteamAppInfoNames.EachApp(good[..43], (_, _) => { }));
        Assert.False(SteamAppInfoNames.IsKnownFormat(With(0, 0x0756442B)));
        Assert.True(SteamAppInfoNames.IsKnownFormat(good));
    }

    [Fact]
    public void TheShardsAreReadAndAStaleSingleFileBesideThemIsNot()
    {
        Assert.Empty(SteamAppInfoNames.Files(_root));
        var appcache = Directory.CreateDirectory(Path.Combine(_root, "appcache")).FullName;
        File.WriteAllBytes(Path.Combine(appcache, "appinfo.vdf"), [1, 2, 3]);
        Assert.Equal([Path.Combine(appcache, "appinfo.vdf")], SteamAppInfoNames.Files(_root));

        var k1 = new List<string>();
        var k2 = new List<string>();
        WriteShard(0x00, Shard(0x00, k1, [(1000, Game(k1, 1000, "First"))]));
        WriteShard(0xfe, Shard(0xfe, k2, [(9100, TwoWayGame(k2))]));
        File.WriteAllText(Path.Combine(appcache, "appinfo", "appinfo_zz.vdf"), "not a shard");
        File.WriteAllText(Path.Combine(appcache, "appinfo", "appinfo_100.vdf"), "not a shard");
        var files = SteamAppInfoNames.Files(_root).Select(Path.GetFileName);
        Assert.Equal(["appinfo_00.vdf", "appinfo_fe.vdf"], files);

        var apps = SteamAppInfoNames.ReadApps(_root, new HashSet<uint> { 9100, 1000, 77 });
        Assert.Equal([1000u, 9100u], apps.Keys.Order());
        Assert.Equal("CourtGame.exe", SteamAppInfoNames.LaunchEntries(apps[9100])[1].Executable);
        Assert.Empty(SteamAppInfoNames.ReadApps(_root, new HashSet<uint>()));

        var names = SteamAppInfoNames.LoadAt(_root, DateTime.UtcNow);
        Assert.Equal("First", names["1000"].Name);
        Assert.Equal("Court Game", names["9100"].Name);
    }

    [Fact]
    public void AColdLoadThatMetAShardMidWriteIsReadAgainSoon()
    {
        var k1 = new List<string>();
        var k2 = new List<string>();
        WriteShard(0x01, Shard(0x01, k1, [(1000, Game(k1, 1000, "First"))]));
        var second = Shard(0x02, k2, [(2000, Game(k2, 2000, "Second"))]);
        WriteShard(0x02, second[..^5]);
        var now = new DateTime(2026, 11, 18, 12, 0, 0, DateTimeKind.Utc);
        var names = SteamAppInfoNames.LoadAt(_root, now);
        Assert.Equal("First", names["1000"].Name);
        Assert.False(names.ContainsKey("2000"));

        WriteShard(0x02, second);
        // Within the short window the partial catalog still answers (no re-parse on every call) ...
        Assert.False(SteamAppInfoNames.LoadAt(_root, now + TimeSpan.FromSeconds(5)).ContainsKey("2000"));
        // ... and soon after it is read again, long before the ten-minute reload.
        names = SteamAppInfoNames.LoadAt(_root, now + SteamAppInfoNames.PartialTtl + TimeSpan.FromSeconds(1));
        Assert.Equal("Second", names["2000"].Name);
        Assert.Equal("First", names["1000"].Name);

        // Whole now: a shard torn later keeps the whole catalog instead of shrinking it.
        WriteShard(0x02, second[..^5]);
        names = SteamAppInfoNames.LoadAt(_root, now + TimeSpan.FromMinutes(11));
        Assert.Equal("Second", names["2000"].Name);
    }

    [Fact]
    public void AntiCheatWordsComeFromEveryShardAndAHalfWrittenOneSaysCannotTell()
    {
        var k1 = new List<string>();
        var k2 = new List<string>();
        WriteShard(0x01, Shard(0x01, k1, [(1000, Game(k1, 1000, "Shooter", vac: true))]));
        var second = Shard(0x02, k2, [(2000, Game(k2, 2000, "Puzzle"))]);
        WriteShard(0x02, second[..^5]);
        var now = new DateTime(2026, 11, 18, 12, 0, 0, DateTimeKind.Utc);
        var steam = new SteamVacFile(() => SteamAppInfoNames.Inspect(_root), () => now);
        // One shard mid-write: nothing is kept, every Steam game is "cannot tell" (possibly VAC), never "none".
        Assert.Equal(SteamWord.CannotTell, steam.Word(1000));
        Assert.Equal(SteamWord.CannotTell, steam.Word(2000));
        WriteShard(0x02, second);
        now += SteamVacFile.RetryAfter + TimeSpan.FromSeconds(1);
        Assert.Equal(SteamWord.Vac, steam.Word(1000));
        Assert.Equal(SteamWord.None, steam.Word(2000));
        Assert.Equal(SteamWord.CannotTell, steam.Word(3000));
        Assert.Equal(2, steam.Parses);
        // Nothing changed: not parsed again.
        Assert.Equal(SteamWord.Vac, steam.Word(1000));
        Assert.Equal(2, steam.Parses);
    }

    [Fact]
    public void SkippedBranchesStillRequireCompleteValuesKeysAndEndMarkers()
    {
        var keys = new List<string>();
        var good = Game(keys, 9200, "One");
        var ids = new[] { 9200u, 9300u };
        foreach (var branch in new[] { "depots", "associations", "other" })
        {
            var kv = new Kv(keys).Open("appinfo").Open("common").Str("name", "Two").Close()
                .Open(branch).Open("unused");
            var offset = kv.Bytes.Length;
            var value = kv.Str("key", "value").U64("number", ulong.MaxValue).Close().Close().Close().Bytes;
            var bad = value.ToArray();
            BinaryPrimitives.WriteInt32LittleEndian(bad.AsSpan(offset + 1), keys.Count);
            foreach (var end in Enumerable.Range(offset, value.Length - offset + 2))
            {
                var bytes = Shard(1, keys, [(ids[0], good), (ids[1], end <= value.Length ? value[..end] : bad)]);
                var seen = new List<uint>();
                var whole = SteamAppInfoNames.EachApp(bytes, (id, _) => seen.Add(id), protectionOnly: true);
                Assert.Equal(end == value.Length, whole);
                Assert.Equal(whole ? ids : ids[..1], seen);
            }
        }
    }

    [Fact]
    public void SteamProtectionMatchesTheWholeRecordWithoutAllocatingUnrelatedSubtrees()
    {
        var keys = new List<string>();
        var records = new List<(uint AppId, byte[] Kv)>();
        foreach (var category in new[] { "", "category_2", "CaTeGoRy_8" })
        foreach (var deck in new[] { "", "tests", "steamos_tests", "steam_machine_tests" })
        foreach (var support in new[] { "", " ", "help" })
        foreach (var launch in new[] { false, true })
        foreach (var root in new[] { "appinfo", "AppInfo", "other" })
        {
            var kv = new Kv(keys).Open(root).Open("depots").Open("common").Str("category_8", "1").Close().Close()
                .Open("CoMMon").Open("associations").Open("0").Str("name", "Other").Close().Close();
            if (category.Length > 0) kv.Open("Category").Int(category, 1).Close();
            if (deck.Length > 0) kv.Open("steam_deck_compatibility").Open(deck).Open("0")
                .Str("Token", "UnsupportedAntiCheatConfiguration").Close().Close().Close();
            kv.Close().Open("Extended").Str("Anti_Cheat_Support_Url", support).Str("anti_cheat_support_url", "second").Close();
            if (launch)
                kv.Open("CONFIG").Open("LAUNCH")
                    .Open("0").Str("executable", "start_protected_game.exe").Str("type", "default").Close()
                    .Open("1").Str("executable", "Example.exe").Str("type", "option1")
                    .Open("description_loc").Str("english", "Example").Close().Close()
                    .Close().Close();
            records.Add(((uint)records.Count + 1, kv.Close().Bytes));
        }
        records.Add((301, new Kv(keys).Open("appinfo").Open("common").Close().Close().Bytes));
        records.Add((302, new Kv(keys).Open("appinfo").Str("common", "empty").Open("common")
            .Open("category").Int("category_8", 1).Close().Close().Close().Bytes));
        records.Add((303, new Kv(keys).Open("appinfo").Open("common").Str("name", "First").Close()
            .Open("COMMON").Open("category").Int("category_8", 1).Close().Close().Close().Bytes));
        records.Add((304, new Kv(keys).Open("appinfo").Open("common").Str("name", "First").Close().Close()
            .Open("common").Open("category").Int("category_8", 1).Close().Close().Bytes));
        var data = Shard(0, keys, [.. records]);
        var full = SteamAppInfoNames.ReadApps(data, records.Select(r => r.AppId).ToHashSet());
        Assert.Equal(records.Count, full.Count);
        WriteShard(0, data);
        var lookup = new SteamVacFile(() => SteamAppInfoNames.Inspect(_root)).ForLibrary();
        foreach (var (id, app) in full)
        {
            var expected = new SteamVacFile.Entry(FromAppInfo(app),
                SteamAppInfoNames.WithoutAntiCheat(SteamAppInfoNames.LaunchEntries(app)));
            Assert.Equal(expected, lookup(id));
        }

        var payload = new string('x', 128 * 1024);
        var heavy = new Kv(keys).Open("appinfo").Open("common").Str("name", "Example")
            .Open("associations").Open("0").Str("name", payload).Close().Close().Close()
            .Open("depots").Open("100").Open("manifests").Str("large", payload).Close().Close().Close().Close().Bytes;
        var shard = Shard(0, keys, [(9100, heavy)]);
        WriteShard(0, shard);
        var steam = new SteamVacFile(() => SteamAppInfoNames.Inspect(_root));
        var start = GC.GetAllocatedBytesForCurrentThread();
        var word = steam.Word(9100);
        var allocated = GC.GetAllocatedBytesForCurrentThread() - start;
        Assert.Equal(SteamWord.None, word);
        Assert.True(allocated < shard.Length + 32_768, $"Protection read allocated {allocated} for a {shard.Length}-byte shard.");
        Assert.Equal(payload, SteamAppInfoNames.ReadApps(shard, new HashSet<uint> { 9100 })[9100].Section("depots/100/manifests").Value("large"));
    }

    [Fact]
    public void ASecondReadOfAll256ShardsDoesNotRebuildPathsOrReparseTheCatalog()
    {
        var keys = new List<string>();
        for (uint index = 0; index < 256; index++)
            WriteShard(index, index == 123 ? Shard(index, keys, [(9100, Game(keys, 9100, "Game", vac: true))]) : Shard(index, [], []));
        var steam = new SteamVacFile(() => SteamAppInfoNames.Inspect(_root));
        Assert.Equal(SteamWord.Vac, steam.Word(9100));
        var start = GC.GetAllocatedBytesForCurrentThread();
        var word = steam.Word(9100);
        var bytes = GC.GetAllocatedBytesForCurrentThread() - start;
        Assert.Equal(SteamWord.Vac, word);
        Assert.Equal(1, steam.Parses);
        Assert.True(bytes < 48 * 1024, $"An unchanged 256-shard catalog allocated {bytes} bytes.");
    }

    [Fact]
    public void SteamCatalogChecksBothTheListingAndTheOpenedFilesAgainstTheBudget()
    {
        var keys = new List<string>();
        var first = Shard(0, keys, [(9100, Game(keys, 9100, "Example", vac: true))]);
        var second = Shard(1, keys, [(9101, Game(keys, 9101, "Another"))]);
        WriteShard(0, first);
        WriteShard(1, second);
        var total = first.Length + second.Length;
        var catalog = SteamAppInfoNames.Inspect(_root)!;
        var below = new SteamVacFile(() => catalog, maxBytes: total - 1);
        Assert.Equal(SteamWord.CannotTell, below.Word(9100));
        Assert.Equal(0, below.Parses);
        var exact = new SteamVacFile(() => catalog, maxBytes: total);
        Assert.Equal(SteamWord.Vac, exact.Word(9100));
        Assert.Equal(SteamWord.None, exact.Word(9101));
        Assert.Equal(1, exact.Parses);
        WriteShard(1, Shard(1, keys, [(9101, Game(keys, 9101, "Another, now larger"))]));
        var grew = new SteamVacFile(() => catalog, maxBytes: total);
        Assert.Equal(SteamWord.CannotTell, grew.Word(9100));
        Assert.Equal(SteamWord.CannotTell, grew.Word(9101));
        Assert.Equal(1, grew.Parses);
    }

    [Fact]
    public void ShardsTakePrecedenceEvenIfHiddenAndVanishingFilesRetryWithoutPublishingHalfARead()
    {
        var keys = new List<string>();
        WriteShard(0, Shard(0, keys, [(9100, Game(keys, 9100, "One", vac: true))]));
        var first = Assert.Single(SteamAppInfoNames.Files(_root));
        var appcache = Path.Combine(_root, "appcache");
        File.WriteAllBytes(Path.Combine(appcache, "appinfo.vdf"), [1, 2, 3]);
        File.SetAttributes(first, FileAttributes.Hidden | FileAttributes.System);
        try
        {
            Assert.Equal(first, Assert.Single(SteamAppInfoNames.Files(_root)));
            var now = new DateTime(2026, 12, 16, 0, 0, 0, DateTimeKind.Utc);
            var catalog = SteamAppInfoNames.Inspect(_root);
            var steam = new SteamVacFile(() => catalog, () => now);
            Assert.Equal(SteamWord.Vac, steam.Word(9100));
            WriteShard(1, Shard(1, keys, [(9101, Game(keys, 9101, "Two"))]));
            catalog = SteamAppInfoNames.Inspect(_root)!;
            var other = catalog.Paths.Last();
            File.Move(other, other + ".partial");
            Assert.Equal(SteamWord.CannotTell, steam.Word(9101));
            Assert.Equal(SteamWord.Vac, steam.Word(9100));
            File.Move(other + ".partial", other);
            Assert.Equal(SteamWord.CannotTell, steam.Word(9101));
            now += SteamVacFile.RetryAfter;
            Assert.Equal(SteamWord.None, steam.Word(9101));
            catalog = null;
            Assert.Equal(SteamWord.CannotTell, steam.Word(9100));
            Assert.Equal(SteamWord.CannotTell, steam.Word(9101));
        }
        finally { File.SetAttributes(first, FileAttributes.Normal); }
    }

    [Fact]
    public void SteamCatalogDetectsRenamesResizesAndSameSizeRewritesInEveryShard()
    {
        var keys = new List<string> { "category_2", "category_8" };
        var clean = Shard(0, keys, [(9100, Game(keys, 9100, "Example"))]);
        var vac = Shard(0, keys, [(9100, Game(keys, 9100, "Example", vac: true))]);
        Assert.Equal(clean.Length, vac.Length);
        var start = new DateTime(2026, 12, 16, 1, 2, 4, DateTimeKind.Utc);
        var folder = Directory.CreateDirectory(Path.Combine(_root, "appcache", "appinfo")).FullName;
        var path = Path.Combine(folder, "appinfo_00.vdf");
        var larger = Shard(0, keys, [(9100, Game(keys, 9100, "A larger example"))]);
        var steam = new SteamVacFile(() => SteamAppInfoNames.Inspect(_root));
        for (var i = 0; i < 256; i++)
        {
            var current = Path.Combine(folder, $"appinfo_{i:x2}.vdf");
            if (i != 0)
            {
                var previous = SteamAppInfoNames.Inspect(_root)!;
                File.Move(path, current);
                Assert.False(previous.Matches(SteamAppInfoNames.Inspect(_root)));
            }
            path = current;
            var next = i % 4;
            var bytes = next == 1 ? vac : next == 2 ? larger : clean;
            File.WriteAllBytes(path, bytes);
            File.SetLastWriteTimeUtc(path, start);
            var catalog = SteamAppInfoNames.Inspect(_root)!;
            Assert.True(catalog.Matches(SteamAppInfoNames.Inspect(_root)));
            Assert.Equal(path, Assert.Single(catalog.Paths));
            Assert.Equal(next == 1 ? SteamWord.Vac : SteamWord.None, steam.Word(9100));
            var parsed = steam.Parses;
            var replacement = next == 1 ? clean : vac;
            File.WriteAllBytes(path, replacement);
            File.SetLastWriteTimeUtc(path, next == 2 ? start : start.AddSeconds(2));
            Assert.False(catalog.Matches(SteamAppInfoNames.Inspect(_root)));
            Assert.Equal(next == 1 ? SteamWord.None : SteamWord.Vac, steam.Word(9100));
            Assert.Equal(next == 1 ? SteamWord.None : SteamWord.Vac, steam.Word(9100));
            Assert.Equal(parsed + 1, steam.Parses);
        }
    }

    [Fact]
    public void SameNamesSizesAndTimesNeverCarryEvidenceToAnotherSteamRoot()
    {
        var time = new DateTime(2026, 12, 16, 0, 0, 0, DateTimeKind.Utc);
        string Write(string root, bool vac, bool torn = false)
        {
            var keys = new List<string>();
            var data = Shard(1, keys, [(9001, Game(keys, 9001, "Example", vac))]);
            var path = Path.Combine(Directory.CreateDirectory(Path.Combine(_root, root)).FullName, "appinfo_01.vdf");
            File.WriteAllBytes(path, torn ? data[..^1] : data);
            File.SetLastWriteTimeUtc(path, time);
            return path;
        }

        var clean = Write("clean", false);
        var guarded = Write("vac", true);
        var broken = Write("partial", false, torn: true);
        Assert.Equal(new FileInfo(clean).Length, new FileInfo(guarded).Length);
        foreach (var first in new[] { clean, guarded })
        {
            var other = first == clean ? guarded : clean;
            var expected = first == clean ? SteamWord.None : SteamWord.Vac;
            var next = first == clean ? SteamWord.Vac : SteamWord.None;
            var path = first;
            var steam = new SteamVacFile(() => SteamAppInfoNames.InspectFile(path), () => time);
            Assert.Equal(expected, steam.Word(9001));
            path = other;
            Assert.Equal(next, steam.Word(9001));
            path = broken;
            Assert.Equal(SteamWord.CannotTell, steam.Word(9001));
            path = first;
            Assert.Equal(expected, steam.Word(9001));
            Assert.Equal(4, steam.Parses);
        }
    }

    [Fact]
    public void ANewCatalogReplacesRetainedTagsBeforeAndAfterTrimming()
    {
        const string id = "9497001";
        var now = new DateTime(2026, 12, 16, 0, 0, 0, DateTimeKind.Utc);
        foreach (var (root, genre, expected) in new[]
        {
            ("A", "1", "action"), ("A", "9", "racing"), ("B", "1", "action"), ("A", "9", "racing")
        })
        {
            var folder = Path.Combine(_root, root);
            var dir = Directory.CreateDirectory(Path.Combine(folder, "appcache", "appinfo"));
            var keys = new List<string>();
            var kv = new Kv(keys).Open("appinfo").Open("common").Str("name", "Test")
                .Open("genres").Str("0", genre).Close().Close().Close().Bytes;
            File.WriteAllBytes(Path.Combine(dir.FullName, "appinfo_01.vdf"), Shard(1, keys, [(9497001, kv)]));
            var names = SteamAppInfoNames.LoadAt(folder, now);
            Assert.Equal(expected, names[id].Tags);
            Assert.Equal(expected, Assert.Single(SteamAppInfoNames.TagsOf(id)));
            SteamAppInfoNames.RetainOnly(new HashSet<string> { id });
            Assert.Equal(expected, Assert.Single(SteamAppInfoNames.TagsOf(id)));
        }
    }

    [Fact]
    public void AMatchingHashCannotMakeIncompleteKeyValuesIntoCleanEvidence()
    {
        var keys = new List<string>();
        var good = Game(keys, 9101, "Second", vac: true);
        var first = Game(keys, 9100, "First");
        void Reject(byte[] damaged)
        {
            var bytes = Shard(1, keys, [(9100, first), (9101, damaged)]);
            var seen = new List<uint>();
            Assert.False(SteamAppInfoNames.EachApp(bytes, (id, _) => seen.Add(id)));
            Assert.Equal([9100u], seen);
            Assert.Equal(["9100"], SteamAppInfoNames.Parse(bytes).Keys);
            Assert.Equal([9100u], SteamAppInfoNames.ReadApps(bytes, new HashSet<uint> { 9100, 9101 }).Keys);
        }
        for (var length = 0; length < good.Length; length++) Reject(good[..length]);
        Reject([8]);
        var wrongIndex = good.ToArray();
        BinaryPrimitives.WriteUInt32LittleEndian(wrongIndex.AsSpan(1), (uint)keys.Count);
        Reject(wrongIndex);
        foreach (var kind in new byte[] { 3, 4, 5, 6, 7, 10, 255 })
            Reject([.. good[..^1], kind, 0, 0, 0, 0, 1]);
        Reject([.. good, 8, 1]);
        var whole = Shard(1, keys, [(9101, [.. good, 8])]);
        Assert.True(SteamAppInfoNames.EachApp(whole, (_, app) => Assert.Equal(SteamWord.Vac, FromAppInfo(app))));
        WriteShard(1, Shard(1, keys, [(9100, first), (9101, good[..^1])]));
        var steam = new SteamVacFile(() => SteamAppInfoNames.Inspect(_root));
        Assert.Equal(SteamWord.CannotTell, steam.Word(9100));
        Assert.Equal(SteamWord.CannotTell, steam.Word(9101));
    }

    [Fact]
    public void RecordDepthIsBoundedThroughCommonAndDepotSections()
    {
        foreach (var depot in new[] { false, true })
        foreach (var depth in new[] { 6, 16, 31, 32, 33, 34, 37 })
        {
            var keys = new List<string>();
            var kv = new Kv(keys).Open("appinfo").Open("common").Str("name", "Nested").Close();
            if (depot) kv.Open("depots").Open("100");
            for (var i = depot ? 3 : 1; i < depth; i++) kv.Open("extra");
            kv.Str("value", "ok");
            for (var i = 0; i < depth; i++) kv.Close();
            var shard = Shard(1, keys, [(9100, kv.Bytes)]);
            var seen = 0;
            var valid = depth <= 33;
            Assert.Equal(valid, SteamAppInfoNames.EachApp(shard, (_, _) => seen++));
            Assert.Equal(valid ? 1 : 0, seen);
            Assert.Equal(valid, SteamAppInfoNames.Parse(shard).ContainsKey("9100"));
            Assert.Equal(valid, SteamAppInfoNames.ReadApps(shard, new HashSet<uint> { 9100 }).ContainsKey(9100));
        }
    }

    [Fact]
    public void ExtraKeyTableEntriesCannotMoveTheNameGenreOrDepotIndexes()
    {
        for (var shift = 0; shift < 23; shift++)
        {
            var keys = Enumerable.Range(0, shift).Select(i => $"unused_{i}").ToList();
            var kv = new Kv(keys).Open("appinfo").Open("common").Str("name", "Example")
                .Str("type", "DLC").Str("parentappid", "998").Open("genres").Str("0", "9").Close().Close()
                .Open("depots").Open("101").Open("manifests").Open("public")
                .Str("size", "1993").Str("download", "1701").Close().Close().Close().Close().Close().Bytes;
            var expected = new SteamAppInfoNames.Entry("Example", "DLC", "998", "racing", 1993, 1701);
            keys.AddRange(keys.AsEnumerable().Reverse().ToArray());
            var data = Shard(2, keys, [(9110, kv)]);
            Assert.Equal(expected, SteamAppInfoNames.Parse(data)["9110"]);
        }
    }

    [Fact]
    public void SelectedRecordsMatchFullReadsAcrossShardLayoutsAndMissingApps()
    {
        var wanted = new HashSet<uint>();
        foreach (var more in new[] { 1, 64, 1996, 2010, 2011, 4096, 6123 })
        {
            var keys = new List<string>();
            var first = Shard(0, keys, [(11, Game(keys, 11, "A")), (22, Game(keys, 22, "B"))], more);
            var others = new List<string>();
            var second = Shard(1, others, [(22, Game(others, 22, "Later")), (33, Game(others, 33, "C"))], more);
            WriteShard(0, first);
            WriteShard(1, second);
            var expected = new Dictionary<uint, string>();
            foreach (var bytes in new[] { first, second })
                Assert.True(SteamAppInfoNames.EachApp(bytes, (id, app) => expected.TryAdd(id, app.Section("common").Value("name")!)));
            for (var mask = 0; mask < 16; mask++)
            {
                wanted.Clear();
                for (var bit = 0; bit < 4; bit++)
                    if ((mask & 1 << bit) != 0) wanted.Add(11u * ((uint)bit + 1));
                var rows = SteamAppInfoNames.ReadApps(_root, wanted);
                Assert.Equal(expected.Keys.Where(wanted.Contains), rows.Keys);
                foreach (var (id, row) in rows)
                    Assert.Equal(expected[id], row.Section("common").Value("name"));
            }

            var index = (int)BinaryPrimitives.ReadUInt32LittleEndian(first.AsSpan(20));
            var table = (int)BinaryPrimitives.ReadUInt32LittleEndian(first.AsSpan(28));
            first[44 + index + table] ^= 1;
            Assert.Empty(SteamAppInfoNames.ReadApps(first, new HashSet<uint> { 22 }));
            WriteShard(0, first);
            var recovered = SteamAppInfoNames.ReadApps(_root, new HashSet<uint> { 22 });
            Assert.Equal("Later", recovered[22].Section("common").Value("name"));
        }
    }

    [Fact]
    public void AnUnrequestedShardDoesNotAllocateItsPayloadOrKeyTable()
    {
        var keys = new List<string>();
        var apps = Enumerable.Range(1, 10).Select(i => ((uint)i, Game(keys, (uint)i, new string('x', 50_000)))).ToArray();
        keys.AddRange(Enumerable.Range(0, 2000).Select(i => $"extra_{i}"));
        var data = Shard(0, keys, apps);
        WriteShard(0, data);
        var missing = new HashSet<uint> { 42 };
        Assert.Empty(SteamAppInfoNames.ReadApps(_root, missing));
        var start = GC.GetAllocatedBytesForCurrentThread();
        var rows = SteamAppInfoNames.ReadApps(_root, missing);
        var bytes = GC.GetAllocatedBytesForCurrentThread() - start;
        Assert.Empty(rows);
        Assert.True(bytes < 32_768, $"A miss in a {data.Length}-byte shard allocated {bytes} bytes.");
    }

    [Fact]
    public void OneProtectionDecisionNeverCombinesTwoGenerationsOfTheSteamCatalog()
    {
        const uint id = 9600100;
        var game = new GameEntry { Id = $"steam:{id}", Store = StoreKind.Steam, Title = "Example", Path = _root, Installed = true };
        var keys = new List<string>();
        byte[] Record(bool vac, bool choice)
        {
            var kv = new Kv(keys).Open("appinfo").Open("common").Str("name", "Example");
            if (vac) kv.Open("category").Int("category_8", 1).Close();
            kv.Close();
            if (!vac) kv.Open("extended").Str("anti_cheat_support_url", "help").Close();
            if (choice)
                kv.Open("config").Open("launch")
                    .Open("0").Str("executable", "start_protected_game.exe").Str("type", "default").Close()
                    .Open("1").Str("executable", "Example.exe").Str("type", "option1").Close()
                    .Close().Close();
            return kv.Close().Bytes;
        }
        WriteShard(1, Shard(1, keys, [(id, Record(false, false))]));
        WriteShard(2, Shard(2, keys, [(id, Record(true, true))]));
        WriteShard(3, Shard(3, keys, [(id, Record(false, true))]));
        var files = SteamAppInfoNames.Files(_root);
        var previous = SteamSource;
        var choose = ChoseWithoutAntiCheat;
        try
        {
            foreach (var pick in new[] { true, false })
            foreach (var evaluate in new Func<Answer>[] { () => FromScan(game, null), () => Of(game, CancellationToken.None), () => Cached(game) })
            {
                var calls = 0;
                SteamSource = new SteamVacFile(() => SteamAppInfoNames.InspectFile(files[calls++ % 2]));
                ChoseWithoutAntiCheat = _ => pick;
                for (var i = 0; i < 4; i++)
                {
                    var result = evaluate();
                    Assert.Equal(Kind.Found, result.Kind);
                    Assert.Equal(i % 2 == 0 ? SteamListed : ValveAntiCheat, result.Name);
                    Assert.Equal(i + 1, calls);
                }
                SteamSource = new SteamVacFile(() => SteamAppInfoNames.InspectFile(files[2]));
                var optional = evaluate();
                Assert.Equal(pick ? Kind.None : Kind.Found, optional.Kind);
                if (pick) Assert.Equal(WithoutAntiCheatEvidence, optional.Evidence);
                else Assert.Equal(SteamListed, optional.Name);
            }
        }
        finally
        {
            SteamSource = previous;
            ChoseWithoutAntiCheat = choose;
        }
    }

    [Fact]
    public void EachLibraryPassSeesOneCompleteSteamCatalogAndDirectLookupsSeeTheNextChange()
    {
        var calls = 0;
        var steam = new SteamVacFile(() => { calls++; return SteamAppInfoNames.Inspect(_root); });
        var now = new DateTime(2026, 12, 10, 0, 0, 0, DateTimeKind.Utc);
        void Write(bool vac)
        {
            var keys = new List<string>();
            WriteShard(1, Shard(1, keys, [(9001, Game(keys, 9001, "One", vac)), (9002, Game(keys, 9002, "Two", !vac))]));
            now = now.AddSeconds(2);
            File.SetLastWriteTimeUtc(Assert.Single(SteamAppInfoNames.Files(_root)), now);
        }
        foreach (var vac in new[] { false, true, true, false })
        {
            calls = 0;
            var first = steam.ForLibrary();
            var next = steam.ForLibrary();
            Assert.Equal(0, calls);
            Write(vac);
            var word = vac ? SteamWord.Vac : SteamWord.None;
            var other = vac ? SteamWord.None : SteamWord.Vac;
            Assert.Equal(word, first(9001).Word);
            Assert.Equal(1, calls);
            Write(!vac);
            Assert.Equal(other, steam.Word(9001));
            Assert.Equal(word, next(9002).Word);
            steam.ReleaseIdle();
            for (var i = 0; i < 221; i++)
            {
                Assert.Equal(other, first(9002).Word);
                Assert.Equal(other, next(9001).Word);
                Assert.Equal(SteamWord.CannotTell, first(9003).Word);
            }
            Assert.Equal(3, calls);
            Assert.Equal(other, steam.Word(9001));
            Assert.Equal(4, calls);
        }
    }

    [Fact]
    public void SteamEvidenceIsIndependentOfRecordOrderGroupingAndRepetition()
    {
        SteamAppInfoNames.AntiCheatFreeLaunch?[] options = [null, new("option1", "Offline", "test.exe"), new("option2", "Offline", "test.exe")];
        var entries = (from word in Enum.GetValues<SteamWord>() where word != SteamWord.NotSteam
                       from option in options select new SteamVacFile.Entry(word, option)).ToArray();
        foreach (var a in entries)
        {
            Assert.Equal(a, a.Merge(a));
            foreach (var b in entries)
            {
                var merged = a.Merge(b);
                Assert.Equal(merged, b.Merge(a));
                Assert.Equal(a.Free == b.Free ? a.Free : null, merged.Free);
                Assert.Equal(a.Word == SteamWord.None && b.Word == SteamWord.None, merged.Word == SteamWord.None);
                Assert.Equal(a.Word == SteamWord.Vac || b.Word == SteamWord.Vac, merged.Word == SteamWord.Vac);
                foreach (var c in entries) Assert.Equal(merged.Merge(c), a.Merge(b.Merge(c)));
            }
        }
    }

    [Fact]
    public void DuplicateAppRecordsNeverDropAStrongerProtectionOrCombineIncompatibleLaunchEntries()
    {
        var keys = new List<string>();
        const uint id = 9100;
        var optional = new Kv(keys).Open("appinfo").Open("common").Str("name", "Example").Close()
            .Open("config").Open("launch")
            .Open("0").Str("executable", "start_protected_game.exe").Str("type", "default").Close()
            .Open("1").Str("executable", "Example.exe").Str("type", "option1").Close()
            .Close().Close().Close().Bytes;
        var listed = new Kv(keys).Open("appinfo").Open("common").Str("name", "Example").Close()
            .Open("extended").Str("anti_cheat_support_url", "help").Close().Close().Bytes;
        var records = new[] { Game(keys, id, "Puzzle"), optional, listed, Game(keys, id, "Shooter", vac: true) };
        var words = new[] { SteamWord.None, SteamWord.None, SteamWord.Listed, SteamWord.Vac };
        for (var i = 0; i < records.Length; i++)
        for (var j = 0; j < records.Length; j++)
        foreach (var separate in new[] { false, true })
        {
            WriteShard(1, Shard(1, keys, separate ? [(id, records[i])] : [(id, records[i]), (id, records[j])]));
            WriteShard(2, separate ? Shard(2, keys, [(id, records[j])]) : Shard(2, [], []));
            var steam = new SteamVacFile(() => SteamAppInfoNames.Inspect(_root));
            Assert.Equal(words[Math.Max(i, j)], steam.Word(id));
            Assert.Equal(i == 1 && j == 1 ? "option1" : null, steam.Free(id)?.Option);
        }
    }

    [Fact]
    public void TheEntryWithoutAntiCheatIsReadWithTheWords()
    {
        var keys = new List<string>();
        var nba = new Kv(keys).Open("appinfo").Int("appid", 3472040).Open("common").Str("name", "NBA 2K26").Str("type", "Game").Close()
            .Open("config").Open("launch")
                .Open("0").Str("executable", "start_protected_game.exe").Str("type", "default").Str("description", "Play NBA 2K26")
                    .Open("config").Str("oslist", "windows").Close().Close()
                .Open("1").Str("executable", "NBA2K26.exe").Str("type", "option1")
                    .Open("description_loc").Str("english", "NBA 2K26 without EAC (offline only)").Close()
                    .Open("config").Str("oslist", "windows").Close().Close()
            .Close().Close().Close().Bytes;
        WriteShard(0x07, Shard(0x07, keys, [(3472040, nba), (2000, Game(keys, 2000, "Puzzle"))]));
        var steam = new SteamVacFile(() => SteamAppInfoNames.Inspect(_root));
        Assert.Equal(new SteamAppInfoNames.AntiCheatFreeLaunch("option1", "NBA 2K26 without EAC (offline only)", "NBA2K26.exe"), steam.Free(3472040));
        Assert.Null(steam.Free(2000));
        Assert.Null(steam.Free(77));
        // The court game's offline entry is tied to a beta: not offered.
        var k2 = new List<string>();
        WriteShard(0x08, Shard(0x08, k2, [(9100, TwoWayGame(k2))]));
        Assert.Null(new SteamVacFile(() => SteamAppInfoNames.Inspect(_root)).Free(9100));
    }
}
