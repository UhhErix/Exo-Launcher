using System.Text.Json.Nodes;
using ExoLauncher.Adapters;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class SteamQuietJournalTests : IDisposable
{
    private const string Account = "steam/111";
    private const string Target = "shared|UserRoamingConfigStore|DisableAllToasts";
    private const string Original = "UserRoamingConfigStore { DisableAllToasts 0 }";
    private const string Quiet = "UserRoamingConfigStore { DisableAllToasts 1 }";
    private readonly string _root = Directory.CreateDirectory(Path.Combine(TestDataDirectory.Root, Guid.NewGuid().ToString("N"))).FullName;
    private readonly string _path;
    private readonly string _journal;
    private readonly IDisposable _scope;

    public SteamQuietJournalTests()
    {
        var user = Path.Combine(_root, "userdata", "111");
        _path = Path.Combine(Directory.CreateDirectory(Path.Combine(user, "7", "remote")).FullName, "sharedconfig.vdf");
        _journal = Path.Combine(_root, "keep.json");
        _scope = Keep.ForcePathForTest(_journal);
        var local = Path.Combine(Directory.CreateDirectory(Path.Combine(user, "config")).FullName, "localconfig.vdf");
        File.WriteAllText(local, StoreQuiet.QuietLocal("UserLocalConfigStore {}"));
        File.WriteAllText(_path, Quiet);
        Assert.True(Keep.Update(doc => doc.Stores[Account] = new Keep.KeepStore
        {
            Held = { [Target] = new Keep.KeepHeld
            {
                File = "shared", Path = ["UserRoamingConfigStore"], Key = "DisableAllToasts", Raw = "0", Depth = 1,
            } },
        }));
    }

    public void Dispose()
    {
        _scope.Dispose();
        DeletionGate.DeleteDirectory(_root, recursive: true);
    }

    [Theory]
    [InlineData("path", null)]
    [InlineData("path", "null")]
    [InlineData("path", "[]")]
    [InlineData("path", "[\"UserRoamingConfigStore\",\"Other\"]")]
    [InlineData("path", "[null]")]
    [InlineData("depth", "0")]
    [InlineData("depth", "2")]
    [InlineData("file", "\"local\"")]
    [InlineData("key", "\"PlaySoundOnToast\"")]
    [InlineData("raw", null)]
    [InlineData("raw", "null")]
    [InlineData("raw", "\"0\\\" another \\\"1\"")]
    [InlineData("raw", "\"\\\\\"")]
    [InlineData("absent", null)]
    [InlineData("absent", "true")]
    public void DamagedRecordsAuthorizeNeitherApplyingNorForgetting(string property, string? json)
    {
        var doc = JsonNode.Parse(File.ReadAllText(_journal))!;
        var held = doc["stores"]![Account]!["held"]![Target]!.AsObject();
        if (json is null) Assert.True(held.Remove(property));
        else held[property] = JsonNode.Parse(json);
        var damaged = doc.ToJsonString();
        File.WriteAllText(_journal, damaged);
        foreach (var wanted in new[] { false, true, false })
        {
            Assert.Equal(0, StoreQuietPass.Run(_root, wanted, () => true).Written);
            Assert.Equal(damaged, File.ReadAllText(_journal));
            Assert.Equal(Quiet, File.ReadAllText(_path));
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void UninstallReachesTheHealthyAccountEvenWhenTheOtherRecordIsDamaged(bool missingPath)
    {
        var doc = JsonNode.Parse(File.ReadAllText(_journal))!;
        var stores = doc["stores"]!;
        var other = stores[Account]!.DeepClone();
        var held = other["held"]![Target]!.AsObject();
        if (missingPath) Assert.True(held.Remove("path"));
        else held["depth"] = 0;
        stores["steam/222"] = other;
        File.WriteAllText(_journal, doc.ToJsonString());
        var file = Path.Combine(Directory.CreateDirectory(Path.Combine(_root, "userdata", "222", "7", "remote")).FullName, "sharedconfig.vdf");
        File.WriteAllText(file, Quiet);
        Assert.True(ExoUninstall.QuietChangesPending(_root));
        Assert.Equal(1, StoreQuietPass.Pending(_root, false));
        var result = StoreQuietPass.Run(_root, false, () => true);
        Assert.Equal(1, result.Written);
        Assert.NotEmpty(result.NotTaken);
        Assert.Equal(Quiet, File.ReadAllText(file));
        Assert.Equal("0", SteamOverlayConfig.Probe(File.ReadAllText(_path), ["UserRoamingConfigStore"], "DisableAllToasts").Raw);
        var after = JsonNode.Parse(File.ReadAllText(_journal))!["stores"]!;
        Assert.Null(after[Account]);
        Assert.True(JsonNode.DeepEquals(other, after["steam/222"]));
    }

    [Fact]
    public void AVersionOneJournalKeepsTheGamesAndMachineThroughRefusalApplyAndOff()
    {
        const string legacy = """
            {
              "version": 1,
              "games": { "cs2": {
                "entries": { "fps_max": { "target": "fps_max", "intended": "0", "exoVersion": "4.0.0" } },
                "context": { "adapter": "GPU 0" }, "shapes": {}, "migrated": true
              } },
              "pc": { "driver": "31.0", "driverTries": 1, "driverSkipped": ["00000001"],
                "gameMode": { "state": "held" }, "windows": "26300.9711" },
              "stores": { "steam/111": { "held": {}, "future": { "v": 3 } } }
            }
            """;
        File.WriteAllText(_journal, legacy, new System.Text.UTF8Encoding(true));
        var original = File.ReadAllBytes(_journal);
        var before = JsonNode.Parse(legacy)!;
        File.WriteAllText(_path, Original);
        Assert.Equal(0, StoreQuietPass.Run(_root, true, () => false).Written);
        Assert.Equal(original, File.ReadAllBytes(_journal));
        foreach (var wanted in new[] { true, false })
        {
            var result = StoreQuietPass.Run(_root, wanted, () => true);
            Assert.Equal(1, result.Written);
            Assert.Empty(result.NotTaken);
            var after = JsonNode.Parse(File.ReadAllText(_journal))!;
            Assert.True(JsonNode.DeepEquals(before["games"], after["games"]));
            Assert.True(JsonNode.DeepEquals(before["pc"], after["pc"]));
            Assert.Equal(3, (int)after["stores"]![Account]!["future"]!["v"]!);
        }
        Assert.Equal(0, StoreQuietPass.Pending(_root, false));
    }

    [Theory]
    [InlineData("FriendsUI { FriendsUIJSON a } FriendsUI { FriendsUIJSON b }")]
    [InlineData("FriendsUI { FriendsUIJSON a FriendsUIJSON b }")]
    public void AmbiguousFriendsPathsDoNotPreventReturningIndependentOriginals(string damaged)
    {
        const string target = "shared|UserRoamingConfigStore/Software/Valve/Steam/FriendsUI|FriendsUIJSON";
        var original = SteamPutBack.Escaped("""{"bNotifications_ShowIngame":true}""");
        Assert.True(Keep.Update(doc => doc.Stores[Account].Held[target] = new Keep.KeepHeld
        {
            File = "shared", Path = ["UserRoamingConfigStore", "Software", "Valve", "Steam", "FriendsUI"],
            Key = "FriendsUIJSON", Raw = original, Depth = 5,
        }));
        var text = "UserRoamingConfigStore { DisableAllToasts 1 Software { Valve { Steam { " + damaged + " } } } }";
        File.WriteAllText(_path, text);
        var result = StoreQuietPass.Run(_root, false, () => true);
        Assert.Equal(1, result.Written);
        Assert.Equal(["FriendsUIJSON"], result.NotTaken);
        Assert.Equal(text.Replace("DisableAllToasts 1", "DisableAllToasts \"0\""), File.ReadAllText(_path));
        var remaining = Keep.Load()!.Stores[Account].Held;
        Assert.Single(remaining);
        Assert.Equal(original, remaining[target].Raw);
        Assert.Equal(1, StoreQuietPass.Pending(_root, false));
    }

    [Theory]
    [InlineData("""{"version":1}""")]
    [InlineData("""{"version":1,"stores":null}""")]
    [InlineData("""{"stores":{}}""")]
    [InlineData("""{"version":0,"stores":{}}""")]
    public void AnIncompleteJournalCannotReplaceAValidBackup(string invalid)
    {
        var valid = File.ReadAllBytes(_journal);
        File.WriteAllBytes(_journal + ".bak", valid);
        File.WriteAllText(_journal, invalid);
        Assert.Null(Keep.Load());
        Assert.Null(StoreQuietPass.Pending(_root, false));
        foreach (var wanted in new[] { false, true })
        {
            Assert.Equal(0, StoreQuietPass.Run(_root, wanted, () => true).Written);
            Assert.Equal(invalid, File.ReadAllText(_journal));
            Assert.Equal(valid, File.ReadAllBytes(_journal + ".bak"));
            Assert.Equal(Quiet, File.ReadAllText(_path));
        }
    }

    [Theory]
    [InlineData("")]
    [InlineData("{")]
    public void FailedQuarantineCannotRotateAValidBackup(string invalid)
    {
        var valid = File.ReadAllBytes(_journal);
        File.WriteAllBytes(_journal + ".bak", valid);
        File.WriteAllText(_journal, invalid);
        using (File.Open(_journal + ".unreadable", FileMode.Create, FileAccess.Write, FileShare.None))
        {
            Assert.Null(Keep.Load());
            Assert.False(Keep.Update(doc => doc.Stores.Clear()));
            Assert.Null(StoreQuietPass.Pending(_root, false));
            Assert.Equal(0, StoreQuietPass.Run(_root, false, () => true).Written);
            Assert.Equal(Quiet, File.ReadAllText(_path));
            Assert.Equal(invalid, File.ReadAllText(_journal));
            Assert.Equal(valid, File.ReadAllBytes(_journal + ".bak"));
        }
        Assert.Equal(1, StoreQuietPass.Run(_root, false, () => true).Written);
        Assert.Equal(valid, File.ReadAllBytes(_journal + ".bak"));
        Assert.Equal(0, StoreQuietPass.Pending(_root, false));
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void AChangedJournalCannotBePromotedOverEvenWhenTheOriginalWasFromBackup(bool backup)
    {
        var valid = File.ReadAllBytes(_journal);
        File.WriteAllBytes(_journal + ".bak", valid);
        if (backup) File.WriteAllText(_journal, "{");
        const string newer = """{"version":2,"stores":{},"keep":"original"}""";
        Assert.False(Keep.Update(doc =>
        {
            doc.Stores.Clear();
            File.WriteAllText(_journal, newer);
        }));
        Assert.Equal(newer, File.ReadAllText(_journal));
        Assert.Equal(valid, File.ReadAllBytes(_journal + ".bak"));
    }

    [Fact]
    public void NoReadableCopyIsNotAnEmptyJournal()
    {
        File.WriteAllText(_journal, "{");
        Assert.Null(Keep.Load());
        Assert.False(Keep.Update(doc => doc.Stores.Clear()));
        Assert.Null(StoreQuietPass.Pending(_root, false));
        Assert.Equal("{", File.ReadAllText(_journal + ".unreadable"));
        Assert.False(File.Exists(_journal));
    }

    [Fact]
    public void ANewerJournalIsReadButCannotAuthorizeAnOlderRecovery()
    {
        var doc = JsonNode.Parse(File.ReadAllText(_journal))!;
        doc["version"] = Keep.Version + 1;
        var newer = doc.ToJsonString();
        File.WriteAllText(_journal, newer);
        Assert.Equal(Keep.Version + 1, Keep.Load()!.Version);
        Assert.Null(StoreQuietPass.Pending(_root, false));
        Assert.Equal(0, StoreQuietPass.Run(_root, false, () => true).Written);
        Assert.Equal(newer, File.ReadAllText(_journal));
        Assert.Equal(Quiet, File.ReadAllText(_path));
    }

    [Fact]
    public void AnUnsupportedPathCannotRedirectAnOtherwiseRecognizedKey()
    {
        Assert.True(Keep.Update(doc =>
        {
            var held = doc.Stores[Account].Held;
            var value = held[Target];
            value.Path = ["UserRoamingConfigStore", "Other"];
            value.Depth = 2;
            held.Remove(Target);
            held["shared|UserRoamingConfigStore/Other|DisableAllToasts"] = value;
        }));
        const string unexpected = "UserRoamingConfigStore { Other { DisableAllToasts 1 } }";
        File.WriteAllText(_path, unexpected);
        var journal = File.ReadAllText(_journal);
        Assert.Equal(0, StoreQuietPass.Run(_root, false, () => true).Written);
        Assert.Equal(unexpected, File.ReadAllText(_path));
        Assert.Equal(journal, File.ReadAllText(_journal));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void AConcurrentJournalUpdateCannotBeConsumedByAnOlderRecovery(bool write)
    {
        File.WriteAllText(_path, write ? Quiet : Original);
        var changed = false;
        var result = StoreQuietPass.Run(_root, false, () =>
        {
            if (!changed)
            {
                changed = true;
                Assert.True(Keep.Update(doc => doc.Stores[Account].Held[Target].Raw = "2"));
            }
            return true;
        });
        Assert.True(changed);
        Assert.Equal(0, result.Written);
        Assert.NotEmpty(result.NotTaken);
        Assert.Equal(write ? Quiet : Original, File.ReadAllText(_path));
        Assert.Equal("2", Keep.Load()!.Stores[Account].Held[Target].Raw);
    }

    [Theory]
    [InlineData("invalid")]
    [InlineData("{\"bSounds_PlayMessage\":true,\"bSounds_PlayMessage\":false}")]
    public void UnreadableFriendsSettingsDoNotBlockIndependentNotificationSwitches(string json)
    {
        var escaped = SteamPutBack.Escaped(json);
        var friends = $"Software {{ Valve {{ Steam {{ FriendsUI {{ FriendsUIJSON \"{escaped}\" }} }} }} }}";
        var text = "UserRoamingConfigStore { DisableAllToasts 0 " + friends + " }";
        File.WriteAllText(_path, text);
        Assert.Null(StoreQuietPass.Pending(_root, true));
        Assert.Equal(1, StoreQuietPass.Run(_root, true, () => true).Written);
        var quiet = File.ReadAllText(_path);
        Assert.Contains(friends, quiet, StringComparison.Ordinal);
        Assert.Equal("1", SteamOverlayConfig.Probe(quiet, ["UserRoamingConfigStore"], "DisableAllToasts").Raw);
        Assert.Null(StoreQuietPass.Pending(_root, true));
        Assert.Equal(0, StoreQuietPass.Run(_root, true, () => true).Written);
        Assert.Equal(1, StoreQuietPass.Run(_root, false, () => true).Written);
        Assert.Contains(friends, File.ReadAllText(_path), StringComparison.Ordinal);
        Assert.Equal("0", SteamOverlayConfig.Probe(File.ReadAllText(_path), ["UserRoamingConfigStore"], "DisableAllToasts").Raw);
        Assert.Equal(0, StoreQuietPass.Pending(_root, false));
    }
}
