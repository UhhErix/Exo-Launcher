using System.Buffers.Binary;
using System.Security.Cryptography;
using System.Text;
using ExoLauncher.Adapters;
using ExoLauncher.Adapters.Cli;
using ExoLauncher.Services;
using Microsoft.Web.WebView2.Core;

namespace ExoLauncher.Tests;

public sealed class LiveFixV7HostTests
{
    [Fact]
    public void MusicPermissionAllowsAutoplayOnPlayerDocumentOnly()
    {
        var allowPlayer = MusicEngineService.DecideMusicPermission(
            CoreWebView2PermissionKind.Autoplay,
            isPlayerDocument: true);
        Assert.Equal(CoreWebView2PermissionState.Allow, allowPlayer);

        var denyOther = MusicEngineService.DecideMusicPermission(
            CoreWebView2PermissionKind.Autoplay,
            isPlayerDocument: false);
        Assert.Equal(CoreWebView2PermissionState.Deny, denyOther);
    }

    [Theory]
    [InlineData("[mk-007] UNKNOWN_ERROR; MEDIA_LICENSE", "license", "license")]
    [InlineData("NotAllowedError: play() failed", "autoplay", "blocked")]
    [InlineData("Unauthorized", "auth", "Sign in")]
    [InlineData("Playback did not start in time", "timeout", "didn't start")]
    public void AppleMusicDescribePlayFailureMapsRealCause(string rawError, string reason, string expectedFragment)
    {
        var message = AppleMusicNative.DescribePlayFailure(rawError, reason);
        Assert.Contains(expectedFragment, message, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void AppleMusicScriptListensForPlaybackErrorAndVerifiesPlayingState()
    {
        var script = AppleMusicNative.Act("play", "am:albums:697194953", null, null, null, null, null, null, installed: false);
        Assert.Contains("mediaPlaybackError", script, StringComparison.Ordinal);
        Assert.Contains("playbackStateDidChange", script, StringComparison.Ordinal);
        Assert.Contains("v === 9", script, StringComparison.Ordinal);
    }

    [Fact]
    public void SteamInstallTimestampWithoutPlaytimeDoesNotSetLastPlayed()
    {
        var map = new Dictionary<string, SteamPlaytime.Entry>(StringComparer.Ordinal);
        const string vdf = """
            "UserLocalConfigStore"
            {
              "Software" { "Valve" { "Steam" { "apps"
              {
                "760410"
                {
                  "LastPlayed" "1775690000"
                }
                "760411"
                {
                  "LastPlayed" "1775690000"
                  "PlaytimeForever" "0"
                }
                "760412"
                {
                  "LastPlayed" "1775690000"
                  "PlaytimeForever" "15"
                }
              } } } }
            }
            """;
        SteamPlaytime.MergeFile(map, vdf);

        Assert.False(map.ContainsKey("760410"));
        Assert.False(map.ContainsKey("760411"));
        Assert.True(map.TryGetValue("760412", out var played));
        Assert.Equal(15, played.Minutes);
        Assert.Equal(DateTimeOffset.FromUnixTimeSeconds(1_775_690_000), played.LastPlayedUtc);
    }

    [Fact]
    public void SteamAppInfoDepotsPopulateSizeBytesForUninstalledOwnedGames()
    {
        var keys = new List<string>();
        var kv = new Kv(keys)
            .Open("appinfo")
                .Int("appid", 760410)
                .Open("common")
                    .Str("name", "Don't Be Afraid")
                    .Str("type", "Game")
                .Close()
                .Open("depots")
                    .Open("760411")
                        .Open("config").Str("oslist", "windows").Close()
                        .Open("manifests").Open("public").Str("size", "4200000000").Str("download", "2100000000").Close().Close()
                    .Close()
                    .Open("760412")
                        .Open("config").Str("oslist", "windows").Close()
                        .Open("manifests").Open("public").Str("size", "4200000000").Str("download", "2100000000").Close().Close()
                    .Close()
                    .Open("760413")
                        .Open("config").Str("oslist", "windows").Str("language", "english").Close()
                        .Open("manifests").Open("public").Str("size", "800000000").Str("download", "400000000").Close().Close()
                    .Close()
                    .Open("760414")
                        .Open("config").Str("oslist", "linux").Close()
                        .Open("manifests").Open("public").Str("size", "3900000000").Close().Close()
                    .Close()
                    .Open("760415")
                        .Open("config").Str("oslist", "windows").Str("language", "german").Close()
                        .Open("manifests").Open("public").Str("size", "750000000").Close().Close()
                    .Close()
                    .Open("760416")
                        .Str("dlcappid", "760499")
                        .Open("manifests").Open("public").Str("size", "1500000000").Close().Close()
                    .Close()
                    .Open("228990")
                        .Str("sharedinstall", "1")
                        .Open("manifests").Open("public").Str("size", "500000000").Close().Close()
                    .Close()
                .Close()
            .Close()
            .Bytes;

        var parsed = SteamAppInfoNames.Parse(BuildShard(0x01, keys, [(760410, kv)]));
        Assert.True(parsed.TryGetValue("760410", out var entry));
        Assert.Equal(5_000_000_000L, entry.SizeBytes);
        Assert.Equal(2_500_000_000L, entry.DownloadBytes);

        var owned = new HashSet<string>(StringComparer.Ordinal) { "760410" };
        var present = new HashSet<string>(StringComparer.Ordinal);
        var games = SteamAccountLibrary.UninstalledOwnedGames(owned, present, parsed, owned);
        var game = Assert.Single(games);
        Assert.Equal(5_000_000_000L, game.SizeBytes);
    }

    [Fact]
    public void OutsideRunStateSuppressesRecentlyEndedExoSessionAndDeduplicatesRepeats()
    {
        var orchestrator = new LaunchOrchestrator(
            adapters: [],
            settings: new SettingsService(),
            deps: new DependencyService(),
            achievements: new AchievementService(),
            stopGame: null,
            downloadIntentStore: null);

        var t0 = new DateTimeOffset(2026, 4, 10, 12, 0, 0, TimeSpan.Zero);
        orchestrator.MarkExoSessionEndedForTest("epic:Sugar", t0);

        for (var i = 0; i < 10; i++)
        {
            var (track, announce) = orchestrator.EvaluateOutsideRunState("epic:Sugar", isRunning: true, t0.AddMilliseconds(i * 15));
            Assert.False(track);
            Assert.False(announce);
        }

        var tLater = t0 + LaunchOrchestrator.EndedExoSessionGrace + TimeSpan.FromSeconds(5);
        var first = orchestrator.EvaluateOutsideRunState("epic:Sugar", isRunning: true, tLater);
        Assert.True(first.TrackPlaytime);
        Assert.True(first.AnnounceOutside);

        var repeat = orchestrator.EvaluateOutsideRunState("epic:Sugar", isRunning: true, tLater.AddMilliseconds(50));
        Assert.True(repeat.TrackPlaytime);
        Assert.False(repeat.AnnounceOutside);

        var exit = orchestrator.EvaluateOutsideRunState("epic:Sugar", isRunning: false, tLater.AddMilliseconds(100));
        Assert.True(exit.TrackPlaytime);
        Assert.False(exit.AnnounceOutside);

        var flap = orchestrator.EvaluateOutsideRunState("epic:Sugar", isRunning: true, tLater.AddMilliseconds(200));
        Assert.True(flap.TrackPlaytime);
        Assert.False(flap.AnnounceOutside);
    }

    [Fact]
    public void LegendaryKnowsInstallRejectsStaleOrMismatchedPaths()
    {
        var rows = new[]
        {
            new LegendaryCli.GameRow("Sugar", "Rocket League", @"C:\Stale\rocketleague", 0, true)
            {
                Executable = "RocketLeague.exe",
                Version = "1.0",
            },
        };

        Assert.False(EpicAdapter.LegendaryKnowsInstall(rows, "Sugar", @"C:\Program Files\Epic Games\rocketleague", (_, _) => false));
        Assert.False(EpicAdapter.LegendaryKnowsInstall(rows, "Sugar", @"C:\Program Files\Epic Games\rocketleague", (_, _) => true));
        Assert.True(EpicAdapter.LegendaryKnowsInstall(rows, "Sugar", @"C:\Stale\rocketleague", (_, _) => true));
    }

    [Fact]
    public void SteamBackOnlineRunsAfterShortFamilySessionWithinLaunchQuiet()
    {
        var launchQuiet = TimeSpan.FromMinutes(2);
        var playAt = new DateTimeOffset(2026, 4, 10, 12, 0, 0, TimeSpan.Zero);
        var closedAt = playAt.AddSeconds(30);
        var settleDoneAt = closedAt.AddSeconds(15);

        Assert.False(WebHostBridge.ShouldSkipSteamBackOnlineForRecentPlay(settleDoneAt, playAt, closedAt, launchQuiet));

        Assert.True(WebHostBridge.ShouldSkipSteamBackOnlineForRecentPlay(settleDoneAt, closedAt.AddSeconds(10), closedAt, launchQuiet));

        Assert.True(WebHostBridge.ShouldSkipSteamBackOnlineForRecentPlay(settleDoneAt, playAt, closedAt: null, launchQuiet));
        Assert.False(WebHostBridge.ShouldSkipSteamBackOnlineForRecentPlay(playAt.AddMinutes(3), playAt, closedAt: null, launchQuiet));
    }

    [Fact]
    public void WireCodec_WriteGameExtras_EncodesAchievementsDownloadAndLocation()
    {
        var dto = new GameExtrasDto
        {
            Ok = true,
            AchievementsUnlocked = 34,
            AchievementsTotal = 57,
            Message = null,
            Achievements =
            [
                new GameAchievementItemDto
                {
                    Id = "a1",
                    Name = "Elden Lord",
                    UnlockedAtUtc = "2026-12-09T10:00:00Z",
                    GlobalUnlockPercent = 2.4,
                    Description = "Finish the game.",
                    IconUrl = "https://example.invalid/a.png",
                    Unlocked = true,
                    Hidden = false,
                },
                new GameAchievementItemDto
                {
                    Id = "a2",
                    Name = "Hidden Boss",
                    Description = "",
                    IconUrl = null,
                    Unlocked = false,
                    Hidden = true,
                },
            ],
            DownloadBytes = 46_400_000_000,
            InstallLocation = @"C:\Games",
        };

        var frame = ExoWireCodec.EncodeResponseFrame(1, ExoWireSchema.MethodGameExtras, ok: true, dto, error: null, useBinaryHotCodecs: true);
        try
        {
            Assert.True(frame.IsBinaryWire);
            Assert.True(frame.Length > 40);
            var text = Encoding.UTF8.GetString(frame.Buffer, 0, frame.Length);
            Assert.Contains("Elden Lord", text);
            Assert.Contains("2026-12-09T10:00:00Z", text);
            Assert.True(frame.Buffer.AsSpan(0, frame.Length).IndexOf(BitConverter.GetBytes(2.4)) >= 0);
            Assert.Contains("Hidden Boss", text);
            Assert.Contains(@"C:\Games", text);
        }
        finally
        {
            frame.Release();
        }
    }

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
        internal Kv Close() { _s.WriteByte(8); return this; }
        internal byte[] Bytes => _s.ToArray();
    }

    private static byte[] BuildShard(uint index, List<string> keys, (uint AppId, byte[] Kv)[] apps)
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
            BinaryPrimitives.WriteUInt32LittleEndian(head[12..], 0);
            entries.Write(head);
        }
        var table = new MemoryStream();
        foreach (var key in keys) { table.Write(Encoding.UTF8.GetBytes(key)); table.WriteByte(0); }
        var header = new byte[44];
        uint[] fields = [0x0756442A, 1, index, 256, (uint)apps.Length, (uint)entries.Length, (uint)keys.Count, (uint)table.Length, (uint)data.Length];
        for (var i = 0; i < fields.Length; i++) BinaryPrimitives.WriteUInt32LittleEndian(header.AsSpan(i * 4), fields[i]);
        return [.. header, .. entries.ToArray(), .. table.ToArray(), .. data.ToArray()];
    }
}
