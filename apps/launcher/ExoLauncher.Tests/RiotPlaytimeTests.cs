using ExoLauncher.Adapters;
using ExoLauncher.Adapters.Riot;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class RiotPlaytimeTests : IDisposable
{
    private const string RecordedLogA = """
        000000.000| ALWAYS| Logging started at 2026-12-06T15:38:37.100
        000029.729|   OKAY| SDK: product-session: Created product session for valorant on patchline live with version <REDACTED>
        000077.246|   OKAY| product-launcher: Session for valorant on patchline live has ended after 47517ms
        000121.419|   OKAY| SDK: product-session: Created product session for valorant on patchline live with version <REDACTED>
        000154.781|   OKAY| product-launcher: Session for valorant on patchline live has ended after 33362ms
        000160.000|   OKAY| product-launcher: Session for riot_client on patchline live has ended after 160000ms
        """;

    private const string RecordedLogB = """
        000000.000| ALWAYS| Logging started at 2026-12-06T15:42:00.167
        000012.834|   OKAY| SDK: product-session: Created product session for valorant on patchline live with version <REDACTED>
        000033.656|   OKAY| SDK: product-session: Session for valorant.live updated phase from None to Idle after 66872ms.
        000081.293|   OKAY| SDK: product-session: Session for valorant.live updated phase from Idle to Gameplay after 47637ms.
        000212.630|   OKAY| SDK: product-session: Session for valorant.live updated phase from Gameplay to Idle after 131316ms.
        000231.304|   OKAY| product-launcher: Detected that the session for valorant on patchline live is no longer running
        000231.304|   OKAY| product-launcher: Session for valorant on patchline live has ended after 218471ms
        000231.310|   OKAY| SDK: product-session: Session for valorant.live terminated with exit code 0
        """;

    private const string RecordedLeagueLog = """
        000000.000| ALWAYS| Logging started at 2026-12-07T18:00:00.000
        002700.000|   OKAY| product-launcher: Session for league_of_legends on patchline live has ended after 2700000ms
        006300.000|   OKAY| product-launcher: Session for bacon on patchline live has ended after 1800000ms
        007200.000|   OKAY| product-launcher: Session for lion on patchline live has ended after 900000ms
        """;

    private static readonly TimeZoneInfo Central = TimeZoneInfo.FindSystemTimeZoneById("Central Standard Time");
    private static DateTimeOffset Utc(string value) => DateTimeOffset.Parse(value, System.Globalization.CultureInfo.InvariantCulture);

    private readonly string _folder = Path.Combine(Path.GetTempPath(), "exo-riot-playtime-" + Guid.NewGuid().ToString("N"));
    private readonly string? _priorDataDir = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);

    public RiotPlaytimeTests()
    {
        Directory.CreateDirectory(_folder);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _folder);
        PlaytimeService.ForgetLoaded();
        PlaytimeService.SetRiotAccountSource(static () => null);
    }

    public void Dispose()
    {
        PlaytimeService.ForgetLoaded();
        PlaytimeService.SetRiotAccountSource(null);
        PlaytimeService.SetClock(null);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _priorDataDir);
        try { DeletionGate.DeleteDirectory(_folder, recursive: true); } catch { }
    }

    private static GameEntry RiotGame(string product, string title) => new()
    {
        Id = "riot:" + product,
        Title = title,
        Store = StoreKind.Riot,
        LaunchTarget = product,
        Installed = true,
    };

    [Fact]
    public void LocalRiotFilesBelongToTheSameIsolatedProfileAsTheHost()
    {
        var root = Path.Combine(TestDataDirectory.Root, "LocalAppData");
        var client = Path.Combine(root, "Riot Games", "Riot Client");
        Assert.Equal(Path.Combine(client, "Logs", "Riot Client Logs"), RiotClientSessionLog.DefaultLogsDir);
        Assert.Equal(Path.Combine(client, "Config", "lockfile"), RiotClientApi.LockfilePath);
        Assert.Equal(Path.Combine(client, "Data"), RiotAccounts.LiveDataDir);
        Assert.Equal(Path.Combine(root, "VALORANT", "Saved", "Config", "WindowsClient", "RiotLocalMachine.ini"), RiotAccounts.ValorantMachineIni);
        Assert.Contains(Path.Combine(root, "Riot Games"), RiotInstallProbe.DefaultRootCandidates);
    }

    [Fact]
    public void ParsesRecordedRiotClientLogSamplesWithRedactedIds()
    {
        var (sessionsA, _) = RiotClientSessionLog.ParseLog(RecordedLogA.ReplaceLineEndings("\r\n"), Central);
        Assert.Equal(2, sessionsA.Count);
        Assert.All(sessionsA, s => Assert.Equal("valorant", s.Product));
        Assert.Equal(47517, (long)(sessionsA[0].EndUtc - sessionsA[0].StartUtc).TotalMilliseconds);
        Assert.Equal(33362, (long)(sessionsA[1].EndUtc - sessionsA[1].StartUtc).TotalMilliseconds);

        var (sessionsB, readToB) = RiotClientSessionLog.ParseLog(RecordedLogB.ReplaceLineEndings("\r\n"), Central);
        var val = Assert.Single(sessionsB);
        Assert.Equal("valorant", val.Product);
        Assert.Equal(218471, (long)(val.EndUtc - val.StartUtc).TotalMilliseconds);
        Assert.Equal(Utc("2026-12-06T21:45:51.471Z"), val.EndUtc);
        Assert.Equal(val.EndUtc, readToB);

        var (multi, _) = RiotClientSessionLog.ParseLog(RecordedLeagueLog, Central);
        Assert.Equal(["league_of_legends", "bacon", "lion"], multi.Select(s => s.Product).ToArray());
        Assert.Equal(45, (int)(multi[0].EndUtc - multi[0].StartUtc).TotalMinutes);
        Assert.Equal(30, (int)(multi[1].EndUtc - multi[1].StartUtc).TotalMinutes);
        Assert.Equal(15, (int)(multi[2].EndUtc - multi[2].StartUtc).TotalMinutes);
    }

    [Fact]
    public void ReadsMultipleLogFilesFromDirectoryReadOnly()
    {
        var logDir = Path.Combine(_folder, "riot-logs");
        Directory.CreateDirectory(logDir);
        File.WriteAllText(Path.Combine(logDir, "2026-12-06T15-38-37_920_Riot Client.log"), RecordedLogA);
        File.WriteAllText(Path.Combine(logDir, "2026-12-06T15-42-00_4512_Riot Client.log"), RecordedLogB);
        File.WriteAllText(Path.Combine(logDir, "2026-12-07T18-00-00_5000_Riot Client.log"), RecordedLeagueLog);

        var (sessions, readTo) = RiotClientSessionLog.ReadAllFromDir(logDir, Central);
        Assert.Equal(6, sessions.Count);
        Assert.Equal(Utc("2026-12-08T02:00:00Z"), readTo);
    }

    [Fact]
    public void BackfillDoesNotDoubleCountAcrossRestartsOrWithExoTracking()
    {
        var valorant = RiotGame("valorant", "VALORANT");
        var league = RiotGame("league_of_legends", "League of Legends");
        GameEntry Shown(GameEntry g) => Assert.Single(PlaytimeService.Enrich([g]));

        PlaytimeService.AdoptSession(valorant.Id, Utc("2026-12-06T21:42:16Z"));
        PlaytimeService.EndSession(valorant.Id, Utc("2026-12-06T21:45:46Z"));
        Assert.Equal(4, Shown(valorant).PlaytimeMinutes);
        Assert.Equal(PlaytimeKind.Tracked, Shown(valorant).PlaytimeKind);

        var logDir = Path.Combine(_folder, "logs-1");
        Directory.CreateDirectory(logDir);
        File.WriteAllText(Path.Combine(logDir, "a.log"), RecordedLogB);
        File.WriteAllText(Path.Combine(logDir, "b.log"), RecordedLeagueLog);

        var (sessions, readTo) = RiotClientSessionLog.ReadAllFromDir(logDir, Central);
        Assert.True(PlaytimeService.BackfillRiot(sessions, readTo));
        Assert.Equal(4, Shown(valorant).PlaytimeMinutes);
        Assert.Equal(45, Shown(league).PlaytimeMinutes);
        Assert.Equal(PlaytimeKind.Tracked, Shown(league).PlaytimeKind);

        PlaytimeService.ForgetLoaded();
        Assert.False(PlaytimeService.BackfillRiot(sessions, readTo));
        Assert.Equal(4, Shown(valorant).PlaytimeMinutes);
        Assert.Equal(45, Shown(league).PlaytimeMinutes);

        var laterLog = """
            000000.000| ALWAYS| Logging started at 2026-12-08T10:00:00.000
            003600.000|   OKAY| product-launcher: Session for league_of_legends on patchline live has ended after 3600000ms
            """;
        File.WriteAllText(Path.Combine(logDir, "c.log"), laterLog);
        var (sessions2, readTo2) = RiotClientSessionLog.ReadAllFromDir(logDir, Central);
        Assert.True(PlaytimeService.BackfillRiot(sessions2, readTo2));
        Assert.Equal(105, Shown(league).PlaytimeMinutes);
    }

    [Fact]
    public void FirstReadDoesNotDoubleCountEarlierExoMinutes()
    {
        var valorant = RiotGame("valorant", "VALORANT");
        File.WriteAllText(Path.Combine(_folder, "playtime.json"), """
            {
              "minutes": { "riot:valorant": 454 },
              "lastPlayed": { "riot:valorant": "2026-12-06T21:45:43.3650599+00:00" }
            }
            """);
        PlaytimeService.ForgetLoaded();

        Assert.False(PlaytimeService.BackfillRiot(RecordedLogB, Central));
        var shown = Assert.Single(PlaytimeService.Enrich([valorant]));
        Assert.Equal(454, shown.PlaytimeMinutes);
        Assert.Equal(PlaytimeKind.Tracked, shown.PlaytimeKind);
    }

    [Fact]
    public void StartingHoursSeedCountsForwardAndPersistsAcrossRestarts()
    {
        var valorant = RiotGame("valorant", "VALORANT");
        GameEntry Shown(GameEntry g) => Assert.Single(PlaytimeService.Enrich([g]));

        PlaytimeService.AdoptSession(valorant.Id, Utc("2026-12-06T10:00:00Z"));
        PlaytimeService.EndSession(valorant.Id, Utc("2026-12-06T12:00:00Z"));
        Assert.Equal(120, Shown(valorant).PlaytimeMinutes);
        Assert.Equal(PlaytimeKind.Tracked, Shown(valorant).PlaytimeKind);

        PlaytimeService.SetManualSeed(valorant.Id, 212 * 60);
        var seeded = Shown(valorant);
        Assert.Equal(212 * 60, seeded.PlaytimeMinutes);
        Assert.Equal(PlaytimeKind.Estimated, seeded.PlaytimeKind);
        Assert.Equal(212 * 60, seeded.PlaytimeSeedMinutes);

        PlaytimeService.AdoptSession(valorant.Id, Utc("2026-12-07T10:00:00Z"));
        PlaytimeService.EndSession(valorant.Id, Utc("2026-12-07T17:00:00Z"));
        var forward = Shown(valorant);
        Assert.Equal((212 + 7) * 60, forward.PlaytimeMinutes);
        Assert.Equal(PlaytimeKind.Estimated, forward.PlaytimeKind);

        PlaytimeService.ForgetLoaded();
        var afterRestart = Shown(valorant);
        Assert.Equal((212 + 7) * 60, afterRestart.PlaytimeMinutes);
        Assert.Equal(PlaytimeKind.Estimated, afterRestart.PlaytimeKind);
        Assert.Equal(212 * 60, afterRestart.PlaytimeSeedMinutes);

        PlaytimeService.SetManualSeed(valorant.Id, null);
        var cleared = Shown(valorant);
        Assert.Equal(9 * 60, cleared.PlaytimeMinutes);
        Assert.Equal(PlaytimeKind.Tracked, cleared.PlaytimeKind);
        Assert.Null(cleared.PlaytimeSeedMinutes);
    }

    [Fact]
    public void PastHoursBelongToTheRiotAccountSignedInAndCountOnlyItsOwnPlayForward()
    {
        var valorant = RiotGame("valorant", "VALORANT");
        var league = RiotGame("league_of_legends", "League of Legends");
        var main = RiotAccounts.KeyFor("puuid-main");
        var alt = RiotAccounts.KeyFor("puuid-alt");
        string? signedIn = main;
        PlaytimeService.SetRiotAccountSource(() => signedIn);
        var now = Utc("2026-12-10T00:00:00Z");
        PlaytimeService.SetClock(() => now);
        GameEntry Shown(GameEntry g) => Assert.Single(PlaytimeService.Enrich([g]));
        void Play(string from, string to)
        {
            now = Utc(to);
            PlaytimeService.AdoptSession(valorant.Id, Utc(from));
            PlaytimeService.EndSession(valorant.Id, now);
        }

        PlaytimeService.AdoptSession(valorant.Id, Utc("2026-12-06T10:00:00Z"));
        PlaytimeService.EndSession(valorant.Id, Utc("2026-12-06T12:00:00Z"));

        Assert.Equal(main, PlaytimeService.SetPastHours(valorant.Id, 240 * 60 + 15));
        Assert.Equal(main, PlaytimeService.SetPastHours(valorant.Id, 240 * 60 + 15));
        Assert.Equal(14_415, Shown(valorant).PlaytimeMinutes);
        Assert.Equal(PlaytimeKind.Estimated, Shown(valorant).PlaytimeKind);
        Assert.Equal(14_415, Shown(valorant).PlaytimeSeedMinutes);
        Assert.Null(Shown(league).PlaytimeSeedMinutes);

        Play("2026-12-11T10:00:00Z", "2026-12-11T11:00:00Z");
        Assert.Equal(14_475, Shown(valorant).PlaytimeMinutes);
        PlaytimeService.SetPastHours(valorant.Id, 240 * 60 + 15);
        Assert.Equal(14_475, Shown(valorant).PlaytimeMinutes);

        signedIn = alt;
        Assert.Equal(180, Shown(valorant).PlaytimeMinutes);
        Assert.Equal(PlaytimeKind.Tracked, Shown(valorant).PlaytimeKind);
        Assert.Null(Shown(valorant).PlaytimeSeedMinutes);
        Play("2026-12-12T10:00:00Z", "2026-12-12T12:00:00Z");
        Assert.Equal(alt, PlaytimeService.SetPastHours(valorant.Id, 100 * 60));
        Assert.Equal(6_000, Shown(valorant).PlaytimeMinutes);
        Play("2026-12-13T10:00:00Z", "2026-12-13T10:30:00Z");
        Assert.Equal(6_030, Shown(valorant).PlaytimeMinutes);

        signedIn = main;
        Assert.Equal(14_475, Shown(valorant).PlaytimeMinutes);

        PlaytimeService.ForgetLoaded();
        Assert.Equal(14_475, Shown(valorant).PlaytimeMinutes);
        Assert.Equal(14_415, Shown(valorant).PlaytimeSeedMinutes);
        signedIn = alt;
        Assert.Equal(6_030, Shown(valorant).PlaytimeMinutes);

        signedIn = main;
        Assert.Equal(main, PlaytimeService.SetPastHours(valorant.Id, null));
        Assert.Equal(330, Shown(valorant).PlaytimeMinutes);
        Assert.Equal(PlaytimeKind.Tracked, Shown(valorant).PlaytimeKind);
        Assert.Null(Shown(valorant).PlaytimeSeedMinutes);
        signedIn = alt;
        Assert.Equal(6_030, Shown(valorant).PlaytimeMinutes);

        signedIn = null;
        Assert.Equal(330, Shown(valorant).PlaytimeMinutes);
        Assert.Null(PlaytimeService.SetPastHours(valorant.Id, 50 * 60));
        Assert.Equal(50 * 60, Shown(valorant).PlaytimeMinutes);
        signedIn = alt;
        Assert.Equal(6_030, Shown(valorant).PlaytimeMinutes);
        signedIn = main;
        Assert.Equal(50 * 60, Shown(valorant).PlaytimeMinutes);
        Assert.Null(PlaytimeService.SetPastHours(valorant.Id, null));
        Assert.Equal(330, Shown(valorant).PlaytimeMinutes);
    }

    [Fact]
    public void PastHoursNeverCountPlayFromBeforeTheyWereSaved()
    {
        var valorant = RiotGame("valorant", "VALORANT");
        var main = RiotAccounts.KeyFor("puuid-main");
        PlaytimeService.SetRiotAccountSource(() => main);
        var now = Utc("2026-12-08T00:15:00Z");
        PlaytimeService.SetClock(() => now);
        GameEntry Shown(GameEntry g) => Assert.Single(PlaytimeService.Enrich([g]));

        PlaytimeService.AdoptSession(valorant.Id, Utc("2026-12-07T23:00:00Z"));
        PlaytimeService.SetPastHours(valorant.Id, 1_000 * 60);
        PlaytimeService.EndSession(valorant.Id, Utc("2026-12-08T01:15:00Z"));
        Assert.Equal(1_000 * 60 + 60, Shown(valorant).PlaytimeMinutes);

        now = Utc("2026-12-09T12:00:00Z");
        PlaytimeService.SetPastHours(valorant.Id, 2_000 * 60);
        now = Utc("2026-12-09T13:00:00Z");
        const string log = """
            000000.000| ALWAYS| Logging started at 2026-12-09T05:30:00.000
            002700.000|   OKAY| product-launcher: Session for valorant on patchline live has ended after 2700000ms
            """;
        Assert.True(PlaytimeService.BackfillRiot(log, Central));
        Assert.Equal(2_000 * 60 + 15, Shown(valorant).PlaytimeMinutes);

        PlaytimeService.SetPastHours(valorant.Id, null);
        Assert.Equal(135 + 45, Shown(valorant).PlaytimeMinutes);
    }    [Fact]
    public void SteamAndEpicStayExactWhileRiotCarriesHonestKind()
    {
        var steam = new GameEntry { Id = "steam:999999901", Title = "Steam Sample", Store = StoreKind.Steam, LaunchTarget = "999999901", Installed = true };
        var epic = new GameEntry { Id = "epic:sample901", Title = "Epic Sample", Store = StoreKind.Epic, LaunchTarget = "sample901", Installed = true };
        var riot = RiotGame("valorant", "VALORANT");

        PlaytimeService.AdoptSession(riot.Id, Utc("2026-12-06T10:00:00Z"));
        PlaytimeService.EndSession(riot.Id, Utc("2026-12-06T13:00:00Z"));

        var enriched = PlaytimeService.Enrich(
            [steam, epic, riot],
            steamAccountMinutes: new Dictionary<string, int> { ["999999901"] = 600 },
            epicMinutesOverride: new Dictionary<string, int> { ["sample901"] = 300 });

        Assert.Equal(600, enriched[0].PlaytimeMinutes);
        Assert.Equal(PlaytimeKind.Exact, enriched[0].PlaytimeKind);
        Assert.Equal(300, enriched[1].PlaytimeMinutes);
        Assert.Equal(PlaytimeKind.Exact, enriched[1].PlaytimeKind);
        Assert.Equal(180, enriched[2].PlaytimeMinutes);
        Assert.Equal(PlaytimeKind.Tracked, enriched[2].PlaytimeKind);
    }
}
