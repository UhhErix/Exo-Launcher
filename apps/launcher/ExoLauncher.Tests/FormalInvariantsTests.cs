using System.IO.Pipes;
using System.Text;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class FormalInvariantsTests
{
    [Fact]
    public void FixedCX08_AntiCheatCheck_IsRiotDetectsPathEvenWhenLaunchTargetIsEmptyOrWrapper()
    {
        var emptyTarget = new GameEntry
        {
            Id = "local:val",
            Title = "Custom Entry",
            Store = StoreKind.Local,
            Path = @"C:\CustomGames\Val\VALORANT.exe",
            LaunchTarget = "",
        };
        Assert.True(AntiCheatCheck.IsRiot(emptyTarget));

        var wrapperTarget = new GameEntry
        {
            Id = "local:val-wrap",
            Title = "Custom Entry",
            Store = StoreKind.Local,
            Path = @"C:\CustomGames\Val\VALORANT.exe",
            LaunchTarget = @"C:\Tools\wrapper.exe",
        };
        Assert.True(AntiCheatCheck.IsRiot(wrapperTarget));

        var riotRootFolder = new GameEntry
        {
            Id = "local:riot-dir",
            Title = "Custom Entry",
            Store = StoreKind.Local,
            Path = @"C:\Riot Games",
            LaunchTarget = "",
        };
        Assert.True(AntiCheatCheck.IsRiot(riotRootFolder));
    }

    [Fact]
    public void FixedCX09_AntiCheatCheck_RefusedArgumentBlocksNewlineAndEqualsValue()
    {
        Assert.NotNull(AntiCheatCheck.RefusedArgument("-insecure"));
        Assert.NotNull(AntiCheatCheck.RefusedArgument("-fullscreen\n-insecure"));
        Assert.NotNull(AntiCheatCheck.RefusedArgument("-fullscreen\r\n-noeac"));
        Assert.NotNull(AntiCheatCheck.RefusedArgument("-insecure=1"));
        Assert.NotNull(AntiCheatCheck.RefusedArgument("--noeac:true"));
        Assert.Null(AntiCheatCheck.RefusedArgument("-eac=1"));
        Assert.Null(AntiCheatCheck.RefusedArgument("-dx11 -fullscreen"));
    }
    [Fact]
    public void FixedCX15_UpdateFlow_AllStatesReachableHaveWayOutAndExplicitApplyMatchesPolicy()
    {
        var seen = new HashSet<UpdateFlow.State> { UpdateFlow.State.Idle };
        for (var grew = true; grew;)
        {
            grew = false;
            foreach (var row in UpdateFlow.Table)
                if (seen.Contains(row.From)) grew |= seen.Add(row.To);
        }
        Assert.Equal(Enum.GetValues<UpdateFlow.State>().ToHashSet(), seen);

        foreach (var state in Enum.GetValues<UpdateFlow.State>())
            Assert.Contains(UpdateFlow.Table, row => row.From == state && row.To != state);

        Assert.Equal(
            UpdateFlow.State.Applying,
            UpdateFlow.Next(UpdateFlow.State.Ready, UpdateFlow.Step.Apply, gameRunning: true));
    }

    [Fact]
    public async Task FixedCX16_NamedPipeHostTransport_NewlineInPostJsonStaysSingleNdjsonFrame()
    {
        var ct = TestContext.Current.CancellationToken;
        var pipeName = "exo-formal-inv-" + Guid.NewGuid().ToString("N");
        using var transport = new NamedPipeHostTransport(pipeName);
        transport.Start();

        using var client = new NamedPipeClientStream(".", pipeName, PipeDirection.InOut, PipeOptions.Asynchronous);
        await client.ConnectAsync(5000, ct);

        var init = Encoding.UTF8.GetBytes("{\"id\":1}\n");
        await client.WriteAsync(init, ct);
        await client.FlushAsync(ct);
        await Task.Delay(50, ct);

        transport.PostJson("{\"a\":1}\n{\"b\":2}");
        transport.PostJson("{\"sentinel\":true}");

        using var reader = new StreamReader(client, Encoding.UTF8, leaveOpen: true);
        var line1 = await reader.ReadLineAsync(ct).AsTask().WaitAsync(TimeSpan.FromSeconds(5), ct);
        var line2 = await reader.ReadLineAsync(ct).AsTask().WaitAsync(TimeSpan.FromSeconds(5), ct);

        Assert.Equal("{\"a\":1} {\"b\":2}", line1);
        Assert.Equal("{\"sentinel\":true}", line2);
    }

    [Fact]
    public void P07_AntiCheatCheck_PolicyMatrixEnforcesRiotUnknownAndPlacedInvariants()
    {
        var allChanges = Enum.GetValues<AntiCheatCheck.Change>();
        var riotGame = new GameEntry { Id = "riot:val", Title = "VALORANT", Store = StoreKind.Riot };
        var cleanGame = new GameEntry { Id = "steam:123", Title = "Indie", Store = StoreKind.Steam };

        var answers = new[]
        {
            AntiCheatCheck.Answer.Clean,
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, "Easy Anti-Cheat", "files"),
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, AntiCheatTree.RiotVanguard, "files"),
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.PossiblyVac, AntiCheatCheck.PossiblyVacName, "steam"),
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Unknown, [], AntiCheatCheck.Unreadable),
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Unknown, [], AntiCheatCheck.OutOfTime),
        };

        foreach (var ans in answers)
        {
            foreach (var change in allChanges)
            {
                Assert.False(AntiCheatCheck.Allows(riotGame, ans, change));
                if (ans.Kind == AntiCheatCheck.Kind.Unknown || ans.Names.Contains(AntiCheatTree.RiotVanguard))
                    Assert.False(AntiCheatCheck.Allows(cleanGame, ans, change));
                if (AntiCheatCheck.CategoryOf(change) == AntiCheatCheck.Category.Placed)
                    Assert.Equal(ans.Kind == AntiCheatCheck.Kind.None, AntiCheatCheck.Allows(cleanGame, ans, change));
            }
        }
    }
}
