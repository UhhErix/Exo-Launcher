using ExoLauncher.Helpers;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class GameSyncProfilesTests : IDisposable
{
    private const uint VSync = 0x00A879CF, Cap = 0x10835002, LowLatency = 0x0005F543, Ultra = 0x10835000, PreRendered = 0x007BA09E;
    private const uint VSyncOn = 0x47814940, VSyncOff = 0x08416747, FastSync = 0x18888888;

    private readonly string _root = Path.Combine(Path.GetTempPath(), "exo-sync-" + Guid.NewGuid().ToString("N"));
    private readonly string? _priorData = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
    private readonly Func<NvidiaProfiles.GameProgram, IReadOnlyCollection<uint>, IReadOnlyDictionary<uint, uint?>?, NvidiaProfiles.GameState>? _priorSeam = NvidiaProfiles.ForGameSeam;
    private readonly Driver _driver = new();

    public GameSyncProfilesTests()
    {
        var data = Path.Combine(_root, "data");
        Directory.CreateDirectory(data);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, data);
        GameSyncProfiles.StatePath = Path.Combine(data, "gpu-sync-games.json");
        NvidiaProfiles.ForGameSeam = _driver.Answer;
    }

    public void Dispose()
    {
        NvidiaProfiles.ForGameSeam = _priorSeam;
        GameSyncProfiles.StatePath = null!;
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _priorData);
        try
        {
            foreach (var file in Directory.EnumerateFiles(_root, "*", SearchOption.AllDirectories)) File.SetAttributes(file, FileAttributes.Normal);
            DeletionGate.DeleteDirectory(_root, recursive: true);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
    }

    private sealed class Driver
    {
        internal Dictionary<string, Dictionary<uint, uint>> Held { get; } = new(StringComparer.OrdinalIgnoreCase);
        internal List<(string Exe, uint Id, uint? Value)> Writes { get; } = [];
        internal HashSet<uint> Unlisted { get; } = [];
        internal bool Refuses { get; set; }

        internal Dictionary<uint, uint> Of(string exe) => Held.TryGetValue(exe, out var values) ? values : Held[exe] = [];

        internal NvidiaProfiles.GameState Answer(NvidiaProfiles.GameProgram program, IReadOnlyCollection<uint> ids, IReadOnlyDictionary<uint, uint?>? writes)
        {
            var values = Of(program.Exe);
            Dictionary<uint, uint?> Read() => ids.ToDictionary(id => id, id => values.TryGetValue(id, out var v) ? v : (uint?)null);
            var before = Read();
            if (writes is not null && Refuses)
                return new(false, "refused", null, new Dictionary<uint, uint?>(), new Dictionary<uint, uint?>(), []);
            var skipped = new List<uint>();
            foreach (var (id, value) in writes ?? new Dictionary<uint, uint?>())
            {
                if (Unlisted.Contains(id)) { skipped.Add(id); continue; }
                Writes.Add((program.Exe, id, value));
                if (value is { } set) values[id] = set;
                else values.Remove(id);
            }
            return new(true, null, "Profile", before, Read(), skipped);
        }
    }

    private static AntiCheatCheck.Answer Clean(GameEntry _) => new(AntiCheatCheck.Kind.None, [], "test");

    private static AntiCheatCheck.Answer Vanguard(GameEntry _) => new(AntiCheatCheck.Kind.Found, [DlssSwapService.RiotVanguard], "test");

    private (GameEntry Game, string Exe) Installed(string id, string title, StoreKind store, params string[] program)
    {
        var folder = Path.Combine(_root, "games", id.Replace(':', '-'));
        var exe = Path.Combine([folder, .. program]);
        Directory.CreateDirectory(Path.GetDirectoryName(exe)!);
        File.WriteAllBytes(exe, [0x4D, 0x5A]);
        return (new GameEntry { Id = id, Title = title, Store = store, Installed = true, Path = folder }, exe);
    }

    private (GameEntry Game, string Exe) CounterStrike() => Installed("steam:730", "Counter-Strike 2", StoreKind.Steam, "game", "bin", "win64", "cs2.exe");

    private (GameEntry Game, string Exe) Valorant() =>
        Installed("riot:valorant", "VALORANT", StoreKind.Riot, "live", "ShooterGame", "Binaries", "Win64", "VALORANT-Win64-Shipping.exe");

    private static Dictionary<uint, uint> UncappedValues => new() { [VSync] = VSyncOff, [Cap] = 0, [LowLatency] = 1, [Ultra] = 0, [PreRendered] = 1 };

    [Fact]
    public void ACompetitiveGameIsUncappedInItsOwnProfileAndNothingElseIsTouched()
    {
        var (cs2, cs2Exe) = CounterStrike();
        var (solo, soloExe) = Installed("local:solo", "Indie Raster", StoreKind.Local, "Indie.exe");
        var (hell, hellExe) = Installed("steam:999003", "Hell is Us", StoreKind.Steam, "HellIsUs.exe");

        GameSyncProfiles.Apply([cs2, solo, hell], vrr: true, 164, antiCheat: Clean);

        Assert.Equal(UncappedValues, _driver.Of(cs2Exe));
        Assert.Empty(_driver.Of(soloExe));
        Assert.Empty(_driver.Of(hellExe));
        var entry = Assert.Single(GameSyncProfiles.Entries()).Value;
        Assert.Equal(cs2Exe, entry.Exe);
        Assert.All(entry.Before.Values, Assert.Null);
    }

    [Fact]
    public void AGameWhoseAntiCheatExoCannotReadIsOnlyWrittenWhenItIsListed()
    {
        var (unread, unreadExe) = Installed("local:unread", "Indie Raster", StoreKind.Local, "Indie.exe");
        var (cs2, cs2Exe) = CounterStrike();

        GameSyncProfiles.Apply([unread, cs2], vrr: true, 164, antiCheat: _ => new(AntiCheatCheck.Kind.Unknown, [], "unreadable"));

        Assert.Empty(_driver.Of(unreadExe));
        Assert.Equal(UncappedValues, _driver.Of(cs2Exe));
    }

    [Fact]
    public void NothingIsWrittenWithoutAVariableRefreshScreen()
    {
        var (cs2, _) = CounterStrike();

        GameSyncProfiles.Apply([cs2], vrr: false, 164, antiCheat: Clean);

        Assert.Empty(_driver.Writes);
        Assert.False(File.Exists(GameSyncProfiles.StatePath));
    }

    [Fact]
    public void AGameThatIsAlreadyRunningIsLeftForTheNextLaunch()
    {
        var (cs2, _) = CounterStrike();

        GameSyncProfiles.Apply([cs2], vrr: true, 164, antiCheat: Clean, running: id => id == cs2.Id);

        Assert.Empty(_driver.Writes);
        Assert.False(File.Exists(GameSyncProfiles.StatePath));
    }

    [Fact]
    public void ValorantGetsOnlyTheAllowedDriverSettingsAndNoFileOfRiotsIsTouched()
    {
        var (valorant, exe) = Valorant();
        File.SetAttributes(exe, FileAttributes.ReadOnly);
        var written = File.GetLastWriteTimeUtc(exe);
        using var held = new FileStream(exe, FileMode.Open, FileAccess.Read, FileShare.Read);
        var files = Directory.EnumerateFileSystemEntries(valorant.Path!, "*", SearchOption.AllDirectories).Order().ToList();

        GameSyncProfiles.Apply([valorant], vrr: true, 165, antiCheat: Vanguard);
        GameSyncProfiles.Restore();
        GameSyncProfiles.Apply([valorant], vrr: true, 165, antiCheat: Vanguard);

        Assert.Equal(UncappedValues, _driver.Of(exe));
        Assert.All(_driver.Writes, write => Assert.Contains(write.Id, SyncPolicy.NvidiaIds));
        Assert.All(_driver.Writes, write => Assert.Equal(exe, write.Exe));
        Assert.Equal(files, Directory.EnumerateFileSystemEntries(valorant.Path!, "*", SearchOption.AllDirectories).Order().ToList());
        Assert.Equal(written, File.GetLastWriteTimeUtc(exe));
    }

    [Fact]
    public void OtherRiotAndVanguardGamesStayRefused()
    {
        var (league, _) = Installed("riot:league_of_legends", "League of Legends", StoreKind.Riot, "Game", "League of Legends.exe");
        var (other, _) = Installed("local:vanguard", "Fortnite", StoreKind.Local, "Fortnite.exe");

        GameSyncProfiles.Apply([league, other], vrr: true, 165, antiCheat: Vanguard);

        Assert.Empty(_driver.Writes);
    }

    [Fact]
    public void UndoPutsBackExactlyWhatTheProfileHeldBeforeExoEvenAfterAReapply()
    {
        var (cs2, exe) = CounterStrike();
        _driver.Of(exe)[VSync] = FastSync;
        _driver.Of(exe)[Cap] = 120;
        var start = new Dictionary<uint, uint>(_driver.Of(exe));

        GameSyncProfiles.Apply([cs2], vrr: true, 164, antiCheat: Clean);
        GameSyncProfiles.Apply([cs2], vrr: true, 164, antiCheat: Clean);
        GameSyncProfiles.Restore();

        Assert.Equal(start, _driver.Of(exe));
        Assert.Empty(GameSyncProfiles.Entries());
        Assert.False(File.Exists(GameSyncProfiles.StatePath));
    }

    [Fact]
    public void UndoKeepsAValueThePlayerChangedAfterExo()
    {
        var (cs2, exe) = CounterStrike();
        GameSyncProfiles.Apply([cs2], vrr: true, 164, antiCheat: Clean);
        _driver.Of(exe)[Cap] = 237;

        GameSyncProfiles.Restore();

        Assert.Equal(new Dictionary<uint, uint> { [Cap] = 237 }, _driver.Of(exe));
    }

    [Fact]
    public void ALaunchNeverOverwritesAGameExoAlreadyUncapped()
    {
        var (cs2, exe) = CounterStrike();
        GameSyncProfiles.Apply([cs2], vrr: true, 164, onlyNew: true, antiCheat: Clean);
        _driver.Of(exe)[VSync] = VSyncOn;

        GameSyncProfiles.Apply([cs2], vrr: true, 164, onlyNew: true, antiCheat: Clean);

        Assert.Equal(VSyncOn, _driver.Of(exe)[VSync]);
    }

    [Fact]
    public void ASettingTheDriverDoesNotListIsNeverRecordedAndARefusedWriteLeavesNoRecord()
    {
        var (cs2, exe) = CounterStrike();
        _driver.Refuses = true;
        GameSyncProfiles.Apply([cs2], vrr: true, 164, antiCheat: Clean);
        Assert.Empty(GameSyncProfiles.Entries());

        _driver.Refuses = false;
        _driver.Unlisted.Add(Ultra);
        GameSyncProfiles.Apply([cs2], vrr: true, 164, antiCheat: Clean);

        var entry = Assert.Single(GameSyncProfiles.Entries()).Value;
        Assert.DoesNotContain(Ultra, entry.Set.Keys);
        Assert.DoesNotContain(Ultra, entry.Before.Keys);
        Assert.DoesNotContain(Ultra, _driver.Of(exe).Keys);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void UndoingTheProfileAndTheGamesOptimizeInEitherOrderEndsWhereItStarted(bool profileFirst)
    {
        var (cs2, exe) = CounterStrike();
        _driver.Of(exe)[VSync] = FastSync;
        var start = new Dictionary<uint, uint>(_driver.Of(exe));
        var optimize = new GameSettings.Profile("cs2", "Counter-Strike 2", "", _ => [], [], Program: _ => exe,
            Sync: SyncPolicy.NvidiaValues(SyncClass.Uncapped, true, 164));

        GameSyncProfiles.Apply([cs2], vrr: true, 164, antiCheat: Clean);
        Assert.Null(GameSettings.SetNvidia(cs2, optimize, GameSettings.EmptyFile, on: true));
        if (profileFirst)
        {
            GameSyncProfiles.Restore();
            Assert.Equal(UncappedValues, _driver.Of(exe));
            Assert.Null(GameSettings.SetNvidia(cs2, optimize, GameSettings.EmptyFile, on: false));
        }
        else
        {
            Assert.Null(GameSettings.SetNvidia(cs2, optimize, GameSettings.EmptyFile, on: false));
            GameSyncProfiles.Restore();
        }

        Assert.Equal(start, _driver.Of(exe));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void OptimizeFirstThenTheProfileAlsoEndsWhereItStarted(bool profileFirst)
    {
        var (cs2, exe) = CounterStrike();
        _driver.Of(exe)[Cap] = 120;
        var start = new Dictionary<uint, uint>(_driver.Of(exe));
        var optimize = new GameSettings.Profile("cs2", "Counter-Strike 2", "", _ => [], [], Program: _ => exe,
            Sync: SyncPolicy.NvidiaValues(SyncClass.Uncapped, true, 164));

        Assert.Null(GameSettings.SetNvidia(cs2, optimize, GameSettings.EmptyFile, on: true));
        GameSyncProfiles.Apply([cs2], vrr: true, 164, antiCheat: Clean);
        if (profileFirst) GameSyncProfiles.Restore();
        Assert.Null(GameSettings.SetNvidia(cs2, optimize, GameSettings.EmptyFile, on: false));
        if (!profileFirst) GameSyncProfiles.Restore();

        Assert.Equal(start, _driver.Of(exe));
    }

    [Theory]
    [InlineData(164, 156u, false)]
    [InlineData(240, 225u, false)]
    [InlineData(164, 156u, true)]
    public void OptimizeGivesAProfiledNonCompetitiveGameTheSyncedRecipeAndNoCapWithFrameGeneration(int refresh, uint cap, bool frameGeneration)
    {
        var (game, _) = Installed("steam:3513350", "Wuthering Waves", StoreKind.Steam, "Client", "Binaries", "Win64", "Client-Win64-Shipping.exe");
        var pc = new GameSettings.Pc("nvidia", null, 16, TopRefresh: refresh, Gpu: "NVIDIA GeForce RTX 4080", Vrr: true);

        var profile = GameSettings.For(game, pc, smoothMotion: frameGeneration)!;
        var values = profile.Sync!.ToDictionary(value => value.Id, value => value.Value);

        Assert.Equal(frameGeneration ? null : VSyncOn, values.GetValueOrDefault(VSync));
        Assert.Equal(frameGeneration ? null : cap, values.GetValueOrDefault(Cap));
        Assert.Equal(1u, values[LowLatency]);
        Assert.Equal(0u, values[Ultra]);
        Assert.Empty(GameSettings.For(game, pc with { Vrr = false })!.Sync!);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void FrameGenerationTakesTheForcedVSyncAndCapOutOfASyncedProfileAndUndoStillWorks(bool fsr)
    {
        var (game, exe) = Installed("local:solo", "Solo", StoreKind.Local, "Solo.exe");
        _driver.Of(exe)[Cap] = 120;
        var start = new Dictionary<uint, uint>(_driver.Of(exe));
        var optimize = new GameSettings.Profile("solo", "Solo", "", _ => [], [], Program: _ => exe,
            Sync: SyncPolicy.NvidiaValues(SyncClass.Synced, true, 164));
        Assert.Null(GameSettings.SetNvidia(game, optimize, GameSettings.EmptyFile, on: true));
        Assert.Equal(156u, _driver.Of(exe)[Cap]);

        GameSettings.ReleaseSyncForFrameGen(Path.GetDirectoryName(exe)!, fsr ? FrameGenKind.Fsr : FrameGenKind.Other);

        Assert.Equal(fsr ? VSyncOff : null, _driver.Of(exe).TryGetValue(VSync, out var vsync) ? vsync : (uint?)null);
        Assert.Equal(fsr ? 0u : 120u, _driver.Of(exe)[Cap]);
        Assert.Null(GameSettings.SetNvidia(game, optimize, GameSettings.EmptyFile, on: false));
        Assert.Equal(start, _driver.Of(exe));
    }

    [Fact]
    public void OptimizeUncapsAProfiledCompetitiveGame()
    {
        var (apex, _) = Installed("steam:1172470", "Apex Legends", StoreKind.Steam, "r5apex.exe");
        var pc = new GameSettings.Pc("nvidia", null, 8, TopRefresh: 164, Gpu: "NVIDIA GeForce RTX 3070", Vrr: true);

        var values = GameSettings.For(apex, pc)!.Sync!.ToDictionary(value => value.Id, value => value.Value!.Value);

        Assert.Equal(UncappedValues, values);
    }
}
