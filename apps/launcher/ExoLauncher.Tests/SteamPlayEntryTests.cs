using ExoLauncher.Adapters.Cli;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[CollectionDefinition(Name, DisableParallelization = true)]
public sealed class SteamTransferCollection
{
    public const string Name = "SteamTransfer";
}

[Collection(SteamTransferCollection.Name)]
public sealed class SteamPlayEntryTests
{
    [Fact]
    public void ProjectingTheLibraryChecksSteamOnceWhenNeededAndNeverForAnUnscannedGame()
    {
        var original = AntiCheatCheck.SteamSource;
        var choice = AntiCheatCheck.ChoseWithoutAntiCheat;
        var checks = 0;
        var steam = new AntiCheatCheck.SteamVacFile(() => { checks++; return null; });
        try
        {
            AntiCheatCheck.SteamSource = steam;
            AntiCheatCheck.ChoseWithoutAntiCheat = _ => true;
            var games = Enumerable.Range(1, 221).Select(i => new GameEntry
            {
                Id = $"steam:{9610000 + i}", Store = StoreKind.Steam, Title = $"Example {i}", Installed = true,
            }).ToArray();
            foreach (var count in new[] { 0, 1, 20, 221 })
            {
                foreach (var game in games.Take(count)) _ = AntiCheatCheck.Cached(game);
                checks = 0;
                for (var pass = 1; pass <= 3; pass++)
                {
                    var display = AntiCheatCheck.LibraryDisplay();
                    foreach (var game in games)
                        _ = WebHostBridge.GameForPage(game, default, static _ => default, display);
                    Assert.Equal(count == 0 ? 0 : pass, checks);
                }
            }
            checks = 0;
            Assert.Null(AntiCheatCheck.WithoutAntiCheatLaunch(games[0]));
            Assert.Equal(1, checks);
            _ = AntiCheatCheck.Cached(games[0]);
            Assert.True(checks > 1);
        }
        finally
        {
            AntiCheatCheck.ChoseWithoutAntiCheat = choice;
            AntiCheatCheck.SteamSource = original;
        }
    }

    [Theory]
    [InlineData("option1")]
    [InlineData("option12")]
    [InlineData("option123")]
    public void AValidPlayMenuEntryIsLaunchedThroughItsSteamUri(string option)
    {
        Assert.Equal($"steam://launch/440/{option}", SteamProtocol.LaunchEntryUri("440", option));
    }

    [Theory]
    [InlineData("optionX")]
    [InlineData("option")]
    [InlineData("optio1")]
    [InlineData("option1x")]
    [InlineData("option123456")]
    public void AnInvalidPlayMenuEntryIsRejected(string option)
    {
        Assert.Throws<ArgumentException>(() => SteamProtocol.LaunchEntryUri("440", option));
    }
}
