using System.Buffers.Binary;
using System.Text;
using ExoLauncher.Adapters;
using ExoLauncher.Services;
using ExoLauncher.Models;
using Kept = ExoLauncher.Adapters.SteamShortcuts.Kept;
using Wanted = ExoLauncher.Adapters.SteamShortcuts.Wanted;

namespace ExoLauncher.Tests;

/// <summary>
/// Ways Exo could get Steam's non-Steam games wrong for a player:
/// - a write that loses another shortcut, a field Steam keeps (play time, tags), or a byte of either;
/// - taking out or rewriting a shortcut the player made, or one Exo made that the player changed since;
/// - putting back a shortcut the player deleted in Steam;
/// - a moved game whose shortcut still starts the old folder;
/// - an id that isn't the one Steam gives the shortcut, so steam://rungameid starts nothing.
/// </summary>
public sealed class SteamShortcutsTests
{
    private static readonly Dictionary<string, Kept> NoRecord = [];
    private static readonly Wanted Hades = new("gog:hades", "Hades", @"D:\GOG\Hades\x64\Hades.exe", @"D:\GOG\Hades\x64", "", @"D:\GOG\Hades\x64\Hades.exe");

    private static byte[] Str(string key, string value) => [0x01, .. Encoding.UTF8.GetBytes(key), 0, .. Encoding.UTF8.GetBytes(value), 0];
    private static byte[] Int(string key, uint value)
    {
        var b = new byte[4];
        BinaryPrimitives.WriteUInt32LittleEndian(b, value);
        return [0x02, .. Encoding.UTF8.GetBytes(key), 0, .. b];
    }
    private static byte[] Sec(string key, params byte[][] body) => [0x00, .. Encoding.UTF8.GetBytes(key), 0, .. body.SelectMany(x => x), 0x08];

    /// <summary>A file as Steam writes it, with one shortcut the player made (and fields Exo never writes).</summary>
    private static byte[] PlayersFile() =>
    [
        .. Sec("shortcuts",
            Sec("0",
                Int("appid", 0x9A1B2C3D), Str("AppName", "Emulator"), Str("Exe", "\"D:\\Emu\\emu.exe\""), Str("StartDir", "\"D:\\Emu\\\""),
                Str("icon", ""), Str("LaunchOptions", "-fullscreen"), Int("IsHidden", 0), Int("LastPlayTime", 1_761_000_000),
                Str("sortas", "emu"), Sec("tags", Str("0", "Favorites")))),
        0x08,
    ];

    private static List<SteamShortcuts.Node> Entries(byte[] file) => SteamShortcuts.Read(file)[0].Entries!;
    private static SteamShortcuts.Node Entry(byte[] file, uint appId) => Entries(file).Single(e => SteamShortcuts.IdOf(e) == appId);
    private static string? Field(SteamShortcuts.Node entry, string key) => entry.Entries!.FirstOrDefault(f => f.Key == key)?.Value;

    [Fact]
    public void AFileReadsAndWritesBackByteForByte()
    {
        var file = PlayersFile();
        Assert.Equal(file, SteamShortcuts.Write(SteamShortcuts.Read(file)));
    }

    [Fact]
    public void AddingExosShortcutKeepsThePlayersWhole()
    {
        var file = PlayersFile();
        var (next, record, dropped) = SteamShortcuts.Plan(file, [Hades], NoRecord);
        Assert.NotNull(next);
        Assert.Empty(dropped);
        var entries = Entries(next);
        Assert.Equal(["0", "1"], entries.Select(e => e.Key));
        // The player's entry is the same bytes as before.
        Assert.Equal(SteamShortcuts.Write([Entries(file)[0]]), SteamShortcuts.Write([entries[0]]));
        var exos = Entry(next, record["gog:hades"].AppId);
        Assert.Equal("Hades", Field(exos, "AppName"));
        Assert.Equal("\"D:\\GOG\\Hades\\x64\\Hades.exe\"", Field(exos, "Exe"));
        Assert.Equal("\"D:\\GOG\\Hades\\x64\"", Field(exos, "StartDir"));
        // Already there: nothing to write the second time.
        Assert.Null(SteamShortcuts.Plan(next, [Hades], record).File);
    }

