using System.Text.Json;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// Ways a store page's facts could read wrong without anything failing (answers are Steam's and CheapShark's own,
/// trimmed, as seen on Oct 27, 2026):
/// - the DRM notice keeps Steam's &lt;br&gt; as a tag, or runs its two notices together;
/// - the account notice keeps Steam's aside about linking, so the cell is cut before the account;
/// - the full-audio footnote counts as a language, or the asterisks stay on the names;
/// - partial controller support reads as full, or PlayStation support named only by its category ids is missed;
/// - a game with none of these shows a fact anyway;
/// - Recent reviews under ten (Steam gives no score: "3 user reviews") read as a verdict, the share is rounded up past
///   Steam's own, or an answer without a summary reads as no reviews instead of no answer;
/// - CheapShark's lowest price is read in the wrong unit, or a game without one gets a $0 lowest.
/// </summary>
public sealed class StoreGameFactsTests
{
    private const string Shadows = """
        {
          "name": "Assassin's Creed Shadows",
          "drm_notice": "Denuvo Anti-tamper<br>5 a day machine activation limit",
          "ext_user_account_notice": "Ubisoft Account (Supports Linking to Steam Account)",
          "supported_languages": "English<strong>*</strong>, French<strong>*</strong>, Arabic, Japanese<strong>*</strong>, Simplified Chinese<br><strong>*</strong>languages with full audio support",
          "controller_support": null,
          "categories": [{ "id": 2, "description": "Single-player" }, { "id": 57, "description": "DualSense Controller Support" }, { "id": 18, "description": "Partial Controller Support" }]
        }
        """;

    private const string EldenRing = """
        {
          "name": "ELDEN RING",
          "drm_notice": null,
          "supported_languages": "English<strong>*</strong>, French, Thai<br><strong>*</strong>languages with full audio support",
          "controller_support": "full",
          "categories": [{ "id": 28, "description": "Full controller support" }, { "id": 23, "description": "Steam Cloud" }]
        }
        """;

    private static StoreService.GameDetail Detail(string json)
    {
        using var doc = JsonDocument.Parse(json);
        return StoreService.ReadDetail("1", doc.RootElement.Clone(), null, new Dictionary<int, string>());
    }

    private static T? Parse<T>(string json, Func<JsonElement, T?> read) where T : class
    {
        using var doc = JsonDocument.Parse(json);
        return read(doc.RootElement);
    }

    [Fact]
    public void ShadowsNamesItsDrmAccountPartialControllerAndLanguages()
    {
        var game = Detail(Shadows);

        Assert.Equal("Denuvo Anti-tamper, 5 a day machine activation limit", game.Drm);
        Assert.Equal("Ubisoft Account", game.Account);
        Assert.Equal(("partial", true), (game.Controller, game.PlayStation));
        Assert.Equal(["English", "French", "Arabic", "Japanese", "Simplified Chinese"], game.Languages);
    }

    [Fact]
    public void EldenRingHasFullControllerSupportAndNoNotices()
    {
        var game = Detail(EldenRing);

        Assert.Null(game.Drm);
        Assert.Null(game.Account);
        Assert.Equal(("full", false), (game.Controller, game.PlayStation));
        Assert.Equal(["English", "French", "Thai"], game.Languages);
    }

    [Fact]
    public void AGameSteamSaysNothingAboutHasNoFacts()
    {
        var game = Detail("""{ "name": "Quiet", "drm_notice": "  ", "ext_user_account_notice": "" }""");

        Assert.Null(game.Drm);
        Assert.Null(game.Account);
        Assert.Null(game.Controller);
        Assert.False(game.PlayStation);
        Assert.Empty(game.Languages);
    }

    [Fact]
    public void RecentReviewsTakeSteamsWordsAndRoundDown()
    {
        var recent = Parse("""{ "response": { "query_summary": { "num_reviews": 1, "review_score": 8, "review_score_desc": "Very Positive", "total_positive": 874, "total_negative": 58, "total_reviews": 932 } } }""",
            StoreService.ReadRecentReviews);

        // 874 of 932 is 93.8%: Steam says 93.
        Assert.Equal(new StoreService.RecentReviews("Very Positive", 93, 932), recent);
    }

    [Fact]
    public void FewRecentReviewsHaveNoScoreAndNoneAreNoneNotMissing()
    {
        var few = Parse("""{ "response": { "query_summary": { "review_score": 0, "review_score_desc": "3 user reviews", "total_positive": 2, "total_negative": 1, "total_reviews": 3 } } }""",
            StoreService.ReadRecentReviews);
        var none = Parse("""{ "response": { "query_summary": { "review_score": 0, "review_score_desc": "No user reviews", "total_positive": 0, "total_negative": 0, "total_reviews": 0 } } }""",
            StoreService.ReadRecentReviews);
        var noSummary = Parse("""{ "response": { "query_summary": { "num_reviews": 1 }, "reviews": [] } }""", StoreService.ReadRecentReviews);

        Assert.Equal(new StoreService.RecentReviews(null, 66, 3), few);
        Assert.Equal(new StoreService.RecentReviews(null, 0, 0), none);
        Assert.Null(noSummary);
    }

