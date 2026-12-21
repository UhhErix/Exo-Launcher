using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// Ways the bridge's size limit could fail:
/// - a retired method keeps a larger limit than other methods;
/// - an oversize request is dropped without its id, so the page waits for a reply that never comes.
/// </summary>
public sealed class BridgeRequestSizeTests
{
    private static string Request(string method, int payload) =>
        "{\"version\":1,\"id\":\"r1\",\"method\":\"" + method + "\",\"params\":{\"png\":\"" + new string('A', payload) + "\"}}";

    [Theory]
    [InlineData("discord.camera", 8_000_000)]
    [InlineData("app.log", 2_000_000)]
    public void OversizeRequestsUseOneLimitAndKeepTheirId(string method, int payload)
    {
        Assert.False(ExoBridgeProtocol.TryParseRequest(Request(method, payload), out var request));
        Assert.Equal("r1", request.Id);
        Assert.Equal(method, request.Method);
        Assert.False(request.HasParams);
    }

    [Fact]
    public void ABigRequestIsJudgedByItsFirstWordsNotBuiltIntoATree()
    {
        // The id and method come last: past the head the host looks at, so there is nothing to answer and no tree is built.
        var tail = "{\"params\":{\"png\":\"" + new string('A', 2_000_000) + "\"},\"version\":1,\"id\":\"r2\",\"method\":\"app.log\"}";
        Assert.False(ExoBridgeProtocol.TryParseRequest(tail, out var request));
        Assert.Empty(request.Id);
    }

    [Fact]
    public void MalformedRequestsHaveNoId()
    {
        Assert.False(ExoBridgeProtocol.TryParseRequest("{\"id\":5,\"method\":\"app.log\"}", out var request));
        Assert.Empty(request.Id);
    }
}
