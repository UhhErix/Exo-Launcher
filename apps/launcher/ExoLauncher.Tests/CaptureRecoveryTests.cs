using System.Collections.Concurrent;
using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

// A dropped or malformed reply must not strand calls on a dead pipe or poison later replies;
// the last saved event must arrive before the old run goes away, and the new run must be isolated.
public sealed class CaptureRecoveryTests
{
    [Theory]
    [InlineData("headset-b", null, "headset-b", "headset-b")]
    [InlineData("", null, "off", "none")]
    [InlineData("headset-b", "off", "off", "none")]
    [InlineData("headset-b", "", "", "windows-default-a")]
    [InlineData("headset-b", "usb-c", "usb-c", "usb-c")]
    public async Task CaptureConfiguresTheSavedMicrophoneAfterUpgradeAndRestart(
        string legacy, string? captureOverride, string expectedMic, string expectedDevice)
    {
        var prior = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
        var fixture = Path.Combine(Path.GetTempPath(), "exo-capture-mic-" + Guid.NewGuid().ToString("N"));
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, fixture);
        try
        {
            var settings = new JsonObject { ["discordInputDevice"] = legacy };
            if (captureOverride is not null) settings["captureMicrophone"] = captureOverride;
            File.WriteAllText(PathHelper.SettingsPath, settings.ToJsonString());
            new SettingsService().Load();
            using var migrated = JsonDocument.Parse(File.ReadAllText(PathHelper.SettingsPath));
            Assert.False(migrated.RootElement.TryGetProperty("discordInputDevice", out _));

            var captureSettings = new SettingsService();
            captureSettings.Load();
            var observed = new TaskCompletionSource<JsonNode>(TaskCreationOptions.RunContinuationsAsynchronously);
            using var addon = new CaptureAddon(() => Fake("""
                while ($line = [Console]::ReadLine()) {
                    $request = ConvertFrom-Json $line
                    if ($request.method -eq 'shutdown') { break }
                    if ($request.method -ne 'configure') { continue }
                    $mic = $request.params.mic
                    $opened = if ($mic -eq 'off') { 'none' } elseif ($mic) { $mic } else { 'windows-default-a' }
                    [Console]::WriteLine((ConvertTo-Json -Compress @{event='mic-open'; data=@{requested=$mic; opened=$opened}}))
                }
                """));
            addon.Event += (name, data) =>
            {
                if (name == "mic-open" && data is not null) observed.TrySetResult(data);
            };
            using var capture = new HeadlessCaptureService(captureSettings, addon: addon);
            capture.Prewarm();
            var opened = await observed.Task.WaitAsync(TimeSpan.FromSeconds(20), TestContext.Current.CancellationToken);
            Assert.Equal(expectedMic, (string?)opened["requested"]);
            Assert.Equal(expectedDevice, (string?)opened["opened"]);
        }
        finally
        {
            Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, prior);
            if (Directory.Exists(fixture)) DeletionGate.DeleteDirectory(fixture, recursive: true);
        }
    }

    [Fact]
    public async Task AnAddOnThatCannotKeepTheMicrophoneOffGetsNoCallsAndStaysStopped()
    {
        var received = new ConcurrentQueue<string>();
        var problem = new TaskCompletionSource<string?>(TaskCreationOptions.RunContinuationsAsynchronously);
        var bye = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var launches = 0;
        using var addon = new CaptureAddon(() =>
        {
            Interlocked.Increment(ref launches);
            return Fake("""
                while ($line = [Console]::ReadLine()) {
                    $request = ConvertFrom-Json $line
                    if ($request.method -eq 'shutdown') { [Console]::WriteLine('{"event":"bye","data":{}}'); break }
                    [Console]::WriteLine((ConvertTo-Json -Compress @{event='got'; data=@{method=$request.method}}))
                }
                """, keepsMicrophoneOff: false);
        });
        addon.Event += (name, data) =>
        {
            if (name == "got") received.Enqueue((string?)data?["method"] ?? "");
            if (name == "problem") problem.TrySetResult((string?)data?["message"]);
            if (name == "bye") bye.TrySetResult();
        };
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        var refused = await Assert.ThrowsAsync<InvalidOperationException>(
            () => addon.CallAsync("record.toggle", new JsonObject(), deadline.Token));
        Assert.Contains("microphone", refused.Message);
        Assert.Contains("microphone", await problem.Task.WaitAsync(deadline.Token));
        Assert.True(addon.IsOutdated);
        Assert.Null(addon.ReadyGeneration);
        await Assert.ThrowsAsync<InvalidOperationException>(() => addon.CallAsync("status", null, deadline.Token));
        await bye.Task.WaitAsync(deadline.Token);
        Assert.Equal(1, Volatile.Read(ref launches));
        Assert.Empty(received);
    }

    [Fact]
    public async Task RestartReplacesOnlyTheRunItNames()
    {
        var launch = 0;
        var exited = 0;
        var secondReady = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var addon = new CaptureAddon(() =>
        {
            Interlocked.Increment(ref launch);
            return Fake(Echo);
        });
        addon.Event += (name, _) =>
        {
            if (name == "exited") Interlocked.Increment(ref exited);
            if (name == "ready" && Volatile.Read(ref launch) == 2) secondReady.TrySetResult();
        };
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        Assert.Equal("ping", (await addon.CallAsync("ping", null, deadline.Token))?.GetValue<string>());
        var first = Assert.IsType<long>(addon.ReadyGeneration);
        addon.Restart(first + 1);
        Assert.Equal("still", (await addon.CallAsync("still", null, deadline.Token))?.GetValue<string>());
        Assert.Equal(first, addon.ReadyGeneration);
        addon.Restart(first);
        await secondReady.Task.WaitAsync(deadline.Token);
        Assert.Equal("back", (await addon.CallAsync("back", null, deadline.Token))?.GetValue<string>());
        Assert.NotEqual(first, addon.ReadyGeneration);
        Assert.Equal(0, Volatile.Read(ref exited));
    }
    [Fact]
    public async Task EofFailsOutstandingCallsAfterDeliveringSavedAndRestarts()
    {
        var savedAndExited = new ConcurrentQueue<string>();
        var restarted = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var launch = 0;
        using var addon = new CaptureAddon(() => Fake(++launch == 1 ? """
            while ($line = [Console]::ReadLine()) {
                $request = ConvertFrom-Json $line
                if ($request.method -eq 'finish') {
                    [Console]::WriteLine('{"event":"saved","data":{"kind":"record"}}')
                    break
                }
            }
            """ : Echo));
        addon.Event += (name, _) =>
        {
            if (name is "saved" or "exited") savedAndExited.Enqueue(name);
            if (name == "ready" && launch == 2) restarted.TrySetResult();
        };
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        var pending = addon.CallAsync("finish", null, deadline.Token);
        var failure = await Assert.ThrowsAsync<InvalidOperationException>(() => pending);
        Assert.Equal("Exo Capture stopped.", failure.Message);
        await restarted.Task.WaitAsync(deadline.Token);
        Assert.Equal(new[] { "saved", "exited" }, savedAndExited.ToArray());
        Assert.Equal("status", (await addon.CallAsync("status", null, deadline.Token))?.GetValue<string>());
        await Assert.ThrowsAsync<InvalidOperationException>(
            () => addon.CallAsync("status", null, deadline.Token, generation: 1));
    }

    [Fact]
    public async Task BrokenMessagesAndDroppedRepliesDoNotPoisonParallelCalls()
    {
        using var addon = new CaptureAddon(() => Fake("""
            [Console]::WriteLine('{"event":42}')
            [Console]::WriteLine('{"event":"bad","event":"duplicate"}')
            [Console]::WriteLine('{"bad":')
            """ + Environment.NewLine + Echo));
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(15));
        var dropped = addon.CallAsync("drop", null, deadline.Token);
        var goodCalls = await Task.WhenAll(addon.CallAsync("first", null, deadline.Token),
            addon.CallAsync("second", null, deadline.Token));
        Assert.Equal(new[] { "first", "second" }, goodCalls.Select(g => g?.GetValue<string>()));
        var timeout = await Assert.ThrowsAsync<InvalidOperationException>(() => dropped);
        Assert.Contains("didn't respond", timeout.Message);
        Assert.Equal("after", (await addon.CallAsync("after", null, deadline.Token))?.GetValue<string>());
    }

    [Fact]
    public async Task SuspendStopsAddonWithoutRestartingUntilResume()
    {
        var launch = 0;
        var secondReady = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var addon = new CaptureAddon(() =>
        {
            var n = Interlocked.Increment(ref launch);
            return Fake(n == 1 ? Echo : "[Console]::WriteLine('{\"event\":\"ready\",\"data\":{\"microphoneOff\":true}}')" + Environment.NewLine + Echo);
        });
        addon.Event += (name, _) =>
        {
            if (name == "ready" && Volatile.Read(ref launch) == 2) secondReady.TrySetResult();
        };
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        Assert.Equal("ping", (await addon.CallAsync("ping", null, deadline.Token))?.GetValue<string>());
        addon.Suspend();
        Assert.True(addon.IsSuspended);
        addon.Start();
        Assert.Equal(1, Volatile.Read(ref launch));
        addon.Resume();
        Assert.False(addon.IsSuspended);
        await secondReady.Task.WaitAsync(deadline.Token);
        Assert.Equal(2, Volatile.Read(ref launch));
        Assert.Equal("back", (await addon.CallAsync("back", null, deadline.Token))?.GetValue<string>());
    }

    [Fact]
    public async Task ABlockedPipeDoesNotBlockTheCallerThread()
    {
        using var addon = new CaptureAddon(() => Fake("Start-Sleep -Seconds 5"));
        using var deadline = new CancellationTokenSource(TimeSpan.FromMilliseconds(750));
        var stopwatch = Stopwatch.StartNew();
        var request = addon.CallAsync("test", new JsonObject { ["data"] = new string('x', 1_000_000) }, deadline.Token);
        Assert.True(stopwatch.Elapsed < TimeSpan.FromSeconds(2), "The call waited for the OS pipe write.");
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => request);
    }

    [Fact]
    public void AnUnacknowledgedSwitchIsCorrectedEvenWhenTheDesiredGameReverts()
    {
        var target = new CaptureGameTarget();
        Assert.True(target.Begin(1, null));
        target.Acknowledge(1, null);
        Assert.False(target.Begin(1, null));
        Assert.True(target.Begin(1, "game-a"));
        target.Acknowledge(1, "game-a");
        Assert.False(target.Begin(1, "GAME-A"));
        Assert.True(target.Begin(1, "game-b"));
        Assert.True(target.Begin(1, "game-a"));
        target.Acknowledge(1, "game-a");
        Assert.True(target.Begin(1, null));
        target.Acknowledge(1, null);
        Assert.False(target.Begin(1, null));
    }

    [Fact]
    public void AReplacementAddOnGetsTheCurrentGameAgain()
    {
        var target = new CaptureGameTarget();
        Assert.True(target.Begin(1, "game-a"));
        target.Acknowledge(1, "game-a");
        Assert.True(target.Begin(2, "game-a"));
        Assert.True(target.Begin(2, null));
        target.Acknowledge(2, null);
        Assert.True(target.Begin(3, null));
    }

    private const string Echo = """
        while ($line = [Console]::ReadLine()) {
            $request = ConvertFrom-Json $line
            if ($request.method -eq 'shutdown') { break }
            if ($request.method -ne 'drop') {
                [Console]::WriteLine((ConvertTo-Json -Compress @{id=$request.id; result=$request.method}))
            }
        }
        """;

    private static ProcessStartInfo Fake(string script, bool keepsMicrophoneOff = true)
    {
        var path = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System),
            "WindowsPowerShell", "v1.0", "powershell.exe");
        var ready = keepsMicrophoneOff
            ? """[Console]::WriteLine('{"event":"ready","data":{"microphoneOff":true}}')""" + Environment.NewLine
            : """[Console]::WriteLine('{"event":"ready","data":{"replayMemoryBudget":true}}')""" + Environment.NewLine;
        var arguments = Convert.ToBase64String(Encoding.Unicode.GetBytes(ready + script));
        return new ProcessStartInfo(path, "-NoProfile -NonInteractive -EncodedCommand " + arguments)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        };
    }
}
