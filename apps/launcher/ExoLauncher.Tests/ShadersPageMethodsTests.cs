using System.Text.RegularExpressions;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// The Shaders page and the methods Exo lets it ask its engine, which nobody notices drifting apart until a button
/// fails with "Unknown request.": a page method left off the list (Refresh, Pause, Resume and Stop were, in 3.15.1's
/// first build); a method the page never calls left on it, widening what the page can reach for nothing; a method that
/// does no work (reading the board, saying it is on screen, moving or pausing what isn't running) starting the engine,
/// which then runs with nothing pressed.
/// </summary>
public sealed partial class ShadersPageMethodsTests
{
    [Fact]
    public void Only_what_you_press_starts_the_engine()
    {
        Assert.Equal([
            "cache.freeOldDriver",
            "driver.setCacheLimit",
            "driver.setCleanupGuard",
            "game.compile",
            "queue.add",
            "queue.resume",
            "queue.start",
            "recorder.auto",
            "scan",
        ], ShadersAddon.StartMethods.Order(StringComparer.Ordinal));
        Assert.True(ShadersAddon.StartMethods.IsSubsetOf(ShadersAddon.PageMethods));
    }

    [Fact]
    public void The_page_offers_no_community_sharing()
    {
        Assert.DoesNotContain(ShadersAddon.PageMethods, method => method.StartsWith("sharing.", StringComparison.Ordinal));
        var source = NativeShadersSource();
        Assert.False(Regex.IsMatch(source, "Patreon|sharing|Sharing|setUpload|signIn"), "The Shaders page still names community sharing.");
    }

    private static string NativeShadersSource() => string.Join('\n', new[]
    {
        Repo.PathOf("native-ui", "crates", "exo-ui", "src", "pc_ai.rs"),
        Repo.PathOf("native-ui", "crates", "exo-ui", "src", "pc_wp9_actions.rs"),
    }.Select(File.ReadAllText));

    private static HashSet<string> PageCalls()
    {
        var source = NativeShadersSource();
        return [.. EngineMethod().Matches(source).Select(m => m.Groups[1].Value)];
    }

    [Fact]
    public void Every_method_the_page_calls_is_allowed()
    {
        var calls = PageCalls();
        Assert.NotEmpty(calls);
        var missing = calls.Except(ShadersAddon.PageMethods).ToList();
        Assert.True(missing.Count == 0, "Not allowed for the Shaders page: " + string.Join(", ", missing));
    }

    [Fact]
    public void Every_allowed_method_is_recognized_by_engine()
    {
        var protocolSrc = File.ReadAllText(Repo.PathOf("native-ui", "crates", "exo-shaders", "src", "protocol.rs"));
        foreach (var method in ShadersAddon.PageMethods)
            Assert.Contains($"\"{method}\"", protocolSrc, StringComparison.Ordinal);
    }

    [GeneratedRegex(@"""((?:snapshot|scan|ui\.[a-zA-Z]+|queue\.[a-zA-Z]+|game\.compile|recorder\.[a-zA-Z]+|driver\.[a-zA-Z]+|cache\.[a-zA-Z]+))""")]
    private static partial Regex EngineMethod();
}
