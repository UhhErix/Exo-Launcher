using System.Buffers.Binary;
using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[CollectionDefinition(nameof(CaptureFlowTests), DisableParallelization = true)]
public sealed class CaptureFlowCollection;

[Collection(nameof(CaptureFlowTests))]
public sealed class CaptureFlowTests : IDisposable
{
    private readonly string _root = Path.Combine(Path.GetTempPath(), "exo-capture-flow-" + Guid.NewGuid().ToString("N"));
    private string Folder => Path.Combine(_root, "Exo Captures");
    private string Thumbs => Path.Combine(_root, "data", "thumbs");

    public CaptureFlowTests() => Directory.CreateDirectory(Folder);

    public void Dispose()
    {
        try { DeletionGate.DeleteDirectory(_root, recursive: true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
    }

    [Theory]
    [InlineData("Ctrl+Alt+F7")]
    [InlineData("Ctrl+K")]
    [InlineData("Alt+Ctrl+F9")]
    public async Task CaptureHotkeysCannotReplaceAnotherExoAction(string combo)
    {
        using var service = new HeadlessCaptureService(new SettingsService(), Thumbs,
            initialSettings: new MainWindow.CaptureSettings { Folder = Folder });
        var result = JsonSerializer.SerializeToElement(await service.UpdateSettingsAsync(
            JsonSerializer.SerializeToElement(new { snipKeys = combo })));
        Assert.False(result.GetProperty("ok").GetBoolean());
        Assert.StartsWith("Already used for ", result.GetProperty("message").GetString());
        Assert.Equal("Ctrl+Alt+F8", result.GetProperty("settings").GetProperty("snipKeys").GetString());
    }

    [Fact]
    public async Task CaptureHotkeysSurviveRestartAndRejectConflictsAndBareModifiers()
    {
        var prior = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _root);
        try
        {
            using (var service = new HeadlessCaptureService(new SettingsService(), Thumbs))
            {
                Assert.True(Ok(await service.UpdateSettingsAsync(JsonSerializer.SerializeToElement(new { saveReplayKeys = "Ctrl+Alt+F21" }))));
                Assert.True(Ok(await service.UpdateSettingsAsync(JsonSerializer.SerializeToElement(new { snipKeys = "Ctrl+Alt+F22" }))));
                var taken = await service.UpdateSettingsAsync(JsonSerializer.SerializeToElement(new { snipKeys = "Ctrl+Alt+F21" }));
                Assert.False(Ok(taken));
                Assert.Equal("Already used for Save replay.", JsonSerializer.SerializeToElement(taken).GetProperty("message").GetString());
                Assert.False(Ok(await service.UpdateSettingsAsync(JsonSerializer.SerializeToElement(new { snipKeys = "Ctrl" }))));
            }
            using var addon = new CaptureAddon(() => Fake("""
                while ($line = [Console]::ReadLine()) {
                    $r = ConvertFrom-Json $line
                    if ($r.method -eq 'shutdown') { break }
                    $reply = @{buffering=$false; recording=$false; configuredKeys=$r.params.hotkeys}
                    [Console]::WriteLine((ConvertTo-Json -Depth 5 -Compress @{id=$r.id; result=$reply}))
                }
                """));
            var configured = new TaskCompletionSource<JsonNode?>(TaskCreationOptions.RunContinuationsAsynchronously);
            addon.Event += (name, data) => { if (name == "state") configured.TrySetResult(data?["configuredKeys"]); };
            using var next = new HeadlessCaptureService(new SettingsService(), Thumbs, addon: addon);
            next.Prewarm();
            var keys = await configured.Task.WaitAsync(TimeSpan.FromSeconds(20), TestContext.Current.CancellationToken);
            Assert.Equal("Ctrl+Alt+F21", keys?["saveReplay"]?.GetValue<string>());
            Assert.Equal("Ctrl+Alt+F22", keys?["snip"]?.GetValue<string>());
            var settings = JsonSerializer.SerializeToElement(next.Status()).GetProperty("settings");
            Assert.Equal("Ctrl+Alt+F21", settings.GetProperty("saveReplayKeys").GetString());
            Assert.Equal("Ctrl+Alt+F22", settings.GetProperty("snipKeys").GetString());
        }
        finally { Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, prior); }
    }

    [Theory]
    [InlineData("replay.save")]
    [InlineData("record.toggle")]
    [InlineData("screenshot")]
    public async Task AnActionTheAddOnAcceptsIsOk(string method)
    {
        using var addon = new CaptureAddon(() => Fake(Replies));
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        Assert.Equal(new CaptureActResult(true, null), await CaptureActions.RunAsync(addon, method, deadline.Token));
    }

    [Fact]
    public async Task ASnipWaitsForTheMenuToCloseThenRuns()
    {
        using var addon = new CaptureAddon(() => Fake(Replies));
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        var clock = Stopwatch.StartNew();
        var result = await CaptureActions.RunAsync(addon, "snip", deadline.Token, TimeSpan.FromMilliseconds(120));
        Assert.True(result.Ok);
        Assert.True(clock.ElapsedMilliseconds >= 100, "The snip froze the screen before Exo's menu closed.");
    }

    [Theory]
    [InlineData("off", "Instant replay is off. Turn it on in Capture settings.")]
    [InlineData("nogame", "Instant replay runs while a game is open. Start a game, or set it to Always in Capture settings.")]
    [InlineData("empty", "Nothing to save yet. Instant replay has only just started.")]
    [InlineData("full", CaptureMessages.FolderProblem)]
    [InlineData("nowindow", "Recording couldn't start: Exo Capture can't see the game's window yet. Try again in a moment.")]
    [InlineData("noencoder", "Exo Capture couldn't start: this PC's graphics card has no video encoder it can use.")]
    public async Task ARefusalReachesTheCallerAsASentence(string method, string sentence)
    {
        using var addon = new CaptureAddon(() => Fake(Replies));
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        Assert.Equal(new CaptureActResult(false, sentence), await CaptureActions.RunAsync(addon, method, deadline.Token));
    }

    [Fact]
    public async Task AnAddOnThatDiesMidRequestIsASentenceNotAHang()
    {
        using var addon = new CaptureAddon(() => Fake("""
            while ($line = [Console]::ReadLine()) { break }
            """));
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        Assert.Equal(new CaptureActResult(false, CaptureMessages.Stopped), await CaptureActions.RunAsync(addon, "record.toggle", deadline.Token));
    }

    [Fact]
    public async Task AnAddOnThatCannotStartIsASentence()
    {
        using var addon = new CaptureAddon(() => null);
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        Assert.Equal(new CaptureActResult(false, CaptureMessages.Stopped), await CaptureActions.RunAsync(addon, "replay.save", deadline.Token));
    }

    [Fact]
    public async Task ASavedEventFromTheAddOnIsAnnouncedWithItsIdKindAndGame()
    {
        var clip = WriteClip("Rocket League", "2026-12-07 10.00.00 clip", 30_000, DateTime.UtcNow);
        var library = Library();
        var announcer = new CaptureAnnouncer(library.Describe);
        var heard = new TaskCompletionSource<CaptureSaved?>(TaskCreationOptions.RunContinuationsAsynchronously);
        using var addon = new CaptureAddon(() => Fake(
            "[Console]::WriteLine('" + new JsonObject
            {
                ["event"] = "saved",
                ["data"] = new JsonObject { ["path"] = clip, ["kind"] = "clip", ["game"] = "steam:252950", ["durationMs"] = 30000 },
            }.ToJsonString().Replace("'", "''") + "')" + Environment.NewLine + Replies));
        addon.Event += (name, data) => { if (name == "saved") heard.TrySetResult(announcer.Saved(data)); };
        addon.Start();
        var saved = await heard.Task.WaitAsync(TimeSpan.FromSeconds(20), Ct);
        Assert.NotNull(saved);
        Assert.Equal("2026-12-07 10.00.00 clip", saved.Name);
        Assert.Equal(CaptureLibrary.IdOf(clip), saved.Id);
        Assert.Equal("clip", saved.Kind);
        Assert.Equal("Rocket League", saved.Game);
        Assert.Equal(Path.Combine("Rocket League", "2026-12-07 10.00.00 clip.mp4"), saved.RelPath);
        Assert.False(saved.InGame);
    }

