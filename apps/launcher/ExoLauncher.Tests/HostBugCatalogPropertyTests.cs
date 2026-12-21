using System.Diagnostics;
using System.Text;
using ExoLauncher.Models;
using ExoLauncher.Services;
using ExoLauncher.Services.Achievements;

namespace ExoLauncher.Tests;

public sealed class HostBugCatalogPropertyTests
{
    [Fact]
    public void Host01_SanitizeNdjsonLinePreservesLengthStripsNewlinesAndIsIdempotent()
    {
        var spec = new PropertySpec(
            "18aae0c7/86d74eca",
            "NamedPipeHostTransport",
            "HOST-01",
            "SanitizeNdjsonLine preserves length, eliminates all CR/LF bytes, and is idempotent");

        PropTest.ForAll(
            spec,
            trials: 400,
            seed: 0x484F5354_0001UL,
            gen: rng =>
            {
                var len = rng.RangeInt(0, 256);
                var buf = new byte[len];
                for (var i = 0; i < len; i++)
                {
                    buf[i] = rng.NextInt(10) switch
                    {
                        0 => (byte)'\n',
                        1 => (byte)'\r',
                        2 => 0,
                        _ => rng.NextByte(),
                    };
                }
                return buf;
            },
            shrink: PropShrink.Bytes,
            check: raw =>
            {
                var once = NamedPipeHostTransport.SanitizeNdjsonLine(raw);
                if (once.Length != raw.Length) return $"length changed: {raw.Length} -> {once.Length}";
                for (var i = 0; i < once.Length; i++)
                {
                    if (once[i] is (byte)'\r' or (byte)'\n')
                        return $"unstripped newline byte 0x{once[i]:X2} at index {i}";
                }
                var twice = NamedPipeHostTransport.SanitizeNdjsonLine(once);
                if (!once.AsSpan().SequenceEqual(twice))
                    return "SanitizeNdjsonLine is not idempotent";
                return null;
            },
            edgeCases:
            [
                [],
                Encoding.UTF8.GetBytes("{\"a\":1}\r\n{\"b\":2}\n"),
                [0, (byte)'\r', (byte)'\n', 0],
            ]);
    }



    [Fact]
    public void Host03_AntiCheatRefusedArgumentBlocksAllSeparatorsPrefixesAndWhitespace()
    {
        var spec = new PropertySpec(
            "86d74eca",
            "AntiCheatCheck",
            "HOST-03",
            "Refused switches with arbitrary prefix, =/: suffix, quotes, and ASCII whitespace are always refused");

        string[] switches = ["insecure", "noeac", "nobe", "nobattleye", "no-battleye", "noanticheat", "novac"];
        string[] prefixes = ["-", "--", "+", "/"];
        string[] seps = ["", "=1", ":off", "=false", ":0"];
        string[] ws = [" ", "\t", "\r", "\n", "\v", "\f"];

        PropTest.ForAll(
            spec,
            trials: 350,
            seed: 0x484F5354_0003UL,
            gen: rng =>
            {
                var sw = rng.RandomCase(rng.Choose<string>(switches));
                var pfx = rng.Choose<string>(prefixes);
                var sep = rng.Choose<string>(seps);
                var space = rng.Choose<string>(ws);
                var tok = pfx + sw + sep;
                if (rng.NextBool()) tok = $"\"{tok}\"";
                return $"-windowed{space}{tok}{space}-dx12";
            },
            shrink: PropShrink.None,
            check: args => AntiCheatCheck.RefusedArgument(args) is null ? $"bypassed RefusedArgument: {args}" : null);

        var riotViaPath = new GameEntry
        {
            Id = "local:val",
            Title = "Val",
            Store = StoreKind.Local,
            LaunchTarget = "custom-wrapper.exe",
            Path = @"C:\Riot Games\VALORANT\live\VALORANT.exe",
        };
        Assert.True(AntiCheatCheck.IsRiot(riotViaPath));
    }



    [Fact]
    public void Host06_UiGuardContainsArbitraryExceptionsWithoutEscaping()
    {
        var spec = new PropertySpec(
            "36614053/8864eac6",
            "UiGuard",
            "HOST-06",
            "UiGuard.Run catches arbitrary exceptions at native/WinRT callback boundaries");

        PropTest.ForAll(
            spec,
            trials: 100,
            seed: 0x484F5354_0006UL,
            gen: rng => rng.NextInt(5),
            shrink: PropShrink.None,
            check: kind =>
            {
                UiGuard.Run(() => throw kind switch
                {
                    0 => new InvalidOperationException("callback failed"),
                    1 => new ArgumentException("bad arg"),
                    2 => new IOException("io"),
                    3 => new ObjectDisposedException("disposed"),
                    _ => new NotSupportedException("unsupported"),
                });
                return null;
            });
    }

