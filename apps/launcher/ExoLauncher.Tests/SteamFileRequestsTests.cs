using ExoLauncher.Adapters;
using ExoLauncher.Helpers;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class SteamFileRequestsTests
{
    [Fact]
    public async Task AReplacementConnectionsReadWaitsForSubmissionBeforeQueryingTheSameCopy()
    {
        var requests = new SteamFileRequests();
        using var move = requests.TryBegin("steam:730", moving: true);
        Assert.NotNull(move);
        var read = requests.WaitForMoveAsync("STEAM:730", CancellationToken.None);
        Assert.False(read.IsCompleted);
        Assert.Null(requests.TryBegin("steam:730", moving: true));
        Assert.Null(requests.TryBegin("steam:730", moving: false));
        Assert.True(requests.WaitForMoveAsync("steam:731", CancellationToken.None).IsCompletedSuccessfully);
        using var other = requests.TryBegin("steam:731", moving: false);
        Assert.NotNull(other);
        Assert.True(requests.WaitForMoveAsync("steam:731", CancellationToken.None).IsCompletedSuccessfully);
        move.Dispose();
        await read.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        using var removal = requests.TryBegin("steam:730", moving: false);
        Assert.NotNull(removal);
        move.Dispose();
        Assert.Null(requests.TryBegin("steam:730", moving: true));
    }

    [Fact]
    public async Task CancellingOneReadDoesNotReleaseAnotherConnectionsSubmission()
    {
        var requests = new SteamFileRequests();
        using var move = requests.TryBegin("steam:730", moving: true);
        Assert.NotNull(move);
        using var cancelled = new CancellationTokenSource();
        var read = requests.WaitForMoveAsync("steam:730", cancelled.Token);
        cancelled.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => read);
        Assert.Null(requests.TryBegin("steam:730", moving: false));
        var fresh = requests.WaitForMoveAsync("steam:730", CancellationToken.None);
        Assert.False(fresh.IsCompleted);
        move.Dispose();
        await fresh.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
    }

    [Fact]
    public async Task ACancelledReadStopsEvenWithNoSubmissionToWaitFor()
    {
        var requests = new SteamFileRequests();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() =>
            requests.WaitForMoveAsync("steam:730", new CancellationToken(canceled: true)));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void AFolderChangeDuringTheLastProgressCheckDoesNotMoveTheGame(bool sourceChanges)
    {
        string[] folders = [@"C:\Steam", @"D:\Library", @"E:\Library"];
        var choice = SteamMoveSelection.Choice(730, 0, 1, folders);
        var checks = 0;
        var source = 0;
        var status = SteamMoveSelection.Submit(730, choice, () =>
        {
            if (++checks == 2)
            {
                if (sourceChanges) source = 2;
                else (folders[1], folders[2]) = (folders[2], folders[1]);
            }
            return false;
        }, () => (source, folders.ToArray()), _ => throw new InvalidOperationException("The selection changed."));
        Assert.Equal(SteamMoveSelection.LibraryChanged, status);
    }

    [Fact]
    public void ARefusalWhileSteamRemainsIdleIsDefinitive()
    {
        string[] folders = [@"C:\Steam", @"D:\Library"];
        var choice = SteamMoveSelection.Choice(730, 0, 1, folders);
        var checks = 0;
        var calls = 0;
        var result = SteamMoveSelection.Submit(730, choice, () => { ++checks; return false; }, () => (0, folders),
            _ => { ++calls; return false; });
        Assert.Equal(1, result);
        Assert.Equal(3, checks);
        Assert.Equal(1, calls);
        Assert.Throws<UserFacingException>(() => WebHostBridge.SteamMoveChange(SteamClientIpc.PropertyStatus(result)));
    }

    [Theory]
    [InlineData(1, 0)]
    [InlineData(2, 0)]
    [InlineData(3, 1)]
    public void AnotherMoveBeforeDuringOrAfterDispatchAlwaysStaysProtected(int activeCheck, int expectedCalls)
    {
        string[] folders = [@"C:\Steam", @"D:\Library"];
        var choice = SteamMoveSelection.Choice(730, 0, 1, folders);
        var checks = 0;
        var calls = 0;
        var result = SteamMoveSelection.Submit(730, choice, () => ++checks >= activeCheck, () => (0, folders),
            _ => { ++calls; return false; });
        Assert.Equal(SteamMoveSelection.AlreadyMoving, result);
        Assert.Equal(expectedCalls, calls);
        Assert.Equal(SteamIpcStatus.AlreadyMoving, SteamClientIpc.PropertyStatus(result));
    }

    [Fact]
    public void AnAcceptedMoveIsBoundToTheAppAndBothDisplayedFolders()
    {
        string[] folders = [@"C:\Steam", @"D:\Library", @"E:\Library"];
        var choice = SteamMoveSelection.Choice(730, 0, 2, folders);
        Assert.True(SteamMoveSelection.IsChoice(choice));
        Assert.DoesNotContain("Library", choice);
        var submitted = new List<int>();
        int Submit(string value, uint appId, int source, params string[] current) =>
            SteamMoveSelection.Submit(appId, value, () => false, () => (source, current),
                target => { submitted.Add(target); return true; });
        var stale = SteamMoveSelection.LibraryChanged;
        Assert.Equal(stale, Submit("2", 730, 0, folders));
        Assert.Equal(stale, Submit(choice, 731, 0, folders));
        Assert.Equal(stale, Submit(choice, 730, 1, folders));
        Assert.Equal(stale, Submit(choice, 730, 0, folders[0], folders[2], folders[1]));
        Assert.Equal(stale, Submit(choice, 730, 0, folders[0], folders[1], @"E:\Other"));
        Assert.Equal(stale, Submit(choice, 730, 0, @"C:\Other", folders[1], folders[2]));
        Assert.Equal(stale, Submit(choice, 730, 0, folders[0], @"E:\LIBRARY\", folders[2]));
        Assert.Equal(stale, Submit(choice, 730, 0, folders[0], "", folders[2]));
        Assert.Equal(stale, Submit(choice, 730, 0, folders[0], "relative", folders[2]));
        Assert.Equal(stale, Submit(choice, 730, 0, folders[..2]));
        Assert.Equal(stale, Submit(choice, 730, 0, [.. folders, .. Enumerable.Range(3, 62).Select(i => $@"C:\{i}")]));
        Assert.Equal(stale, Submit(SteamMoveSelection.Choice(730, 0, 0, folders), 730, 0, folders));
        Assert.Empty(submitted);
        Assert.Equal(0, Submit(choice, 730, 0, folders));
        Assert.Equal(2, Assert.Single(submitted));
        var status = SteamClientIpc.PropertyStatus(stale);
        Assert.Equal(SteamIpcStatus.LibraryChanged, status);
        Assert.Throws<UserFacingException>(() => WebHostBridge.SteamMoveChange(status));
    }

    [Fact]
    public async Task SteamAlreadyMovingTheAppIsNotARefusalToBeForgotten()
    {
        var status = SteamClientIpc.PropertyStatus(5);
        Assert.Equal(SteamIpcStatus.AlreadyMoving, status);
        var reply = await WebHostBridge.SteamMoveChange(status)
            .BuildReplyAsync("folder", () => throw new InvalidOperationException("No second lookup."));
        var response = ExoBridgeProtocol.SerializeResponse("request", true, reply, null);
        using var parsed = System.Text.Json.JsonDocument.Parse(response);
        var result = parsed.RootElement.GetProperty("result");
        Assert.False(result.GetProperty("ok").GetBoolean());
        Assert.True(result.GetProperty("pending").GetBoolean());
        Assert.Contains("already moving", result.GetProperty("message").GetString());
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void OnlyAConflictingMoveLeavesTheMoveOutstanding(bool moving)
    {
        var requests = new SteamFileRequests();
        using var existing = requests.TryBegin("steam:730", moving);
        Assert.NotNull(existing);
        Assert.Null(requests.TryBegin("steam:730", moving: true, out var inFlight));
        var response = ExoBridgeProtocol.SerializeResponse("request", true, WebHostBridge.MoveConflict(inFlight), null);
        using var parsed = System.Text.Json.JsonDocument.Parse(response);
        var result = parsed.RootElement.GetProperty("result");
        Assert.False(result.GetProperty("ok").GetBoolean());
        Assert.Equal(moving, result.GetProperty("pending").GetBoolean());
        Assert.Contains(moving ? "already" : "try again", result.GetProperty("message").GetString());
    }

    [Fact]
    public async Task RetiringAHandoffCancelsItsReadAndLeavesTheSubmissionRunning()
    {
        var requests = new SteamFileRequests();
        using var move = requests.TryBegin("steam:730", moving: true);
        Assert.NotNull(move);
        var connection = new BridgeRequestRegistry();
        Assert.Null(connection.Begin("1", "game.properties.set", CancellationToken.None));
        using var read = connection.Begin("2", "game.properties", CancellationToken.None);
        Assert.NotNull(read);
        var wait = requests.WaitForMoveAsync("steam:730", read.Token);
        connection.CancelAll();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => wait);
        Assert.Null(requests.TryBegin("steam:730", moving: false));
    }

    [Theory]
    [InlineData(0, true, false)]
    [InlineData(1, false, false)]
    [InlineData(2, false, false)]
    [InlineData(3, false, false)]
    [InlineData(-2, false, false)]
    [InlineData(-1, false, true)]
    [InlineData(4, false, true)]
    public void OnlyAnUnansweredSubmissionCanBeUncertain(int exit, bool success, bool uncertain)
    {
        var status = SteamClientIpc.PropertyStatus(exit);
        Assert.Equal(success, status == SteamIpcStatus.Ok);
        Assert.Equal(uncertain, status == SteamIpcStatus.Unavailable);
        if (!success && !uncertain)
            Assert.Throws<UserFacingException>(() => WebHostBridge.SteamMoveChange(status));
    }
}
