using System.Text.Json;
using ExoLauncher.Helpers;
using ExoLauncher.Services;
using Microsoft.Data.Sqlite;
using Keys = ExoLauncher.Helpers.AmdAdlx.Keys;

namespace ExoLauncher.Tests;

public sealed class SyncMigrationTests : IDisposable
{
    private const uint VSync = 0x00A879CF, Cap = 0x10835002, LowLatency = 0x0005F543, Ultra = 0x10835000, PreRendered = 0x007BA09E;
    private const uint Feature = 0x1094F157, Mode = 0x1094F1F7, AppMode = 0x1194F158, VrrControl = 0x10A879CE;
    private const uint VSyncOn = 0x47814940, FastSync = 0x18888888;

    private readonly string _root = Path.Combine(Path.GetTempPath(), "exo-sync-migrate-" + Guid.NewGuid().ToString("N"));
    private readonly string _data;
    private readonly string? _priorData = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
    private readonly Func<NvidiaProfiles.GameProgram, IReadOnlyCollection<uint>, IReadOnlyDictionary<uint, uint?>?, NvidiaProfiles.GameState>? _priorSeam = NvidiaProfiles.ForGameSeam;
    private readonly Func<GameSettings.Profile, bool>? _priorBusy = GameSettings.BusySeam.Value;

