using ExoLauncher.Models;
using ExoLauncher.Services.Achievements;

namespace ExoLauncher.Tests;

/// <summary>
/// Live unlocks: Epic and GOG (two reads of the account's achievements), Steam (two reads of its stats file), and when
/// the pop-up is held and its sound plays. Ways it could fail: the first read of a session bannering everything already
/// unlocked; a row a partial catalog left out of the earlier read looking new; an account switch mid-game bannering the
/// other account's unlocks; an unusable read making the next good one look all new; a hidden achievement, renamed when
/// it unlocks, missed; a Steam rescan repeating a pop-up; a stats file appearing mid-game popping up old unlocks.
/// </summary>
public sealed class AchievementLiveTests
{
    private static AchievementEntry Row(string id, bool unlocked, string? name = null, DateTimeOffset? at = null) => new()
    {
        Definition = new AchievementDefinition { ProviderId = "gog", SourceGameId = "1", ExternalId = id, Name = name ?? id },
        State = new AchievementState { ExternalId = id, Unlocked = unlocked, UnlockedAtUtc = unlocked ? at : null },
    };

    private static AchievementSnapshot Read(string account, AchievementCoverageStatus coverage, params AchievementEntry[] rows) => new()
    {
        ProviderId = "gog", SourceGameId = "1", CoverageKey = account, Coverage = coverage, Entries = rows,
    };

    [Fact]
    public void The_first_read_is_the_baseline_not_a_banner() =>
        Assert.Empty(AchievementWatch.NewlyUnlocked(null, Read("a", AchievementCoverageStatus.Complete, Row("x", true))));

    [Fact]
    public void Only_rows_that_were_locked_before_are_new_oldest_first()
    {
        var before = Read("a", AchievementCoverageStatus.Complete, Row("old", true), Row("b", false), Row("c", false), Row("d", false));
        var now = Read("a", AchievementCoverageStatus.Complete, Row("old", true), Row("b", true, at: DateTimeOffset.FromUnixTimeSeconds(200)),
            Row("c", true, at: DateTimeOffset.FromUnixTimeSeconds(100)), Row("d", false));
        Assert.Equal(["c", "b"], AchievementWatch.NewlyUnlocked(before, now).Select(e => e.Definition.ExternalId));
    }

    [Fact]
    public void A_row_the_earlier_partial_read_lacked_is_not_new()
    {
        var before = Read("a", AchievementCoverageStatus.Partial, Row("b", false));
        var now = Read("a", AchievementCoverageStatus.Complete, Row("b", false), Row("z", true));
        Assert.Empty(AchievementWatch.NewlyUnlocked(before, now));
    }

    [Fact]
    public void A_hidden_achievement_shows_by_its_real_name_once_unlocked()
    {
        var before = Read("a", AchievementCoverageStatus.Complete, Row("h", false, "Hidden achievement"));
        var now = Read("a", AchievementCoverageStatus.Complete, Row("h", true, "The Secret Room"));
        Assert.Equal("The Secret Room", Assert.Single(AchievementWatch.NewlyUnlocked(before, now)).Definition.Name);
    }

    [Theory]
    [InlineData("b", AchievementCoverageStatus.Complete)]
    [InlineData("a", AchievementCoverageStatus.Unavailable)]
    public void Another_account_or_an_unusable_read_is_never_a_banner(string account, AchievementCoverageStatus coverage)
    {
        var before = Read("a", AchievementCoverageStatus.Complete, Row("b", false));
        Assert.Empty(AchievementWatch.NewlyUnlocked(before, Read(account, coverage, Row("b", true))));
        Assert.Empty(AchievementWatch.NewlyUnlocked(Read("a", AchievementCoverageStatus.Unavailable), Read("a", AchievementCoverageStatus.Complete, Row("b", true))));
    }

    private static readonly DateTimeOffset Started = DateTimeOffset.FromUnixTimeSeconds(1_800_000_000);

