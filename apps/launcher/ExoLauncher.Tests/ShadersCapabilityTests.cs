using System.Text.Json.Nodes;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class ShadersCapabilityTests
{
    [Fact]
    public void Stub_rust_engine_ready_and_snapshot_cannot_compile()
    {
        var ready = JsonNode.Parse("""{"protocol":1,"service":"exo-shaders-native","engine":"0.1.0","safe":false}""");
        var snap = JsonNode.Parse("""{"rev":1,"app":{"status":"idle","speedNote":"Native MIT Rust · 6 of 8 threads"},"queue":{"running":false,"paused":false,"items":[]}}""");

        var fromReady = ShadersAddon.EvaluateCapability(ready, null);
        Assert.False(fromReady.CanCompile);
        Assert.Equal(ShadersAddon.CompileUnavailableMessage, fromReady.Reason);

        var fromBoth = ShadersAddon.EvaluateCapability(ready, snap);
        Assert.False(fromBoth.CanCompile);

        var fromAtRest = ShadersAddon.EvaluateCapability(null, snap);
        Assert.False(fromAtRest.CanCompile);
    }

    [Fact]
    public void Real_scskiller_engine_ready_and_snapshot_can_compile()
    {
        var ready = JsonNode.Parse("""{"protocol":1,"service":"0.1.0","engine":"1.4.9","safe":false}""");
        var snap = JsonNode.Parse("""{"rev":0,"app":{"status":"idle","version":"0.1.0","engineVersion":"1.4.9","speedNote":"Below-normal priority"},"queue":{"running":false,"compiling":false,"paused":false,"canStart":false,"waiting":[],"finished":[]}}""");

        var fromReady = ShadersAddon.EvaluateCapability(ready, null);
        Assert.True(fromReady.CanCompile);
        Assert.Null(fromReady.Reason);

        var fromBoth = ShadersAddon.EvaluateCapability(ready, snap);
        Assert.True(fromBoth.CanCompile);

        var fromAtRest = ShadersAddon.EvaluateCapability(null, snap);
        Assert.True(fromAtRest.CanCompile);
    }

    [Fact]
    public void Safe_mode_and_explicit_capability_flags_are_respected()
    {
        var safeReady = JsonNode.Parse("""{"protocol":1,"service":"0.1.0","engine":"1.4.9","safe":true}""");
        var safeCap = ShadersAddon.EvaluateCapability(safeReady, null);
        Assert.False(safeCap.CanCompile);

        var explicitFalse = JsonNode.Parse("""{"protocol":1,"service":"0.2.0","engine":"1.5.0","safe":false,"capabilities":{"compile":false,"reason":"No DX12 compiler on this PC."}}""");
        var falseCap = ShadersAddon.EvaluateCapability(explicitFalse, null);
        Assert.False(falseCap.CanCompile);
        Assert.Equal("No DX12 compiler on this PC.", falseCap.Reason);

        var futureRustCapable = JsonNode.Parse("""{"protocol":1,"service":"exo-shaders-native","engine":"0.2.0","safe":false,"capabilities":{"compile":true}}""");
        var trueCap = ShadersAddon.EvaluateCapability(futureRustCapable, null);
        Assert.True(trueCap.CanCompile);
    }

    [Fact]
    public void Supported_methods_list_gates_compile_capability()
    {
        var inventoryOnly = JsonNode.Parse("""{"protocol":1,"service":"0.2.0","engine":"2.0.0","safe":false,"supportedMethods":["snapshot","scan","ui.visible"]}""");
        Assert.False(ShadersAddon.EvaluateCapability(inventoryOnly, null).CanCompile);

        var withCompile = JsonNode.Parse("""{"protocol":1,"service":"0.2.0","engine":"2.0.0","safe":false,"supportedMethods":["snapshot","scan","game.compile"]}""");
        Assert.True(ShadersAddon.EvaluateCapability(withCompile, null).CanCompile);
    }

    [Fact]
    public void Map_engine_reply_detects_errors_not_supported_and_scrubs_paths()
    {
        var ok = ShadersAddon.MapEngineReply("game.compile", JsonNode.Parse("""{"ok":true}"""), null);
        Assert.True(ok.Ok);
        Assert.False(ok.NotSupported);

        var unsupportedErr = ShadersAddon.MapEngineReply("game.compile", null, "unknown method 'game.compile'");
        Assert.False(unsupportedErr.Ok);
        Assert.True(unsupportedErr.NotSupported);

        var safeErr = ShadersAddon.MapEngineReply("queue.start", null, "not available in safe mode");
        Assert.False(safeErr.Ok);
        Assert.True(safeErr.NotSupported);

        var unsupportedObj = ShadersAddon.MapEngineReply("cache.freeOldDriver", JsonNode.Parse("""{"supported":false,"message":"Not supported on this driver."}"""), null);
        Assert.False(unsupportedObj.Ok);
        Assert.True(unsupportedObj.NotSupported);
        Assert.Equal("Not supported on this driver.", unsupportedObj.Message);

        var plainErr = ShadersAddon.MapEngineReply("game.compile", JsonNode.Parse("""{"ok":false,"error":"The shader cache is full."}"""), null);
        Assert.False(plainErr.Ok);
        Assert.False(plainErr.NotSupported);
        Assert.Equal("The shader cache is full.", plainErr.Message);

        var pathLeak = ShadersAddon.MapEngineReply("scan", null, @"Could not read C:\Users\Erix\AppData\Local\SCSKiller\state.json");
        Assert.False(pathLeak.Ok);
        Assert.DoesNotContain(@"C:\", pathLeak.Message);
        Assert.Equal("Exo Shaders could not do that.", pathLeak.Message);
    }
}
