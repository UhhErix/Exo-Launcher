using System.Globalization;
using System.Text.Json;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class PlaytimeLedgerTests : IDisposable
{
    private const string GameA = "steam:999999961";
    private const string GameB = "steam:999999962";
    private static readonly TimeZoneInfo Central = TimeZoneInfo.FindSystemTimeZoneById("Central Standard Time");
    private static readonly DateTimeOffset Now = new(2026, 12, 10, 12, 0, 0, TimeSpan.Zero);
    private static readonly DateTimeOffset Installed = new(2026, 1, 1, 0, 0, 0, TimeSpan.Zero);

    private readonly string _folder = Path.Combine(Path.GetTempPath(), "exo-ledger-" + Guid.NewGuid().ToString("N"));
    private readonly string? _priorDataDir = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);

    public PlaytimeLedgerTests()
    {
        Directory.CreateDirectory(_folder);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _folder);
        PlaytimeService.SetClock(() => Now);
        PlaytimeService.ForgetLoaded();
    }

    public void Dispose()
    {
        PlaytimeService.SetClock(null);
        PlaytimeService.ForgetLoaded();
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _priorDataDir);
        try { DeletionGate.DeleteDirectory(_folder, recursive: true); } catch {}
    }

    private string Store => Path.Combine(_folder, "playtime.json");

    private static string WeekKey(int weeksBack) => WeekKeyAt(Now, weeksBack);

    private static string WeekKeyAt(DateTimeOffset now, int weeksBack) =>
        KeyFor(PlaytimeService.WeekStart(now).AddDays(-7 * weeksBack));

    private static string KeyFor(DateTimeOffset weekStart) =>
        ISOWeek.GetYear(weekStart.UtcDateTime).ToString("D4", CultureInfo.InvariantCulture) +
        "-W" + ISOWeek.GetWeekOfYear(weekStart.UtcDateTime).ToString("D2", CultureInfo.InvariantCulture);

    private static int[]? Weeks(string gameId, DateTimeOffset now) =>
        JsonSerializer.SerializeToElement(WebHostBridge.MapGameDetails(new GameDetailsRecord { Id = gameId, Ok = true }, now))
            .TryGetProperty("playtimeWeeks", out var weeks)
            ? weeks.EnumerateArray().Select(value => value.GetInt32()).ToArray()
            : null;

    private static GameEntry Game(string id) => new()
    {
        Id = id, Title = "Weekly ledger fixture " + id, Store = StoreKind.Steam, LaunchTarget = id["steam:".Length..],
    };

    private static int ShownMinutes(string id) => PlaytimeService.Enrich([Game(id)])[0].PlaytimeMinutes ?? 0;

    private void WriteStore(string weeklyLedger, bool seeds = false)
    {
        var manual = seeds
            ? "  \"manualSeeds\": { \"" + GameB + "\": { \"minutes\": 600, \"kind\": \"estimated\" } },\n" +
              "  \"manualBase\": { \"" + GameB + "\": 0 },\n"
            : "";
        File.WriteAllText(Store,
            "{\n" +
            "  \"minutes\": { \"" + GameA + "\": 300, \"" + GameB + "\": 120 },\n" +
            "  \"lastPlayed\": { \"" + GameA + "\": \"2026-12-01T10:00:00.0000000+00:00\" },\n" +
            manual +
            "  \"weeklyLedger\": { " + weeklyLedger + " }\n" +
            "}\n");
    }

    [Theory]
    [InlineData("null")]
    [InlineData("\"5400\"")]
    [InlineData("-5400")]
    [InlineData("0")]
    [InlineData("1e300")]
    public void OneDamagedWeekCostsOnlyThatWeek(string badValue)
    {
        WriteStore($$"""
            "{{GameA}}": { "{{WeekKey(3)}}": 5400, "{{WeekKey(1)}}": {{badValue}} },
            "{{GameB}}": { "{{WeekKey(3)}}": 1800 }
            """, seeds: true);

        var weeksA = Weeks(GameA, Now);
        Assert.NotNull(weeksA);
        Assert.Equal(90, weeksA![4]);
        Assert.Equal(0, weeksA[6]);
        var weeksB = Weeks(GameB, Now);
        Assert.NotNull(weeksB);
        Assert.Equal(30, weeksB![4]);

        Assert.Single(Directory.GetFiles(_folder));

        PlaytimeService.AdoptSession(GameA, Now.AddMinutes(-60));
        PlaytimeService.EndSession(GameA, Now);
        PlaytimeService.ForgetLoaded();

        using var stored = JsonDocument.Parse(File.ReadAllText(Store));
        var root = stored.RootElement;
        Assert.Equal(360, root.GetProperty("minutes").GetProperty(GameA).GetInt32());
        Assert.Equal(120, root.GetProperty("minutes").GetProperty(GameB).GetInt32());
        Assert.Equal(600, root.GetProperty("manualSeeds").GetProperty(GameB).GetProperty("minutes").GetInt32());
        var ledger = root.GetProperty("weeklyLedger");
        Assert.Equal(5400, ledger.GetProperty(GameA).GetProperty(WeekKey(3)).GetDouble());
        Assert.Equal(3600, ledger.GetProperty(GameA).GetProperty(WeekKey(0)).GetDouble());
        Assert.False(ledger.GetProperty(GameA).TryGetProperty(WeekKey(1), out _));
        Assert.Equal(1800, ledger.GetProperty(GameB).GetProperty(WeekKey(3)).GetDouble());

        var afterReload = Weeks(GameA, Now)!;
        Assert.Equal(90, afterReload[4]);
        Assert.Equal(60, afterReload[7]);
        Assert.Equal(360, ShownMinutes(GameA));
    }

    [Fact]
    public void TheSameSessionsDrawTheSameBarsWhetherExoOpensBetweenThemOrAfterBoth()
    {
        var firstOnly = """
            [2026-11-30 09:00:00] AppID 999999961 adding PID 100 as a tracked process
            [2026-11-30 10:30:00] AppID 999999961 no longer tracking PID 100, exit code 0
            """.ReplaceLineEndings("\r\n");
        var log = firstOnly + """

            [2026-12-09 20:00:00] AppID 999999961 adding PID 200 as a tracked process
            [2026-12-09 20:30:00] AppID 999999961 no longer tracking PID 200, exit code 0
            """.ReplaceLineEndings("\r\n");

        File.WriteAllText(Store, """{ "minutes": { "steam:999999961": 90 } }""");
        PlaytimeService.ForgetLoaded();
        PlaytimeService.BackfillSteam(log, Installed, Central);
        PlaytimeService.ForgetLoaded();
        var onePass = Weeks(GameA, Now);
        var onePassMinutes = ShownMinutes(GameA);

        File.WriteAllText(Store, """{ "minutes": { "steam:999999961": 90 } }""");
        PlaytimeService.ForgetLoaded();
        PlaytimeService.BackfillSteam(firstOnly, Installed, Central);
        PlaytimeService.ForgetLoaded();
        PlaytimeService.BackfillSteam(log, Installed, Central);
        PlaytimeService.ForgetLoaded();
        var twoPasses = Weeks(GameA, Now);
        var twoPassesMinutes = ShownMinutes(GameA);

        Assert.NotNull(onePass);
        Assert.Equal(90, onePass[6]);
        Assert.Equal(30, onePass[7]);
        Assert.Equal(onePass, twoPasses);
        Assert.Equal(120, onePassMinutes);
        Assert.Equal(onePassMinutes, twoPassesMinutes);
    }

    [Fact]
    public void ARepeatedLogAndACachedLiveIntervalAreNeverDrawnTwice()
    {
        var log = """
            [2026-11-30 09:00:00] AppID 999999961 adding PID 100 as a tracked process
            [2026-11-30 10:30:00] AppID 999999961 no longer tracking PID 100, exit code 0
            """.ReplaceLineEndings("\r\n");
        File.WriteAllText(Store, """{ "minutes": { "steam:999999961": 90 } }""");
        PlaytimeService.ForgetLoaded();
        PlaytimeService.BackfillSteam(log, Installed, Central);
        PlaytimeService.BackfillSteam(log, Installed, Central);
        PlaytimeService.ForgetLoaded();
        Assert.Equal(90, Weeks(GameA, Now)![6]);
        Assert.Equal(90, ShownMinutes(GameA));

        PlaytimeService.AdoptSession(GameA, new DateTimeOffset(2026, 12, 7, 10, 0, 0, TimeSpan.Zero));
        PlaytimeService.EndSession(GameA, new DateTimeOffset(2026, 12, 7, 10, 45, 0, TimeSpan.Zero));
        PlaytimeService.BackfillSteam(log + """

            [2026-12-07 04:00:00] AppID 999999961 adding PID 300 as a tracked process
            [2026-12-07 04:45:00] AppID 999999961 no longer tracking PID 300, exit code 0
            """.ReplaceLineEndings("\r\n"), Installed, Central);
        PlaytimeService.BackfillSteam(log + """

            [2026-12-07 04:00:00] AppID 999999961 adding PID 300 as a tracked process
            [2026-12-07 04:45:00] AppID 999999961 no longer tracking PID 300, exit code 0
            """.ReplaceLineEndings("\r\n"), Installed, Central);
        PlaytimeService.ForgetLoaded();
        Assert.Equal(45, Weeks(GameA, Now)![7]);
        Assert.Equal(135, ShownMinutes(GameA));
    }

    [Fact]
    public void TheSameDatedIntervalTwiceInOneBackfillIsOneWeeklyContribution()
    {
        var log = """
            [2026-11-30 09:00:00] AppID 999999961 adding PID 100 as a tracked process
            [2026-11-30 10:30:00] AppID 999999961 no longer tracking PID 100, exit code 0
            [2026-11-30 09:00:00] AppID 999999961 adding PID 101 as a tracked process
            [2026-11-30 10:30:00] AppID 999999961 no longer tracking PID 101, exit code 0
            """.ReplaceLineEndings("\r\n");
        File.WriteAllText(Store, """{ "minutes": { } }""");
        PlaytimeService.ForgetLoaded();
        PlaytimeService.BackfillSteam(log, Installed, Central);
        PlaytimeService.ForgetLoaded();
        Assert.Equal(90, Weeks(GameA, Now)![6]);
        using (var stored = JsonDocument.Parse(File.ReadAllText(Store)))
            Assert.Single(stored.RootElement.GetProperty("ledgerSpans").EnumerateArray());
        PlaytimeService.ForgetLoaded();
        Assert.Equal(90, Weeks(GameA, Now)![6]);
    }

    [Fact]
    public void AGameLeftPastTheWindowLosesItsHistoryButKeepsItsLifetimeMinutes()
    {
        var clock = Now;
        PlaytimeService.SetClock(() => clock);
        File.WriteAllText(Store, """{ "minutes": { } }""");
        PlaytimeService.ForgetLoaded();
        PlaytimeService.AdoptSession(GameA, clock.AddMinutes(-45));
        PlaytimeService.EndSession(GameA, clock);
        Assert.Equal(45, Weeks(GameA, clock)![7]);

        clock = Now.AddDays(7 * 13);
        PlaytimeService.SetClock(() => clock);
        PlaytimeService.AdoptSession(GameB, clock.AddMinutes(-30));
        PlaytimeService.EndSession(GameB, clock);
        PlaytimeService.ForgetLoaded();
        PlaytimeService.SetClock(() => clock);

        using var stored = JsonDocument.Parse(File.ReadAllText(Store));
        var root = stored.RootElement;
        var ledger = root.GetProperty("weeklyLedger");
        Assert.False(ledger.TryGetProperty(GameA, out _));
        Assert.True(ledger.GetProperty(GameB).TryGetProperty(WeekKeyAt(clock, 0), out var bWeek));
        Assert.Equal(1800, bWeek.GetDouble());
        Assert.Equal(45, root.GetProperty("minutes").GetProperty(GameA).GetInt32());

        Assert.Null(Weeks(GameA, clock));
        Assert.Equal(45, ShownMinutes(GameA));
        Assert.Equal(30, Weeks(GameB, clock)![7]);
    }

    [Fact]
    public void ANullOrMalformedDatedSessionKeepsEveryGamesTotalsWeekAndSeed()
    {
        File.WriteAllText(Store,
            "{\n" +
            "  \"minutes\": { \"" + GameA + "\": 300, \"" + GameB + "\": 120 },\n" +
            "  \"weeklyLedger\": { \"" + GameA + "\": { \"" + WeekKey(3) + "\": 5400 }, \"" + GameB + "\": { \"" + WeekKey(3) + "\": 1800 } },\n" +
            "  \"manualSeeds\": { \"" + GameB + "\": { \"minutes\": 600, \"kind\": \"estimated\" } },\n" +
            "  \"manualBase\": { \"" + GameB + "\": 0 },\n" +
            "  \"ledgerSpans\": [ null, \"a session\", 7, {}, { \"gameId\": 42 }, { \"gameId\": \"" + GameA + "\" } ]\n" +
            "}\n");

        var weeks = Weeks(GameA, Now);
        Assert.NotNull(weeks);
        Assert.Equal(90, weeks![4]);
        Assert.Equal(30, Weeks(GameB, Now)![4]);

        PlaytimeService.AdoptSession(GameA, Now.AddMinutes(-60));
        PlaytimeService.EndSession(GameA, Now);
        PlaytimeService.ForgetLoaded();

        Assert.True(File.Exists(Store));
        Assert.Single(Directory.GetFiles(_folder));

        using (var stored = JsonDocument.Parse(File.ReadAllText(Store)))
        {
            var root = stored.RootElement;
            Assert.Equal(360, root.GetProperty("minutes").GetProperty(GameA).GetInt32());
            Assert.Equal(120, root.GetProperty("minutes").GetProperty(GameB).GetInt32());
            Assert.Equal(600, root.GetProperty("manualSeeds").GetProperty(GameB).GetProperty("minutes").GetInt32());
            var ledger = root.GetProperty("weeklyLedger");
            Assert.Equal(5400, ledger.GetProperty(GameA).GetProperty(WeekKey(3)).GetDouble());
            Assert.Equal(3600, ledger.GetProperty(GameA).GetProperty(WeekKey(0)).GetDouble());
            Assert.Equal(1800, ledger.GetProperty(GameB).GetProperty(WeekKey(3)).GetDouble());
        }

        var afterReload = Weeks(GameA, Now)!;
        Assert.Equal(90, afterReload[4]);
        Assert.Equal(60, afterReload[7]);
        Assert.Equal(360, ShownMinutes(GameA));
        Assert.Equal(30, Weeks(GameB, Now)![4]);
    }

    [Fact]
    public void AWeekTheYearDoesNotHaveIsDroppedAndARealWeek53Survives()
    {
        var clock = new DateTimeOffset(2026, 1, 2, 12, 0, 0, TimeSpan.Zero);
        Assert.Equal("2026-W01", KeyFor(PlaytimeService.WeekStart(clock)));
        PlaytimeService.SetClock(() => clock);
        File.WriteAllText(Store,
            "{\n" +
            "  \"minutes\": { \"" + GameA + "\": 120 },\n" +
            "  \"weeklyLedger\": { \"" + GameA + "\": { \"2025-W53\": 3600, \"2026-W01\": 1800 } }\n" +
            "}\n");
        PlaytimeService.ForgetLoaded();

        var weeks = Weeks(GameA, clock);
        Assert.NotNull(weeks);
        Assert.Equal(8, weeks!.Length);
        Assert.Equal(30, weeks[7]);
        Assert.Equal(30, weeks.Sum());

        PlaytimeService.AdoptSession(GameA, clock.AddMinutes(-10));
        PlaytimeService.EndSession(GameA, clock);
        PlaytimeService.ForgetLoaded();
        using (var stored = JsonDocument.Parse(File.ReadAllText(Store)))
        {
            var ledger = stored.RootElement.GetProperty("weeklyLedger").GetProperty(GameA);
            Assert.False(ledger.TryGetProperty("2025-W53", out _));
            Assert.Equal(2400, ledger.GetProperty("2026-W01").GetDouble());
        }
        Assert.Equal(40, Weeks(GameA, clock)![7]);
        Assert.Equal(130, ShownMinutes(GameA));

        var lastWeek = new DateTimeOffset(2026, 12, 31, 12, 0, 0, TimeSpan.Zero);
        Assert.Equal("2026-W53", KeyFor(PlaytimeService.WeekStart(lastWeek)));
        PlaytimeService.SetClock(() => lastWeek);
        File.WriteAllText(Store,
            "{\n" +
            "  \"minutes\": { \"" + GameA + "\": 60 },\n" +
            "  \"weeklyLedger\": { \"" + GameA + "\": { \"2026-W53\": 1800 } }\n" +
            "}\n");
        PlaytimeService.ForgetLoaded();
        Assert.Equal(30, Weeks(GameA, lastWeek)![7]);
        PlaytimeService.ForgetLoaded();
        Assert.Equal(30, Weeks(GameA, lastWeek)![7]);
        using (var stored = JsonDocument.Parse(File.ReadAllText(Store)))
            Assert.Equal(1800, stored.RootElement.GetProperty("weeklyLedger").GetProperty(GameA).GetProperty("2026-W53").GetDouble());
    }
}
