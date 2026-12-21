using ExoLauncher.Adapters;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class SteamWritePassTests : IDisposable
{
    private readonly string _root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
    private readonly IDisposable _journal;
    private readonly string _config;
    private readonly string _shortcuts;
    private const string Local = "\"UserLocalConfigStore\"\n{\n\t\"apps\"\n\t{\n\t\t\"10\"\n\t\t{\n\t\t\t\"OverlayAppEnable\"\t\t\"0\"\n\t\t}\n\t}\n}\n";
    private static readonly SteamShortcuts.Wanted Game = new("local:one", "One", @"D:\Games\One.exe", @"D:\Games", "");
    private SteamAccountSettings _saved = new() { ThroughSteam = [Game.GameId], SteamOverlay = { ["10"] = "on=?" } };
    private Dictionary<string, string> _prior = [];
    private bool _pending;
    private bool _active = true;
    private bool _running;
    private Action<SteamAccountSettings>? _saving;
    private SteamShortcuts.Wanted _target = Game;
    private bool _missingGame;
    private bool _missingExe;
    private bool _missingMetadata;
    private bool _nativeAbsent;
    private bool _offline;
    private string? _rule = "2";

    public SteamWritePassTests()
    {
        var dir = Directory.CreateDirectory(Path.Combine(_root, "userdata", "111", "config")).FullName;
        _config = Path.Combine(dir, "localconfig.vdf");
        _shortcuts = Path.Combine(dir, "shortcuts.vdf");
        File.WriteAllText(_config, Local);
        _journal = Keep.ForcePathForTest(Path.Combine(_root, "keep.json"));
    }

    public void Dispose()
    {
        _journal.Dispose();
        DeletionGate.DeleteDirectory(_root, recursive: true);
    }

    private WebHostBridge.PropertyChange Run(bool shortcut = true)
    {
        var account = new SteamAccountWriter(_saved, profile =>
        {
            _saving?.Invoke(profile);
            _saved = SettingsService.CopySteamAccount(profile);
        });
        var pass = new WebHostBridge.SteamFilePass(_root, _config, account, _prior, next => _prior = next,
            _nativeAbsent ? new Dictionary<string, bool>() : new Dictionary<string, bool> { ["10"] = false },
            _missingMetadata ? new Dictionary<string, string?>() : new Dictionary<string, string?> { ["10"] = _rule },
            profile => WebHostBridge.SelectShortcuts(profile,
                id => _missingGame || id != Game.GameId ? null : new GameEntry { Id = id, Title = "One", Installed = !_offline, Store = StoreKind.Local },
                _ => _missingExe ? null : _target), false,
            () => _active, () => _running, pending => _pending = pending, new Dictionary<string, string>());
        return WebHostBridge.ReconcileSteamFiles(pass, shortcut);
    }

    [Theory]
    [InlineData("steamOverlay", true)]
    [InlineData("steamOverlay", false)]
    [InlineData("throughSteam", true)]
    [InlineData("throughSteam", false)]
    public void ARebuildForAnotherAccountCannotAnswerTheOriginalChoice(string key, bool alsoPending)
    {
        var waiting = new WebHostBridge.PropertyChange("Waiting for this Steam account.", true) { SteamAccountId = "111" };
        var other = new WebHostBridge.PropertiesView
        {
            SteamAccountId = "222",
            ThroughSteam = key == "throughSteam" ? false : null,
            SteamOverlay = key == "steamOverlay" ? false : null,
            SteamOverlayNote = "unrelated warning",
            SteamPending = alsoPending,
            SteamPendingNote = alsoPending ? "another account's waiting note" : null,
            StoreProperties = "another account's settings",
        };
        var response = ExoBridgeProtocol.SerializeResponse("request", true, other.Reply(key, waiting), null);
        using var document = System.Text.Json.JsonDocument.Parse(response);
        var result = document.RootElement.GetProperty("result");
        Assert.True(result.GetProperty("ok").GetBoolean());
        Assert.True(result.GetProperty("pending").GetBoolean());
        Assert.Equal(waiting.Message, result.GetProperty("message").GetString());
        var properties = result.GetProperty("properties");
        Assert.True(properties.GetProperty("ok").GetBoolean());
        foreach (var field in new[] { "steamOverlay", "steamOverlayNote", "throughSteam", "steamPendingNote", "steamPendingValue", "storeProperties", "steamAccountId" })
            Assert.False(properties.TryGetProperty(field, out _), field);
        Assert.DoesNotContain("111", response, StringComparison.Ordinal);
        Assert.DoesNotContain("222", response, StringComparison.Ordinal);
    }

    [Fact]
    public void ReversingAnUnwrittenChoiceSettlesWithoutWaitingForSteam()
    {
        _running = true;
        Assert.True(Run().Pending);
        Assert.True(WebHostBridge.ShortcutPending(_saved, Game.GameId));
        _saved = _saved with { ThroughSteam = [] };
        var pass = Run();
        Assert.True(pass.Pending);
        var reply = pass.ForSteamChoice(WebHostBridge.ShortcutPending(_saved, Game.GameId), null);
        Assert.False(reply.Pending);
        Assert.Null(reply.Message);
        Assert.False(File.Exists(_shortcuts));
        Assert.Equal(pass, pass.ForSteamChoice(null, null));
    }

    [Fact]
    public void ADeferredGameCannotKeepAnotherGamesChoiceWaiting()
    {
        _saved = _saved with { ThroughSteam = [Game.GameId, "other"] };
        var pass = Run();
        Assert.True(pass.Pending);
        Assert.True(_pending);
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, Game, out _));
        Assert.False(pass.ForSteamChoice(WebHostBridge.ShortcutPending(_saved, Game.GameId), null).Pending);
        var other = pass.ForSteamChoice(WebHostBridge.ShortcutPending(_saved, "other"), "Waiting.");
        Assert.True(other.Pending);
        Assert.Equal("Waiting.", other.Message);
    }

    [Fact]
    public void OnlySettledSteamChoicesNotifyTheirGamePages()
    {
        _saved = _saved with { ThroughSteam = [Game.GameId, "other"] };
        var initial = _saved;
        _running = true;
        Assert.True(Run().Pending);
        Assert.Empty(WebHostBridge.SettledSteamProperties(initial, _saved));
        _running = false;
        Assert.True(Run().Pending);
        var complete = WebHostBridge.SettledSteamProperties(initial, _saved);
        Assert.Equal(new[] { Game.GameId, "steam:10" }, complete.Order(StringComparer.Ordinal));
        var saved = _saved;
        Run();
        Assert.Empty(WebHostBridge.SettledSteamProperties(saved, _saved));
        _saved = _saved with { ThroughSteam = ["other"] };
        var removing = _saved;
        Run();
        Assert.Equal([Game.GameId], WebHostBridge.SettledSteamProperties(removing, _saved));
    }

    [Fact]
    public void AWaitingOffChoiceStaysVisibleUntilItsShortcutIsGone()
    {
        Assert.True(WebHostBridge.ShortcutPending(_saved, Game.GameId));
        Assert.False(Run().Pending);
        Assert.False(WebHostBridge.ShortcutPending(_saved, Game.GameId));
        _saved = _saved with { ThroughSteam = [] };
        _running = true;
        Assert.True(Run().Pending);
        Assert.True(WebHostBridge.ShortcutPending(_saved, Game.GameId));
        Assert.False(WebHostBridge.ShortcutPending(_saved, "other"));
        _running = false;
        Assert.False(Run().Pending);
        Assert.False(WebHostBridge.ShortcutPending(_saved, Game.GameId));
        Assert.Empty(_saved.SteamShortcuts);
    }

    [Fact]
    public void AnOfflineDriveIsNotAnUninstall()
    {
        Assert.False(Run().Pending);
        var bytes = File.ReadAllBytes(_shortcuts);
        _offline = true;
        Assert.True(Run().Pending);
        Assert.True(_pending);
        Assert.Equal(bytes, File.ReadAllBytes(_shortcuts));
        Assert.Single(_saved.SteamShortcuts);
        _saved = _saved with { RemovedShortcuts = [Game.GameId] };
        Assert.False(Run().Pending);
        Assert.Empty(_saved.SteamShortcuts);
        Assert.Empty(SteamShortcuts.Read(File.ReadAllBytes(_shortcuts))[0].Entries!);
        Assert.Equal([Game.GameId], _saved.ThroughSteam);
        _offline = false;
        Assert.False(Run().Pending);
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, Game, out _));
        Assert.Empty(_saved.RemovedShortcuts);
    }

    [Theory]
    [InlineData("\"1\" \"D:\\\\SteamLibrary\"")]
    [InlineData("\"0\" { \"path\" \"D:\\\\SteamLibrary\" }")]
    [InlineData("\"1\" { \"path\" \"{root}\" \"Path\" \"D:\\\\SteamLibrary\" }")]
    [InlineData("\"1\" { \"path\" \"{root}\" }")]
    [InlineData("\"1\"")]
    [InlineData("\"1\" { \"path\" \"{root}\\\\offline\" }")]
    [InlineData("\"01\" { \"path\" \"{root}\" }")]
    [InlineData("\"1\" { \"path\" \"{root}\\\\\" }")]
    [InlineData("\"1\" { \"path\" \"{root}\\\\.\" }")]
    [InlineData("\"1\" { \"path\" \"{root}\\\\folder\\\\..\" }")]
    [InlineData("\"1\" { \"path\" \"{root}\\\\offline\" }", true)]
    [InlineData("\"apps\" { \"1\" { \"path\" \"{root}\\\\offline\" } }", true)]
    [InlineData("\"apps\" { \"1\" \"D:\\\\OfflineLibrary\" }", true)]
    [InlineData("\"apps\" { \"10\" \"-1\" }", true)]
    [InlineData("\"apps\" { \"1\" \"18446744073709551616\" }", true)]
    public void AnAmbiguousSteamLibraryIsNotProofOfRemoval(string extra, bool nested = false)
    {
        Assert.False(Run().Pending);
        _nativeAbsent = _missingMetadata = true;
        var dir = Directory.CreateDirectory(Path.Combine(_root, "steamapps")).FullName;
        var path = SteamPutBack.Escaped(_root);
        var item = extra.Replace("{root}", path);
        var folders = $"\"libraryfolders\" {{ \"0\" {{ \"path\" \"{path}\" {(nested ? item : "")} }} {(nested ? "" : item)} }}";
        File.WriteAllText(Path.Combine(dir, "libraryfolders.vdf"), folders);
        Assert.Null(SteamTransferScan.InstalledManifestIds(_root));
        var saved = File.ReadAllText(_config);
        Run();
        Assert.True(_pending);
        Assert.Equal(">2", _saved.SteamInput["10"]);
        Assert.Equal(saved, File.ReadAllText(_config));
    }

    [Fact]
    public void AJunctionCannotStandInForAnIndependentSteamLibrary()
    {
        Assert.False(Run().Pending);
        _nativeAbsent = _missingMetadata = true;
        var apps = Directory.CreateDirectory(Path.Combine(_root, "steamapps")).FullName;
        var copy = Directory.CreateDirectory(Path.Combine(_root, "other")).FullName;
        var link = Path.Combine(copy, "steamapps");
        using var junction = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("cmd.exe")
        {
            ArgumentList = { "/c", "mklink", "/J", link, apps },
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true,
        })!;
        junction.WaitForExit();
        Assert.Equal(0, junction.ExitCode);
        try
        {
            var inventory = $"\"libraryfolders\" {{ \"0\" {{ \"path\" \"{SteamPutBack.Escaped(_root)}\" }} \"1\" {{ \"path\" \"{SteamPutBack.Escaped(copy)}\" }} }}";
            File.WriteAllText(Path.Combine(apps, "libraryfolders.vdf"), inventory);
            Assert.Null(SteamTransferScan.InstalledManifestIds(_root));
            var before = File.ReadAllText(_config);
            Run();
            Assert.Equal(before, File.ReadAllText(_config));
            Assert.True(_pending);
            Assert.Equal(">2", _saved.SteamInput["10"]);
        }
        finally { DeletionGate.DeleteDirectory(link, recursive: false); }
    }

    [Fact]
    public void ReinstallAtTheSameLocationClearsRemovalBeforeAnotherDisconnect()
    {
        Assert.False(Run().Pending);
        var original = File.ReadAllBytes(_shortcuts);
        _saved = _saved with { RemovedShortcuts = [Game.GameId] };
        _offline = _running = true;
        Assert.True(Run().Pending);
        Assert.Single(_saved.RemovedShortcuts);
        _offline = _running = false;
        Assert.False(Run().Pending);
        Assert.Empty(_saved.RemovedShortcuts);
        _offline = true;
        Assert.True(Run().Pending);
        Assert.Single(_saved.SteamShortcuts);
        Assert.Equal(original, File.ReadAllBytes(_shortcuts));
    }

    [Fact]
    public void OnlyACompleteSteamLibraryCanProveAnAppIsGone()
    {
        Assert.False(Run().Pending);
        _missingMetadata = true;
        _nativeAbsent = true;
        var dir = Directory.CreateDirectory(Path.Combine(_root, "steamapps")).FullName;
        var folders = Path.Combine(dir, "libraryfolders.vdf");
        var manifest = Path.Combine(dir, "appmanifest_10.acf");
        var complete = $"\"libraryfolders\"\n{{\n\"0\"\n{{\n\"path\" \"{SteamPutBack.Escaped(_root)}\"\n}}\n}}\n";
        File.WriteAllText(folders, complete[..complete.LastIndexOf('}')]);
        Run();
        Assert.Equal(">2", _saved.SteamInput["10"]);
        File.WriteAllText(folders, complete.Insert(complete.IndexOf('}'), "\"apps\" { \"10\" \"1\" }\n"));
        Assert.Contains("10", SteamTransferScan.InstalledManifestIds(_root)!);
        Run();
        Assert.Equal(">2", _saved.SteamInput["10"]);
        File.WriteAllText(folders, complete);
        File.WriteAllText(manifest, "");
        Run();
        Assert.Equal(">2", _saved.SteamInput["10"]);
        DeletionGate.DeleteFile(manifest);
        Run();
        Assert.False(_saved.SteamInput.ContainsKey("10"));
        Assert.Null(SteamInputConfig.Read(SteamOverlayConfig.Apps(File.ReadAllText(_config)), "10"));
        Assert.False(_pending);
    }

    [Fact]
    public void AConflictingSignedInAccountNeverFallsBackToTheOnlyConfig()
    {
        Assert.Equal(_config, SteamPlaytime.TryGetLocalConfigPath(_root));
        Assert.Equal("111", SteamPlaytime.ResolveActiveAccountId(_root, null));
        Assert.Equal("111", SteamPlaytime.ResolveActiveAccountId(_root, "111"));
        Assert.Null(SteamPlaytime.ResolveActiveAccountId(_root, "222"));
        Assert.True(WebHostBridge.SignedInTo(_config, 111));
        Assert.False(WebHostBridge.SignedInTo(_config, 222));
        Assert.False(WebHostBridge.SignedInTo(_config, 0));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void IncompleteLibraryAndMissingExecutablesPreserveExistingShortcuts(bool missingGame)
    {
        Assert.False(Run().Pending);
        var bytes = File.ReadAllBytes(_shortcuts);
        var original = File.ReadAllText(_config);
        var saved = _saved.SteamShortcuts[Game.GameId];
        _missingGame = missingGame;
        _missingExe = !missingGame;
        Assert.True(Run().Pending);
        Assert.True(_pending);
        Assert.Equal(bytes, File.ReadAllBytes(_shortcuts));
        Assert.Equal(original, File.ReadAllText(_config));
        Assert.Equal(saved, _saved.SteamShortcuts[Game.GameId]);
        _missingGame = _missingExe = false;
        Assert.False(Run().Pending);
        Assert.False(_pending);
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, Game, out _));
    }

    [Fact]
    public void MissingAppInfoDoesNotReturnThePlayersControllerSettingUntilTheRuleIsKnown()
    {
        Assert.False(Run().Pending);
        var input = _saved.SteamInput["10"];
        _missingMetadata = true;
        Assert.False(Run().Pending);
        Assert.True(_pending);
        Assert.Equal(input, _saved.SteamInput["10"]);
        Assert.Equal("2", SteamInputConfig.Read(SteamOverlayConfig.Apps(File.ReadAllText(_config)), "10"));
        _missingMetadata = false;
        _rule = null;
        Assert.False(Run().Pending);
        Assert.False(_pending);
        Assert.False(_saved.SteamInput.ContainsKey("10"));
        Assert.Null(SteamInputConfig.Read(SteamOverlayConfig.Apps(File.ReadAllText(_config)), "10"));
    }

    [Theory]
    [InlineData(111, true)]
    [InlineData(222, false)]
    [InlineData(0, false)]
    public async Task ShortcutDispatchChecksTheSignedInAccountAfterWaitingForTheWriter(int atDispatch, bool allowed)
    {
        Assert.False(Run().Pending);
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, Game, out var kept));
        var ct = TestContext.Current.CancellationToken;
        using var writes = new WebHostBridge.SteamWrites();
        uint signedIn = 111;
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var writer = writes.RunAsync(ct, async token => { await release.Task.WaitAsync(token); return default; });
        var calls = new List<string>();
        var play = WebHostBridge.DispatchShortcutAsync(writes, _config, () => _saved, () => Game, () => signedIn,
            uri => { calls.Add(uri); return true; }, ct);
        Assert.False(play.IsCompleted);
        Assert.Empty(calls);
        signedIn = (uint)atDispatch;
        release.SetResult();
        await writer;
        var result = await play;
        if (allowed)
        {
            Assert.Equal(kept, result);
            Assert.Equal(FormattableString.Invariant($"steam://rungameid/{SteamShortcuts.GameId(kept.AppId)}"), Assert.Single(calls));
        }
        else
        {
            Assert.Null(result);
            Assert.Empty(calls);
        }
    }

    [Fact]
    public async Task AChangedTargetOrFailedHandoffDoesNotReportAStartedGame()
    {
        Assert.False(Run().Pending);
        using var writes = new WebHostBridge.SteamWrites();
        var calls = 0;
        Task<SteamShortcuts.Kept?> Dispatch(SteamShortcuts.Wanted game) =>
            WebHostBridge.DispatchShortcutAsync(writes, _config, () => _saved, () => game, () => 111,
                _ => { calls++; return false; }, TestContext.Current.CancellationToken);
        Assert.Null(await Dispatch(Game with { LaunchOptions = "--changed" }));
        Assert.Equal(0, calls);
        Assert.Null(await Dispatch(Game));
        Assert.Equal(1, calls);
    }

    [Theory]
    [InlineData("10 { OverlayAppEnable 0 overlayappenable 1 }")]
    [InlineData("10 { UseSteamControllerConfig 0 } 10 { UseSteamControllerConfig 2 }")]
    [InlineData("10 { OverlayAppEnable 9 }")]
    [InlineData("10 { UseSteamControllerConfig xyz }")]
    public void AnAmbiguousGameKeepsItsChoiceAndOriginalWhileOtherGamesSettle(string entries)
    {
        var text = "UserLocalConfigStore { apps { " + entries + " } }";
        File.WriteAllText(_config, text);
        _saved.SteamInput["10"] = "0>2";
        Assert.True(Run(shortcut: false).Pending);
        Assert.True(_pending);
        Assert.Equal("on=?", _saved.SteamOverlay["10"]);
        Assert.Equal("0>2", _saved.SteamInput["10"]);
        Assert.Empty(_prior);
        var back = File.ReadAllText(_config);
        Assert.Contains(entries, back, StringComparison.Ordinal);
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, Game, out var kept));
        var apps = SteamOverlayConfig.Apps(back);
        Assert.Equal("2", SteamInputConfig.Read(apps, kept.AppId.ToString()));
        Assert.Equal("0", SteamInputConfig.Read(apps, SteamInputConfig.DesktopLayout));
        File.WriteAllText(_config, back.Replace(entries, "10 { OverlayAppEnable 0 UseSteamControllerConfig 2 }"));
        Assert.False(Run().Pending);
        Assert.False(_pending);
        Assert.Equal("on=", _saved.SteamOverlay["10"]);
        Assert.Equal("0>2", _saved.SteamInput["10"]);
    }

    [Theory]
    [InlineData("UserLocalConfigStore { apps {} apps { 10 { OverlayAppEnable 0 } } }")]
    [InlineData("UserLocalConfigStore {} UserLocalConfigStore { apps { 10 { OverlayAppEnable 0 } } }")]
    [InlineData("UserLocalConfigStore { apps 1 }")]
    public void AnAmbiguousFileCannotAcknowledgeAChoiceOrChangeShortcutOwnership(string text)
    {
        File.WriteAllText(_config, text);
        var before = _saved;
        Assert.True(Run().Pending);
        Assert.True(_pending);
        Assert.Same(before, _saved);
        Assert.Empty(_prior);
        Assert.Equal(text, File.ReadAllText(_config));
        Assert.False(File.Exists(_shortcuts));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void AHealthyShortcutSettlesWhileAnotherInputEntryIsAmbiguous(bool existing)
    {
        var two = new SteamShortcuts.Wanted("gog:two", "Two", @"D:\Games\Two.exe", @"D:\Games", "");
        var proposed = SteamShortcuts.Plan(null, [Game], new Dictionary<string, SteamShortcuts.Kept>());
        var id = proposed.Record[Game.GameId].AppId.ToString();
        _saved.ThroughSteam.Add(two.GameId);
        if (existing)
        {
            File.WriteAllBytes(_shortcuts, proposed.File!);
            _saved.SteamShortcuts[Game.GameId] = id + ":" + proposed.Record[Game.GameId].Stamp;
            _saved.SteamInput[id] = "0>2";
        }
        var damaged = id + " { UseSteamControllerConfig 0 UseSteamControllerConfig 2 }";
        File.WriteAllText(_config, "UserLocalConfigStore { apps { " + damaged + " } }");
        var original = _saved.SteamShortcuts.GetValueOrDefault(Game.GameId);
        var updated = Game with { LaunchOptions = "--changed" };
        Assert.True(RunWithCopies().Pending);
        Assert.True(_pending);
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, two, out var healthy));
        Assert.Equal(original, _saved.SteamShortcuts.GetValueOrDefault(Game.GameId));
        Assert.Equal(existing ? "0>2" : null, _saved.SteamInput.GetValueOrDefault(id));
        Assert.False(WebHostBridge.ConfirmedShortcut(_saved, _config, updated, out _));
        Assert.Equal(existing, WebHostBridge.ConfirmedShortcut(_saved, _config, Game, out _));
        var text = File.ReadAllText(_config);
        Assert.Contains(damaged, text, StringComparison.Ordinal);
        Assert.Equal("2", SteamInputConfig.Read(SteamOverlayConfig.Apps(text), healthy.AppId.ToString()));
        File.WriteAllText(_config, text.Replace(damaged, id + " { UseSteamControllerConfig 2 }"));
        Assert.False(RunWithCopies().Pending);
        Assert.False(_pending);
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, two, out _));
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, updated, out _));

        WebHostBridge.PropertyChange RunWithCopies()
        {
            var account = new SteamAccountWriter(_saved, profile => _saved = SettingsService.CopySteamAccount(profile));
            return WebHostBridge.ReconcileSteamFiles(new WebHostBridge.SteamFilePass(
                _root, _config, account, _prior, next => _prior = next, new Dictionary<string, bool>(),
                new Dictionary<string, string?>(), _ => new([updated, two], []), false, () => true,
                () => false, pending => _pending = pending, new Dictionary<string, string>()), shortcutChange: true);
        }
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void PlayerChangesTakePriorityOverDeferringAnAmbiguousShortcutInput(bool deleted)
    {
        var two = new SteamShortcuts.Wanted("gog:two", "Two", @"D:\Games\Two.exe", @"D:\Games", "");
        var plan = SteamShortcuts.Plan(null, [Game], new Dictionary<string, SteamShortcuts.Kept>());
        var kept = plan.Record[Game.GameId];
        var id = kept.AppId.ToString();
        _saved.ThroughSteam.Add(two.GameId);
        _saved.SteamShortcuts[Game.GameId] = id + ":" + kept.Stamp;
        _saved.SteamInput[id] = "0>2";
        var player = Game with { LaunchOptions = "--player" };
        var edited = SteamShortcuts.Plan(plan.File, deleted ? [] : [player], plan.Record);
        File.WriteAllBytes(_shortcuts, edited.File!);
        var damaged = id + " { UseSteamControllerConfig 0 UseSteamControllerConfig 2 }";
        File.WriteAllText(_config, "UserLocalConfigStore { apps { " + damaged + " } }");
        var account = new SteamAccountWriter(_saved, profile => _saved = SettingsService.CopySteamAccount(profile));
        var pass = new WebHostBridge.SteamFilePass(_root, _config, account, _prior, next => _prior = next,
            new Dictionary<string, bool>(), new Dictionary<string, string?>(), _ => new([Game, two], []),
            false, () => true, () => false, pending => _pending = pending, new Dictionary<string, string>());
        Assert.True(WebHostBridge.ReconcileSteamFiles(pass, shortcutChange: true).Pending);
        Assert.True(_pending);
        Assert.DoesNotContain(Game.GameId, _saved.ThroughSteam);
        Assert.False(_saved.SteamShortcuts.ContainsKey(Game.GameId));
        Assert.Equal("0>2", _saved.SteamInput[id]);
        Assert.Contains(damaged, File.ReadAllText(_config), StringComparison.Ordinal);
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, two, out _));
        var file = File.ReadAllBytes(_shortcuts);
        if (!deleted) Assert.True(SteamShortcuts.MatchesTarget(file, edited.Record[Game.GameId], player));
        Assert.Equal(deleted ? 1 : 2, SteamShortcuts.Read(file).Single().Entries!.Count);
    }

    [Fact]
    public void AnAmbiguousShortcutInputWaitsWithoutBlockingTheSteamGame()
    {
        var planned = SteamShortcuts.Plan(null, [Game], new Dictionary<string, SteamShortcuts.Kept>());
        var app = planned.Record[Game.GameId].AppId.ToString();
        var damaged = $"{app} {{ UseSteamControllerConfig 0 UseSteamControllerConfig 2 }}";
        var text = "UserLocalConfigStore { apps { 10 { OverlayAppEnable 0 } " + damaged + " } }";
        File.WriteAllText(_config, text);
        Assert.True(Run().Pending);
        Assert.True(_pending);
        Assert.Empty(_saved.SteamShortcuts);
        Assert.False(File.Exists(_shortcuts));
        Assert.False(_saved.SteamInput.ContainsKey(app));
        Assert.Equal("on=", _saved.SteamOverlay["10"]);
        Assert.Equal("0", _prior["111/10"]);
        var back = File.ReadAllText(_config);
        Assert.Contains(damaged, back, StringComparison.Ordinal);
        Assert.True(SteamOverlayConfig.Read(SteamOverlayConfig.Apps(back), "10"));
        File.WriteAllText(_config, back.Replace(damaged, ""));
        Assert.False(Run().Pending);
        Assert.False(_pending);
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, Game, out _));
    }

    [Fact]
    public void AnUnmanagedGamesDamagedSettingsDoNotScheduleRetries()
    {
        const string damaged = "99 { UseSteamControllerConfig xyz } 99 {}";
        var text = "UserLocalConfigStore { apps { 10 { OverlayAppEnable 0 } " + damaged + " } }";
        File.WriteAllText(_config, text);
        Assert.False(Run().Pending);
        Assert.False(_pending);
        Assert.Equal("on=", _saved.SteamOverlay["10"]);
        var back = File.ReadAllText(_config);
        Assert.Contains(damaged, back, StringComparison.Ordinal);
        Assert.True(WebHostBridge.ResolveSteamOverlayState(null, back, "10").Shown);
        Assert.False(Run().Pending);
        Assert.Equal(back, File.ReadAllText(_config));
    }

    [Fact]
    public async Task AFaultStartingSteamReleasesTheWriterBeforeTheNextHandoff()
    {
        Assert.False(Run().Pending);
        using var writes = new WebHostBridge.SteamWrites();
        var ct = TestContext.Current.CancellationToken;
        Task<SteamShortcuts.Kept?> Dispatch(Func<string, bool> start) =>
            WebHostBridge.DispatchShortcutAsync(writes, _config, () => _saved, () => Game, () => 111, start, ct);
        await Assert.ThrowsAsync<IOException>(() => Dispatch(_ => throw new IOException("fixture")));
        Assert.NotNull(await Dispatch(_ => true).WaitAsync(TimeSpan.FromSeconds(3), ct));
    }

    [Fact]
    public async Task PlayReconcilesChangedOptionsBeforeConsideringAColdStart()
    {
        Assert.False(Run().Pending);
        _target = Game with { LaunchOptions = "--changed" };
        var attempts = 0;
        Task Refresh()
        {
            attempts++;
            Assert.False(Run().Pending);
            return Task.CompletedTask;
        }
        Assert.False(await WebHostBridge.PrepareShortcutAsync(_saved, _config, _target, () => true, Refresh, () => _saved));
        Assert.Equal(0, attempts);
        Assert.True(await WebHostBridge.PrepareShortcutAsync(_saved, _config, _target, () => false, Refresh, () => _saved));
        Assert.True(await WebHostBridge.PrepareShortcutAsync(_saved, _config, _target, () => false, Refresh, () => _saved));
        Assert.Equal(1, attempts);
        Assert.False(WebHostBridge.ConfirmedShortcut(_saved, _config, Game, out _));
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, _target, out _));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void AutomaticOverlayWritesHaveOwnershipBeforePromotionAndRollBackRefusals(bool refuse)
    {
        _saved = new();
        _rule = null;
        var noInput = SteamInputConfig.Write(Local, new Dictionary<string, string> { [SteamInputConfig.DesktopLayout] = "0" });
        var original = SteamOverlayConfig.Write(noInput, new Dictionary<string, bool> { ["10"] = true });
        File.WriteAllText(_config, original);
        var staged = false;
        _saving = next =>
        {
            if (next.SteamOverlay.GetValueOrDefault("10") == "off?")
            {
                Assert.Equal(original, File.ReadAllText(_config));
                Assert.Equal("1", _prior["111/10"]);
                staged = true;
                _running = refuse;
            }
            if (next.SteamOverlay.GetValueOrDefault("10") == "off") throw new IOException("interrupted after rename");
        };
        if (refuse)
        {
            Assert.True(Run(shortcut: false).Pending);
            Assert.Empty(_saved.SteamOverlay);
            Assert.Empty(_prior);
            Assert.Equal(original, File.ReadAllText(_config));
        }
        else
        {
            Assert.Throws<IOException>(() => Run(shortcut: false));
            Assert.Equal("off?", _saved.SteamOverlay["10"]);
            Assert.Equal("1", _prior["111/10"]);
            Assert.False(SteamOverlayConfig.Read(SteamOverlayConfig.Apps(File.ReadAllText(_config)), "10"));
        }
        Assert.True(staged);
        _running = false;
        _saving = null;
        Assert.False(Run(shortcut: false).Pending);
        Assert.Equal("off", _saved.SteamOverlay["10"]);
        Assert.False(SteamOverlayConfig.Read(SteamOverlayConfig.Apps(File.ReadAllText(_config)), "10"));
    }

    [Fact]
    public void ARemovalAfterAnInterruptedSaveSurvivesRecoveryOfTheOlderShortcut()
    {
        _saving = next =>
        {
            if (_saved.PendingShortcuts is not null && next.PendingShortcuts is null) throw new IOException("settings locked");
        };
        Assert.True(Run().Pending);
        Assert.NotNull(_saved.PendingShortcuts);
        Assert.Single(SteamShortcuts.Read(File.ReadAllBytes(_shortcuts))[0].Entries!);
        _saving = null;
        _offline = true;
        _saved = _saved with { RemovedShortcuts = [Game.GameId] };
        Assert.False(Run().Pending);
        Assert.False(_pending);
        Assert.Null(_saved.PendingShortcuts);
        Assert.Single(_saved.RemovedShortcuts);
        Assert.Empty(_saved.SteamShortcuts);
        Assert.Empty(SteamShortcuts.Read(File.ReadAllBytes(_shortcuts))[0].Entries!);
    }

    [Fact]
    public void AFailedOwnershipSaveRecoversOnTheNextPass()
    {
        _saving = next =>
        {
            if (_saved.PendingShortcuts is not null && next.PendingShortcuts is null) throw new IOException("settings locked");
        };
        Assert.True(Run().Pending);
        Assert.True(_pending);
        Assert.NotNull(_saved.PendingShortcuts);
        Assert.Empty(_saved.SteamShortcuts);
        Assert.False(WebHostBridge.ConfirmedShortcut(_saved, _config, Game, out _));
        var bytes = File.ReadAllBytes(_shortcuts);
        Assert.Single(SteamShortcuts.Read(bytes)[0].Entries!);
        _saving = null;
        Assert.False(Run().Pending);
        Assert.False(_pending);
        Assert.Null(_saved.PendingShortcuts);
        Assert.Single(_saved.SteamShortcuts);
        Assert.Equal(bytes, File.ReadAllBytes(_shortcuts));
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, Game, out var kept));
        Assert.Equal("2", SteamInputConfig.Read(SteamOverlayConfig.Apps(File.ReadAllText(_config)), kept.AppId.ToString()));
        Assert.False(WebHostBridge.ConfirmedShortcut(_saved, _config, Game with { LaunchOptions = "--changed" }, out _));
    }

    [Fact]
    public void AnInterruptedUpdateNeverAuthorizesEitherTargetUntilConfirmed()
    {
        Assert.False(Run().Pending);
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, Game, out var original));
        _target = Game with { LaunchOptions = "--new" };
        _saving = next =>
        {
            if (_saved.PendingShortcuts is not null && next.PendingShortcuts is null) throw new IOException("settings locked");
        };
        Assert.True(Run().Pending);
        Assert.NotNull(_saved.PendingShortcuts);
        Assert.Single(_saved.SteamShortcuts);
        Assert.False(WebHostBridge.ConfirmedShortcut(_saved, _config, Game, out _));
        Assert.False(WebHostBridge.ConfirmedShortcut(_saved, _config, _target, out _));
        _saving = null;
        Assert.False(Run().Pending);
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, _target, out var current));
        Assert.Equal(original.AppId, current.AppId);
        Assert.NotEqual(original.Stamp, current.Stamp);
        Assert.Single(SteamShortcuts.Read(File.ReadAllBytes(_shortcuts))[0].Entries!);
    }

    [Fact]
    public void BrokenShortcutsWaitWithoutBlockingSteamGamesOrChangingShortcutInput()
    {
        const string id = "3000000001";
        _saved.SteamInput[id] = "0>2";
        _saved.SteamShortcuts[Game.GameId] = id + ":5";
        var text = SteamInputConfig.Write(Local, new Dictionary<string, string> { [id] = "2" });
        File.WriteAllText(_config, text);
        File.WriteAllBytes(_shortcuts, [0, 1]);
        var overlay = Run(shortcut: false);
        Assert.False(overlay.Pending);
        Assert.True(_pending);
        var apps = SteamOverlayConfig.Apps(File.ReadAllText(_config));
        Assert.True(SteamOverlayConfig.Read(apps, "10"));
        Assert.Equal("on=", _saved.SteamOverlay["10"]);
        Assert.Equal("0", _prior["111/10"]);
        Assert.Equal("2", SteamInputConfig.Read(apps, "10"));
        Assert.Equal("2", SteamInputConfig.Read(apps, id));
        Assert.Equal("0>2", _saved.SteamInput[id]);
        Assert.Equal(id + ":5", _saved.SteamShortcuts[Game.GameId]);
        var change = Run();
        Assert.True(change.Pending);
        Assert.Contains("shortcuts", change.Message);
        Assert.Equal(new byte[] { 0, 1 }, File.ReadAllBytes(_shortcuts));
        Assert.Equal([Game.GameId], _saved.ThroughSteam);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void StartingSteamOrSwitchingAccountsWhileSavingDefersTheWrite(bool open)
    {
        _saving = next =>
        {
            if (next.PendingShortcuts is null) return;
            if (open) _running = true;
            else _active = false;
        };
        Assert.True(Run().Pending);
        Assert.True(_pending);
        Assert.Empty(_saved.SteamShortcuts);
        Assert.Null(_saved.PendingShortcuts);
        Assert.Equal(Local, File.ReadAllText(_config));
        Assert.False(File.Exists(_shortcuts));
        Assert.Empty(_prior);
        _saving = null;
        _running = false;
        _active = true;
        Assert.False(Run().Pending);
        Assert.True(WebHostBridge.ConfirmedShortcut(_saved, _config, Game, out _));
        _saved = _saved with { ThroughSteam = [] };
        _running = true;
        Assert.True(Run().Pending);
        Assert.Single(_saved.SteamShortcuts);
        _running = false;
        Assert.False(Run().Pending);
        Assert.Empty(_saved.SteamShortcuts);
        Assert.Empty(SteamShortcuts.Read(File.ReadAllBytes(_shortcuts))[0].Entries!);
    }
}