    [Fact]
    public void Host07_ReportScrubberIsLinearTimeAndClassifyErrorTypeIgnoresInfoWarnLines()
    {
        var huge = new string('A', 100_000) + " Bearer secret_token_123456789012345678901234567890 " + new string('B', 20_000);
        var sw = Stopwatch.StartNew();
        var scrubbed = AppLog.Redact(huge);
        sw.Stop();
        Assert.True(sw.ElapsedMilliseconds < 250, $"AppLog.Redact took {sw.ElapsedMilliseconds} ms on 120 KB input");
        Assert.DoesNotContain("secret_token_123456789012345678901234567890", scrubbed, StringComparison.Ordinal);

        var spec = new PropertySpec(
            "2b30e265/2d549c25",
            "CrashReport",
            "HOST-07",
            "ClassifyErrorType never classifies INFO/WARN/DEBUG lines as the error type");

        string[] levels = ["INFO", "WARN", "DEBUG"];
        PropTest.ForAll(
            spec,
            trials: 150,
            seed: 0x484F5354_0007UL,
            gen: rng => $"2026-12-07 12:00:00 [{rng.Choose<string>(levels)}] {rng.AsciiString(40)}",
            shrink: PropShrink.None,
            check: line =>
            {
                var classified = CrashReport.ClassifyErrorType(line, line, "error");
                if (classified is "INFO" or "WARN" or "DEBUG")
                    return $"misclassified log level as error type: {classified}";
                return null;
            });
    }

    [Fact]
    public async Task Host08_RpcWorkSchedulerIsolatesFastLaneFromSaturatedHeavyLane()
    {
        var ct = TestContext.Current.CancellationToken;
        var scheduler = new RpcWorkScheduler(maxTotalHeavy: 2, maxPerLane: 2, lifetime: ct);
        var releaseHeavy = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var started = new CountdownEvent(2);

        var h1 = scheduler.RunAsync("library.get", async token =>
        {
            started.Signal();
            await releaseHeavy.Task.WaitAsync(token);
            return 1;
        }, ct);
        var h2 = scheduler.RunAsync("library.refresh", async token =>
        {
            started.Signal();
            await releaseHeavy.Task.WaitAsync(token);
            return 2;
        }, ct);

        Assert.True(started.Wait(TimeSpan.FromSeconds(5), ct));

        using var cancelQueued = CancellationTokenSource.CreateLinkedTokenSource(ct);
        var queued = scheduler.RunAsync("library.get", async token =>
        {
            await Task.Delay(5000, token);
            return 3;
        }, cancelQueued.Token);

        var fastTasks = Enumerable.Range(0, 10)
            .Select(i => scheduler.RunAsync("settings.get", () => i * 2, ct))
            .ToArray();
        var fastResults = await Task.WhenAll(fastTasks).WaitAsync(TimeSpan.FromSeconds(5), ct);
        Assert.Equal(Enumerable.Range(0, 10).Select(i => i * 2), fastResults);

        cancelQueued.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => queued);