    [Fact]
    public void AClipWhoseVoiceIsStillBeingCleanedIsAnnouncedOnceAndAtOnce()
    {
        var clip = WriteClip("Rocket League", "2026-12-07 10.00.00 clip", 30_000, DateTime.UtcNow);
        var announcer = new CaptureAnnouncer(Library().Describe);
        var early = announcer.Saved(new JsonObject { ["path"] = clip, ["raw"] = "raw.pcm", ["clean"] = "clean.pcm", ["kind"] = "clip" });
        Assert.NotNull(early);
        Assert.Null(announcer.Saved(new JsonObject { ["path"] = clip, ["kind"] = "clip" }));
        Assert.NotNull(announcer.Saved(new JsonObject { ["path"] = clip, ["kind"] = "clip" }));
        Assert.Null(announcer.Saved(new JsonObject { ["kind"] = "clip" }));
    }

    [Fact]
    public void ASnipIsAnnouncedAsASnipAndAFileOutsideTheFolderHasNoId()
    {
        var snip = WritePicture("Desktop", "2026-12-07 11.00.00", DateTime.UtcNow);
        var announcer = new CaptureAnnouncer(Library().Describe);
        var announced = announcer.Saved(new JsonObject { ["path"] = snip, ["kind"] = "snip", ["inGame"] = true });
        Assert.NotNull(announced);
        Assert.Equal("2026-12-07 11.00.00", announced.Name);
        Assert.Equal(CaptureLibrary.IdOf(snip), announced.Id);
        Assert.Equal("snip", announced.Kind);
        Assert.Equal("", announced.Game);
        Assert.Equal(Path.Combine("Desktop", "2026-12-07 11.00.00.png"), announced.RelPath);
        Assert.True(announced.InGame);
        var outside = Path.Combine(_root, "elsewhere.png");
        File.WriteAllBytes(outside, [1]);
        Assert.Null(announcer.Saved(new JsonObject { ["path"] = outside, ["kind"] = "snip" })!.Id);
    }

    [Fact]
    public async Task OnlyAnUnchangedLibraryClipCanBeTrimmedAndTheCopyMustBeDistinct()
    {
        var clip = WriteClip("Desktop", "original", 3000, DateTime.UtcNow);
        var picture = WritePicture("Desktop", "shot", DateTime.UtcNow);
        var id = CaptureLibrary.IdOf(clip);
        var original = File.ReadAllBytes(clip);
        using var addon = new CaptureAddon(() => Fake("""
            while ($line = [Console]::ReadLine()) {
                $r = $line | ConvertFrom-Json
                $p = $r.params
                if ($r.method -eq 'trim.info') {
                    $reply = @{durationMs=3000; keyframesMs=@(0,1000,2000)}
                } elseif ($r.method -eq 'trim' -and $p.aligned -and $p.startMs -eq 1000 -and $p.endMs -eq 2500) {
                    $dest = $p.path + ' copy.mp4'
                    [IO.File]::Copy($p.path, $dest, $false)
                    $reply = @{path=$dest}
                } else {
                    $reply = @{path=$p.path}
                }
                [Console]::WriteLine((ConvertTo-Json -Depth 4 -Compress @{id=$r.id; result=$reply}))
            }
            """));
        using var service = new HeadlessCaptureService(new SettingsService(), Thumbs,
            initialSettings: new MainWindow.CaptureSettings { Folder = Folder }, addon: addon);
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        var ct = deadline.Token;
        Assert.False((await service.TrimAsync(clip, null, ct)).Ok);
        Assert.False((await service.TrimAsync(CaptureLibrary.IdOf(picture), null, ct)).Ok);
        var info = await service.TrimAsync(id, null, ct);
        Assert.True(info.Ok, info.Message);
        Assert.Equal(3000, info.DurationMs);
        Assert.Equal(3, info.KeyframesMs!.Count);

        var cut = new CaptureCut(info.Source, 1000, 2500);
        var saved = await service.TrimAsync(id, cut, ct);
        Assert.True(saved.Ok, saved.Message);
        Assert.NotEqual(id, saved.Item!.Id);
        Assert.Equal(original, File.ReadAllBytes(clip));
        Assert.False((await service.TrimAsync(id, cut with { StartMs = 2500 }, ct)).Ok);
        Assert.False((await service.TrimAsync(id, cut with { StartMs = double.NaN }, ct)).Ok);
        Assert.False((await service.TrimAsync(id, cut with { StartMs = 0 }, ct)).Ok);

        File.SetLastWriteTimeUtc(clip, DateTime.UtcNow.AddHours(-1));
        var stale = await service.TrimAsync(id, cut, ct);
        Assert.False(stale.Ok);
        Assert.Contains("changed", stale.Message);
    }

    [Fact]
    public async Task Mp4PresetsUseTheSelectedRangeAndRefuseUnverifiedOrOversizeExports()
    {
        var clip = WriteClip("Desktop", "source", 3000, DateTime.UtcNow);
        var id = CaptureLibrary.IdOf(clip);
        var original = File.ReadAllBytes(clip);
        using var addon = new CaptureAddon(() => Fake("""
            while ($line = [Console]::ReadLine()) {
                $r = $line | ConvertFrom-Json
                $p = $r.params
                $reply = @{path=$p.path}
                if ($r.method -eq 'trim.info') {
                    $reply = @{durationMs=3000; keyframesMs=@(0,1000,2000); canExport=$true}
                } elseif ($r.method -eq 'export' -and $p.aligned -and $p.endMs -eq 3000) {
                    $dest = $p.path + '.' + $p.preset + '.' + $p.startMs + '.mp4'
                    try {
                        $write = [IO.File]::OpenWrite($p.path)
                        $write.Dispose()
                    } catch {
                        [IO.File]::Copy($p.path, $dest, $false)
                        if ($p.startMs -eq 2000) {
                            $file = [IO.File]::OpenWrite($dest)
                            $file.SetLength(10485761)
                            $file.Dispose()
                        }
                        $reply = @{path=$dest}
                    }
                }
                [Console]::WriteLine((ConvertTo-Json -Depth 4 -Compress @{id=$r.id; result=$reply}))
            }
            """));
        using var service = new HeadlessCaptureService(new SettingsService(), Thumbs,
            initialSettings: new MainWindow.CaptureSettings { Folder = Folder }, addon: addon);
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        var ct = deadline.Token;
        var info = await service.TrimAsync(id, null, ct);
        Assert.True(info.CanExport);
        var cut = new CaptureCut(info.Source, 0, 3000, "discord");
        foreach (var invalid in new[] { "webm", "gif", "unrecognized", "" })
            Assert.False((await service.TrimAsync(id, cut with { Preset = invalid }, ct)).Ok);
        service.HandleAddonEvent("state", new JsonObject { ["recording"] = true });
        Assert.False((await service.TrimAsync(id, cut, ct)).Ok);
        Assert.Single(Directory.GetFiles(Path.GetDirectoryName(clip)!));
        service.HandleAddonEvent("state", new JsonObject { ["recording"] = false });

        foreach (var preset in new[] { "discord", "vertical", "youtube" })
        {
            var start = preset == "discord" ? 0 : 1000;
            var saved = await service.TrimAsync(id, cut with { Preset = preset, StartMs = start }, ct);
            Assert.True(saved.Ok, saved.Message);
            Assert.Equal($"source.mp4.{preset}.{start}", saved.Item!.Name);
        }
        Assert.False((await service.TrimAsync(id, cut with { EndMs = 2000 }, ct)).Ok);
        Assert.False((await service.TrimAsync(id, cut with { StartMs = 2000 }, ct)).Ok);
        File.SetLastWriteTimeUtc(clip, DateTime.UtcNow.AddHours(-1));
        var stale = await service.TrimAsync(id, cut with { StartMs = 1000 }, ct);
        Assert.Contains("changed", stale.Message);
        Assert.Equal(original, File.ReadAllBytes(clip));
    }

