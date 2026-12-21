using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// CoverMissMemory: the 24-hour per-game pause on art searches. Ways it could fail silently: a miss suppresses past 24
/// hours; a corrupt file throws; a saved miss is lost on restart; "Find cover" (Forget) leaves the game suppressed.
/// </summary>
public sealed class CoverMissMemoryTests : IDisposable
{
    private static readonly DateTimeOffset T0 = new(2026, 11, 9, 12, 0, 0, TimeSpan.Zero);
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "exo-cover-miss-" + Guid.NewGuid().ToString("N"));

    public void Dispose()
    {
        if (Directory.Exists(_dir)) DeletionGate.DeleteDirectory(_dir, recursive: true);
    }

    private string Path_ => Path.Combine(_dir, "cover-misses.json");

    [Fact]
    public void AMissIsNotAskedAgainWithinADay()
    {
        var memory = new CoverMissMemory(Path_);
        Assert.False(memory.Suppressed("local:osu", T0));
        memory.Remember("local:osu", T0);
        Assert.True(memory.Suppressed("local:osu", T0.AddHours(23)));
        Assert.False(memory.Suppressed("local:osu", T0.AddHours(24)));
    }

    [Fact]
    public void FutureMissesCannotBlockACoverLookupAfterClockCorrection()
    {
        var memory = new CoverMissMemory(Path_);
        foreach (var delta in new[] { TimeSpan.FromTicks(1), TimeSpan.FromHours(1), TimeSpan.FromDays(360) })
        {
            memory.Remember("local:later", T0 + delta);
            Assert.False(memory.Suppressed("local:later", T0));
            Assert.False(new CoverMissMemory(Path_).Suppressed("local:later", T0));
        }
    }

    [Fact]
    public void ASteamTitleMissExpiresAndRejectsCorruptOrFutureTimes()
    {
        var now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        var ttl = (long)CoverArtService.NegativeTitleMapTtl.TotalSeconds;
        foreach (var age in new[] { 0, 10, ttl / 2, ttl - 60 })
            Assert.True(CoverArtService.IsActiveNegativeCache("0:" + (now - age)));
        foreach (var age in new[] { -3600, -86400, ttl, ttl + 3600 })
            Assert.False(CoverArtService.IsActiveNegativeCache("0:" + (now - age)));
        foreach (var value in new[] { "0", "0:", "0:nan", "", " ", "1234", "0:" + long.MinValue, "0:" + long.MaxValue })
            Assert.False(CoverArtService.IsActiveNegativeCache(value));
    }

    [Fact]
    public void AMissSurvivesARestart()
    {
        new CoverMissMemory(Path_).Remember("local:osu", T0);
        Assert.True(new CoverMissMemory(Path_).Suppressed("local:osu", T0.AddHours(1)));
    }

    [Fact]
    public void FindCoverForgetsTheGameAtOnce()
    {
        var memory = new CoverMissMemory(Path_);
        memory.Remember("local:osu", T0);
        memory.Forget("local:osu");
        Assert.False(memory.Suppressed("local:osu", T0.AddMinutes(1)));
        Assert.False(new CoverMissMemory(Path_).Suppressed("local:osu", T0.AddMinutes(1)));
    }

    [Fact]
    public void AnotherGameIsNotSuppressed()
    {
        var memory = new CoverMissMemory(Path_);
        memory.Remember("local:osu", T0);
        Assert.False(memory.Suppressed("steam:1145360", T0.AddHours(1)));
    }

    [Fact]
    public void InvalidRowsDoNotDiscardUnrelatedMissesAndExpiredRowsArePrunedOnSave()
    {
        Directory.CreateDirectory(_dir);
        File.WriteAllText(Path_, System.Text.Json.JsonSerializer.Serialize(new Dictionary<string, object?>
        {
            ["steam:1"] = T0,
            ["steam:2"] = "yesterday",
            ["steam:3"] = T0 - CoverMissMemory.Window,
            ["steam:4"] = null,
            ["steam:5"] = 14,
        }));
        var memory = new CoverMissMemory(Path_);
        Assert.True(memory.Suppressed("steam:1", T0));
        foreach (var n in new[] { 2, 3, 4, 5 }) Assert.False(memory.Suppressed("steam:" + n, T0));
        memory.Remember("steam:6", T0);
        Assert.Equal(["steam:1", "steam:6"], ReadSaved().Keys.Order(StringComparer.Ordinal));
    }

    private Dictionary<string, DateTimeOffset> ReadSaved() =>
        System.Text.Json.JsonSerializer.Deserialize<Dictionary<string, DateTimeOffset>>(File.ReadAllBytes(Path_))!;

    [Fact]
    public void RepeatingAnUnchangedDecisionDoesNotRewriteTheFile()
    {
        var memory = new CoverMissMemory(Path_);
        memory.Remember("epic:one", T0);
        File.SetLastWriteTimeUtc(Path_, new DateTime(2024, 1, 1, 0, 0, 0, DateTimeKind.Utc));
        var saved = File.GetLastWriteTimeUtc(Path_);
        memory.Remember("epic:one", T0.ToOffset(TimeSpan.FromHours(1)));
        memory.Forget("epic:two");
        Assert.Equal(saved, File.GetLastWriteTimeUtc(Path_));
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ConflictsPreserveBothPriorMissesAndExplicitRetries(bool blockInitialRead)
    {
        var prior = new CoverMissMemory(Path_);
        prior.Remember("local:keep", T0);
        prior.Remember("local:retry", T0);
        var memory = new CoverMissMemory(Path_);
        if (!blockInitialRead) Assert.True(memory.Suppressed("local:keep", T0));
        using (File.Open(Path_, FileMode.Open, FileAccess.Read, blockInitialRead ? FileShare.None : FileShare.Read))
        {
            memory.Remember("local:new", T0);
            memory.Forget("local:retry");
            Assert.True(memory.Suppressed("local:new", T0));
            Assert.False(memory.Suppressed("local:retry", T0));
        }
        memory.Forget("local:retry");
        Assert.True(memory.Suppressed("local:keep", T0));
        Assert.Equal(["local:keep", "local:new"], ReadSaved().Keys.Order(StringComparer.Ordinal));
        Assert.Single(Directory.EnumerateFiles(_dir));
    }

    [Fact]
    public void ALongWarmPublishesEveryThirtyTwoChangesAndAlwaysFlushesOnExit()
    {
        var memory = new CoverMissMemory(Path_);
        void InterruptedWarm()
        {
            using var batch = memory.BeginBatch();
            for (var n = 1; n <= 221; n++)
            {
                var id = "steam:" + n;
                memory.Remember(id, T0.AddSeconds(n));
                Assert.True(memory.Suppressed(id, T0.AddHours(1)));
                if (n < 32) Assert.False(File.Exists(Path_));
                if (n % 32 == 0 || n == 221) Assert.Equal(n / 32 * 32, ReadSaved().Count);
            }
            throw new OperationCanceledException();
        }
        Assert.Throws<OperationCanceledException>(InterruptedWarm);
        Assert.Equal(221, ReadSaved().Count);
        var next = new CoverMissMemory(Path_);
        for (var n = 1; n <= 221; n++)
            Assert.True(next.Suppressed("steam:" + n, T0.AddHours(1)));
    }

    [Fact]
    public void FinishingEitherOverlappingWarmPersistsItsDecisionsAndKeepsTheOtherBatchOpen()
    {
        var memory = new CoverMissMemory(Path_);
        memory.Remember("old", T0);
        using var a = memory.BeginBatch();
        memory.Remember("a", T0);
        using var b = memory.BeginBatch();
        memory.Forget("old");
        Assert.False(memory.Suppressed("old", T0));
        a.Dispose();
        a.Dispose();
        Assert.Equal(["a"], ReadSaved().Keys);
        memory.Remember("b", T0);
        Assert.Equal(["a"], ReadSaved().Keys);
        b.Dispose();
        Assert.Equal(["a", "b"], ReadSaved().Keys.Order(StringComparer.Ordinal));
    }

    [Fact]
    public void ParallelWarmAndFindCoverOperationsSurviveRestartAtEveryExpiryBoundary()
    {
        var memory = new CoverMissMemory(Path_);
        var names = Enumerable.Range(0, 127).Select(i => "steam:" + i).ToArray();
        using (memory.BeginBatch())
        {
            Parallel.For(0, names.Length, i =>
            {
                memory.Remember(names[i], T0.AddTicks(i));
                if (i % 3 == 0) memory.Forget(names[i]);
            });
        }
        var next = new CoverMissMemory(Path_);
        for (var i = 0; i < names.Length; i++)
        {
            var at = T0.AddTicks(i);
            foreach (var delta in new[] { -1, 0, 1, CoverMissMemory.Window.Ticks - 1, CoverMissMemory.Window.Ticks })
            {
                var suppressed = i % 3 != 0 && delta >= 0 && delta < CoverMissMemory.Window.Ticks;
                Assert.Equal(suppressed, memory.Suppressed(names[i], at.AddTicks(delta)));
                Assert.Equal(suppressed, next.Suppressed(names[i], at.AddTicks(delta)));
            }
        }
    }

    [Fact]
    public void ACorruptFileReadsAsEmpty()
    {
        Directory.CreateDirectory(_dir);
        File.WriteAllText(Path_, "{not json");
        var memory = new CoverMissMemory(Path_);
        Assert.False(memory.Suppressed("local:osu", T0));
        memory.Remember("local:osu", T0); // and the next save replaces it
        Assert.True(new CoverMissMemory(Path_).Suppressed("local:osu", T0.AddHours(1)));
    }
}
