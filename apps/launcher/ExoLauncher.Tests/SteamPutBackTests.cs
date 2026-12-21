using System.Text.Json.Nodes;
using ExoLauncher.Adapters;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class SteamPutBackTests
{
    private const string Config =
        "\"UserLocalConfigStore\"\n{\n\t\"apps\"\n\t{\n" +
        "\t\t\"10\"\n\t\t{\n\t\t\t\"OverlayAppEnable\"\t\t\"0\"\n\t\t\t\"UseSteamControllerConfig\"\t\t\"2\"\n\t\t}\n" +
        "\t\t\"20\"\n\t\t{\n\t\t\t\"OverlayAppEnable\"\t\t\"1\"\n\t\t\t\"UseSteamControllerConfig\"\t\t\"1\"\n\t\t}\n" +
        "\t\t\"30\"\n\t\t{\n\t\t\t\"OverlayAppEnable\"\t\t\"0\"\n\t\t}\n" +
        "\t}\n}\n";

    private static JsonNode Settings() => JsonNode.Parse("""
        {
          "steamOverlay": { "10": "off", "20": "off!", "30": "off=" },
          "steamOverlayPrior": { "111/10": "1", "111/20": "", "111/30": "1", "222/10": "" },
          "steamInput": { "10": "0>2", "20": ">0" },
          "other": 1
        }
        """)!;

    [Fact]
    public void PutsBackWhatDiffersFromBeforeExoButNotAPropertiesChoice()
    {
        var records = SteamPutBack.Read(Settings());
        var (text, overlay, input) = SteamPutBack.Restored(Config, "111", input: true, records);
        var apps = SteamOverlayConfig.Apps(text);
        Assert.True(SteamOverlayConfig.Read(apps, "10"));
        Assert.Null(SteamOverlayConfig.Read(apps, "20"));
        Assert.False(SteamOverlayConfig.Read(apps, "30"));
        Assert.Equal("0", SteamInputConfig.Read(apps, "10"));
        Assert.Equal("1", SteamInputConfig.Read(apps, "20"));
        Assert.Equal(new[] { "111/10", "111/20" }, overlay);
        Assert.Equal(new[] { "10" }, input);
    }

    [Fact]
    public void AnotherAccountGetsOnlyItsOwnOverlayBackAndSteamInputWaitsForOneAccount()
    {
        var records = SteamPutBack.Read(Settings());
        var (text, overlay, input) = SteamPutBack.Restored(Config, "222", input: false, records);
        var apps = SteamOverlayConfig.Apps(text);
        Assert.Null(SteamOverlayConfig.Read(apps, "10"));
        Assert.Equal("2", SteamInputConfig.Read(apps, "10"));
        Assert.Equal(new[] { "222/10" }, overlay);
        Assert.Empty(input);
        Assert.Equal(Config.Replace("\t\t\t\"OverlayAppEnable\"\t\t\"0\"\n\t\t\t\"UseSteamControllerConfig\"\t\t\"2\"", "\t\t\t\"UseSteamControllerConfig\"\t\t\"2\""), text);
    }

    [Fact]
    public void ForgetsOnlyWhatWasSettled()
    {
        var settings = Settings();
        Assert.Equal(2, SteamPutBack.Forget(settings, ["111/10"], ["10"]));
        Assert.Equal("""{"111/20":"","111/30":"1","222/10":""}""", settings["steamOverlayPrior"]!.ToJsonString());
        Assert.Equal(3, settings["steamOverlay"]!.AsObject().Count);
        Assert.Equal(">0", (string?)settings["steamInput"]!["20"]);
        Assert.Single(settings["steamInput"]!.AsObject());
        SteamPutBack.Forget(settings, ["222/10", "111/20"], []);
        Assert.Equal("off=", (string?)settings["steamOverlay"]!["30"]);
        Assert.Single(settings["steamOverlay"]!.AsObject());
        Assert.Equal(1, (int)settings["other"]!);
    }

    [Fact]
    public void AJournaledSteamInputWriteIsPutBackWhetherItLandedOrNot()
    {
        var records = SteamPutBack.Read(JsonNode.Parse("""{"steamInput":{"10":"1>2?0","30":">2?"}}"""));
        var (text, _, input) = SteamPutBack.Restored(Config, "111", input: true, records);
        var apps = SteamOverlayConfig.Apps(text);
        Assert.Equal("1", SteamInputConfig.Read(apps, "10"));
        Assert.Null(SteamInputConfig.Read(apps, "30"));
        Assert.Equal(new[] { "10", "30" }, input);
    }

    [Theory]
    [InlineData("0>bad?", null)]
    [InlineData("0>2?bad", "2")]
    [InlineData("99>2", "2")]
    [InlineData("0>2?0?1", "2")]
    [InlineData("0>", null)]
    [InlineData("0>?", null)]
    [InlineData("0>1>2", "1")]
    public void AMalformedInputJournalCannotClaimEitherSideOfAWrite(string entry, string? current)
    {
        var text = "UserLocalConfigStore { apps { 10 { " +
            (current is null ? "" : "UseSteamControllerConfig " + current) + " } } }";
        var record = new Dictionary<string, string> { ["10"] = entry };
        var restored = SteamPutBack.Restored(text, "111", true, new([], [], record));
        Assert.Equal(text, restored.Text);
        Assert.Empty(restored.Input);
        var plan = SteamInputConfig.Plan(SteamOverlayConfig.Apps(text), new Dictionary<string, string?> { ["10"] = "0" },
            new Dictionary<string, string>(), record);
        Assert.Equal(entry, plan.Record["10"]);
        Assert.False(plan.Writes.ContainsKey("10"));
    }

    [Theory]
    [InlineData(">2?", "1")]
    [InlineData("1>2?1", null)]
    [InlineData("0>?2", "1")]
    [InlineData(">1?0", null)]
    public void AnInterruptedInputWriteDoesNotOwnAPlayersExplicitDefault(string entry, string? current)
    {
        var text = "UserLocalConfigStore { apps { 10 { " +
            (current is null ? "" : "UseSteamControllerConfig " + current) + " } } }";
        var record = new Dictionary<string, string> { ["10"] = entry };
        var restored = SteamPutBack.Restored(text, "111", true, new([], [], record));
        Assert.Equal(text, restored.Text);
        Assert.Empty(restored.Input);
        var plan = SteamInputConfig.Plan(SteamOverlayConfig.Apps(text), new Dictionary<string, string?> { ["10"] = "2" },
            new Dictionary<string, string>(), record);
        Assert.Equal(SteamInputConfig.Players, plan.Record["10"]);
        Assert.False(plan.Writes.ContainsKey("10"));
    }

    [Theory]
    [InlineData("Other {}")]
    [InlineData("UserLocalConfigStore {}")]
    [InlineData("UserRoamingConfigStore 1")]
    [InlineData("UserRoamingConfigStore {} userroamingconfigstore {}")]
    public void QuietRecoveryWaitsForTheRightFileBeforeForgettingOriginals(string replacement)
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var dir = Directory.CreateDirectory(Path.Combine(root, "userdata", "111", "7", "remote")).FullName;
        var path = Path.Combine(dir, "sharedconfig.vdf");
        using var journal = Keep.ForcePathForTest(Path.Combine(root, "keep.json"));
        try
        {
            const string target = "shared|UserRoamingConfigStore|DisableAllToasts";
            Assert.True(Keep.Update(doc => doc.Stores["steam/111"] = new Keep.KeepStore
            {
                Held = { [target] = new Keep.KeepHeld
                {
                    File = "shared", Path = ["UserRoamingConfigStore"], Key = "DisableAllToasts", Raw = "0", Depth = 1,
                } },
            }));
            File.WriteAllText(path, replacement);
            Assert.Equal(0, StoreQuietPass.Run(root, false, () => true).Written);
            Assert.Equal(replacement, File.ReadAllText(path));
            Assert.Equal("0", Keep.Load()!.Stores["steam/111"].Held[target].Raw);
            Assert.Equal(1, StoreQuietPass.Pending(root, false));
            File.WriteAllText(path, "UserRoamingConfigStore { DisableAllToasts 1 }");
            Assert.Empty(StoreQuietPass.Run(root, false, () => true).NotTaken);
            Assert.Equal("UserRoamingConfigStore { DisableAllToasts \"0\" }", File.ReadAllText(path));
            Assert.Equal(0, StoreQuietPass.Pending(root, false));
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Theory]
    [InlineData("incomplete")]
    [InlineData("[]")]
    [InlineData("{\"bSounds_PlayMessage\":false,\"bSounds_PlayMessage\":true}")]
    public void DamagedFriendsSettingsRetainTheOriginalAcrossRetries(string damaged)
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var dir = Directory.CreateDirectory(Path.Combine(root, "userdata", "111", "7", "remote")).FullName;
        var path = Path.Combine(dir, "sharedconfig.vdf");
        using var journal = Keep.ForcePathForTest(Path.Combine(root, "keep.json"));
        try
        {
            const string target = "shared|UserRoamingConfigStore/Software/Valve/Steam/FriendsUI|FriendsUIJSON";
            string[] sections = ["UserRoamingConfigStore", "Software", "Valve", "Steam", "FriendsUI"];
            static string Shared(string json) => "UserRoamingConfigStore { Software { Valve { Steam { FriendsUI { FriendsUIJSON \"" +
                SteamPutBack.Escaped(json) + "\" } } } } }";
            var original = SteamPutBack.Escaped("""{"bSounds_PlayMessage":true}""");
            Assert.True(Keep.Update(doc => doc.Stores["steam/111"] = new Keep.KeepStore
            {
                Held = { [target] = new Keep.KeepHeld
                {
                    File = "shared", Path = sections, Key = "FriendsUIJSON", Raw = original, Depth = 5,
                } },
            }));
            File.WriteAllText(path, Shared(damaged));
            Assert.Contains("FriendsUIJSON", StoreQuietPass.Run(root, false, () => true).NotTaken);
            Assert.Equal(Shared(damaged), File.ReadAllText(path));
            Assert.Equal(original, Keep.Load()!.Stores["steam/111"].Held[target].Raw);
            File.WriteAllText(path, Shared("""{"bSounds_PlayMessage":false,"myPreference":42}"""));
            Assert.Empty(StoreQuietPass.Run(root, false, () => true).NotTaken);
            Assert.Equal(Shared("""{"bSounds_PlayMessage":true,"myPreference":42}"""), File.ReadAllText(path));
            Assert.Equal(0, StoreQuietPass.Pending(root, false));
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Fact]
    public void ACorruptFriendsOriginalNeverAuthorizesASecondWriteOrARelease()
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var dir = Directory.CreateDirectory(Path.Combine(root, "userdata", "111", "7", "remote")).FullName;
        var local = Directory.CreateDirectory(Path.Combine(root, "userdata", "111", "config")).FullName;
        var path = Path.Combine(dir, "sharedconfig.vdf");
        using var journal = Keep.ForcePathForTest(Path.Combine(root, "keep.json"));
        try
        {
            const string target = "shared|UserRoamingConfigStore/Software/Valve/Steam/FriendsUI|FriendsUIJSON";
            string[] sections = ["UserRoamingConfigStore", "Software", "Valve", "Steam", "FriendsUI"];
            var text = SteamOverlayConfig.SetValue(StoreQuiet.QuietShared("UserRoamingConfigStore {}"), sections,
                "FriendsUIJSON", SteamPutBack.Escaped("""{"bSounds_PlayMessage":true}"""));
            File.WriteAllText(Path.Combine(local, "localconfig.vdf"), StoreQuiet.QuietLocal(Config));
            File.WriteAllText(path, text);
            Assert.True(Keep.Update(doc => doc.Stores["steam/111"] = new Keep.KeepStore
            {
                Held = { [target] = new Keep.KeepHeld
                {
                    File = "shared", Path = sections, Key = "FriendsUIJSON", Raw = "{", Depth = 5,
                } },
            }));
            foreach (var wanted in new[] { true, false })
            {
                Assert.Contains("FriendsUIJSON", StoreQuietPass.Run(root, wanted, () => true).NotTaken);
                Assert.Equal(text, File.ReadAllText(path));
                Assert.Equal("{", Keep.Load()!.Stores["steam/111"].Held[target].Raw);
            }
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Fact]
    public void QuietChangesWaitForASafeWriteAndKeepTheirOriginalsUntilRestored()
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var dir = Directory.CreateDirectory(Path.Combine(root, "userdata", "111", "config")).FullName;
        var path = Path.Combine(dir, "localconfig.vdf");
        using var journal = Keep.ForcePathForTest(Path.Combine(root, "keep.json"));
        try
        {
            File.WriteAllText(path, Config);
            Assert.Equal(1, StoreQuietPass.Pending(root, true));
            var refused = StoreQuietPass.Run(root, true, () => false);
            Assert.Equal(0, refused.Written);
            Assert.NotEmpty(refused.NotTaken);
            Assert.Equal(Config, File.ReadAllText(path));
            var applied = StoreQuietPass.Run(root, true, () => true);
            Assert.Equal(1, applied.Written);
            Assert.Empty(applied.NotTaken);
            var quiet = File.ReadAllText(path);
            Assert.NotEqual(Config, quiet);
            Assert.Equal(0, StoreQuietPass.Pending(root, true));
            var waiting = StoreQuietPass.Run(root, false, () => false);
            Assert.Equal(0, waiting.Written);
            Assert.NotEmpty(waiting.NotTaken);
            Assert.Equal(quiet, File.ReadAllText(path));
            Assert.Equal(1, StoreQuietPass.Pending(root, false));
            var back = StoreQuietPass.Run(root, false, () => true);
            Assert.Equal(1, back.Written);
            Assert.Empty(back.NotTaken);
            Assert.Equal(0, StoreQuietPass.Pending(root, false));
            Assert.Equal(Config, File.ReadAllText(path));
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Fact]
    public void RefusedQuietChangesCannotResurfaceInTheJournalBackup()
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var path = Path.Combine(root, "keep.json");
        using var journal = Keep.ForcePathForTest(path);
        try
        {
            Assert.True(Keep.Update(doc => doc.Stores["original"] = new()));
            Assert.False(Keep.Update(doc => doc.Stores["refused"] = new(), () => false));
            File.WriteAllText(path, "{");
            Assert.Equal(["original"], Keep.Load()!.Stores.Keys);
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Fact]
    public void ARejectedSharedChangeNeverBecomesTheOriginal()
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var account = Directory.CreateDirectory(Path.Combine(root, "userdata", "111")).FullName;
        var config = Directory.CreateDirectory(Path.Combine(account, "config")).FullName;
        var remote = Directory.CreateDirectory(Path.Combine(account, "7", "remote")).FullName;
        var path = Path.Combine(remote, "sharedconfig.vdf");
        var journalPath = Path.Combine(root, "keep.json");
        using var journal = Keep.ForcePathForTest(journalPath);
        try
        {
            File.WriteAllText(Path.Combine(config, "localconfig.vdf"), Config);
            var before = "\"UserRoamingConfigStore\"\n{\n}\n";
            var external = "\"UserRoamingConfigStore\"\n{\n\t\"DisableAllToasts\"\t\t\"0\"\n}\n";
            File.WriteAllText(path, before);
            var rejected = StoreQuietPass.Run(root, true, () =>
            {
                File.WriteAllText(path, external);
                return true;
            });
            Assert.NotEmpty(rejected.NotTaken);
            Assert.Equal(external, File.ReadAllText(path));
            Assert.Empty(StoreQuietPass.Run(root, true, () => true).NotTaken);
            Assert.NotEqual(external, File.ReadAllText(path));
            using (File.Open(journalPath, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
            {
                Assert.Null(StoreQuietPass.Pending(root, false));
                Assert.False(ExoUninstall.QuietChangesPending(root));
                Assert.NotEmpty(StoreQuietPass.Run(root, false, () => true).NotTaken);
            }
            Assert.True(ExoUninstall.QuietChangesPending(root));
            Assert.Empty(StoreQuietPass.Run(root, false, () => true).NotTaken);
            Assert.Equal(external, File.ReadAllText(path));
            Assert.Equal(Config, File.ReadAllText(Path.Combine(config, "localconfig.vdf")));
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Fact]
    public void QuietChangesWaitForTheJournalAndNeverRepairATruncatedFile()
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var dir = Directory.CreateDirectory(Path.Combine(root, "userdata", "111", "config")).FullName;
        var path = Path.Combine(dir, "localconfig.vdf");
        var journalPath = Path.Combine(root, "keep.json");
        using var journal = Keep.ForcePathForTest(journalPath);
        try
        {
            var partial = Config[..Config.LastIndexOf('}')];
            File.WriteAllText(path, partial);
            Assert.Empty(StoreQuiet.SteamEdits(root));
            Assert.Equal(partial, File.ReadAllText(path));
            File.WriteAllText(path, Config);
            using var held = File.Open(journalPath, FileMode.CreateNew, FileAccess.ReadWrite, FileShare.None);
            var result = StoreQuietPass.Run(root, true, () => true);
            Assert.Equal(0, result.Written);
            Assert.NotEmpty(result.NotTaken);
            Assert.Equal(Config, File.ReadAllText(path));
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Fact]
    public void UninstallTakesOutOnlyTheShortcutsStillExos()
    {
        var root = Path.Combine(Path.GetTempPath(), "exo-putback-" + Guid.NewGuid().ToString("N"));
        var config = Path.Combine(root, "userdata", "111", "config");
        Directory.CreateDirectory(config);
        try
        {
            var hades = new SteamShortcuts.Wanted("gog:hades", "Hades", @"D:\GOG\Hades\Hades.exe", @"D:\GOG\Hades", "");
            var emu = new SteamShortcuts.Wanted("player", "Emulator", @"D:\Emu\emu.exe", @"D:\Emu", "");
            var (file, record, _) = SteamShortcuts.Plan(null, [hades, emu], new Dictionary<string, SteamShortcuts.Kept>());
            File.WriteAllBytes(Path.Combine(config, "shortcuts.vdf"), file!);
            var ours = record["gog:hades"];
            var settings = JsonNode.Parse($$"""{"steamShortcuts":{"gog:hades":"{{ours.AppId}}:{{ours.Stamp}}!"},"other":1}""")!;
            Assert.True(SteamPutBack.Pending(settings));
            var (written, settled) = SteamPutBack.TakeOutShortcuts(root, settings, () => true);
            Assert.Equal(1, written);
            Assert.True(settled);
            var left = SteamShortcuts.Read(File.ReadAllBytes(Path.Combine(config, "shortcuts.vdf")))[0].Entries!;
            Assert.Equal(record["player"].AppId, SteamShortcuts.IdOf(Assert.Single(left)));
            Assert.Null(settings["steamShortcuts"]);
            Assert.Equal(1, (int)settings["other"]!);

            Directory.CreateDirectory(Path.Combine(root, "userdata", "222", "config"));
            var again = JsonNode.Parse($$"""{"steamShortcuts":{"gog:hades":"{{ours.AppId}}:{{ours.Stamp}}"} }""")!;
            Assert.Equal((0, false), SteamPutBack.TakeOutShortcuts(root, again, () => true));
            Assert.NotNull(again["steamShortcuts"]);
        }
        finally
        {
            DeletionGate.DeleteDirectory(root, recursive: true);
        }
    }

    [Fact]
    public void EachSteamAccountGetsOnlyItsOwnShortcutsAndControllerSettingsRestored()
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        try
        {
            var game = new SteamShortcuts.Wanted("gog:one", "One", @"D:\Games\one.exe", @"D:\Games", "");
            var (file, record, _) = SteamShortcuts.Plan(null, [game], new Dictionary<string, SteamShortcuts.Kept>());
            var kept = record[game.GameId];
            var owned = $"{kept.AppId}:{kept.Stamp}";
            string Folder(string id) => Directory.CreateDirectory(Path.Combine(root, "userdata", id, "config")).FullName;
            var a = Folder("111");
            var b = Folder("222");
            foreach (var dir in new[] { a, b })
            {
                File.WriteAllText(Path.Combine(dir, "localconfig.vdf"), Config);
                File.WriteAllBytes(Path.Combine(dir, "shortcuts.vdf"), file!);
            }
            var settings = JsonNode.Parse("""
                {
                  "steamOverlayPrior":{"111/10":"1","222/10":"1"},
                  "steamAccounts":{
                    "111":{"steamInput":{"10":"0>2"},"steamOverlay":{"10":"off"}},
                    "222":{"steamInput":{"10":"1>2"},"steamOverlay":{"10":"off!"}}
                  },
                  "steamInput":{"10":"!"},
                  "steamShortcuts":{"legacy":"9:9"}
                }
                """)!;
            var first = settings["steamAccounts"]!["111"]!;
            first["pendingShortcuts"] = new JsonObject
            {
                ["before"] = "absent", ["after"] = SteamShortcutJournal.Stamp(file),
                ["record"] = new JsonObject { [game.GameId] = owned },
            };
            Assert.True(SteamPutBack.Pending(settings));
            Assert.Equal((0, false), SteamPutBack.TakeOutShortcuts(root, settings, () => false));
            Assert.Equal((0, 0), SteamPutBack.Run(root, settings, () => false));
            Assert.NotNull(first["pendingShortcuts"]);
            Assert.Equal((1, true), SteamPutBack.TakeOutShortcuts(root, settings, () => true));
            Assert.Null(first["pendingShortcuts"]);
            Assert.Empty(SteamShortcuts.Read(File.ReadAllBytes(Path.Combine(a, "shortcuts.vdf")))[0].Entries!);
            Assert.Equal(file, File.ReadAllBytes(Path.Combine(b, "shortcuts.vdf")));
            Assert.Equal(2, SteamPutBack.Run(root, settings, () => true).Written);
            var appsA = SteamOverlayConfig.Apps(File.ReadAllText(Path.Combine(a, "localconfig.vdf")));
            var appsB = SteamOverlayConfig.Apps(File.ReadAllText(Path.Combine(b, "localconfig.vdf")));
            Assert.True(SteamOverlayConfig.Read(appsA, "10"));
            Assert.False(SteamOverlayConfig.Read(appsB, "10"));
            Assert.Equal("0", SteamInputConfig.Read(appsA, "10"));
            Assert.Equal("1", SteamInputConfig.Read(appsB, "10"));
            Assert.Equal("!", (string?)settings["steamInput"]!["10"]);
            Assert.Equal("9:9", (string?)settings["steamShortcuts"]!["legacy"]);
            Assert.Null(first["steamInput"]!["10"]);
            Assert.Equal((0, 0), SteamPutBack.Run(root, settings, () => true));
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Fact]
    public void InvalidProfilesNeverFallBackToLegacyOwnership()
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var dir = Directory.CreateDirectory(Path.Combine(root, "userdata", "111", "config")).FullName;
        var path = Path.Combine(dir, "localconfig.vdf");
        try
        {
            File.WriteAllText(path, Config);
            var settings = JsonNode.Parse("""
                {"steamAccounts":17,"steamOverlay":{"10":"off"},"steamOverlayPrior":{"111/10":"1"},"steamShortcuts":{"one":"42:3"}}
                """)!;
            var original = settings.ToJsonString();
            Assert.Equal((0, 0), SteamPutBack.Run(root, settings, () => true));
            Assert.Equal((0, false), SteamPutBack.TakeOutShortcuts(root, settings, () => true));
            Assert.Equal(original, settings.ToJsonString());
            Assert.Equal(Config, File.ReadAllText(path));
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void ReplacedSteamFilesCannotSettleAfterTheLastGuard(bool hasFile)
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var dir = Directory.CreateDirectory(Path.Combine(root, "userdata", "111", "config")).FullName;
        var config = Path.Combine(dir, "localconfig.vdf");
        var path = Path.Combine(dir, "shortcuts.vdf");
        try
        {
            var target = new SteamShortcuts.Wanted("local:one", "One", "one.exe", "games", "");
            var (file, record, _) = SteamShortcuts.Plan(null, [target], new Dictionary<string, SteamShortcuts.Kept>());
            var owned = record[target.GameId];
            var settings = JsonNode.Parse("""
                {"steamOverlay":{"10":"off"},"steamOverlayPrior":{"111/10":"1"},"steamShortcuts":{}}
                """)!;
            settings["steamShortcuts"]![target.GameId] = $"{owned.AppId}:{owned.Stamp}";
            File.WriteAllText(config, Config);
            if (hasFile) File.WriteAllBytes(path, file!);
            var calls = 0;
            var cleaned = SteamPutBack.TakeOutShortcuts(root, settings, () =>
            {
                if (++calls == (hasFile ? 5 : 3)) File.WriteAllBytes(path, file!);
                return true;
            });
            Assert.False(cleaned.Settled);
            Assert.NotNull(settings["steamShortcuts"]);
            Assert.Equal(file, File.ReadAllBytes(path));
            calls = 0;
            var back = SteamPutBack.Run(root, settings, () =>
            {
                if (++calls == 5) File.WriteAllText(config, Config);
                return true;
            });
            Assert.Equal(0, back.Forgotten);
            Assert.Equal("1", (string?)settings["steamOverlayPrior"]!["111/10"]);
            Assert.Equal(Config, File.ReadAllText(config));
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Fact]
    public void MissingOrUnverifiedAccountProfilesCannotRestoreAPrior()
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        try
        {
            var settings = JsonNode.Parse("""
                {
                  "steamAccounts": {
                    "111": { "steamOverlay":{"10":"off?"} },
                    "222": 17,
                    "333": { "steamOverlay":{"10":"on"} }
                  },
                  "steamOverlayPrior":{"111/10":"1","222/10":"1","333/10":"1","444/10":"1"}
                }
                """)!;
            foreach (var id in new[] { "111", "222", "333", "444" })
            {
                var dir = Directory.CreateDirectory(Path.Combine(root, "userdata", id, "config"));
                File.WriteAllText(Path.Combine(dir.FullName, "localconfig.vdf"), Config);
            }
            Assert.Equal(1, SteamPutBack.Run(root, settings, () => true).Written);
            Assert.Equal(3, settings["steamOverlayPrior"]!.AsObject().Count);
            foreach (var id in new[] { "222", "333", "444" })
                Assert.Equal(Config, File.ReadAllText(Path.Combine(root, "userdata", id, "config", "localconfig.vdf")));
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Fact]
    public void APlayerEditDuringTheFinalConfigGuardSurvives()
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        try
        {
            var path = Path.Combine(root, "localconfig.vdf");
            File.WriteAllText(path, Config);
            var checks = 0;
            Assert.False(SteamOverlayConfig.TryWriteUnchanged(path, Config, Config + "\n", () =>
            {
                if (++checks == 2) File.WriteAllText(path, Config + "\n\n");
                return true;
            }));
            Assert.Equal(Config + "\n\n", File.ReadAllText(path));
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Theory]
    [InlineData(2)]
    [InlineData(3)]
    public void AChangedOrLockedShortcutFileRetainsOwnershipDuringUninstall(int editAt)
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var dir = Directory.CreateDirectory(Path.Combine(root, "userdata", "111", "config")).FullName;
        var path = Path.Combine(dir, "shortcuts.vdf");
        try
        {
            var target = new SteamShortcuts.Wanted("local:one", "One", "one.exe", "games", "");
            var (file, record, _) = SteamShortcuts.Plan(null, [target], new Dictionary<string, SteamShortcuts.Kept>());
            var owned = record[target.GameId];
            var settings = JsonNode.Parse("""{"steamAccounts":{"111":{"steamShortcuts":{}}}}""")!;
            var profile = settings["steamAccounts"]!["111"]!;
            profile["steamShortcuts"]![target.GameId] = $"{owned.AppId}:{owned.Stamp}";
            File.WriteAllBytes(path, file!);
            using (File.Open(path, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
                Assert.Equal((0, false), SteamPutBack.TakeOutShortcuts(root, settings, () => true));
            var calls = 0;
            var external = SteamShortcuts.Plan(null, [target with { LaunchOptions = "--player" }], new Dictionary<string, SteamShortcuts.Kept>()).File!;
            Assert.Equal((0, false), SteamPutBack.TakeOutShortcuts(root, settings, () =>
            {
                if (++calls == editAt) File.WriteAllBytes(path, external);
                return true;
            }));
            Assert.NotNull(profile["steamShortcuts"]);
            Assert.Equal(external, File.ReadAllBytes(path));
            Assert.Equal((0, true), SteamPutBack.TakeOutShortcuts(root, settings, () => true));
            Assert.Equal(external, File.ReadAllBytes(path));
            Assert.Null(profile["steamShortcuts"]);
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Fact]
    public void PendingOnlyWithSomethingRecorded()
    {
        Assert.True(SteamPutBack.Pending(Settings()));
        Assert.False(SteamPutBack.Pending(JsonNode.Parse("""{"steamInput":{"10":"!"}}""")));
        Assert.False(SteamPutBack.Pending(null));
    }

    [Theory]
    [InlineData("10 {} 10 { OverlayAppEnable 0 }")]
    [InlineData("10 { OverlayAppEnable 0 \"overlayappenable\" \"1\" }")]
    [InlineData("10 { UseSteamControllerConfig 2 UseSteamControllerConfig 0 }")]
    [InlineData("10 { overlayappenable { value 0 } }")]
    [InlineData("10 { OverlayAppEnable 0 \"OverlayApp\\Enable\" 1 }")]
    [InlineData("10 { OverlayAppEnable 0 } } APPS { 10 { UseSteamControllerConfig 2 }")]
    public void AmbiguousEntriesKeepTheOriginalFileAndRecoveryRecord(string sections)
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var dir = Directory.CreateDirectory(Path.Combine(root, "userdata", "111", "config")).FullName;
        var file = Path.Combine(dir, "localconfig.vdf");
        try
        {
            var settings = JsonNode.Parse("""
                {"steamOverlayPrior":{"111/10":""},"steamAccounts":{"111":{"steamOverlay":{"10":"off"},"steamInput":{"10":"0>2"}}}}
                """)!;
            var record = settings.ToJsonString();
            var text = "UserLocalConfigStore { apps { " + sections + " } }";
            File.WriteAllText(file, text);
            Assert.True(SteamPutBack.Complete(text));
            Assert.Equal((0, 0), SteamPutBack.Run(root, settings, () => true));
            Assert.Equal(text, File.ReadAllText(file));
            Assert.Equal(record, settings.ToJsonString());
            Assert.Null(WebHostBridge.ResolveSteamOverlayState(null, text, "10").Shown);
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Theory]
    [InlineData("10 {} 10 { OverlayAppEnable 0 }")]
    [InlineData("10 { OverlayAppEnable 0 OverlayAppEnable 1 }")]
    [InlineData("10 { UseSteamControllerConfig 4 }")]
    public void OneAmbiguousGameDoesNotPreventReturningAnotherGamesSettings(string damaged)
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var dir = Directory.CreateDirectory(Path.Combine(root, "userdata", "111", "config")).FullName;
        var file = Path.Combine(dir, "localconfig.vdf");
        try
        {
            const string valid = "20 { OverlayAppEnable 0 UseSteamControllerConfig 2 }";
            var text = "UserLocalConfigStore { apps { " + damaged + " " + valid + " } }";
            File.WriteAllText(file, text);
            var settings = JsonNode.Parse("""
                {"steamOverlayPrior":{"111/10":"","111/20":"1"},"steamAccounts":{"111":{
                    "steamOverlay":{"10":"off","20":"off"},"steamInput":{"10":"0>2","20":"1>2"}}}}
                """)!;
            Assert.Equal((1, 3), SteamPutBack.Run(root, settings, () => true));
            var back = File.ReadAllText(file);
            Assert.Equal(text.Replace(valid, "20 { OverlayAppEnable \"1\" UseSteamControllerConfig \"1\" }"), back);
            Assert.True(WebHostBridge.ResolveSteamOverlayState(null, back, "20").Shown);
            Assert.Null(WebHostBridge.ResolveSteamOverlayState(null, back, "10").Shown);
            Assert.Equal("""{"111/10":""}""", settings["steamOverlayPrior"]!.ToJsonString());
            var profile = settings["steamAccounts"]!["111"]!;
            Assert.Equal("""{"10":"off"}""", profile["steamOverlay"]!.ToJsonString());
            var retained = Assert.Single(profile["steamInput"]!.AsObject());
            Assert.Equal("10", retained.Key);
            Assert.Equal("0>2", retained.Value!.GetValue<string>());
            Assert.True(SteamPutBack.Pending(settings));
            Assert.Equal((0, 0), SteamPutBack.Run(root, settings, () => true));
            Assert.Equal(back, File.ReadAllText(file));
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Fact]
    public void UnrelatedRepeatedKeysDoNotPreventAnExactRestoration()
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var dir = Directory.CreateDirectory(Path.Combine(root, "userdata", "111", "config")).FullName;
        var file = Path.Combine(dir, "localconfig.vdf");
        try
        {
            const string text = "UserLocalConfigStore { apps { 10 { Flag 2 flag 7 OverlayAppEnable 0 UseSteamControllerConfig 2 } } }";
            var settings = JsonNode.Parse("""
                {"steamOverlayPrior":{"111/10":""},"steamAccounts":{"111":{"steamOverlay":{"10":"off"},"steamInput":{"10":"0>2"}}}}
                """)!;
            File.WriteAllText(file, text);
            Assert.Equal((1, 3), SteamPutBack.Run(root, settings, () => true));
            var back = File.ReadAllText(file);
            Assert.Equal(text.Replace("OverlayAppEnable 0", "").Replace("UseSteamControllerConfig 2", "UseSteamControllerConfig \"0\""), back);
            var apps = SteamOverlayConfig.Apps(back);
            Assert.Null(SteamOverlayConfig.Read(apps, "10"));
            Assert.Equal("0", SteamInputConfig.Read(apps, "10"));
            Assert.False(SteamPutBack.Pending(settings));
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Theory]
    [InlineData("DisableAllToasts 0 \"DisableAllToasts\" \"1\"")]
    [InlineData("\"DisableAllToasts\" \"1\" disablealltoasts 0")]
    [InlineData("DisableAllToasts 0 } UserRoamingConfigStore { DisableAllToasts 1")]
    public void AnOldAbsentJournalCannotRemoveAnAmbiguousBarePlayerSetting(string entries)
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var dir = Directory.CreateDirectory(Path.Combine(root, "userdata", "111", "7", "remote")).FullName;
        var file = Path.Combine(dir, "sharedconfig.vdf");
        var local = Directory.CreateDirectory(Path.Combine(root, "userdata", "111", "config")).FullName;
        using var journal = Keep.ForcePathForTest(Path.Combine(root, "keep.json"));
        try
        {
            const string target = "shared|UserRoamingConfigStore|DisableAllToasts";
            var text = "UserRoamingConfigStore { " + entries + " }";
            File.WriteAllText(file, text);
            File.WriteAllText(Path.Combine(local, "localconfig.vdf"), StoreQuiet.QuietLocal(Config));
            Assert.True(Keep.Update(doc => doc.Stores["steam/111"] = new Keep.KeepStore
            {
                Held = { [target] = new Keep.KeepHeld
                {
                    File = "shared", Path = ["UserRoamingConfigStore"], Key = "DisableAllToasts", Absent = true, Depth = 1,
                } },
            }));
            foreach (var wanted in new[] { true, false, false })
            {
                StoreQuietPass.Run(root, wanted, () => true);
                Assert.Equal(text, File.ReadAllText(file));
                Assert.True(Keep.Load()!.Stores["steam/111"].Held[target].Absent);
            }
            Assert.Equal(1, StoreQuietPass.Pending(root, false));
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Fact]
    public void RestoringASwitchDoesNotErasePlayerSettingsOnTheSameLine()
    {
        const string text =
            "\"UserLocalConfigStore\"\r\n{\r\n\t\"apps\"\r\n\t{\r\n\t\t\"10\"\r\n\t\t{\r\n" +
            "\t\t\t\"Cloud\" \"1\" \"OverlayAppEnable\" \"0\" \"Playtime\" \"99\" // keep this\r\n" +
            "\t\t}\r\n\t}\r\n}\r\n";
        var back = SteamPutBack.Restored(text, "222", input: false, SteamPutBack.Read(Settings())).Text;
        var apps = SteamOverlayConfig.Apps(back);
        Assert.Null(SteamOverlayConfig.Read(apps, "10"));
        Assert.Equal("99", apps.Section("10").Value("Playtime"));
        Assert.Equal("1", apps.Section("10").Value("Cloud"));
        Assert.Equal(text.Replace("\"OverlayAppEnable\" \"0\"", ""), back);
    }

    [Fact]
    public void ReturningQuietSettingsPreservesInlineSectionsAndAdjacentComments()
    {
        const string text = "\"root\" {\n\"one\" \"a\" \"audio\" { \"quiet\" \"1\" } \"two\" \"b\" // player\n}\n";
        var back = StoreQuietPass.Restored(text, [new Keep.KeepHeld
        {
            Path = ["root", "audio"], Key = "quiet", Absent = true, Depth = 1,
        }]);
        Assert.Equal(text.Replace("\"audio\" { \"quiet\" \"1\" }", ""), back);
        Assert.True(SteamPutBack.Complete(back));
        const string split = "\"root\" { \"first\" \"1\" \"quiet\" // note\n \"1\" \"next\" \"2\" }\n";
        var trimmed = SteamOverlayConfig.RemoveValue(split, ["root"], "quiet");
        Assert.Equal("\"root\" { \"first\" \"1\"  // note\n  \"next\" \"2\" }\n", trimmed);
        Assert.True(SteamPutBack.Complete(trimmed));
    }

    [Fact]
    public void CommentedSectionsAndBareScalarsAreUpdatedInPlace()
    {
        const string text = "\"UserLocalConfigStore\" // player\n{ apps { \"10\" { OverlayAppEnable 0 \"untouched\" \"音楽\" } } }";
        var next = SteamOverlayConfig.Write(text, new Dictionary<string, bool> { ["10"] = true });
        Assert.Equal(text.Replace("OverlayAppEnable 0", "OverlayAppEnable \"1\""), next);
        Assert.True(SteamOverlayConfig.Read(SteamOverlayConfig.Apps(next), "10"));
        Assert.Equal("0", SteamOverlayConfig.Probe(text, ["UserLocalConfigStore", "apps", "10"], "OverlayAppEnable").Raw);
    }

    [Theory]
    [InlineData("\"UserLocalConfigStore\" { \"orphan\" }")]
    [InlineData("\"UserLocalConfigStore\" { \"a\" \"b\" } \"truncated\"")]
    [InlineData("{{}}")]
    [InlineData("\"root\" { \"a\" \"b\" { } }")]
    [InlineData("\"root\" { \"ab\0cd\" \"1\" }")]
    public void BalancedBracesAreNotProofOfACompleteSettingsFile(string text)
    {
        Assert.False(SteamPutBack.Complete(text));
        Assert.False(WebHostBridge.SteamSettingsReady(text, out var reply));
        Assert.True(reply.Pending);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void GuardedWritesKeepTheUtf8PreambleAndNeverReplaceLossyText(bool preamble)
    {
        var root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
        var path = Path.Combine(root, "localconfig.vdf");
        try
        {
            var utf8 = new System.Text.UTF8Encoding(preamble, true);
            var next = Config + "// 音楽\n";
            File.WriteAllText(path, Config, utf8);
            Assert.True(SteamOverlayConfig.TryWriteUnchanged(path, Config, next, () => true));
            var encoded = utf8.GetPreamble().Concat(utf8.GetBytes(next)).ToArray();
            Assert.Equal(encoded, File.ReadAllBytes(path));
            var bad = encoded.Concat(new byte[] { (byte)'/', (byte)'/', 0xff }).ToArray();
            File.WriteAllBytes(path, bad);
            Assert.False(SteamOverlayConfig.TryWriteUnchanged(path, next + "//\ufffd", Config, () => true));
            Assert.Equal(bad, File.ReadAllBytes(path));
            File.WriteAllText(path, Config, System.Text.Encoding.Unicode);
            var wide = File.ReadAllBytes(path);
            Assert.False(SteamOverlayConfig.TryWriteUnchanged(path, Config, next, () => true));
            Assert.Equal(wide, File.ReadAllBytes(path));
        }
        finally { DeletionGate.DeleteDirectory(root, recursive: true); }
    }

    [Fact]
    public void AHalfWrittenFileIsNotComplete()
    {
        Assert.True(SteamPutBack.Complete(Config));
        Assert.False(SteamPutBack.Complete(Config[..(Config.Length - 3)]));
        Assert.True(SteamPutBack.Complete("\"a\"\n{\n\t\"json\"\t\t\"{\\\"b\\\":{}\"\n}\n"));
        Assert.False(SteamPutBack.Complete("\"a\"\n{\n\t\"json\"\t\t\"{\\\"b\\\":{}\n}\n"));
        Assert.False(SteamPutBack.Complete(""));
        Assert.False(SteamPutBack.Complete("\"a\"\n{\n\t\"b\"\t\t\"1\"\n\t// }\n"));
        Assert.True(SteamPutBack.Complete("\"a\"\n{\n\t// it's \"odd\n\t\"b\"\t\t\"1\"\n}\n"));
    }

    [Fact]
    public void TheFriendsListGetsBackOnlyWhatExoQuieted()
    {
        var merged = JsonNode.Parse(SteamPutBack.FriendsBack(
            """{"bNotifications_ShowIngame":false,"bSounds_PlayMessage":true,"nChatFlashMode":2,"bCompactFriendsList":true}""",
            """{"bNotifications_ShowIngame":true,"bSounds_PlayMessage":true,"nChatFlashMode":0,"bCompactFriendsList":false}""")!)!;
        Assert.True((bool)merged["bNotifications_ShowIngame"]!);
        Assert.True((bool)merged["bSounds_PlayMessage"]!);
        Assert.Equal(0, (int)merged["nChatFlashMode"]!);
        Assert.True((bool)merged["bCompactFriendsList"]!);
        Assert.Equal("a\"b\\c", SteamPutBack.Unescaped(SteamPutBack.Escaped("a\"b\\c")));
    }

    [Fact]
    public void AFieldTheFriendsListGainedAfterExoStaysAsThePlayerSetIt()
    {
        var merged = JsonNode.Parse(SteamPutBack.FriendsBack(
            """{"bNotifications_ShowIngame":false,"bNotifications_New":false,"nChatFlashMode":2}""",
            """{"bNotifications_ShowIngame":true}""")!)!;
        Assert.True((bool)merged["bNotifications_ShowIngame"]!);
        Assert.False((bool)merged["bNotifications_New"]!);
        Assert.Null(merged["nChatFlashMode"]);
    }

    [Fact]
    public void AFieldSteamAddsOnAfterTheFirstPassGetsItsOwnPrior()
    {
        var priors = SteamPutBack.FriendsPriors(
            """{"bNotifications_ShowIngame":true}""",
            """{"bNotifications_ShowIngame":false,"bSounds_New":true,"bCompactFriendsList":true}""")!;
        var merged = JsonNode.Parse(SteamPutBack.FriendsBack("""{"bNotifications_ShowIngame":false,"bSounds_New":false}""", priors)!)!;
        Assert.True((bool)merged["bNotifications_ShowIngame"]!);
        Assert.True((bool)merged["bSounds_New"]!);
        Assert.Null(JsonNode.Parse(priors)!["bCompactFriendsList"]);
        Assert.Null(SteamPutBack.FriendsPriors(priors, """{"bSounds_New":false}"""));
    }

    [Fact]
    public void TheFlashModeExoAddedIsNeverRecordedAsTheOriginal()
    {
        var priors = SteamPutBack.FriendsPriors(
            """{"bNotifications_ShowIngame":true}""",
            """{"bNotifications_ShowIngame":false,"nChatFlashMode":2,"bSounds_New":true}""")!;
        Assert.Null(JsonNode.Parse(priors)!["nChatFlashMode"]);
        var merged = JsonNode.Parse(SteamPutBack.FriendsBack("""{"bNotifications_ShowIngame":false,"nChatFlashMode":2,"bSounds_New":false}""", priors)!)!;
        Assert.Null(merged["nChatFlashMode"]);
        Assert.True((bool)merged["bSounds_New"]!);
    }

    [Fact]
    public void FriendsJsonAsSteamEscapesItReadsBack()
    {
        var raw = "{\\\"bSounds_PlayMessage\\\":false,\\n\\t\\\"nChatFlashMode\\\":2}";
        var json = SteamPutBack.Unescaped(raw);
        Assert.Equal("{\"bSounds_PlayMessage\":false,\n\t\"nChatFlashMode\":2}", json);
        Assert.NotNull(SteamPutBack.FriendsBack(json, """{"bSounds_PlayMessage":true,"nChatFlashMode":0}"""));
    }

    [Fact]
    public void ALaunchDialogValueSteamChangedSinceIsTheirs()
    {
        var text = "\"UserLocalConfigStore\"\n{\n\t\"WebStorage\"\n\t{\n" +
            "\t\t\"Deck_ConfiguratorInterstitialApps_GamepadRequired\"\t\t\"[1790600,620]\"\n" +
            "\t\t\"Deck_ConfiguratorInterstitialsVersionSeen_GamepadRecommended\"\t\t\"2\"\n" +
            "\t\t\"Deck_ConfiguratorInterstitialsCheckbox_GamepadRequired\"\t\t\"1\"\n\t}\n}\n";
        string[] path = ["UserLocalConfigStore", "WebStorage"];
        var held = new List<KeyValuePair<string, Keep.KeepHeld>>
        {
            new("apps", new Keep.KeepHeld { File = "local", Path = path, Key = "Deck_ConfiguratorInterstitialApps_GamepadRequired", Absent = true, Depth = 2 }),
            new("seen", new Keep.KeepHeld { File = "local", Path = path, Key = "Deck_ConfiguratorInterstitialsVersionSeen_GamepadRecommended", Raw = "0", Depth = 2 }),
            new("box", new Keep.KeepHeld { File = "local", Path = path, Key = "Deck_ConfiguratorInterstitialsCheckbox_GamepadRequired", Absent = true, Depth = 2 }),
        };
        var (back, settled) = StoreQuietPass.Settled(text, held);
        Assert.Equal(new[] { "apps", "seen" }, settled);
        Assert.Contains("[1790600,620]", back);
        Assert.Contains("VersionSeen_GamepadRecommended\"\t\t\"2\"", back);
        Assert.DoesNotContain("Checkbox_GamepadRequired", back);
    }

    [Fact]
    public void QuietIsPutBackOnlyWhereSteamStillHoldsExosValue()
    {
        var text = "\"UserRoamingConfigStore\"\n{\n\t\"DisableAllToasts\"\t\t\"1\"\n\t\"PlaySoundOnToast\"\t\t\"1\"\n}\n";
        string[] path = ["UserRoamingConfigStore"];
        var held = new List<KeyValuePair<string, Keep.KeepHeld>>
        {
            new("toasts", new Keep.KeepHeld { File = "shared", Path = path, Key = "DisableAllToasts", Raw = "0", Depth = 1 }),
            new("sound", new Keep.KeepHeld { File = "shared", Path = path, Key = "PlaySoundOnToast", Raw = "1", Depth = 1 }),
        };
        var (back, settled) = StoreQuietPass.Settled(text, held);
        Assert.Equal(text.Replace("\"DisableAllToasts\"\t\t\"1\"", "\"DisableAllToasts\"\t\t\"0\""), back);
        Assert.Equal(new[] { "sound" }, settled);
    }
}