using ExoLauncher.Services;
using Xunit;

namespace ExoLauncher.Tests;

public class MouseProfileSessionTests
{
    private const string Game = "steam:1620730";

    [Fact]
    public void A_start_before_the_switcher_exists_is_replayed_when_it_can_hear()
    {
        var session = new MouseProfileSession();

        Assert.Empty(session.Observe(Game, true));

        Assert.Equal([(Game, true)], session.Arm([]));
    }

    [Fact]
    public void An_exit_seen_before_the_switcher_can_hear_beats_a_stale_running_snapshot()
    {
        var session = new MouseProfileSession();
        session.Observe(Game, true);
        Assert.Empty(session.Observe(Game, false));

        Assert.Empty(session.Arm([Game]));
    }

    [Fact]
    public void A_game_already_running_is_delivered_when_the_switcher_can_hear()
    {
        var session = new MouseProfileSession();

        Assert.Equal([(Game, true)], session.Arm([Game]));
    }

    [Fact]
    public void Leaving_Devices_still_delivers_the_exit_that_restores_Desktop()
    {
        var session = new MouseProfileSession();
        Assert.Equal([(Game, true)], session.Arm([Game]));

        Assert.True(session.PageClosed());
        Assert.True(session.Armed);

        Assert.Equal([(Game, false)], session.Observe(Game, false));
    }

    [Fact]
    public void Shutdown_drops_later_edges_until_the_switcher_can_hear_again()
    {
        var session = new MouseProfileSession();
        session.Arm([Game]);
        session.Shutdown();

        Assert.False(session.Armed);
        Assert.Empty(session.Observe(Game, true));
        Assert.Equal([(Game, true)], session.Arm([]));
    }
}