    public SyncMigrationTests()
    {
        _data = Path.Combine(_root, "data");
        Directory.CreateDirectory(_data);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _data);
        GameSettings.BusySeam.Value = _ => false;
    }

    public void Dispose()
    {
        NvidiaProfiles.ForGameSeam = _priorSeam;
        GameSettings.BusySeam.Value = _priorBusy;
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _priorData);
        try
        {
            foreach (var file in Directory.EnumerateFiles(_root, "*", SearchOption.AllDirectories)) File.SetAttributes(file, FileAttributes.Normal);
            DeletionGate.DeleteDirectory(_root, recursive: true);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
    }

    private sealed class Global
    {
        internal Dictionary<uint, uint?> Held { get; } = new() { [Feature] = 0, [Mode] = 0, [AppMode] = 0, [VrrControl] = 0 };
        internal List<uint> Written { get; } = [];
        internal bool Vrr { get; set; } = true;
        internal bool Refuses { get; set; }

        internal GpuProfileService.SyncDriver Driver => new(
            () => new GpuProfile.Variant(30, Vrr),
            variant => GpuProfile.NvidiaPlan(variant, 500, new HashSet<uint> { Feature, Mode, AppMode, VrrControl, VSync, Cap }).Writes,
            ids => ids.ToDictionary(id => id, id => Held.GetValueOrDefault(id)),
            (writes, _) =>
            {
                if (Refuses) return false;
                foreach (var (id, value) in writes)
                {
                    Written.Add(id);
                    Held[id] = value;
                }
                return true;
            });
    }

    private string Backup => Path.Combine(_data, "gpu-profile.json");

    private void OldBackup(string before = """{"0x1094F157":1,"0x1094F1F7":2,"0x1194F158":null,"0x10A879CE":null}""", string extra = "") =>
        File.WriteAllText(Backup, "{\"driver\":61742," + extra + "\"before\":" + before + "}");

    private Dictionary<string, uint?> BackupBefore()
    {
        using var json = JsonDocument.Parse(File.ReadAllText(Backup));
        return json.RootElement.GetProperty("before").EnumerateObject()
            .ToDictionary(item => item.Name, item => item.Value.ValueKind == JsonValueKind.Null ? (uint?)null : item.Value.GetUInt32());
    }

    [Fact]
    public void GsyncExoTurnedOffComesBackOnOnceAndUndoStillHoldsWhatThePlayerHadBeforeExo()
    {
        OldBackup();
        var before = BackupBefore();
        var global = new Global();

        Assert.True(GpuProfileService.MigrateSync(global.Driver));

        Assert.Equal(1u, global.Held[Feature]);
        Assert.Equal(1u, global.Held[Mode]);
        Assert.Null(global.Held[AppMode]);
        Assert.Equal(1u, global.Held[VrrControl]);
        Assert.DoesNotContain(VSync, global.Written);
        Assert.DoesNotContain(Cap, global.Written);
        Assert.Equal(before, BackupBefore());

        global.Written.Clear();
        global.Held[Feature] = 0;
        Assert.True(GpuProfileService.MigrateSync(global.Driver));
        Assert.Empty(global.Written);
        Assert.Equal(0u, global.Held[Feature]);
    }

    [Theory]
    [InlineData(Feature, 1u)]
    [InlineData(Mode, 2u)]
    [InlineData(VrrControl, null)]
    public void AGsyncSettingThePlayerChangedAfterExoIsKeptAndNothingElseOfItIsWritten(uint id, uint? changed)
    {
        OldBackup();
        var global = new Global();
        global.Held[id] = changed;

        Assert.True(GpuProfileService.MigrateSync(global.Driver));
        Assert.True(GpuProfileService.MigrateSync(global.Driver));

        Assert.Empty(global.Written);
        Assert.Equal(changed, global.Held[id]);
    }

    [Fact]
    public void WithoutAVariableRefreshScreenGsyncWaitsAndComesBackWhenOneIsTheMainScreen()
    {
        OldBackup();
        var global = new Global { Vrr = false };

        Assert.True(GpuProfileService.MigrateSync(global.Driver));
        Assert.Empty(global.Written);

        global.Vrr = true;
        Assert.True(GpuProfileService.MigrateSync(global.Driver));
        Assert.Equal(1u, global.Held[Feature]);
    }

    [Fact]
    public void ARefusedWriteLeavesTheBackupAsItWasAndIsTriedAgain()
    {
        OldBackup();
        var before = BackupBefore();
        var global = new Global { Refuses = true };

        Assert.False(GpuProfileService.MigrateSync(global.Driver));
        Assert.Equal(before, BackupBefore());
        Assert.False(GpuProfileService.SyncMigrated);

        global.Refuses = false;
        Assert.True(GpuProfileService.MigrateSync(global.Driver));
        Assert.True(GpuProfileService.SyncMigrated);
        Assert.Equal(before, BackupBefore());
    }

    [Fact]
    public void APlayerSetVSyncAndCapOnTheOldGsyncProfileStay()
    {
        OldBackup("""{"0x00A879CF":null,"0x10835002":null}""", "\"gsync\":true,");
        var global = new Global();
        global.Held[VSync] = VSyncOn;
        global.Held[Cap] = 157;

        Assert.True(GpuProfileService.MigrateSync(global.Driver));

        Assert.Equal(VSyncOn, global.Held[VSync]);
        Assert.Equal(157u, global.Held[Cap]);
        Assert.DoesNotContain(VSync, global.Written);
        Assert.DoesNotContain(Cap, global.Written);
        Assert.False(GpuProfileService.WasGsync(File.ReadAllText(Backup)));
    }

    private sealed class GameDriver
    {
        internal Dictionary<uint, uint> Held { get; } = [];
        internal int WriteCalls { get; private set; }

        internal NvidiaProfiles.GameState Answer(NvidiaProfiles.GameProgram program, IReadOnlyCollection<uint> ids, IReadOnlyDictionary<uint, uint?>? writes)
        {
            Dictionary<uint, uint?> Read() => ids.ToDictionary(id => id, id => Held.TryGetValue(id, out var v) ? v : (uint?)null);
            var before = Read();
            if (writes is not null) WriteCalls++;
            foreach (var (id, value) in writes ?? new Dictionary<uint, uint?>())
                if (value is { } set) Held[id] = set;
                else Held.Remove(id);
            return new(true, null, "Profile", before, Read(), []);
        }
    }

    private string UltraRecord()
    {
        var root = Path.Combine(_data, "graphics-features");
        var state = new GameGraphicsFeatures.PersistedState();
        state.Games["steam:1"] = new GameGraphicsFeatures.GameRecord
        {
            EnabledFeatures = [GameGraphicsFeatures.FeatureReflex],
            NvidiaProgramExe = @"C:\Games\T\t.exe",
            NvidiaTitle = "T",
            NvidiaSet = new() { [LowLatency] = 2, [Ultra] = 1, [PreRendered] = 1 },
            NvidiaBefore = new() { [LowLatency] = 0, [Ultra] = null, [PreRendered] = 3 },
        };
        GameGraphicsFeatures.SaveState(root, state);
        return root;
    }

    [Fact]
    public void AnUltraRecordGoesBackToWhatTheGameHadAndOnlyOnce()
    {
        var root = UltraRecord();
        var driver = new GameDriver();
        driver.Held[LowLatency] = 2;
        driver.Held[Ultra] = 1;
        driver.Held[PreRendered] = 1;
        NvidiaProfiles.ForGameSeam = driver.Answer;

        Assert.True(GameGraphicsFeatures.RetireUltraOverrides(root));
        Assert.True(GameGraphicsFeatures.RetireUltraOverrides(root));

        Assert.Equal(new Dictionary<uint, uint> { [LowLatency] = 0, [PreRendered] = 3 }, driver.Held);
        Assert.Equal(1, driver.WriteCalls);
        Assert.Empty(GameGraphicsFeatures.LoadState(root).Games);
    }

    [Fact]
    public void AnUltraValueThePlayerChangedIsKept()
    {
        var root = UltraRecord();
        var driver = new GameDriver();
        driver.Held[LowLatency] = 1;
        driver.Held[Ultra] = 1;
        driver.Held[PreRendered] = 1;
        NvidiaProfiles.ForGameSeam = driver.Answer;

        Assert.True(GameGraphicsFeatures.RetireUltraOverrides(root));

        Assert.Equal(new Dictionary<uint, uint> { [LowLatency] = 1, [PreRendered] = 3 }, driver.Held);
    }

    private (string Root, string Database, string Ini) WuWaRecord(string rate = "3", string limit = "120.000000")
    {
        var root = Path.Combine(_data, "graphics-features");
        var backups = GameGraphicsFeatures.BackupsDir(root);
        var game = Path.Combine(_root, "wuwa");
        Directory.CreateDirectory(backups);
        Directory.CreateDirectory(game);
        var database = Path.Combine(game, "LocalStorage.db");
        var ini = Path.Combine(game, "GameUserSettings.ini");
        Database(Path.Combine(backups, "db.orig"), "2");
        Database(database, rate);
        File.WriteAllText(Path.Combine(backups, "ini.orig"), "[/Script/Engine.GameUserSettings]\r\nFrameRateLimit=60.000000\r\nFramePace=0\r\n");
        File.WriteAllText(ini, $"[/Script/Engine.GameUserSettings]\r\nFrameRateLimit={limit}\r\nFramePace=0\r\nMine=1\r\n");
        var state = new GameGraphicsFeatures.PersistedState();
        state.Games["steam:3513350"] = new GameGraphicsFeatures.GameRecord
        {
            EnabledFeatures = [GameGraphicsFeatures.FeatureHiddenSettings],
            FileBackups = new()
            {
                [database] = new(database, "db.orig", true, null),
                [ini] = new(ini, "ini.orig", true, null),
            },
        };
        GameGraphicsFeatures.SaveState(root, state);
        return (root, database, ini);
    }

    private static void Database(string path, string rate)
    {
        using var connection = new SqliteConnection(new SqliteConnectionStringBuilder { DataSource = path, Pooling = false }.ToString());
        connection.Open();
        using var command = connection.CreateCommand();
        command.CommandText = "CREATE TABLE LocalStorage (key TEXT PRIMARY KEY, value TEXT); INSERT INTO LocalStorage VALUES ('CustomFrameRate', $rate), ('Mine', '1')";
        command.Parameters.AddWithValue("$rate", rate);
        command.ExecuteNonQuery();
    }

    [Fact]
    public void TheWutheringWaves120LinesExoWroteGoBackAndTheRestOfTheFilesStay()
    {
        var (root, database, ini) = WuWaRecord();

        Assert.True(GameGraphicsFeatures.RetireWutheringWavesCap(root));

        Assert.Equal("2", GameGraphicsFeatures.ReadWuWaLocalStorageValue(database, "CustomFrameRate"));
        Assert.Equal("1", GameGraphicsFeatures.ReadWuWaLocalStorageValue(database, "Mine"));
        Assert.Equal("[/Script/Engine.GameUserSettings]\r\nFrameRateLimit=60.000000\r\nFramePace=0\r\nMine=1\r\n", File.ReadAllText(ini));

        File.WriteAllText(ini, "FrameRateLimit=120.000000\r\n");
        Assert.True(GameGraphicsFeatures.RetireWutheringWavesCap(root));
        Assert.Equal("FrameRateLimit=120.000000\r\n", File.ReadAllText(ini));
    }

    [Fact]
    public void AWutheringWavesFrameRateThePlayerChangedIsKept()
    {
        var (root, database, ini) = WuWaRecord(rate: "1", limit: "90.000000");

        Assert.True(GameGraphicsFeatures.RetireWutheringWavesCap(root));

        Assert.Equal("1", GameGraphicsFeatures.ReadWuWaLocalStorageValue(database, "CustomFrameRate"));
        Assert.Contains("FrameRateLimit=90.000000", File.ReadAllText(ini));
    }

    [Theory]
    [InlineData("running")]
    [InlineData("missing")]
    [InlineData("readOnly")]
    public void AWutheringWavesFileExoCannotWriteNowIsTriedAgain(string why)
    {
        var (root, database, ini) = WuWaRecord();
        var text = File.ReadAllText(ini);
        if (why == "missing") File.Move(ini, ini + ".away");
        if (why == "readOnly") File.SetAttributes(ini, FileAttributes.ReadOnly);

        Assert.False(GameGraphicsFeatures.RetireWutheringWavesCap(root, _ => why == "running"));
        Assert.False(GameGraphicsFeatures.LoadState(root).Games["steam:3513350"].FrameCapRetired);

        if (why == "missing") File.Move(ini + ".away", ini);
        if (why == "readOnly") File.SetAttributes(ini, FileAttributes.Normal);
        Assert.True(GameGraphicsFeatures.RetireWutheringWavesCap(root, _ => false));
        Assert.Equal(text.Replace("120.000000", "60.000000", StringComparison.Ordinal), File.ReadAllText(ini));
        Assert.Equal("2", GameGraphicsFeatures.ReadWuWaLocalStorageValue(database, "CustomFrameRate"));
    }

    private GameSettings.Profile CapProfile(string file, bool caps) => new("cap-retire", "Capped Game", file,
        _ => [new("framecap", "Frame cap", caps ? [new("CapFps", "true"), new("MaxFpsInGame", "141")] : [])], [], Program: _ => null);

    [Fact]
    public void AFrameCapLineExoWroteGoesBackAndOneThePlayerChangedStays()
    {
        var file = Path.Combine(_root, "settings.txt");
        File.WriteAllText(file, "CapFps = false // one of true, false\nMaxFpsInGame = 0 // 0 to 1000\nOther = 5\n");
        Assert.True(GameSettings.Set(CapProfile(file, caps: true), null, on: true));
        Assert.Contains("CapFps = true", File.ReadAllText(file));
        Assert.Contains("MaxFpsInGame = 141", File.ReadAllText(file));
        File.WriteAllText(file, File.ReadAllText(file).Replace("MaxFpsInGame = 141", "MaxFpsInGame = 200", StringComparison.Ordinal));
        var retired = CapProfile(file, caps: false);

        GameSettings.BusySeam.Value = _ => true;
        Assert.False(GameSettings.RetireCapLines(retired));
        GameSettings.BusySeam.Value = _ => false;
        using (new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.None))
            Assert.False(GameSettings.RetireCapLines(retired));
        File.Move(file, file + ".away");
        Assert.False(GameSettings.RetireCapLines(retired));
        File.Move(file + ".away", file);

        Assert.True(GameSettings.RetireCapLines(retired));

        Assert.Equal("CapFps = false // one of true, false\nMaxFpsInGame = 200 // 0 to 1000\nOther = 5\n", File.ReadAllText(file));
        Assert.Empty(GameSettings.Kept(retired.Id));
        var text = File.ReadAllText(file);
        Assert.True(GameSettings.RetireCapLines(retired));
        Assert.Equal(text, File.ReadAllText(file));
    }

    private sealed class Vendor(Dictionary<string, int> values) : IGpuDriver
    {
        internal Dictionary<string, int> Values { get; } = values;
        public GpuDriverState? Read() => new("GPU", "26.10.1", new Dictionary<string, int>(Values), 30, 300);

        public string? Write(IReadOnlyList<KeyValuePair<string, int>> writes)
        {
            foreach (var (key, value) in writes) Values[key] = value;
            return null;
        }
    }

    [Fact]
    public void FreeSyncExoTurnedOffComesBackOnOnceAndOldChillCapsAreForgotten()
    {
        var screen = Keys.FreeSync + "Main";
        var driver = new Vendor(new() { [screen] = 0 });
        File.WriteAllText(Path.Combine(_data, "amd-profile.json"), "{\"software\":\"26.10.1\",\"before\":{\"" + screen + "\":1}}");
        File.WriteAllText(Path.Combine(_data, "amd-games.json"), """{"chillCaps":{"steam:1":60},"restore":{}}""");
        var radeon = new RadeonProfileService(driver, _data, () => true, () => false, () => true);

        radeon.AtStart(() => new GpuProfile.Screen("Main", 144, true));

        Assert.Equal(1, driver.Values[screen]);
        Assert.DoesNotContain("chillCaps", File.ReadAllText(Path.Combine(_data, "amd-games.json")), StringComparison.Ordinal);
        driver.Values[screen] = 0;
        radeon.AtStart(() => new GpuProfile.Screen("Main", 144, true));
        Assert.Equal(0, driver.Values[screen]);
        radeon.Undo(new GpuProfile.Screen("Main", 144, true));
        Assert.Equal(1, driver.Values[screen]);
    }

    [Theory]
    [InlineData(1, 1)]
    [InlineData(0, null)]
    public void AFreeSyncValueExoDidNotSwitchOffIsLeftAlone(int held, int? before)
    {
        var screen = Keys.FreeSync + "Main";
        var driver = new Vendor(new() { [screen] = held });
        var backup = before is { } was ? "\"" + screen + "\":" + was : "\"antiLag\":0";
        File.WriteAllText(Path.Combine(_data, "amd-profile.json"), "{\"software\":\"26.10.1\",\"before\":{" + backup + "}}");

        new RadeonProfileService(driver, _data, () => true, () => false, () => true).AtStart(() => new GpuProfile.Screen("Main", 144, true));

        Assert.Equal(held, driver.Values[screen]);
    }

    [Theory]
    [InlineData(0)]
    [InlineData(1)]
    public void TheRadeonAndIntelProfilesSwitchVariableRefreshOnAndUndoPutsTheStartBack(int start)
    {
        var screen = Keys.FreeSync + "Main";
        var amd = new Vendor(new() { [screen] = start });
        var radeon = new RadeonProfileService(amd, _data, () => true, () => false, () => true);
        radeon.Apply(new GpuProfile.Screen("Main", 144, true));
        radeon.Apply(new GpuProfile.Screen("Main", 144, true));
        Assert.Equal(1, amd.Values[screen]);
        radeon.Undo(new GpuProfile.Screen("Main", 144, true));
        Assert.Equal(start, amd.Values[screen]);

        var arc = new Vendor(new() { [IntelIgcl.Keys.AdaptiveSync] = start });
        var intel = new IntelProfileService(arc, _data, () => true, () => false);
        intel.Apply(GpuProfile.LowLatencyOn);
        intel.Apply(GpuProfile.LowLatencyOn);
        Assert.Equal(1, arc.Values[IntelIgcl.Keys.AdaptiveSync]);
        intel.Undo();
        Assert.Equal(start, arc.Values[IntelIgcl.Keys.AdaptiveSync]);
    }

    [Theory]
    [InlineData(1, """{"adaptiveSync":1}""")]
    [InlineData(0, """{"endurance":1}""")]
    public void AnAdaptiveSyncValueExoDidNotSwitchOffIsLeftAlone(int held, string before)
    {
        var driver = new Vendor(new() { [IntelIgcl.Keys.AdaptiveSync] = held });
        File.WriteAllText(Path.Combine(_data, "intel-profile.json"), "{\"driver\":\"1\",\"lowLatency\":\"on\",\"before\":" + before + "}");

        new IntelProfileService(driver, _data, () => true, () => false).TurnAdaptiveSyncBackOn(driver.Read()!);

        Assert.Equal(held, driver.Values[IntelIgcl.Keys.AdaptiveSync]);
    }

    [Fact]
    public void AdaptiveSyncComesBackOnOnceAndAPerGameLimitGoesBack()
    {
        var driver = new Vendor(new() { [IntelIgcl.Keys.AdaptiveSync] = 0 });
        File.WriteAllText(Path.Combine(_data, "intel-profile.json"), """{"driver":"1","lowLatency":"on","before":{"adaptiveSync":1}}""");
        File.WriteAllText(Path.Combine(_data, "intel-games.json"), """{"frameLimit":{"steam:1":60,"steam:2":90},"restore":{}}""");
        var intel = new IntelProfileService(driver, _data, () => true, () => false);

        intel.TurnAdaptiveSyncBackOn(driver.Read()!);
        driver.Values[IntelIgcl.Keys.AdaptiveSync] = 0;
        intel.TurnAdaptiveSyncBackOn(driver.Read()!);
        Assert.Equal(0, driver.Values[IntelIgcl.Keys.AdaptiveSync]);

        var written = new List<(string Exe, int Fps)>();
        string? Write(string exe, int fps)
        {
            written.Add((exe, fps));
            return null;
        }
        Assert.False(intel.RetireFrameLimits(id => id == "steam:1" ? "one.exe" : null, Write, exe => exe == "one.exe" ? 60 : null));
        Assert.True(intel.RetireFrameLimits(id => "two.exe", Write, _ => 90));
        Assert.True(intel.RetireFrameLimits(id => "two.exe", Write, _ => 90));
        Assert.Equal([("one.exe", 0), ("two.exe", 0)], written);
    }

    [Fact]
    public void AnIntelLimitThePlayerChangedAfterExoIsLeftAlone()
    {
        File.WriteAllText(Path.Combine(_data, "intel-games.json"), """{"frameLimit":{"steam:1":60},"restore":{}}""");
        var intel = new IntelProfileService(new Vendor([]), _data, () => true, () => false);
        var written = new List<int>();

        Assert.True(intel.RetireFrameLimits(_ => "one.exe", (_, fps) => { written.Add(fps); return null; }, _ => 144));

        Assert.Empty(written);
        Assert.False(File.ReadAllText(Path.Combine(_data, "intel-games.json")).Contains("steam:1", StringComparison.Ordinal));
    }
}