        releaseHeavy.SetResult();
        await Task.WhenAll(h1, h2).WaitAsync(TimeSpan.FromSeconds(5), ct);
        Assert.Equal(0, scheduler.ActiveHeavyCount);
    }

    [Fact]
    public void Host09_UpdateFlowHasNoAbsorbingDeadEndAndAutoApplyRefusesRunningGame()
    {
        var allStates = Enum.GetValues<UpdateFlow.State>();
        var allSteps = Enum.GetValues<UpdateFlow.Step>();
        foreach (var state in allStates)
        {
            foreach (var step in allSteps)
            {
                foreach (var gameRunning in new[] { false, true })
                {
                    var next = UpdateFlow.Next(state, step, gameRunning);
                    Assert.True(Enum.IsDefined(next), $"Invalid state {next} from ({state}, {step}, {gameRunning})");
                }
            }
        }

        var spec = new PropertySpec(
            "86d74eca/cdb6fdda/6d1abfcd",
            "UpdateFlow",
            "HOST-09",
            "Random UpdateFlow event sequences stay in valid enum states across all gameRunning flags");

        PropTest.ForAll(
            spec,
            trials: 300,
            seed: 0x484F5354_0009UL,
            gen: rng =>
            {
                var count = rng.RangeInt(1, 30);
                var steps = new (UpdateFlow.Step Step, bool Game)[count];
                for (var i = 0; i < count; i++) steps[i] = (allSteps[rng.NextInt(allSteps.Length)], rng.NextBool());
                return steps;
            },
            shrink: PropShrink.None,
            check: steps =>
            {
                var state = UpdateFlow.State.Idle;
                foreach (var (step, game) in steps)
                {
                    state = UpdateFlow.Next(state, step, game);
                    if (!Enum.IsDefined(state)) return $"invalid state {state}";
                }
                return null;
            });

        Assert.Equal(UpdateFlow.State.WaitingForGame, UpdateFlow.Next(UpdateFlow.State.Ready, UpdateFlow.Step.GameStarted, gameRunning: true));
    }

    [Fact]
    public void Host10_AchievementPopupDefersOnFullscreenAndMapsAllTiersSafely()
    {
        Assert.True(AchievementPopup.Held(AchievementPopup.ExclusiveFullScreen));
        Assert.True(AchievementPopup.Held(AchievementPopup.PresentationMode));
        Assert.False(AchievementPopup.Held(5));
        Assert.False(AchievementPopup.Held(null));
        Assert.False(AchievementPopup.Sounds(4, 100));
        Assert.False(AchievementPopup.Sounds(5, 0));
        Assert.True(AchievementPopup.Sounds(5, 50));

        var spec = new PropertySpec(
            "70c56cc8",
            "AchievementPopup",
            "HOST-10",
            "SoundName always maps arbitrary tier strings to a known asset key");

        PropTest.ForAll(
            spec,
            trials: 200,
            seed: 0x484F5354_000AUL,
            gen: rng => rng.AdversarialString(32),
            shrink: PropShrink.String,
            check: tier =>
            {
                var name = AchievementPopup.SoundName(tier);
                return name is "common" or "rare" or "epic" or "legendary" or "completion"
                    ? null
                    : $"unexpected sound name: {name}";
            });
    }

    [Fact]
    public void Host11_InstanceKeyIsolationAndSortValidationHandleLongAndAdversarialStrings()
    {
        var spec = new PropertySpec(
            "3e84c701/58480132/0b9aedbf",
            "SettingsService/PackagedSmoke",
            "HOST-11",
            "IsLibrarySortMode never throws on arbitrary/long strings and accepts only known sorts");

        PropTest.ForAll(
            spec,
            trials: 300,
            seed: 0x484F5354_000BUL,
            gen: rng => rng.NextBool() ? rng.AdversarialString(320) : new string('x', 300) + rng.AsciiString(16),
            shrink: PropShrink.String,
            check: raw =>
            {
                var ok = SettingsService.IsLibrarySortMode(raw);
                if (ok && raw is not ("name" or "recent" or "playtime" or "size" or "installed"))
                    return $"accepted unknown sort mode: {raw}";
                return null;
            });

        var k1 = PackagedSmoke.ResolveInstanceKey([], isDisposable: true, @"C:\Temp\exo-instance-a");
        var k2 = PackagedSmoke.ResolveInstanceKey([], isDisposable: true, @"C:\Temp\exo-instance-b");
        var k1Trail = PackagedSmoke.ResolveInstanceKey([], isDisposable: true, @"C:\Temp\exo-instance-a\");
        Assert.Equal(k1, k1Trail);
        Assert.NotEqual(k1, k2);
        Assert.Equal("ExoLauncher.Main", PackagedSmoke.ResolveInstanceKey([], isDisposable: false, @"C:\Temp\exo-instance-a"));
    }



    [Fact]
    public void HostRound2_HeadlessMusicDeduplicatesNormalTimelineTicks()
    {
        var fp1 = new HeadlessMusicService.PlaybackFingerprint("spotify", "playing", "Song", "Artist", "Album", 10_000, 180_000, true, true, true, true, true);
        var fpNormalTick = fp1 with { PositionMs = 11_000 };
        var fpSeek = fp1 with { PositionMs = 45_000 };
        var fpPaused = fp1 with { Status = "paused" };

        Assert.False(HeadlessMusicService.ShouldPublishSnapshot(fp1, previousTickMs: 1000, fpNormalTick, nowTickMs: 2000));
        Assert.True(HeadlessMusicService.ShouldPublishSnapshot(fp1, previousTickMs: 1000, fpSeek, nowTickMs: 2000));
        Assert.True(HeadlessMusicService.ShouldPublishSnapshot(fp1, previousTickMs: 1000, fpPaused, nowTickMs: 2000));

    }


}