    [Fact]
    public void CheapSharksLowestIsInCentsWithItsDay()
    {
        var lowest = Parse("""{ "info": { "title": "Hades II" }, "cheapestPriceEver": { "price": "20.99", "date": 1782413542 }, "deals": [] }""", StoreService.ReadLowest);
        var none = Parse("""{ "info": { "title": "Hades II" }, "deals": [] }""", StoreService.ReadLowest);
        var free = Parse("""{ "cheapestPriceEver": { "price": "0.00", "date": 1782413542 } }""", StoreService.ReadLowest);

        Assert.Equal(new StoreService.Lowest(2099, DateTimeOffset.FromUnixTimeSeconds(1782413542)), lowest);
        Assert.Null(none);
        Assert.Null(free);
    }

    /// <summary>
    /// An About could read wrong by showing markup or a script's words, losing its paragraphs or lists, keeping entities
    /// (some Steam encodes twice), eating words with an angle bracket in them, or running past what a page should hold.
    /// </summary>
    [Fact]
    public void About_is_plain_paragraphs_of_the_full_text()
    {
        var html = """
            <h1>About This Game</h1>
            <img src="https://cdn/banner.gif" />
            <p class="bb_paragraph">Tom &amp;amp; Jerry&#39;s <strong>big</strong>&nbsp;day.<br><br>Damage < 10 still hurts.</p>
            <script>steal();</script><style>p{color:red}</style>
            <ul class="bb_ul"><li>Two <i>players</i></li><li>No ads</li></ul>
            <video src="x"><source src="y">fallback</video>&lt;b&gt;Double&lt;/b&gt; encoded
            """;

        var text = StoreService.AboutText(html);

        Assert.Equal("## About This Game\n\nTom & Jerry's big day.\n\nDamage < 10 still hurts.\n\n\u2022 Two players\n\u2022 No ads\n\nDouble encoded", text);
    }

    [Fact]
    public void About_with_only_pictures_is_nothing_and_a_long_one_stops_at_a_sentence()
    {
        Assert.Null(StoreService.AboutText("<img src='a.gif'><p> </p><br>"));
        var text = StoreService.AboutText(string.Concat(Enumerable.Repeat("<p>One sentence that goes on for a while.</p>", 400)));
        Assert.NotNull(text);
        Assert.True(text.Length <= StoreService.AboutMost + 1);
        Assert.EndsWith(".\u2026", text);
    }

    [Fact]
    public void About_keeps_paragraph_bullets_inline_drops_orphan_video_captions_and_keeps_allowed_steam_images()
    {
        var html = """
            <p class="bb_paragraph">A 1-4 player fishing game.</p>
            <p class="bb_paragraph"><strong>Here is a gif:</strong></p>
            <p class="bb_paragraph"><span class="bb_img_ctn"><video class="bb_img" poster="https://shared.akamai.steamstatic.com/a.poster.avif"><source src="https://shared.akamai.steamstatic.com/a.webm"></video></span></p>
            <p class="bb_paragraph"><strong>What you do in the game:</strong></p>
            <ul class="bb_ul"><li><p class="bb_paragraph">Fish fish, kill fish, sell fish</p></li><li><p class="bb_paragraph">Fight bosses</p></li></ul>
            <p class="bb_paragraph"><strong>Screenshot preview:</strong></p>
            <p class="bb_paragraph"><img src="https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/4001890/extras/preview.png?t=1" /></p>
            <p class="bb_paragraph"><strong>Another one:</strong></p>
            <p class="bb_paragraph"><span class="bb_img_ctn"><video class="bb_img"><source src="https://shared.akamai.steamstatic.com/b.mp4"></video></span></p>
            """;

        var text = StoreService.AboutText(html);

        Assert.NotNull(text);
        Assert.Contains("## What you do in the game:\n\n\u2022 Fish fish, kill fish, sell fish\n\u2022 Fight bosses", text);
        Assert.DoesNotContain("\u2022\n", text);
        Assert.DoesNotContain("Here is a gif:", text);
        Assert.DoesNotContain("Another one:", text);
        Assert.Contains("## Screenshot preview:", text);
        Assert.Contains("![image](https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/4001890/extras/preview.png?t=1)", text);
    }

    [Fact]
    public void About_normalizes_non_breaking_hyphens_and_strips_soft_hyphens()
    {
        var html = "<p>Fan\u2011favorite all&#8209;new close\u2010quarters cover\u2011based combat re\u00adimagined to dis&shy;cover.</p>";

        var text = StoreService.AboutText(html);

        Assert.Equal("Fan-favorite all-new close-quarters cover-based combat reimagined to discover.", text);

        var game = Detail("""{ "name": "Gears", "short_description": "All\u2011new cover\u2010based re\u00adimagined" }""");
        Assert.Equal("All-new cover-based reimagined", game.Description);
    }

    [Fact]
    public void About_preserves_steam_headings_and_standalone_bold_section_lines()
    {
        var html = """
            <h2 class="bb_tag">Satisfying Whip Action</h2>
            <p class="bb_paragraph">Castlevania's <strong>iconic</strong> whip action is more satisfying than ever!</p>
            <h3 class="bb_tag">Diverse Bosses and the Arcana System</h3>
            <p class="bb_paragraph">Face-off against legendary bosses.<br><br><strong>Community-translated languages</strong><br>Valheim has community translations.</p>
            """;

        var text = StoreService.AboutText(html);

        Assert.Equal(
            "## Satisfying Whip Action\n\nCastlevania's iconic whip action is more satisfying than ever!\n\n## Diverse Bosses and the Arcana System\n\nFace-off against legendary bosses.\n\n## Community-translated languages\n\nValheim has community translations.",
            text);
    }
}