    [Fact]
    public void ANewFileHasOnlyExosShortcut()
    {
        var (next, record, _) = SteamShortcuts.Plan(null, [Hades], NoRecord);
        Assert.Single(Entries(next!));
        Assert.Equal(SteamShortcuts.AppId("\"D:\\GOG\\Hades\\x64\\Hades.exe\"", "Hades"), record["gog:hades"].AppId);
    }

    [Fact]
    public void TurningItOffTakesOutOnlyWhatExoAdded()
    {
        var (withExos, record, _) = SteamShortcuts.Plan(PlayersFile(), [Hades], NoRecord);
        var (after, next, dropped) = SteamShortcuts.Plan(withExos, [], record);
        Assert.Equal(PlayersFile(), after);
        Assert.Empty(next);
        Assert.Empty(dropped);
    }

    [Fact]
    public void AMovedGameGetsItsShortcutUpdatedInPlace()
    {
        var (withExos, record, _) = SteamShortcuts.Plan(PlayersFile(), [Hades], NoRecord);
        var moved = Hades with { Exe = @"E:\Games\Hades\x64\Hades.exe", StartDir = @"E:\Games\Hades\x64", LaunchOptions = "-novsync" };
        var (after, next, dropped) = SteamShortcuts.Plan(withExos, [moved], record);
        Assert.Empty(dropped);
        Assert.Equal(record["gog:hades"].AppId, next["gog:hades"].AppId);   // Steam's id, so its play time and layout, kept
        var exos = Entry(after!, next["gog:hades"].AppId);
        Assert.Equal("\"E:\\Games\\Hades\\x64\\Hades.exe\"", Field(exos, "Exe"));
        Assert.Equal("-novsync", Field(exos, "LaunchOptions"));
        Assert.Equal(2, Entries(after!).Count);
    }

    [Fact]
    public void AShortcutThePlayerChangedOrDeletedIsTheirs()
    {
        var (withExos, record, _) = SteamShortcuts.Plan(PlayersFile(), [Hades], NoRecord);
        var top = SteamShortcuts.Read(withExos!);
        top[0].Entries!.Single(e => SteamShortcuts.IdOf(e) == record["gog:hades"].AppId).Entries!.Single(f => f.Key == "LaunchOptions").Value = "-windowed";
        var changed = SteamShortcuts.Write(top);

        // Turned off in Exo: the changed shortcut stays.
        Assert.Null(SteamShortcuts.Plan(changed, [], record).File);
        // Still on in Exo: the game is dropped, and the shortcut is neither rewritten nor added again.
        var (same, next, dropped) = SteamShortcuts.Plan(changed, [Hades], record);
        Assert.Null(same);
        Assert.Empty(next);
        Assert.Equal(["gog:hades"], dropped);

        var (deleted, afterDelete, droppedAfterDelete) = SteamShortcuts.Plan(PlayersFile(), [Hades], record);
        Assert.Null(deleted);
        Assert.Empty(afterDelete);
        Assert.Equal(["gog:hades"], droppedAfterDelete);
    }

    [Fact]
    public void IdsAreTheOnesSteamUses()
    {
        var appId = SteamShortcuts.AppId("\"C:\\Games\\game.exe\"", "Game");
        Assert.True((appId & 0x80000000) != 0);
        Assert.Equal(Helpers.Crc32.Of(Encoding.UTF8.GetBytes("\"C:\\Games\\game.exe\"Game")) | 0x80000000, appId);
        Assert.Equal(((ulong)appId << 32) | 0x02000000, SteamShortcuts.GameId(appId));
        // Two games of one name and program get two shortcuts.
        var (_, record, _) = SteamShortcuts.Plan(null, [Hades, Hades with { GameId = "local:hades" }], NoRecord);
        Assert.NotEqual(record["gog:hades"].AppId, record["local:hades"].AppId);
    }

