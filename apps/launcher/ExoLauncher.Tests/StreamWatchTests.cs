using ExoLauncher.Services.DiscordClient;
using Xunit;

namespace ExoLauncher.Tests;

public sealed class StreamWatchTests
{
    private const string Key = "guild:100000000000000001:200000000000000001:300000000000000001";
    private const string User = "300000000000000001";
    private const string Server = "400000000000000001";

    private sealed class Harness
    {
        internal readonly StreamWatches Board = new();
        internal readonly List<int> Asks = [];
        internal readonly List<string> Stopped = [];
        internal int Connections;
        internal int Ended;
        internal long Now = 5_000;

        internal WatchStep Watch(string user = User)
        {
            var move = Board.Watch(Key, user, Now);
            Apply(move);
            return move.Step;
        }

        internal WatchStep Create(string? server = Server, string? channel = null) => Apply(Board.Create(Key, server, channel));

        internal WatchStep Update(string? endpoint = "snam.discord.media", string? token = "token") => Apply(Board.Update(Key, endpoint, token));

        internal WatchStep Delete() => Apply(Board.Delete(Key, Now));

        internal WatchStep Stop(string? user = User)
        {
            var stopped = Board.Stop(user, Now);
            foreach (var watch in stopped) Stopped.Add(watch.Key);
            return stopped.Count == 0 ? WatchStep.None : WatchStep.Ended;
        }

        internal WatchStep Retry(long generation)
        {
            var move = Board.RetryDue(Key, generation, Now);
            Apply(move);
            return move.Step;
        }

        internal int AsksSent => Asks.Count;
        internal int Retries;
        internal int LastDelay;

        private WatchStep Apply(WatchMove move)
        {
            switch (move.Step)
            {
                case WatchStep.Ask: Asks.Add(move.Stream!.Retries + 1); break;
                case WatchStep.Connect: Connections++; Board.Opened(move.Stream!); break;
                case WatchStep.Retry: Retries++; LastDelay = move.DelayMs; Now += move.DelayMs; break;
                case WatchStep.Ended: Ended++; break;
            }
            return move.Step;
        }
    }

    [Fact]
    public void FiveWatchRequestsForOneStreamAskDiscordOnceAndCloseNothing()
    {
        var h = new Harness();
        for (var n = 0; n < 5; n++) Assert.NotEqual(WatchStep.Ended, h.Watch());
        Assert.Equal(1, h.AsksSent);
        Assert.Empty(h.Stopped);
        Assert.Equal(1, h.Board.Count);
        Assert.Equal(0, h.Retries);
    }

    [Fact]
    public void AWatchThatIsAlreadyPlayingStillAsksNothing()
    {
        var h = new Harness();
        h.Watch();
        Assert.Equal(WatchStep.None, h.Create());
        Assert.Equal(WatchStep.Connect, h.Update());
        Assert.Equal(WatchStep.Watching, h.Watch(User));
        Assert.Equal(1, h.AsksSent);
        Assert.Equal(1, h.Connections);
        Assert.Equal(WatchStep.None, h.Create());
        Assert.Equal(WatchStep.None, h.Update());
        Assert.Equal(1, h.Connections);
    }

    [Fact]
    public void TheDeleteOfASupersededAttemptDoesNotAskAgain()
    {
        var h = new Harness();
        h.Watch();
        h.Create();
        h.Update();
        Assert.Equal(1, h.Connections);
        Assert.Equal(WatchStep.Ended, h.Stop());
        Assert.Equal(WatchStep.Ask, h.Watch());
        Assert.Equal(2, h.AsksSent);
        Assert.Equal(WatchStep.None, h.Delete());
        Assert.Equal(2, h.AsksSent);
        Assert.Equal(0, h.Retries);
        Assert.Equal(WatchStep.Watching, h.Watch());
        Assert.Equal(2, h.AsksSent);
    }

    [Fact]
    public void ARemoteCloseAsksAgainWithGrowingBackoffAndStops()
    {
        var h = new Harness();
        h.Watch();
        h.Create();
        h.Update();
        Assert.Equal(1, h.Connections);
        for (var attempt = 1; attempt <= StreamWatches.Backoff.Length; attempt++)
        {
            Assert.Equal(WatchStep.Retry, h.Delete());
            Assert.Equal(StreamWatches.Backoff[attempt - 1], h.LastDelay);
            Assert.Equal(WatchStep.Ask, h.Retry(h.Board.Find(Key)!.Generation));
            Assert.Equal(1 + attempt, h.AsksSent);
        }
        Assert.Equal(WatchStep.Ended, h.Delete());
        Assert.Equal(1, h.Ended);
        Assert.Equal(0, h.Board.Count);
        Assert.Equal(WatchStep.Ask, h.Watch());
    }

    [Fact]
    public void StoppingWhileConnectingClosesWhatWasAskingAndDoesNotAskAgain()
    {
        var h = new Harness();
        h.Watch();
        Assert.Equal(WatchStep.None, h.Create());
        Assert.Equal(WatchStep.Ended, h.Stop());
        Assert.Single(h.Stopped);
        Assert.Equal(WatchStep.None, h.Delete());
        Assert.Equal(1, h.AsksSent);
        Assert.Equal(0, h.Retries);
        Assert.Equal(WatchStep.None, h.Stop());
        Assert.Equal(0, h.Board.Count);
    }

    [Fact]
    public void DispatchesFromAnAttemptAlreadyGivenUpOnStartNothing()
    {
        var h = new Harness();
        h.Watch();
        h.Create();
        h.Update();
        Assert.Equal(1, h.Connections);
        Assert.Equal(WatchStep.Retry, h.Delete());
        Assert.Equal(WatchStep.None, h.Create("900000000000000000"));
        Assert.Equal(WatchStep.None, h.Update("old.example", "oldtoken"));
        Assert.Equal(1, h.Connections);
        Assert.Equal(WatchStep.Ask, h.Retry(h.Board.Find(Key)!.Generation));
        Assert.Equal(WatchStep.None, h.Create(Server));
        Assert.Equal(WatchStep.Connect, h.Update());
        Assert.Equal(2, h.Connections);
        Assert.Equal(2, h.AsksSent);
    }
}