    [Fact]
    public void SaveEditWritesBesideOriginalAndKeepsOriginalUntouched()
    {
        var original = WritePicture("Desktop", "2026-12-07 11.05.00", DateTime.UtcNow);
        var origBytes = File.ReadAllBytes(original);
        var editedPng = MakeValidPng(16, 12, 128);
        var b64 = Convert.ToBase64String(editedPng);
        using var library = Library();

        var reply = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
            library.SaveEdit(CaptureLibrary.IdOf(original), null, b64), Camel))!;
        Assert.True(reply["ok"]!.GetValue<bool>());
        Assert.Null(reply["path"]);
        Assert.Null(reply["folder"]);
        var item = reply["item"]!;
        var relPath = item["relPath"]!.GetValue<string>();
        Assert.EndsWith(" edited.png", relPath);
        Assert.DoesNotContain(Folder, relPath, StringComparison.OrdinalIgnoreCase);
        var editedPath = Path.Combine(Folder, relPath);
        Assert.NotEqual(original, editedPath);
        Assert.Equal(editedPng, File.ReadAllBytes(editedPath));
        Assert.Equal(origBytes, File.ReadAllBytes(original));

        var second = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
            library.SaveEdit(null, Path.Combine("Desktop", "2026-12-07 11.05.00.png"), b64), Camel))!;
        Assert.True(second["ok"]!.GetValue<bool>());
        Assert.EndsWith(" edited 2.png", second["item"]!["relPath"]!.GetValue<string>());

        var absRejected = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
            library.SaveEdit(null, original, b64), Camel))!;
        Assert.False(absRejected["ok"]!.GetValue<bool>());

        var outside = Path.Combine(_root, "outside.png");
        File.WriteAllBytes(outside, origBytes);
        var rejected = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
            library.SaveEdit(null, outside, b64), Camel))!;
        Assert.False(rejected["ok"]!.GetValue<bool>());

        var fakeHeader = new byte[] { 0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4 };
        var fakePng = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
            library.SaveEdit(CaptureLibrary.IdOf(original), null, Convert.ToBase64String(fakeHeader)), Camel))!;
        Assert.False(fakePng["ok"]!.GetValue<bool>());

        var badPng = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
            library.SaveEdit(CaptureLibrary.IdOf(original), null, Convert.ToBase64String([1, 2, 3])), Camel))!;
        Assert.False(badPng["ok"]!.GetValue<bool>());

        var bombPng = MakeValidPng(20_000, 20_000, 32);
        var bombReply = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
            library.SaveEdit(CaptureLibrary.IdOf(original), null, Convert.ToBase64String(bombPng)), Camel))!;
        Assert.False(bombReply["ok"]!.GetValue<bool>());

        var trailingPng = editedPng.Concat(new byte[] { 0xAA, 0xBB }).ToArray();
        var trailingReply = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
            library.SaveEdit(CaptureLibrary.IdOf(original), null, Convert.ToBase64String(trailingPng)), Camel))!;
        Assert.False(trailingReply["ok"]!.GetValue<bool>());
    }

    [Fact]
    public void SaveEditMultiMegabytePngPassesThroughBridgeProtocolChunkedLimits()
    {
        var original = WritePicture("Desktop", "2026-12-09 14.00.00", DateTime.UtcNow);
        var bigPng = MakeValidPng(3840, 2160, 2_600_000);
        Assert.True(bigPng.Length > 2_500_000);

        using var library = Library();
        const int chunkBytes = 384 * 1024;
        var totalChunks = (bigPng.Length + chunkBytes - 1) / chunkBytes;
        Assert.True(totalChunks >= 6);

        string? token = null;
        JsonNode? finalReply = null;
        for (var idx = 0; idx < totalChunks; idx++)
        {
            var offset = idx * chunkBytes;
            var count = Math.Min(chunkBytes, bigPng.Length - offset);
            var chunkB64 = Convert.ToBase64String(bigPng, offset, count);
            var reqParams = new JsonObject
            {
                ["chunkIndex"] = idx,
                ["totalChunks"] = totalChunks,
                ["chunkBase64"] = chunkB64,
            };
            if (token is not null) reqParams["token"] = token;
            if (idx == totalChunks - 1) reqParams["id"] = CaptureLibrary.IdOf(original);
            var wireJson = new JsonObject
            {
                ["version"] = ExoBridgeProtocol.Version,
                ["id"] = "chunk-" + idx,
                ["method"] = "capture.saveEdit",
                ["params"] = reqParams,
            }.ToJsonString();

            Assert.True(wireJson.Length <= ExoBridgeProtocol.MaxRequestCharacters);
            Assert.True(ExoBridgeProtocol.TryParseRequest(wireJson, out var parsed));
            Assert.Equal("capture.saveEdit", parsed.Method);

            var p = parsed.Params;
            var replyObj = library.SaveEdit(
                p.TryGetProperty("id", out var idEl) ? idEl.GetString() : null,
                p.TryGetProperty("relPath", out var rpEl) ? rpEl.GetString() : null,
                p.TryGetProperty("pngBase64", out var b64El) ? b64El.GetString() : null,
                p.TryGetProperty("token", out var tokEl) ? tokEl.GetString() : null,
                p.TryGetProperty("chunkIndex", out var ciEl) ? ciEl.GetInt32() : null,
                p.TryGetProperty("totalChunks", out var tcEl) ? tcEl.GetInt32() : null,
                p.TryGetProperty("chunkBase64", out var cbEl) ? cbEl.GetString() : null);

            var reply = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(replyObj, Camel))!;
            Assert.True(reply["ok"]!.GetValue<bool>());
            if (idx < totalChunks - 1)
            {
                token = reply["token"]!.GetValue<string>();
                Assert.Equal(32, token.Length);
            }
            else
            {
                finalReply = reply;
            }
        }

        Assert.NotNull(finalReply);
        var relPath = finalReply!["item"]!["relPath"]!.GetValue<string>();
        Assert.EndsWith(" edited.png", relPath);
        var written = Path.Combine(Folder, relPath);
        Assert.Equal(bigPng, File.ReadAllBytes(written));
        Assert.False(Directory.Exists(library.StageDir) && Directory.EnumerateFiles(library.StageDir).Any());
    }

    [Fact]
    public void SaveEditRejectsAdsDeviceNamesNonPngWrongDepthAndReparsePoints()
    {
        var shot = WritePicture("Desktop", "2026-12-09 14.10.00", DateTime.UtcNow);
        var clip = WriteClip("Desktop", "2026-12-09 14.11.00", 5_000, DateTime.UtcNow);
        var nestedDir = Path.Combine(Folder, "Desktop", "nested");
        Directory.CreateDirectory(nestedDir);
        File.WriteAllBytes(Path.Combine(nestedDir, "deep.png"), MakeValidPng(4, 4, 16));
        var loose = Path.Combine(Folder, "loose.png");
        File.WriteAllBytes(loose, MakeValidPng(4, 4, 16));

        var outsideTarget = Path.Combine(_root, "outside-target");
        Directory.CreateDirectory(outsideTarget);
        File.WriteAllBytes(Path.Combine(outsideTarget, "escaped.png"), MakeValidPng(4, 4, 16));
        var junctionDir = Path.Combine(Folder, "LinkedGame");
        using (var mklink = Process.Start(new ProcessStartInfo("cmd.exe", $"/c mklink /J \"{junctionDir}\" \"{outsideTarget}\"")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        }))
        {
            mklink?.WaitForExit(5000);
        }

        var validB64 = Convert.ToBase64String(MakeValidPng(8, 8, 32));
        using var library = Library();

        var listed = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(library.List(null, null, null, present: true), Camel))!;
        Assert.DoesNotContain(listed["items"]!.AsArray(), i => i!["name"]!.GetValue<string>() == "escaped");

        Assert.False(Ok(library.SaveEdit(CaptureLibrary.IdOf(clip), null, validB64)));
        foreach (var badRel in new[]
        {
            shot,
            @"Desktop\2026-12-09 14.10.00.png:stream",
            @"Desktop\CON.png",
            @"NUL\2026-12-09 14.10.00.png",
            @"Desktop\2026-12-09 14.11.00.mp4",
            @"Desktop\nested\deep.png",
            @"loose.png",
            @"..\outside-target\escaped.png",
            @"LinkedGame\escaped.png",
        })
        {
            Assert.False(Ok(library.SaveEdit(null, badRel, validB64)), "Must reject relPath: " + badRel);
        }
        Assert.False(File.Exists(Path.Combine(outsideTarget, "escaped edited.png")));
    }

    [Fact]
    public async Task SaveEditConcurrentCallsNeverOverwriteEachOther()
    {
        var original = WritePicture("Desktop", "2026-12-09 14.20.00", DateTime.UtcNow);
        var id = CaptureLibrary.IdOf(original);
        using var library = Library();
        var payloads = Enumerable.Range(0, 8).Select(i => MakeValidPng(16, 16, 64 + i)).ToArray();

        var replies = await Task.WhenAll(payloads.Select(bytes =>
            Task.Run(() => JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
                library.SaveEdit(id, null, Convert.ToBase64String(bytes)), Camel))!)));

        Assert.All(replies, r => Assert.True(r["ok"]!.GetValue<bool>()));
        var relPaths = replies.Select(r => r["item"]!["relPath"]!.GetValue<string>()).ToList();
        Assert.Equal(payloads.Length, relPaths.Distinct(StringComparer.OrdinalIgnoreCase).Count());
        for (var i = 0; i < payloads.Length; i++)
            Assert.Equal(payloads[i], File.ReadAllBytes(Path.Combine(Folder, relPaths[i])));
        Assert.Empty(Directory.EnumerateFiles(Path.Combine(Folder, "Desktop"), "*.tmp"));
    }

    [Fact]
    public void SaveEditSweepsAbandonedStagesOnStartRejectsReparseStageDirAndCancelsExplicitly()
    {
        var original = WritePicture("Desktop", "2026-12-09 14.30.00", DateTime.UtcNow);
        var stageDir = Path.Combine(Path.GetDirectoryName(Path.GetFullPath(Thumbs))!, "edit-stage");
        Directory.CreateDirectory(stageDir);
        var ownedPart = Path.Combine(stageDir, "0123456789abcdef0123456789abcdef.part");
        var unrelatedPart = Path.Combine(stageDir, "keep-me.part");
        var unrelatedFile = Path.Combine(stageDir, "notes.txt");
        File.WriteAllBytes(ownedPart, [1, 2, 3, 4]);
        File.WriteAllBytes(unrelatedPart, [5, 6]);
        File.WriteAllText(unrelatedFile, "keep");

        using (var library = Library())
        {
            Assert.False(File.Exists(ownedPart));
            Assert.True(File.Exists(unrelatedPart));
            Assert.True(File.Exists(unrelatedFile));

            var png = MakeValidPng(32, 32, 128);
            var chunk0 = Convert.ToBase64String(png, 0, png.Length / 2);
            var chunk1 = Convert.ToBase64String(png, png.Length / 2, png.Length - png.Length / 2);
            var started = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
                library.SaveEdit(null, null, null, null, 0, 2, chunk0), Camel))!;
            Assert.True(started["ok"]!.GetValue<bool>());
            var token = started["token"]!.GetValue<string>();
            var stagedFile = Path.Combine(stageDir, token + ".part");
            Assert.True(File.Exists(stagedFile));

            var cancelled = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
                library.SaveEdit(null, null, null, token, cancel: true), Camel))!;
            Assert.True(cancelled["ok"]!.GetValue<bool>());
            Assert.False(File.Exists(stagedFile));

            var afterCancel = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
                library.SaveEdit(CaptureLibrary.IdOf(original), null, null, token, 1, 2, chunk1), Camel))!;
            Assert.False(afterCancel["ok"]!.GetValue<bool>());
        }

        DeletionGate.DeleteDirectory(stageDir, recursive: true);
        var outsideStage = Path.Combine(_root, "outside-stage");
        Directory.CreateDirectory(outsideStage);
        var sentinel = Path.Combine(outsideStage, "abcdef0123456789abcdef0123456789.part");
        File.WriteAllBytes(sentinel, [9, 9, 9]);
        using (var mklink = Process.Start(new ProcessStartInfo("cmd.exe", $"/c mklink /J \"{stageDir}\" \"{outsideStage}\"")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        }))
        {
            mklink?.WaitForExit(5000);
        }

        using var reparseLibrary = Library();
        Assert.True(File.Exists(sentinel), "startup sweep must never follow a reparse-point StageDir");
        var probePng = MakeValidPng(16, 16, 64);
        var rejected = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
            reparseLibrary.SaveEdit(null, null, null, null, 0, 2, Convert.ToBase64String(probePng, 0, probePng.Length / 2)), Camel))!;
        Assert.False(rejected["ok"]!.GetValue<bool>(), "chunked staging must reject a reparse-point StageDir");
        Assert.Single(Directory.EnumerateFiles(outsideStage), sentinel);
    }

    private sealed class FailingHalfwayStream(byte[] prefix, Action? onFirstRead = null) : MemoryStream(prefix)
    {
        private bool _threw;
        private bool _observed;
        public override int Read(byte[] buffer, int offset, int count)
        {
            if (!_observed)
            {
                _observed = true;
                onFirstRead?.Invoke();
            }
            if (Position >= Length && !_threw)
            {
                _threw = true;
                throw new IOException("Simulated disk write interruption");
            }
            return base.Read(buffer, offset, count);
        }
    }

    [Fact]
    public void WriteEditedExclusiveIsAtomicAndLeavesNoPartialPngOrTempFileOnFailure()
    {
        var original = WritePicture("Desktop", "2026-12-09 14.40.00", DateTime.UtcNow);
        using var library = Library();
        var dir = Path.GetDirectoryName(original)!;

        var finalPath = Path.Combine(dir, "2026-12-09 14.40.00 edited.png");
        bool? finalExistedMidCopy = null;
        bool? tempExistedMidCopy = null;
        using var failing = new FailingHalfwayStream(
            [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A],
            () =>
            {
                finalExistedMidCopy = File.Exists(finalPath);
                tempExistedMidCopy = Directory.EnumerateFiles(dir, ".exo-edit-*.tmp").Any();
            });
        Assert.Throws<IOException>(() => library.WriteEditedExclusive(original, failing));
        Assert.False(finalExistedMidCopy, "the final PNG must not exist while the copy is running");
        Assert.True(tempExistedMidCopy, "the copy must go to a temporary file, then be renamed");
        Assert.False(File.Exists(finalPath));
        Assert.Empty(Directory.EnumerateFiles(dir, "*.tmp"));

        var png = MakeValidPng(16, 16, 64);
        using var ok1 = new MemoryStream(png, writable: false);
        var out1 = library.WriteEditedExclusive(original, ok1);
        Assert.EndsWith(" edited.png", out1);
        Assert.Equal(png, File.ReadAllBytes(out1));
        Assert.Empty(Directory.EnumerateFiles(dir, "*.tmp"));

        using var ok2 = new MemoryStream(png, writable: false);
        var out2 = library.WriteEditedExclusive(original, ok2);
        Assert.EndsWith(" edited 2.png", out2);
        Assert.Equal(png, File.ReadAllBytes(out2));
        Assert.Empty(Directory.EnumerateFiles(dir, "*.tmp"));

        var rpcPng = MakeValidPng(16, 16, 90);
        var rpc = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
            library.SaveEdit(CaptureLibrary.IdOf(original), null, Convert.ToBase64String(rpcPng)), Camel))!;
        Assert.True(rpc["ok"]!.GetValue<bool>());
        var rpcRel = rpc["item"]!["relPath"]!.GetValue<string>();
        Assert.EndsWith(" edited 3.png", rpcRel);
        Assert.Equal(rpcPng, File.ReadAllBytes(Path.Combine(Folder, rpcRel)));
        Assert.Empty(Directory.EnumerateFiles(dir, ".exo-edit-*.tmp"));

        var wirePng = MakeValidPng(16, 16, 120);
        var wire = new JsonObject
        {
            ["version"] = ExoBridgeProtocol.Version,
            ["id"] = "atomic-1",
            ["method"] = "capture.saveEdit",
            ["params"] = new JsonObject
            {
                ["id"] = CaptureLibrary.IdOf(original),
                ["pngBase64"] = Convert.ToBase64String(wirePng),
            },
        }.ToJsonString();
        Assert.True(ExoBridgeProtocol.TryParseRequest(wire, out var parsed));
        Assert.Equal("capture.saveEdit", parsed.Method);
        var p = parsed.Params;
        var viaWire = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
            library.SaveEdit(
                p.TryGetProperty("id", out var wireId) ? wireId.GetString() : null,
                p.TryGetProperty("relPath", out var wireRel) ? wireRel.GetString() : null,
                p.TryGetProperty("pngBase64", out var wireB64) ? wireB64.GetString() : null), Camel))!;
        Assert.True(viaWire["ok"]!.GetValue<bool>());
        var wireRelPath = viaWire["item"]!["relPath"]!.GetValue<string>();
        Assert.EndsWith(" edited 4.png", wireRelPath);
        Assert.Equal(wirePng, File.ReadAllBytes(Path.Combine(Folder, wireRelPath)));
        Assert.Empty(Directory.EnumerateFiles(dir, ".exo-edit-*.tmp"));
    }

    [Theory]
    [InlineData("Nothing to save yet", "", "Nothing to save yet. Instant replay has only just started.")]
    [InlineData("Recording failed", "There is not enough space on the disk.", "Recording stopped: the disk is full.")]
    [InlineData("Recording failed", "", "The recording couldn't be saved.")]
    [InlineData("Recording failed", "the capture stopped", "Recording failed: the capture stopped.")]
    [InlineData("Recording stopped early", "There is not enough space on the disk.", "Recording stopped: the disk is full. What was recorded is saved.")]
    [InlineData("Snip copied, not saved", "", "The snip was copied, but it wasn't saved: the captures folder can't be written.")]
    [InlineData("Exo Capture can't record this game in exclusive full screen", "Set it to borderless", "Exo Capture can't record this game in exclusive full screen. Set the game to borderless.")]
    [InlineData("Couldn't capture the screen (no active display).", "", "Couldn't capture the screen (no active display).")]
    [InlineData("That window gives no picture; is it minimized?", "", "That window gives no picture; is it minimized?")]
    [InlineData("", "", "Exo Capture couldn't do that. Try again.")]
    public void AProblemFromAHotkeyOrARecordingIsASentence(string message, string detail, string sentence) =>
        Assert.Equal(new CaptureFailed(sentence), CaptureAnnouncer.Problem(new JsonObject { ["message"] = message, ["detail"] = detail }));

    [Fact]
    public void AnAddOnThatStopsSaysWhatWasLostAndStaysQuietWhenNothingWas()
    {
        Assert.Equal(new CaptureFailed(CaptureMessages.StoppedWhileRecording),
            CaptureAnnouncer.Exited(JsonNode.Parse("""{"recording":true,"buffering":true}""")));
        Assert.Equal(new CaptureFailed(CaptureMessages.StoppedWhileBuffering),
            CaptureAnnouncer.Exited(JsonNode.Parse("""{"recording":false,"buffering":true}""")));
        Assert.Null(CaptureAnnouncer.Exited(JsonNode.Parse("""{"recording":false,"buffering":false}""")));
        Assert.Null(CaptureAnnouncer.Exited(null));
    }

    [Fact]
    public void TheStorageLimitTakesTheOldestFirstAndNeverTheCaptureJustSaved()
    {
        var now = new DateTime(2026, 12, 7, 12, 0, 0, DateTimeKind.Utc);
        const long gb = 1024L * 1024 * 1024;
        var files = new[]
        {
            ("new", now, 30 * gb),
            ("old", now.AddDays(-40), 10 * gb),
            ("mid", now.AddDays(-5), 10 * gb),
        };
        Assert.Equal(new[] { "old", "mid" }, MainWindow.CapturesPastLimit(files, 0, 25, now));
        Assert.Equal(new[] { "old" }, MainWindow.CapturesPastLimit(files, 30, 0, now));
        Assert.Empty(MainWindow.CapturesPastLimit(files, 0, 0, now));
        Assert.Empty(MainWindow.CapturesPastLimit(new[] { ("only", now.AddDays(-400), 900 * gb) }, 7, 1, now));
    }

    [Fact]
    public void TheListIsNewestFirstBoundedAndCarriesNoPath()
    {
        var now = DateTime.UtcNow;
        var clip = WriteClip("Rocket League", "2026-12-07 10.00.00 clip", 30_000, now.AddMinutes(-3));
        var shot = WritePicture("Hades II", "2026-12-07 10.05.00", now.AddMinutes(-2));
        var desktop = WritePicture("Desktop", "2026-12-07 10.06.00", now.AddMinutes(-1));
        File.WriteAllText(Path.Combine(Folder, "Hades II", "notes.txt"), "not a capture");
        File.WriteAllBytes(Path.Combine(Folder, "Hades II", "2026-12-07 10.05.00.jxr"), [1, 2, 3]);
        File.WriteAllBytes(Path.Combine(Folder, "loose.png"), [1]);
        var library = Library();

        var all = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(library.List(null, null, null, present: true), Camel))!;
        Assert.Equal(new[] { CaptureLibrary.IdOf(desktop), CaptureLibrary.IdOf(shot), CaptureLibrary.IdOf(clip) },
            all["items"]!.AsArray().Select(i => i!["id"]!.GetValue<string>()));
        Assert.Equal(new[] { "screenshot", "screenshot", "clip" }, all["items"]!.AsArray().Select(i => i!["kind"]!.GetValue<string>()));
        Assert.Equal(new[] { "", "Hades II", "Rocket League" }, all["items"]!.AsArray().Select(i => i!["game"]!.GetValue<string>()));
        Assert.Equal(30_000, all["items"]![2]!["durationMs"]!.GetValue<double>());
        Assert.Null(all["items"]![0]!["durationMs"]);
        Assert.Equal(3, all["total"]!.GetValue<int>());
        Assert.Equal(1, all["clips"]!.GetValue<int>());
        Assert.Equal(2, all["screenshots"]!.GetValue<int>());
        Assert.Equal(new FileInfo(clip).Length + new FileInfo(shot).Length + new FileInfo(desktop).Length, all["totalBytes"]!.GetValue<long>());
        Assert.Equal(CaptureLibrary.IdOf(desktop), all["latest"]!["id"]!.GetValue<string>());
        foreach (var item in all["items"]!.AsArray())
            Assert.DoesNotContain(Folder, item!.ToJsonString().Replace(@"\\", @"\"), StringComparison.OrdinalIgnoreCase);

        var clips = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(library.List("clips", null, null, present: true), Camel))!;
        Assert.Equal(new[] { CaptureLibrary.IdOf(clip) }, clips["items"]!.AsArray().Select(i => i!["id"]!.GetValue<string>()));
        var paged = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(library.List("screenshots", 1, 1, present: true), Camel))!;
        Assert.Equal(new[] { CaptureLibrary.IdOf(shot) }, paged["items"]!.AsArray().Select(i => i!["id"]!.GetValue<string>()));
        Assert.Equal(2, paged["total"]!.GetValue<int>());
        var capped = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(library.List(null, -5, 100_000, present: false), Camel))!;
        Assert.Equal(3, capped["items"]!.AsArray().Count);
        Assert.False(capped["present"]!.GetValue<bool>());
    }

    [Fact]
    public void AnEmptyOrMissingFolderIsAnEmptyList()
    {
        DeletionGate.DeleteDirectory(Folder, recursive: true);
        var empty = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(Library().List(null, null, null, present: true), Camel))!;
        Assert.Empty(empty["items"]!.AsArray());
        Assert.Equal(0, empty["totalBytes"]!.GetValue<long>());
        Assert.Null(empty["latest"]);
    }

    [Fact]
    public void RevealStartsOnlyAFileTheListHolds()
    {
        var clip = WriteClip("Rocket League", "2026-12-07 10.00.00 clip", 30_000, DateTime.UtcNow);
        var started = new List<ProcessStartInfo>();
        using var library = Library(start: started.Add);
        Assert.True(Ok(library.Reveal(CaptureLibrary.IdOf(clip))));
        Assert.Equal("explorer.exe", started[0].FileName);
        Assert.Equal("/select,\"" + clip + "\"", started[0].Arguments);

        foreach (var bad in new[] { null, "", "nope", CaptureLibrary.IdOf(@"C:\Windows\win.ini"), "../../../../win.ini" })
        {
            Assert.False(Ok(library.Reveal(bad)));
            Assert.False(Ok(library.Delete(bad)));
        }
        Assert.Single(started);
        Assert.False(Ok(Library(start: _ => throw new System.ComponentModel.Win32Exception(1155)).Reveal(CaptureLibrary.IdOf(clip))));
    }

    [Fact]
    public void DeleteGoesToTheRecycleBinWithItsHdrCopyAndThumbnail()
    {
        var shot = WritePicture("Hades II", "2026-12-07 10.05.00", DateTime.UtcNow);
        var hdr = Path.ChangeExtension(shot, ".jxr");
        File.WriteAllBytes(hdr, [1, 2, 3]);
        Directory.CreateDirectory(Thumbs);
        var thumb = Path.Combine(Thumbs, CaptureLibrary.IdOf(shot) + ".jpg");
        File.WriteAllBytes(thumb, [1]);
        var recycled = new List<string>();
        var library = Library(recycle: path => { recycled.Add(path); File.Move(path, path + ".binned"); return true; });
        Assert.True(Ok(library.Delete(CaptureLibrary.IdOf(shot))));
        Assert.Equal(new[] { shot, hdr }, recycled);
        Assert.False(File.Exists(thumb));
        Assert.True(File.Exists(shot + ".binned"), "Delete must hand the file to the Recycle Bin, never remove it itself.");

        var kept = WritePicture("Hades II", "2026-12-07 10.06.00", DateTime.UtcNow);
        var refused = Library(recycle: _ => false).Delete(CaptureLibrary.IdOf(kept));
        Assert.False(Ok(refused));
        Assert.True(File.Exists(kept));
    }

    [Fact]
    public async Task ThumbnailsWaitForTheGameToEndThenAreMadeOnceAndAFailureIsNotRetriedForever()
    {
        var clip = WriteClip("Rocket League", "2026-12-07 10.00.00 clip", 30_000, DateTime.UtcNow.AddMinutes(-1));
        var broken = WriteClip("Rocket League", "2026-12-07 10.01.00 clip", 30_000, DateTime.UtcNow);
        var playing = true;
        var asked = new List<string>();
        var library = Library(gameRunning: () => playing, makeThumb: (path, output, _) =>
        {
            lock (asked) asked.Add(path);
            if (path == broken) return Task.FromResult(false);
            File.WriteAllBytes(output, [0xFF, 0xD8]);
            return Task.FromResult(true);
        });

        var during = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(library.List(null, null, null, present: true), Camel))!;
        Assert.Equal(2, during["thumbsPending"]!.GetValue<int>());
        Assert.True(during["thumbsPaused"]!.GetValue<bool>());
        await Task.Delay(300, Ct);
        lock (asked) Assert.Empty(asked);
        Assert.False(Directory.Exists(Thumbs) && Directory.EnumerateFiles(Thumbs).Any());

        playing = false;
        library.Pump();
        var thumb = Path.Combine(Thumbs, CaptureLibrary.IdOf(clip) + ".jpg");
        for (var i = 0; i < 100 && !File.Exists(thumb); i++) await Task.Delay(50, Ct);
        Assert.True(File.Exists(thumb));
        JsonNode after = null!;
        for (var i = 0; i < 6; i++)
        {
            after = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(library.List(null, null, null, present: true), Camel))!;
            await Task.Delay(150, Ct);
        }
        Assert.Equal(CaptureLibrary.IdOf(clip) + ".jpg", after["items"]![1]!["thumb"]!.GetValue<string>());
        Assert.Null(after["items"]![0]!["thumb"]);
        Assert.Equal(0, after["thumbsPending"]!.GetValue<int>());
        Assert.Equal(Thumbs, after["thumbsDir"]!.GetValue<string>());
        lock (asked)
        {
            Assert.Equal(1, asked.Count(p => p == clip));
            Assert.Equal(2, asked.Count(p => p == broken));
        }
    }

    [Fact]
    public void AClipsLengthIsReadFromItsHeaderInBothVersionsAndRubbishHasNone()
    {
        Assert.Equal(30_000, CaptureLibrary.Mp4DurationMs(new MemoryStream(Mp4(30_000, version: 0))));
        Assert.Equal(125_500, CaptureLibrary.Mp4DurationMs(new MemoryStream(Mp4(125_500, version: 1))));
        Assert.Null(CaptureLibrary.Mp4DurationMs(new MemoryStream(Mp4(0, version: 0))));
        Assert.Null(CaptureLibrary.Mp4DurationMs(new MemoryStream([1, 2, 3])));
        Assert.Null(CaptureLibrary.Mp4DurationMs(new MemoryStream(new byte[64])));
        var truncated = Mp4(30_000, version: 0)[..40];
        Assert.Null(CaptureLibrary.Mp4DurationMs(new MemoryStream(truncated)));
    }

    private static CancellationToken Ct => TestContext.Current.CancellationToken;

    private static readonly System.Text.Json.JsonSerializerOptions Camel = new() { PropertyNamingPolicy = System.Text.Json.JsonNamingPolicy.CamelCase };

    private static bool Ok(object reply) =>
        JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(reply, Camel))!["ok"]!.GetValue<bool>();

    [Fact]
    public void UnseenCountCountsAllMatchingFilesAcrossWholeLibraryBeyondOnePage()
    {
        var baseUtc = new DateTime(2026, 12, 9, 10, 0, 0, DateTimeKind.Utc);
        WritePicture("Desktop", "old-1", baseUtc.AddMinutes(-10));
        WritePicture("Rocket League", "old-2", baseUtc.AddMinutes(-5));
        for (var i = 1; i <= 61; i++)
            WritePicture(i % 2 == 0 ? "Desktop" : "Rocket League", $"new-{i:D2}", baseUtc.AddSeconds(i));

        var library = Library();
        var page = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(library.List(null, 0, 60, present: true), Camel))!;
        Assert.Equal(60, page["items"]!.AsArray().Count);
        Assert.Equal(63, page["total"]!.GetValue<int>());

        var unseen = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(library.UnseenCount(baseUtc.ToString("o")), Camel))!;
        Assert.True(unseen["ok"]!.GetValue<bool>());
        Assert.Equal(61, unseen["count"]!.GetValue<int>());

        var allUnseen = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(library.UnseenCount(null), Camel))!;
        Assert.Equal(63, allUnseen["count"]!.GetValue<int>());
    }

    [Fact]
    public void UnseenCountDoesNotReportAnUnavailableCaptureRootAsEmpty()
    {
        using var capture = new HeadlessCaptureService(new SettingsService(), Thumbs,
            initialSettings: new MainWindow.CaptureSettings { Folder = Folder });
        WritePicture("Desktop", "fresh", DateTime.UtcNow);
        Assert.Equal(1, JsonSerializer.SerializeToElement(capture.UnseenCount(null)).GetProperty("count").GetInt32());
        Directory.Move(Folder, Folder + "-offline");
        Assert.False(Ok(capture.UnseenCount(null)));
        File.WriteAllText(Folder, "not a directory");
        Assert.False(Ok(capture.UnseenCount(null)));
    }

    [Fact]
    public async Task HeadlessCaptureEmitsLibraryChangedOnSavedEditDeleteAndRetention()
    {
        var updates = Path.Combine(TestDataDirectory.Root, "LocalAppData", "ExoLauncher", "updates");
        Assert.Equal(updates, AppUpdateService.DefaultUpdatesDirectory);
        Directory.CreateDirectory(updates);
        var updaterPartial = Path.Combine(updates, $"ExoLauncher-Setup-{Guid.NewGuid():N}.partial");
        File.WriteAllText(updaterPartial, "interrupted fixture download");

        var nowUtc = DateTime.UtcNow;
        var watermark = nowUtc.AddDays(-12).ToString("o");
        var oldShot = WritePicture("Desktop", "old-shot", nowUtc.AddDays(-10));
        var newShot = WritePicture("Desktop", "new-shot", nowUtc.AddHours(-1));
        File.WriteAllBytes(newShot, MakeValidPng(32, 32, 16));
        File.SetCreationTimeUtc(newShot, nowUtc.AddHours(-1));

        var settings = new MainWindow.CaptureSettings { Folder = Folder, KeepDays = 0 };
        var events = new System.Collections.Concurrent.ConcurrentQueue<(string Name, JsonNode? Data)>();
        var retained = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var capture = new HeadlessCaptureService(
            new SettingsService(),
            Thumbs,
            path => { DeletionGate.DeleteFile(path); return true; },
            settings);
        capture.Attach((name, data) =>
        {
            var payload = data is null ? null : JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(data, Camel));
            events.Enqueue((name, payload));
            if (name == "capture.libraryChanged" && payload?["reason"]?.GetValue<string>() == "retention")
                retained.TrySetResult();
        });

        var initialCount = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(capture.UnseenCount(watermark), Camel))!;
        Assert.Equal(2, initialCount["count"]!.GetValue<int>());

        capture.HandleAddonEvent("saved", new JsonObject { ["path"] = newShot, ["kind"] = "screenshot" });
        Assert.Contains(events, e => e.Name == "capture.saved");
        Assert.Contains(events, e => e.Name == "capture.libraryChanged" && e.Data?["reason"]?.GetValue<string>() == "saved");

        events.Clear();
        using var retentionSettings = System.Text.Json.JsonDocument.Parse("""{"keepDays":7}""");
        Assert.True(Ok(await capture.UpdateSettingsAsync(retentionSettings.RootElement)));
        await retained.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        Assert.False(File.Exists(oldShot));
        Assert.Contains(events, e => e.Name == "capture.libraryChanged" && e.Data?["reason"]?.GetValue<string>() == "retention");
        Assert.DoesNotContain(events, e => e.Name == "capture.saved");
        var afterRetention = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(capture.UnseenCount(watermark), Camel))!;
        Assert.Equal(1, afterRetention["count"]!.GetValue<int>());

        events.Clear();
        var editRes = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(
            capture.SaveEdit(CaptureLibrary.IdOf(newShot), null, Convert.ToBase64String(MakeValidPng(16, 16, 12))), Camel))!;
        Assert.True(editRes["ok"]!.GetValue<bool>());
        Assert.Contains(events, e => e.Name == "capture.libraryChanged" && e.Data?["reason"]?.GetValue<string>() == "edited");

        events.Clear();
        var delRes = JsonNode.Parse(System.Text.Json.JsonSerializer.Serialize(capture.Delete(CaptureLibrary.IdOf(newShot)), Camel))!;
        Assert.True(delRes["ok"]!.GetValue<bool>());
        Assert.Contains(events, e => e.Name == "capture.libraryChanged" && e.Data?["reason"]?.GetValue<string>() == "deleted");
        Assert.Equal("interrupted fixture download", File.ReadAllText(updaterPartial));
    }

    [Fact]
    public void SettingsFromBeforeLeaveTheCallOut()
    {
        var options = new JsonSerializerOptions { PropertyNamingPolicy = JsonNamingPolicy.CamelCase };
        var legacy = JsonSerializer.Deserialize<MainWindow.CaptureSettings>(
            """{"quality":50,"replayMode":"games","autoShrink":true}""", options);
        Assert.NotNull(legacy);
        Assert.False(legacy.CallVoices);
        Assert.False(new MainWindow.CaptureSettings().CallVoices);

        var optedIn = JsonSerializer.Serialize(new MainWindow.CaptureSettings { CallVoices = true }, options);
        Assert.True(JsonSerializer.Deserialize<MainWindow.CaptureSettings>(optedIn, options)!.CallVoices);
    }

    private CaptureLibrary Library(
        Func<string, bool>? recycle = null,
        Func<bool>? gameRunning = null,
        Func<string, string, CancellationToken, Task<bool>>? makeThumb = null,
        Action<ProcessStartInfo>? start = null) =>
        new(() => Folder, Thumbs, recycle ?? (_ => false), gameRunning ?? (() => false), makeThumb, start ?? (_ => { }), DeletionGate.DeleteFile);

    private static CaptureAddon ClipEngine() => new(() => Fake("""
        while ($line = [Console]::ReadLine()) {
            $r = $line | ConvertFrom-Json
            $p = $r.params
            $reply = @{ok=$false; skipped='unexpected'}
            if ($r.method -eq 'concat.facts') {
                $reply = @()
                foreach ($path in $p.paths) {
                    $sig = if ($path -like '*convert.mp4') { 'different' } else { 'same' }
                    $reply += @{ok=$true; signature=$sig; durationMs=3000; width=1921; height=1081; hdr=($path -like '*hdr.mp4')}
                }
            } elseif ($r.method -eq 'concat' -or $r.method -eq 'shrink') {
                $source = if ($p.input) { $p.input } else { $p.paths[0] }
                try {
                    $write = [IO.File]::OpenWrite($source)
                    $write.Dispose()
                    throw 'source not locked'
                } catch [IO.IOException] {
                    [Console]::WriteLine((ConvertTo-Json -Compress @{event='clip.progress'; data=@{job=$p.job;percent=37}}))
                    if ($p.job -eq 'wait') {
                        $waiting = $r.id
                        $method = $r.method
                        continue
                    } elseif ($p.job -in @('game','recording','closing')) {
                        $reply = @{ok=$false; skipped='cancelled'; reason=$p.job}
                    } elseif ($p.job -in @('quality-loss','not-smaller')) {
                        $reply = @{ok=$false; skipped=$p.job}
                    } elseif ($r.method -eq 'concat') {
                        if ($source -like '*old.mp4' -and $p.mode -eq $p.job -and $p.width -eq 1920 -and $p.height -eq 1080) {
                            [IO.File]::Copy($source,$p.output,$false)
                            $reply = @{ok=$true;path=$p.output}
                        }
                    } else {
                        $out = [IO.Path]::ChangeExtension($source,'shrink.mp4')
                        $bytes = [IO.File]::ReadAllBytes($source)
                        $file = [IO.File]::Open($out,'CreateNew')
                        $file.Write($bytes,0,$bytes.Length-100)
                        $file.Dispose()
                        $reply = @{ok=$true;output=$out;outputBytes=$bytes.Length-100;ssim=@{mean=0.99;lowest=0.98;frames=24}}
                    }
                }
            } elseif ($r.method -eq "$method.cancel" -and $p.job -eq 'wait') {
                [Console]::WriteLine((ConvertTo-Json -Compress @{id=$waiting;result=@{ok=$false;skipped='cancelled'}}))
                $reply = $true
            }
            [Console]::WriteLine((ConvertTo-Json -Depth 5 -Compress @{id=$r.id;result=$reply}))
        }
        """));

    [Theory]
    [InlineData("fast", "copy")]
    [InlineData("convert", "reencode")]
    public async Task ReelInspectsLibraryIdsAndJoinsLockedClipsOldestFirst(string name, string mode)
    {
        var first = WriteClip("One", "old", 3000, DateTime.UtcNow.AddHours(-1));
        var second = WriteClip("Two", name, 3000, DateTime.UtcNow);
        var original = File.ReadAllBytes(first);
        var ids = JsonSerializer.SerializeToElement(new { ids = new[] { CaptureLibrary.IdOf(second), CaptureLibrary.IdOf(first) } });
        using var service = new HeadlessCaptureService(new SettingsService(), Thumbs,
            initialSettings: new MainWindow.CaptureSettings { Folder = Folder }, addon: ClipEngine());
        var results = new HashSet<string>();
        for (var i = 0; i < 2; i++)
        {
            var info = await service.ReelInfoAsync(ids, Ct);
            Assert.True(info.Ok, info.Message);
            Assert.Equal(6000, info.DurationMs);
            Assert.Equal(mode == "reencode", info.Convert);
            var joined = await service.MakeReelAsync(info.Token, mode, Ct);
            Assert.True(joined.Ok, joined.Message);
            Assert.StartsWith("One\\Reel ", joined.Item!.RelPath);
            Assert.True(results.Add(joined.Item.Id));
        }
        Assert.Equal(original, File.ReadAllBytes(first));
        Assert.Equal(original, File.ReadAllBytes(second));
        var stale = await service.ReelInfoAsync(ids, Ct);
        File.SetLastWriteTimeUtc(second, DateTime.UtcNow.AddDays(-1));
        Assert.False((await service.MakeReelAsync(stale.Token, mode, Ct)).Ok);
    }

    [Fact]
    public async Task ReelRefusesPathsPicturesDuplicatesAndMatchingHdrBeforeJoining()
    {
        var path = WriteClip("One", "old", 3000, DateTime.UtcNow);
        var id = CaptureLibrary.IdOf(path);
        var shot = CaptureLibrary.IdOf(WritePicture("One", "shot", DateTime.UtcNow));
        var hdr = CaptureLibrary.IdOf(WriteClip("One", "hdr", 3000, DateTime.UtcNow));
        using var service = new HeadlessCaptureService(new SettingsService(), Thumbs,
            initialSettings: new MainWindow.CaptureSettings { Folder = Folder }, addon: ClipEngine());
        foreach (string[] ids in new string[][] { [id], [id, path], [id, shot], [id, id], Enumerable.Repeat(id, 51).ToArray() })
            Assert.False((await service.ReelInfoAsync(JsonSerializer.SerializeToElement(new { ids }), Ct)).Ok);
        var refusal = await service.ReelInfoAsync(JsonSerializer.SerializeToElement(new { ids = new[] { id, hdr } }), Ct);
        Assert.False(refusal.Ok);
        Assert.Contains("HDR", refusal.Message);
        Assert.False((await service.ShrinkAsync(shot, "test", Ct)).Ok);
        Assert.False((await service.ShrinkAsync(path, "test", Ct)).Ok);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task ARunningClipBlocksEveryOtherJobAndCancelWaitsForTheEngine(bool reel)
    {
        var id = CaptureLibrary.IdOf(WriteClip("One", "old", 3000, DateTime.UtcNow.AddHours(-1)));
        var next = CaptureLibrary.IdOf(WriteClip("One", "next", 3000, DateTime.UtcNow));
        var ids = JsonSerializer.SerializeToElement(new { ids = new[] { id, next } });
        using var service = new HeadlessCaptureService(new SettingsService(), Thumbs,
            initialSettings: new MainWindow.CaptureSettings { Folder = Folder }, addon: ClipEngine());
        var info = await service.ReelInfoAsync(ids, Ct);
        var progress = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        service.Attach((name, args) =>
        {
            if (name == "capture.clipProgress" && JsonSerializer.SerializeToElement(args).GetProperty("percent").GetInt32() == 37)
                progress.TrySetResult();
        });
        var pending = reel ? service.MakeReelAsync(info.Token, "wait", Ct) : service.ShrinkAsync(id, "wait", Ct);
        await progress.Task.WaitAsync(TimeSpan.FromSeconds(10), Ct);
        Assert.False((await service.CancelClipAsync("stale", Ct)).Ok);
        const string busy = "Another clip is being prepared.";
        Assert.Equal(busy, (await service.TrimAsync(id, null, Ct)).Message);
        Assert.Equal(busy, (await service.TrimAsync(id, new CaptureCut("s", 1, 2, "vertical"), Ct)).Message);
        Assert.Equal(busy, (await service.ReelInfoAsync(ids, Ct)).Message);
        Assert.Equal(busy, (await service.ShrinkAsync(id, "second", Ct)).Message);
        Assert.True((await service.CancelClipAsync("wait", Ct)).Ok);
        Assert.Contains("cancelled", (await pending.WaitAsync(TimeSpan.FromSeconds(10), Ct)).Message);
        Assert.False(service.IsCaptureBusy);
        Assert.Equal(2, Directory.GetFiles(Path.Combine(Folder, "One")).Length);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task ReplaceRejectsChangesToEitherFileAfterShrink(bool originalChanged)
    {
        var path = WriteClip("One", "old", 3000, DateTime.UtcNow.AddDays(-2));
        using (var append = File.Open(path, FileMode.Append)) append.Write(new byte[100]);
        var original = File.ReadAllBytes(path);
        using var service = new HeadlessCaptureService(new SettingsService(), Thumbs,
            _ => throw new InvalidOperationException("Unexpected recycle"), new MainWindow.CaptureSettings { Folder = Folder }, ClipEngine());
        var result = await service.ShrinkAsync(CaptureLibrary.IdOf(path), "ok", Ct);
        Assert.True(result.Ok, result.Message);
        var output = Path.Combine(Folder, result.Item!.RelPath);
        File.SetLastWriteTimeUtc(originalChanged ? path : output, DateTime.UtcNow.AddDays(-1));
        Assert.Contains("changed", (await service.ReplaceShrinkAsync(result.Token)).Message);
        Assert.Equal(original, File.ReadAllBytes(path));
        Assert.Equal(original[..^100], File.ReadAllBytes(output));
    }

    [Fact]
    public async Task ShrinkKeepsBothUntilTheCheckedPairIsExplicitlyReplaced()
    {
        var path = WriteClip("One", "old", 3000, DateTime.UtcNow.AddDays(-2));
        var created = File.GetCreationTimeUtc(path);
        using (var append = File.Open(path, FileMode.Append)) append.Write(new byte[100]);
        var original = File.ReadAllBytes(path);
        var id = CaptureLibrary.IdOf(path);
        var bin = Path.Combine(_root, "recycled");
        using var service = new HeadlessCaptureService(new SettingsService(), Thumbs,
            p => { File.Move(p, bin); return true; }, new MainWindow.CaptureSettings { Folder = Folder }, ClipEngine());
        foreach (var (reason, words) in new[] { ("not-smaller", "No space saved"), ("quality-loss", "quality check"),
            ("game", "game started"), ("recording", "recording started"), ("closing", "closing") })
        {
            var refused = await service.ShrinkAsync(id, reason, Ct);
            Assert.False(refused.Ok);
            Assert.Contains(words, refused.Message);
            Assert.Equal(original, File.ReadAllBytes(path));
        }
        var saved = await service.ShrinkAsync(id, "ok", Ct);
        Assert.True(saved.Ok, saved.Message);
        Assert.Equal(original.Length, saved.BeforeBytes);
        Assert.Equal(original.Length - 100, saved.Item!.SizeBytes);
        Assert.False(File.Exists(bin));
        Assert.Equal(original, File.ReadAllBytes(path));
        Assert.False((await service.ShrinkAsync(id, "again", Ct)).Ok);
        Assert.False((await service.ReplaceShrinkAsync("wrong")).Ok);
        var result = await service.ReplaceShrinkAsync(saved.Token);
        Assert.True(result.Ok, result.Message);
        Assert.Equal(original, File.ReadAllBytes(bin));
        Assert.Equal(created, File.GetCreationTimeUtc(path));
        Assert.Equal(original[..^100], File.ReadAllBytes(path));
        Assert.False((await service.ReplaceShrinkAsync(saved.Token)).Ok);
    }

    private string WriteClip(string game, string name, int ms, DateTime createdUtc)
    {
        var path = Path.Combine(Folder, game, name + ".mp4");
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllBytes(path, Mp4(ms, version: 0));
        File.SetCreationTimeUtc(path, createdUtc);
        return path;
    }

    private string WritePicture(string game, string name, DateTime createdUtc)
    {
        var path = Path.Combine(Folder, game, name + ".png");
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllBytes(path, [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
        File.SetCreationTimeUtc(path, createdUtc);
        return path;
    }

    private static byte[] MakeValidPng(int width, int height, int idatBytes)
    {
        using var ms = new MemoryStream();
        ms.Write([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
        void WriteChunk(string type, byte[] data)
        {
            Span<byte> len = stackalloc byte[4];
            BinaryPrimitives.WriteUInt32BigEndian(len, (uint)data.Length);
            var typeBytes = Encoding.ASCII.GetBytes(type);
            ms.Write(len);
            ms.Write(typeBytes);
            ms.Write(data);
            var crc = 0xFFFFFFFFu;
            foreach (var b in typeBytes) crc = UpdateCrcByte(crc, b);
            foreach (var b in data) crc = UpdateCrcByte(crc, b);
            Span<byte> crcBuf = stackalloc byte[4];
            BinaryPrimitives.WriteUInt32BigEndian(crcBuf, crc ^ 0xFFFFFFFFu);
            ms.Write(crcBuf);
        }
        var ihdr = new byte[13];
        BinaryPrimitives.WriteUInt32BigEndian(ihdr.AsSpan(0), (uint)width);
        BinaryPrimitives.WriteUInt32BigEndian(ihdr.AsSpan(4), (uint)height);
        ihdr[8] = 8;
        ihdr[9] = 6;
        WriteChunk("IHDR", ihdr);
        var idat = new byte[idatBytes];
        for (var i = 0; i < idat.Length; i++) idat[i] = (byte)(i * 31 + 7);
        WriteChunk("IDAT", idat);
        WriteChunk("IEND", []);
        return ms.ToArray();
    }

    private static uint UpdateCrcByte(uint crc, byte b)
    {
        crc ^= b;
        for (var k = 0; k < 8; k++)
            crc = (crc & 1) != 0 ? 0xEDB88320u ^ (crc >> 1) : crc >> 1;
        return crc;
    }

    private static byte[] Mp4(int ms, int version)
    {
        using var file = new MemoryStream();
        void Box(string type, byte[] body)
        {
            Span<byte> size = stackalloc byte[4];
            BinaryPrimitives.WriteUInt32BigEndian(size, (uint)(8 + body.Length));
            file.Write(size);
            file.Write(Encoding.ASCII.GetBytes(type));
            file.Write(body);
        }
        Box("ftyp", Encoding.ASCII.GetBytes("isom\0\0\0\0isom"));
        Box("mdat", new byte[24]);
        var mvhd = new byte[version == 1 ? 112 : 100];
        mvhd[0] = (byte)version;
        if (version == 1)
        {
            BinaryPrimitives.WriteUInt32BigEndian(mvhd.AsSpan(20), 1000);
            BinaryPrimitives.WriteUInt64BigEndian(mvhd.AsSpan(24), (ulong)ms);
        }
        else
        {
            BinaryPrimitives.WriteUInt32BigEndian(mvhd.AsSpan(12), 1000);
            BinaryPrimitives.WriteUInt32BigEndian(mvhd.AsSpan(16), (uint)ms);
        }
        using var moov = new MemoryStream();
        Span<byte> inner = stackalloc byte[4];
        BinaryPrimitives.WriteUInt32BigEndian(inner, (uint)(8 + mvhd.Length));
        moov.Write(inner);
        moov.Write(Encoding.ASCII.GetBytes("mvhd"));
        moov.Write(mvhd);
        Box("moov", moov.ToArray());
        return file.ToArray();
    }

    private const string Replies = """
        while ($line = [Console]::ReadLine()) {
            $request = ConvertFrom-Json $line
            if ($request.method -eq 'shutdown') { break }
            $errors = @{
                off = 'Instant replay is off'
                nogame = 'It runs while a game is open'
                empty = 'Nothing to save yet'
                full = "The captures folder can't be written."
                nowindow = 'Recording could not start'
                noencoder = 'Capture could not start: no hardware video encoder'
            }
            if ($errors.ContainsKey($request.method)) {
                [Console]::WriteLine((ConvertTo-Json -Compress @{id=$request.id; error=$errors[$request.method]}))
            } else {
                [Console]::WriteLine((ConvertTo-Json -Compress @{id=$request.id; result=@{buffering=$true; recording=$false}}))
            }
        }
        """;

    private static ProcessStartInfo Fake(string script)
    {
        var path = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System),
            "WindowsPowerShell", "v1.0", "powershell.exe");
        var ready = """[Console]::WriteLine('{"event":"ready","data":{"microphoneOff":true}}')""" + Environment.NewLine;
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