    [Fact]
    public void OnlyMissingShortcutsStartEmptyAndFailedReadsKeepTheirRecord()
    {
        var dir = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var config = Path.Combine(dir, "localconfig.vdf");
        var path = Path.Combine(dir, "shortcuts.vdf");
        try
        {
            Assert.True(WebHostBridge.TryPlanShortcuts(config, [], NoRecord, out var nothing));
            Assert.Null(nothing);
            Assert.True(WebHostBridge.TryPlanShortcuts(config, [Hades], NoRecord, out var create));
            Assert.NotNull(create);
            Assert.Null(create.Original);
            File.WriteAllBytes(path, PlayersFile());
            Assert.False(WebHostBridge.TryWriteShortcuts(config, create, () => true));
            Assert.Equal(PlayersFile(), File.ReadAllBytes(path));

            using (File.Open(path, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
            {
                Assert.False(WebHostBridge.TryPlanShortcuts(config, [Hades], NoRecord, out var locked));
                Assert.Null(locked);
            }
            foreach (var bytes in new[] { Array.Empty<byte>(), PlayersFile()[..^1] })
            {
                File.WriteAllBytes(path, bytes);
                Assert.False(WebHostBridge.TryPlanShortcuts(config, [], create.Record, out var broken));
                Assert.Null(broken);
                Assert.Equal(bytes, File.ReadAllBytes(path));
            }
        }
        finally { DeletionGate.DeleteDirectory(dir, recursive: true); }
    }

    [Fact]
    public void AWaitingShortcutIsRecordedOnlyOnceTheFileHasBeenWritten()
    {
        var dir = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var config = Path.Combine(dir, "localconfig.vdf");
        var path = Path.Combine(dir, "shortcuts.vdf");
        try
        {
            File.WriteAllBytes(path, PlayersFile());
            Assert.True(WebHostBridge.TryPlanShortcuts(config, [Hades], NoRecord, out var first));
            Assert.NotNull(first);
            Assert.False(WebHostBridge.TryWriteShortcuts(config, first, () => false));
            Assert.Equal(PlayersFile(), File.ReadAllBytes(path));
            var newer = SteamShortcuts.Plan(PlayersFile(), [Hades with { Name = "A player edit" }], NoRecord).File!;
            File.WriteAllBytes(path, newer);
            Assert.False(WebHostBridge.TryWriteShortcuts(config, first, () => true));
            var writer = new SteamAccountWriter(new(), _ => Assert.Fail("stale source was staged"));
            Assert.False(SteamShortcutJournal.Apply(writer, config, first, new(), () => true));
            Assert.Equal(newer, File.ReadAllBytes(path));

            Assert.True(WebHostBridge.TryPlanShortcuts(config, [Hades], NoRecord, out var retry));
            Assert.NotNull(retry);
            Assert.True(WebHostBridge.TryWriteShortcuts(config, retry, () => true));
            Assert.True(WebHostBridge.TryPlanShortcuts(config, [Hades], retry.Record, out var done));
            Assert.NotNull(done);
            Assert.Empty(done.Dropped);
            Assert.Null(done.File);
            Assert.Equal(3, Entries(File.ReadAllBytes(path)).Count);
            Assert.Empty(Directory.EnumerateFiles(dir, "*.exo-tmp"));
        }
        finally { DeletionGate.DeleteDirectory(dir, recursive: true); }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void InterruptedSavesNeverDuplicateAShortcutOrAuthorizeUnconfirmedLaunches(bool afterRename)
    {
        var dir = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var config = Path.Combine(dir, "localconfig.vdf");
        var path = Path.Combine(dir, "shortcuts.vdf");
        try
        {
            var saved = new SteamAccountSettings { ThroughSteam = [Hades.GameId] };
            var writes = 0;
            var writer = new SteamAccountWriter(saved, profile =>
            {
                if (++writes == (afterRename ? 2 : 1)) throw new IOException("settings locked");
                saved = profile;
            });
            Assert.True(WebHostBridge.TryPlanShortcuts(config, [Hades], NoRecord, out var plan));
            Assert.NotNull(plan);
            var kept = plan.Record[Hades.GameId];
            Dictionary<string, string> record = new() { [Hades.GameId] = $"{kept.AppId}:{kept.Stamp}" };
            Assert.Throws<IOException>(() => SteamShortcutJournal.Apply(writer, config, plan, record, () => true));
            Assert.Empty(saved.SteamShortcuts);
            Assert.Equal(afterRename, saved.PendingShortcuts is not null);
            Assert.Equal(afterRename, File.Exists(path));
            var retry = new SteamAccountWriter(saved, profile => saved = profile);
            if (afterRename)
            {
                Assert.False(SteamShortcutJournal.Recover(retry, path, () => false));
                File.WriteAllBytes(path, PlayersFile());
                Assert.False(SteamShortcutJournal.Recover(retry, path, () => true));
                Assert.NotNull(saved.PendingShortcuts);
                Assert.Empty(saved.SteamShortcuts);
                File.WriteAllBytes(path, plan.File!);
            }
            Assert.True(SteamShortcutJournal.Recover(retry, path, () => true));
            Assert.Null(saved.PendingShortcuts);
            var active = afterRename ? plan.Record : NoRecord;
            if (afterRename) Assert.Equal(record, saved.SteamShortcuts);
            Assert.True(WebHostBridge.TryPlanShortcuts(config, [Hades], active, out var again));
            Assert.NotNull(again);
            Assert.Equal(!afterRename, again.File is not null);
            Assert.True(SteamShortcutJournal.Apply(retry, config, again, record, () => true));
            Assert.Null(saved.PendingShortcuts);
            Assert.Equal(record, saved.SteamShortcuts);
            Assert.Single(Entries(File.ReadAllBytes(path)));
        }
        finally { DeletionGate.DeleteDirectory(dir, recursive: true); }
    }

    [Fact]
    public void AStagedShortcutWithoutARenameKeepsTheChoiceForRetry()
    {
        var dir = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var path = Path.Combine(dir, "shortcuts.vdf");
        try
        {
            var saved = new SteamAccountSettings { ThroughSteam = [Hades.GameId] };
            var writer = new SteamAccountWriter(saved, profile =>
            {
                if (profile.PendingShortcuts is null) throw new IOException("interrupted rollback");
                saved = profile;
            });
            var config = Path.Combine(dir, "localconfig.vdf");
            Assert.True(WebHostBridge.TryPlanShortcuts(config, [Hades], NoRecord, out var plan));
            Assert.NotNull(plan);
            var guards = 0;
            var kept = plan.Record[Hades.GameId];
            Dictionary<string, string> record = new() { [Hades.GameId] = $"{kept.AppId}:{kept.Stamp}" };
            Assert.Throws<IOException>(() => SteamShortcutJournal.Apply(writer, config, plan, record, () => ++guards == 1));
            Assert.False(File.Exists(path));
            Assert.NotNull(saved.PendingShortcuts);
            var retry = new SteamAccountWriter(saved, profile => saved = profile);
            Assert.True(SteamShortcutJournal.Recover(retry, path, () => true));
            Assert.Null(saved.PendingShortcuts);
            Assert.Empty(saved.SteamShortcuts);
            Assert.Equal([Hades.GameId], saved.ThroughSteam);
        }
        finally { DeletionGate.DeleteDirectory(dir, recursive: true); }
    }

    [Fact]
    public void AConflictingFileNeverClaimsAnUnconfirmedShortcutOrDisablesOtherGames()
    {
        var dir = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var path = Path.Combine(dir, "shortcuts.vdf");
        try
        {
            var other = Hades with { GameId = "local:other", Name = "Other" };
            var (old, prior, _) = SteamShortcuts.Plan(null, [other], NoRecord);
            var (file, record, _) = SteamShortcuts.Plan(old, [Hades, other], prior);
            var kept = record[Hades.GameId];
            var mine = $"{prior[other.GameId].AppId}:{prior[other.GameId].Stamp}";
            var saved = new SteamAccountSettings
            {
                ThroughSteam = [Hades.GameId, "local:other"],
                SteamShortcuts = { ["local:other"] = mine },
                PendingShortcuts = new()
                {
                    Before = SteamShortcutJournal.Stamp(old),
                    After = SteamShortcutJournal.Stamp(file),
                    Record = { [Hades.GameId] = $"{kept.AppId}:{kept.Stamp}", ["local:other"] = mine },
                },
            };
            var writer = new SteamAccountWriter(saved, profile => saved = profile);
            File.WriteAllBytes(path, PlayersFile()[..^1]);
            Assert.False(SteamShortcutJournal.RecoverForPass(writer, path, () => true));
            Assert.NotNull(saved.PendingShortcuts);
            var changed = SteamShortcuts.Plan(PlayersFile(), [other, Hades], NoRecord).File!;
            File.WriteAllBytes(path, changed);
            Assert.True(SteamShortcutJournal.RecoverForPass(writer, path, () => true));
            Assert.Equal(changed, File.ReadAllBytes(path));
            Assert.Null(saved.PendingShortcuts);
            Assert.Equal(["local:other"], saved.ThroughSteam);
            Assert.Equal(mine, Assert.Single(saved.SteamShortcuts).Value);
            var next = SteamShortcuts.Plan(changed, [other], prior);
            Assert.Null(next.File);
            Assert.Equal(prior[other.GameId], next.Record[other.GameId]);
        }
        finally { DeletionGate.DeleteDirectory(dir, recursive: true); }
    }

    [Fact]
    public void RecordOnlyChangesRevalidateTheFileAndTheAccount()
    {
        var dir = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var path = Path.Combine(dir, "shortcuts.vdf");
        var config = Path.Combine(dir, "localconfig.vdf");
        try
        {
            var (file, ours, _) = SteamShortcuts.Plan(null, [Hades], NoRecord);
            var saved = new SteamAccountSettings { ThroughSteam = [Hades.GameId], SteamShortcuts = { [Hades.GameId] = "42:38" } };
            var account = new SteamAccountWriter(saved, profile => saved = profile);
            Assert.True(WebHostBridge.TryPlanShortcuts(config, [Hades], ours, out var deleted));
            Assert.NotNull(deleted);
            Assert.Null(deleted.File);
            Assert.Contains(Hades.GameId, deleted.Dropped);
            Assert.False(SteamShortcutJournal.Apply(account, config, deleted, new(), () =>
            {
                File.WriteAllBytes(path, file!);
                return true;
            }));
            Assert.Single(saved.SteamShortcuts);
            File.WriteAllBytes(path, PlayersFile());
            Assert.True(WebHostBridge.TryPlanShortcuts(config, [Hades], ours, out var changed));
            Assert.NotNull(changed);
            Assert.False(SteamShortcutJournal.Apply(account, config, changed, new(), () => false));
            Assert.Single(saved.ThroughSteam);
            Assert.False(SteamShortcutJournal.Apply(account, config, changed, new(), () =>
            {
                File.WriteAllBytes(path, file!);
                return true;
            }));
            Assert.Single(saved.ThroughSteam);
            File.WriteAllBytes(path, PlayersFile());
            Assert.True(SteamShortcutJournal.Apply(account, config, changed, new(), () => true));
            Assert.Empty(saved.SteamShortcuts);
            Assert.Empty(saved.ThroughSteam);
        }
        finally { DeletionGate.DeleteDirectory(dir, recursive: true); }
    }

    [Fact]
    public void AnUnrelatedDuplicateFieldBlocksEditingButDoesNotBlockAConfirmedTarget()
    {
        var (file, record, _) = SteamShortcuts.Plan(PlayersFile(), [Hades], NoRecord);
        var top = SteamShortcuts.Read(file!);
        var player = top[0].Entries![0].Entries!;
        player.Add(player.First(field => field.Key == "Exe"));
        var bytes = SteamShortcuts.Write(top);
        Assert.True(SteamShortcuts.MatchesTarget(bytes, record[Hades.GameId], Hades));
        Assert.Throws<InvalidDataException>(() => SteamShortcuts.Plan(bytes, [], record));
    }

    [Theory]
    [InlineData(0)]
    [InlineData(1)]
    [InlineData(2)]
    [InlineData(3)]
    public void AmbiguousShortcutOwnershipCannotDeleteOrLaunchEntries(int ambiguity)
    {
        var (file, record, _) = SteamShortcuts.Plan(null, [Hades], NoRecord);
        var top = SteamShortcuts.Read(file!);
        var root = top[0];
        var entry = root.Entries![0];
        if (ambiguity == 0) top.Add(root);
        else if (ambiguity == 1) root.Entries.Add(entry);
        else if (ambiguity == 2) entry.Entries!.Add(entry.Entries!.First(field => field.Key == "Exe"));
        else
        {
            var player = Entries(PlayersFile())[0];
            player.Entries!.Add(entry.Entries!.First(field => field.Key == "appid"));
            root.Entries.Add(player);
        }
        var ambiguous = SteamShortcuts.Write(top);
        Assert.Throws<InvalidDataException>(() => SteamShortcuts.Plan(ambiguous, [], record));
        Assert.False(SteamShortcuts.MatchesTarget(ambiguous, record[Hades.GameId], Hades));
    }

    [Fact]
    public void NoPartialOrLossyShortcutFileCanBeRewritten()
    {
        var original = PlayersFile();
        for (var end = 0; end < original.Length; end++)
        {
            var partial = original[..end];
            Assert.True(Rejects(partial), $"accepted {end}/{original.Length} bytes");
        }
        var invalidText = original.ToArray();
        invalidText[Array.IndexOf(invalidText, (byte)'E')] = 0xff;
        Assert.True(Rejects(invalidText));
        var invalidKey = original.ToArray();
        invalidKey[Array.IndexOf(invalidKey, (byte)'A')] = 0xff;
        Assert.True(Rejects(invalidKey));
        Assert.True(Rejects([0x08]));
        var deep = Str("other", "東京 — São Paulo");
        for (var i = 0; i < 63; i++) deep = Sec("nested", deep);
        byte[] atLimit = [.. Sec("shortcuts", deep), 0x08];
        Assert.Equal(atLimit, SteamShortcuts.Write(SteamShortcuts.Read(atLimit)));
        Assert.False(Rejects(atLimit));
        Assert.True(Rejects([.. Sec("shortcuts", Sec("oneMore", deep)), 0x08]));
        Assert.NotNull(SteamShortcuts.Plan(original, [Hades], NoRecord).File);

        static bool Rejects(byte[] file)
        {
            try { SteamShortcuts.Plan(file, [Hades], NoRecord); }
            catch (InvalidDataException) { return true; }
            return false;
        }
    }

    [Fact]
    public void AFileExoDoesntKnowIsNeverWritten()
    {
        byte[] odd = [0x00, .. "shortcuts"u8, 0, 0x05, .. "w"u8, 0, 0x41, 0, 0, 0, 0x08, 0x08];
        Assert.Throws<InvalidDataException>(() => SteamShortcuts.Plan(odd, [Hades], NoRecord));
        Assert.Throws<InvalidDataException>(() => SteamShortcuts.Read([0x00, .. "shortcuts"u8, 0, 0x01, .. "AppName"u8, 0, .. "x"u8]));
    }
}
