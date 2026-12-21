using System.Text.Json;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class GameDetailsPlaytimeWeeksTests : IDisposable
{
    private readonly string _folder = Path.Combine(Path.GetTempPath(), "exo-weeks-" + Guid.NewGuid().ToString("N"));
    private readonly string? _priorDataDir = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);

    private static readonly DateTimeOffset Now = new(2026, 12, 10, 12, 0, 0, TimeSpan.Zero);

    public GameDetailsPlaytimeWeeksTests()
    {
        Directory.CreateDirectory(_folder);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _folder);
        PlaytimeService.ForgetLoaded();
    }

    public void Dispose()
    {
        PlaytimeService.ForgetLoaded();
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _priorDataDir);
        try { DeletionGate.DeleteDirectory(_folder, recursive: true); } catch { }
    }

    [Fact]
    public void DatedSessionsBecomeEightWeeklyBucketsAndASpanIsSplitAtTheWeekBoundary()
    {
        const string id = "steam:999999941";
        var monday = PlaytimeService.WeekStart(Now);
        Assert.Equal(2026, monday.Year);
        Assert.Equal(12, monday.Month);
        Assert.Equal(7, monday.Day);
        Assert.Equal(DayOfWeek.Monday, monday.DayOfWeek);

        PlaytimeService.AdoptSession(id, monday.AddDays(-14).AddHours(9));
        PlaytimeService.EndSession(id, monday.AddDays(-14).AddHours(10).AddMinutes(30));
        PlaytimeService.AdoptSession(id, monday.AddDays(-1).AddHours(22));
        PlaytimeService.EndSession(id, monday.AddHours(1));

        var dto = WebHostBridge.MapGameDetails(new GameDetailsRecord { Id = id, Ok = true }, Now);
        var weeks = Weeks(dto);
        Assert.Equal(8, weeks.Length);
        Assert.Equal([0, 0, 0, 0, 0, 90, 120, 60], weeks);
    }

    [Fact]
    public void ALifetimeTotalWithoutDatedSessionsSendsNoWeeklyGraph()
    {
        const string id = "steam:999999942";
        PlaytimeService.SetManualSeed(id, 600, PlaytimeKind.Estimated);

        var dto = WebHostBridge.MapGameDetails(new GameDetailsRecord { Id = id, Ok = true }, Now);
        var json = JsonSerializer.Serialize(dto);
        Assert.DoesNotContain("playtimeWeeks", json);
    }

    [Fact]
    public void OrdinaryBackfillPruningItsSpanCacheKeepsBothWeeksOfTheGraph()
    {
        const string id = "steam:999999941";
        var now = Now;
        PlaytimeService.AdoptSession(id, now.AddDays(-14).AddHours(-3));
        PlaytimeService.EndSession(id, now.AddDays(-14).AddHours(-1.5));
        PlaytimeService.AdoptSession(id, now.AddDays(-3).AddHours(-3));
        PlaytimeService.EndSession(id, now.AddDays(-3).AddHours(-1.5));
        Assert.Equal([0, 0, 0, 0, 0, 90, 0, 90], Weeks(WebHostBridge.MapGameDetails(
            new GameDetailsRecord { Id = id, Ok = true }, now)));

        var log = """
            [2026-12-10 05:00:00] AppID 999999952 adding PID 100 as a tracked process
            [2026-12-10 06:00:00] AppID 999999952 no longer tracking PID 100, exit code 0
            """.ReplaceLineEndings("\r\n");
        PlaytimeService.BackfillSteam(log, now.AddYears(-1), TimeZoneInfo.FindSystemTimeZoneById("Central Standard Time"));

        var kept = PlaytimeService.DatedSpans(id);
        Assert.DoesNotContain(kept, span => span.End < now.AddDays(-7));
        Assert.Contains(kept, span => span.End > now.AddDays(-4));

        PlaytimeService.ForgetLoaded();
        var weeks = Weeks(WebHostBridge.MapGameDetails(new GameDetailsRecord { Id = id, Ok = true }, now));
        Assert.Equal(8, weeks.Length);
        Assert.Equal(90, weeks[5]);
        Assert.Equal(90, weeks[7]);
    }

    [Fact]
    public void TheFirstLoadSeedsTheLedgerFromTheDatedSpansTheOldFileCarries()
    {
        const string id = "steam:999999943";
        var start = Now.AddDays(-14).AddHours(-3);
        var end = start.AddMinutes(90);
        File.WriteAllText(Path.Combine(_folder, "playtime.json"),
            JsonSerializer.Serialize(new
            {
                minutes = new Dictionary<string, int> { [id] = 90 },
                lastPlayed = new Dictionary<string, string> { [id] = end.ToString("O") },
                countedSteamSessions = new Dictionary<string, object[]>
                {
                    [id] = [new { startUtc = start.ToString("O"), endUtc = end.ToString("O") }],
                },
            }));

        var weeks = Weeks(WebHostBridge.MapGameDetails(new GameDetailsRecord { Id = id, Ok = true }, Now));
        Assert.Equal(8, weeks.Length);
        Assert.Equal(90, weeks[5]);
        Assert.Equal(0, weeks[7]);

        PlaytimeService.ForgetLoaded();
        Assert.Equal(90, Weeks(WebHostBridge.MapGameDetails(new GameDetailsRecord { Id = id, Ok = true }, Now))[5]);
    }

    private static int[] Weeks(GameDetailsDto dto)
    {
        using var document = JsonDocument.Parse(JsonSerializer.Serialize(dto));
        return document.RootElement.GetProperty("playtimeWeeks")
            .EnumerateArray().Select(value => value.GetInt32()).ToArray();
    }
}