    private static Dictionary<string, DateTimeOffset> Stats(params (string Api, int SecondsAfterStart)[] rows) =>
        rows.ToDictionary(r => r.Api, r => Started.AddSeconds(r.SecondsAfterStart), StringComparer.Ordinal);

    [Fact]
    public void A_steam_rescan_with_nothing_new_is_no_pop_up()
    {
        var known = Stats(("old", -86_400), ("mid", 30));
        Assert.Empty(AchievementWatch.Fresh(known, baseline: true, Stats(("old", -86_400), ("mid", 30)), Started));
    }

    [Fact]
    public void Steam_unlocks_since_the_game_started_pop_up_once_oldest_first()
    {
        var known = Stats(("old", -86_400));
        var now = Stats(("old", -86_400), ("b", 200), ("a", 100));
        Assert.Equal(["a", "b"], AchievementWatch.Fresh(known, baseline: true, now, Started).Select(p => p.Key));
        foreach (var (api, at) in now) known[api] = at;
        Assert.Empty(AchievementWatch.Fresh(known, baseline: true, now, Started));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void A_stats_file_that_appears_mid_game_never_pops_up_what_was_unlocked_before(bool baseline)
    {
        var now = Stats(("last-week", -604_800), ("yesterday", -86_400), ("just-now", 45));
        Assert.Equal(["just-now"], AchievementWatch.Fresh(new Dictionary<string, DateTimeOffset>(), baseline, now, Started).Select(p => p.Key));
    }

    [Fact]
    public void An_unlock_with_no_time_counts_only_after_a_good_starting_read()
    {
        var now = new Dictionary<string, DateTimeOffset> { ["untimed"] = DateTimeOffset.UnixEpoch };
        Assert.Single(AchievementWatch.Fresh(new Dictionary<string, DateTimeOffset>(), baseline: true, now, Started));
        Assert.Empty(AchievementWatch.Fresh(new Dictionary<string, DateTimeOffset>(), baseline: false, now, Started));
    }

    [Fact]
    public void A_clock_a_little_behind_still_pops_up()
    {
        var now = Stats(("skewed", -90), ("too-old", -121));
        Assert.Equal(["skewed"], AchievementWatch.Fresh(new Dictionary<string, DateTimeOffset>(), baseline: true, now, Started).Select(p => p.Key));
    }

    [Theory]
    [InlineData(null, false)]
    [InlineData(1, false)]
    [InlineData(2, false)]
    [InlineData(3, true)]
    [InlineData(4, true)]
    [InlineData(5, false)]
    [InlineData(7, false)]
    public void Only_exclusive_full_screen_and_presenting_hold_the_pop_up(int? state, bool held) =>
        Assert.Equal(held, AchievementPopup.Held(state));

    [Theory]
    [InlineData(5, 60, true)]
    [InlineData(3, 60, true)]
    [InlineData(null, 5, true)]
    [InlineData(5, 0, false)]
    [InlineData(3, 0, false)]
    [InlineData(4, 100, false)]
    public void The_sound_plays_at_any_volume_above_zero_even_when_the_pop_up_is_held(int? state, int volume, bool sounds) =>
        Assert.Equal(sounds, AchievementPopup.Sounds(state, volume));

    [Theory]
    [InlineData("common", "common")]
    [InlineData("rare", "rare")]
    [InlineData("epic", "epic")]
    [InlineData("legendary", "legendary")]
    [InlineData("completion", "completion")]
    [InlineData("..\\..\\secret", "common")]
    [InlineData("", "common")]
    public void A_tier_names_one_of_the_five_shipped_sounds(string tier, string file)
    {
        Assert.Equal(file, AchievementPopup.SoundName(tier));
        Assert.True(File.Exists(Repo.PathOf("ExoLauncher", "Assets", "Overlay", "sounds", file + ".wav")));
    }
}
