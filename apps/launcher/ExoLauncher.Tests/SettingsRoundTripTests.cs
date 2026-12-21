using System.Reflection;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// settings.json through the real SettingsService, save then load.
/// Ways it could fail: a new AppSettings property is left out of SettingsService.Clone, so every save
/// writes its default and the user's choice is gone after the next change (silently: nothing errors);
/// a per-screen map (NVIDIA color, the profile SDR gamma replaced) loses entries or its case-insensitive keys; an older settings.json still holds a key that is gone (startMaximized) and fails to load.
/// </summary>
public sealed class SettingsRoundTripTests : IDisposable
{
    private readonly string? _prior = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "exo-settings-rt-" + Guid.NewGuid().ToString("N"));

    /// <summary>Locked product defaults, and values Clone normalizes on purpose (a fixed word list, validated keys).</summary>
    private static readonly HashSet<string> NotFree =
    [
        nameof(AppSettings.AntiCheatSafeMode), nameof(AppSettings.MinimizeWhilePlaying), nameof(AppSettings.AutoInstallRedistributables),
        nameof(AppSettings.CloseStoreClientsAfterLaunch), nameof(AppSettings.FramelessMode),
        nameof(AppSettings.CheckForUpdates), nameof(AppSettings.LaunchOverrides), nameof(AppSettings.CustomCoverImages),
        nameof(AppSettings.PreferredGameSources),
    ];

    public SettingsRoundTripTests()
    {
        Directory.CreateDirectory(_dir);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _dir);
    }

    public void Dispose()
    {
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _prior);
        try { DeletionGate.DeleteDirectory(_dir, true); } catch { }
    }

    private static IEnumerable<PropertyInfo> Free() => typeof(AppSettings)
        .GetProperties(BindingFlags.Public | BindingFlags.Instance)
        .Where(p => p.CanWrite && p.PropertyType != typeof(string) && !NotFree.Contains(p.Name));

    [Fact]
    public void Legacy_display_arguments_never_change_consent()
    {
        var service = new SettingsService();
        service.Load();
        bool?[] flags = [null, false, true];
        for (int mask = 0; mask < 16; mask++)
        {
            var consent = (Usage: (mask & 1) != 0, Crashes: (mask & 2) != 0, Logs: (mask & 4) != 0, Chosen: (mask & 8) != 0);
            service.ApplyPatch(sendUsageData: consent.Usage, sendCrashReports: consent.Crashes,
                sendDiagnosticLogs: consent.Logs, privacyChoiceMade: consent.Chosen);
            foreach (var hdr in flags)
            foreach (var gamma in flags)
            {
                service.ApplyPatch(null, null, null, null, null, null, null, null, null, null, hdr, gamma);
                var s = service.Current;
                Assert.Equal(consent, (s.SendUsageData, s.SendCrashReports, s.SendDiagnosticLogs, s.PrivacyChoiceMade));
            }
        }
    }

    [Fact]
    public void A_retired_key_in_an_old_settings_file_is_ignored()
    {
        File.WriteAllText(PathHelper.SettingsPath, """
            { "startMaximized": true, "showLibraryTools": true, "sortMode": "played",
              "hiddenGames": ["steam:123"], "uiPrefs": { "tourSeen": true } }
            """);
        var service = new SettingsService();
        service.Load();
        Assert.True(service.Current.ShowLibraryTools);
        service.UpdateProfile(settings => settings.ShowLibraryTools = false);
        Assert.DoesNotContain("startMaximized", File.ReadAllText(PathHelper.SettingsPath));
        var reloaded = new SettingsService();
        reloaded.Load();
        Assert.False(reloaded.Current.ShowLibraryTools);
        Assert.Equal("played", reloaded.Current.SortMode);
        Assert.Contains("steam:123", reloaded.Current.HiddenGames);
        Assert.True(reloaded.Current.UiPrefs["tourSeen"].GetBoolean());
    }

    [Fact]
    public void An_existing_overlay_profile_keeps_its_switches_across_an_unrelated_save()
    {
        File.WriteAllText(PathHelper.SettingsPath, """
            { "fpsCounter": true, "fpsCounterPosition": "middle", "fpsCounterSize": "large",
              "fpsCounterItems": ["low", "frametime", "gpu", "gputemp", "cpu", "vram", "ram", "battery", "clock"],
              "fpsCounterHideOverBuiltIn": false }
            """);
        var settings = new SettingsService();
        settings.Load();
        settings.UpdateProfile(s => s.ShowLibraryTools = true);
        var reloaded = new SettingsService();
        reloaded.Load();
        var actual = reloaded.Current;
        Assert.True(actual.FpsCounter);
        Assert.False(actual.FpsCounterHideOverBuiltIn);
        Assert.Equal("middle", actual.FpsCounterPosition);
        Assert.Equal("large", actual.FpsCounterSize);
        Assert.Equal(["low", "frametime", "gpu", "gputemp", "cpu", "vram", "ram", "battery", "clock"], actual.FpsCounterItems);
    }

    [Fact]
    public void A_settings_file_without_the_overlay_hide_switch_reads_false()
    {
        File.WriteAllText(PathHelper.SettingsPath, """
            { "fpsCounter": true }
            """);
        var settings = new SettingsService();
        settings.Load();
        Assert.True(settings.Current.FpsCounter);
        Assert.False(settings.Current.FpsCounterHideOverBuiltIn);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void The_overlay_hide_switch_round_trips_explicit_true_and_false(bool value)
    {
        var settings = new SettingsService();
        settings.Load();
        settings.UpdateProfile(s => s.FpsCounterHideOverBuiltIn = value);
        var reloaded = new SettingsService();
        reloaded.Load();
        Assert.Equal(value, reloaded.Current.FpsCounterHideOverBuiltIn);
    }

    [Fact]
    public void Steam_settings_are_detached_and_never_claim_a_write_during_restore()
    {
        var service = new SettingsService();
        service.Load();
        var scope = new SteamAccountScope("111", true);
        service.UpdateProfile(settings =>
        {
            settings.SteamInput["10"] = "1>2";
            settings.ThroughSteam.Add("gog:one");
            settings.SteamShortcuts["gog:one"] = "42:28";
        });
        var writer = SteamAccountWriter.Open(service, scope, service.Current);
        var next = writer.Current with { PendingShortcuts = new() { Before = "old", After = "new", Record = { ["one"] = "1:2" }, Dropped = ["two"] } };
        writer.Commit(next);
        next.SteamInput.Clear();
        next.ThroughSteam.Clear();
        next.SteamShortcuts.Clear();
        next.PendingShortcuts!.Record.Clear();
        next.PendingShortcuts.Dropped.Clear();
        Assert.Equal("1>2", writer.Current.SteamInput["10"]);
        Assert.Equal("1:2", writer.Current.PendingShortcuts!.Record["one"]);
        var saved = service.Current;
        var profile = scope.Read(saved);
        Assert.Empty(saved.SteamInput);
        Assert.Empty(saved.SteamShortcuts);
        Assert.Empty(saved.ThroughSteam);
        Assert.Equal("1>2", profile.SteamInput["10"]);
        Assert.Equal("42:28", profile.SteamShortcuts["GOG:ONE"]);
        Assert.Equal(["gog:one"], profile.ThroughSteam);
        Assert.Equal("1:2", profile.PendingShortcuts!.Record["ONE"]);
        Assert.Equal(["two"], profile.PendingShortcuts!.Dropped);
        var loaded = new SettingsService();
        loaded.Load();
        var restarted = SteamAccountWriter.Open(loaded, scope, loaded.Current);
        Assert.Equal("new", restarted.Current.PendingShortcuts!.After);
        Assert.Equal("1:2", restarted.Current.PendingShortcuts.Record["ONE"]);
        Assert.Equal(["two"], restarted.Current.PendingShortcuts.Dropped);
        loaded.KeepRestoredFile();
        Assert.Throws<IOException>(() => restarted.Commit(new()));
        Assert.NotNull(restarted.Current.PendingShortcuts);
        Assert.NotNull(scope.Read(loaded.Current).PendingShortcuts);
    }

    [Fact]
    public void A_malformed_Steam_account_cannot_erase_another_accounts_recovery_record()
    {
        File.WriteAllText(PathHelper.SettingsPath, """
            {
              "steamAccounts": {
                "111": { "steamInput": 19 },
                "222": { "steamShortcuts": { "one": "1:2" }, "pendingShortcuts": { "before": "abc", "after": "xyz", "record": { "two": "3:4" } } }
              }
            }
            """);
        var service = new SettingsService();
        service.Load();
        var broken = new SteamAccountScope("111", false);
        var other = new SteamAccountScope("222", false);
        Assert.Throws<InvalidDataException>(() => SteamAccountWriter.Open(service, broken, service.Current));
        var writer = SteamAccountWriter.Open(service, other, service.Current);
        var changed = writer.Current with { ThroughSteam = ["two"] };
        using (File.Open(PathHelper.SettingsPath, FileMode.Open, FileAccess.Read, FileShare.Read))
            Assert.Throws<IOException>(() => writer.Commit(changed));
        Assert.Empty(writer.Current.ThroughSteam);
        Assert.Empty(other.Read(service.Current).ThroughSteam);
        writer.Commit(changed);
        service.UpdateProfile(s => s.SortMode = "played");
        var reloaded = new SettingsService();
        reloaded.Load();
        Assert.Equal(19, reloaded.Current.SteamAccounts["111"].GetProperty("steamInput").GetInt32());
        var resumed = other.Read(reloaded.Current);
        Assert.Equal("1:2", resumed.SteamShortcuts["one"]);
        Assert.Equal("3:4", resumed.PendingShortcuts!.Record["two"]);
        Assert.Equal(["two"], resumed.ThroughSteam);
    }

    [Fact]
    public void Legacy_Steam_ownership_requires_one_account_and_no_conflicting_history()
    {
        string Config(string id) => Path.Combine(Directory.CreateDirectory(Path.Combine(_dir, "userdata", id, "config")).FullName, "localconfig.vdf");
        var config = Config("111");
        var s = new AppSettings { ThroughSteam = ["gog:one"] };
        var single = SteamAccountScope.FromConfig(_dir, config);
        Assert.True(single.OnlyAccount);
        Assert.Equal(["gog:one"], single.Read(s).ThroughSteam);
        s.SteamOverlayPrior["222/42"] = "1";
        Assert.Empty(single.Read(s).ThroughSteam);
        s.SteamOverlayPrior.Clear();
        _ = Config("222");
        Assert.False(SteamAccountScope.FromConfig(_dir, config).OnlyAccount);
        Assert.Empty(SteamAccountScope.FromConfig(_dir, config).Read(s).ThroughSteam);
    }

    [Fact]
    public void Steam_ownership_cannot_move_when_the_profile_changed_after_planning()
    {
        var service = new SettingsService();
        service.Load();
        service.UpdateProfile(settings => settings.ThroughSteam.Add("gog:one"));
        var scope = new SteamAccountScope("111", true);
        var writer = SteamAccountWriter.Open(service, scope, service.Current);
        service.UpdateProfile(settings => settings.ThroughSteam.Add("gog:two"));
        Assert.Throws<IOException>(() => writer.Commit(writer.Current));
        Assert.Equal(["gog:one", "gog:two"], service.Current.ThroughSteam);
        service.UpdateProfile(settings => settings.ThroughSteam.Remove("gog:two"));
        service.UpdateProfile(settings => settings.SteamOverlayPrior["222/42"] = "0");
        Assert.Throws<IOException>(() => writer.Commit(writer.Current));
        Assert.Empty(service.Current.SteamAccounts);
        Assert.Equal(["gog:one"], service.Current.ThroughSteam);

        var fresh = SteamAccountWriter.Open(service, scope, service.Current);
        fresh.Commit(new() { SteamShortcuts = null!, ThroughSteam = ["gog:two", "GOG:TWO", ""] });
        Assert.Equal(["gog:two"], fresh.Current.ThroughSteam);
        var again = new SettingsService();
        again.Load();
        var restored = scope.Read(again.Current);
        Assert.Equal(fresh.Current.ThroughSteam, restored.ThroughSteam);
        Assert.Empty(restored.SteamShortcuts);
        Assert.Equal(["gog:one"], again.Current.ThroughSteam);
    }

    [Fact]
    public void A_shared_PC_never_assigns_ambiguous_legacy_values_to_the_next_user()
    {
        var s = new AppSettings { SteamInput = { ["10"] = "1>2" }, ThroughSteam = ["gog:one"], SteamShortcuts = { ["gog:one"] = "42:28" } };
        var a = new SteamAccountScope("111", false);
        var b = new SteamAccountScope("222", false);
        Assert.Empty(a.Read(s).ThroughSteam);
        Assert.Empty(b.Read(s).SteamInput);
        a.Store(s, new() { SteamInput = { ["10"] = "2>0" }, ThroughSteam = ["gog:two"], SteamShortcuts = { ["gog:two"] = "44:86" } });
        Assert.Empty(b.Read(s).SteamShortcuts);
        Assert.Empty(new SteamAccountScope("222", true).Read(s).ThroughSteam);
        b.Store(s, new() { SteamInput = { ["10"] = "!" } });
        Assert.Equal("2>0", a.Read(s).SteamInput["10"]);
        Assert.Equal("!", b.Read(s).SteamInput["10"]);
        Assert.Equal("44:86", a.Read(s).SteamShortcuts["gog:two"]);
        Assert.Equal("42:28", s.SteamShortcuts["gog:one"]);
        Assert.Equal(["gog:one"], s.ThroughSteam);
        Assert.Equal("1>2", s.SteamInput["10"]);
    }

    [Fact]
    public void Every_setting_survives_save_and_load()
    {
        var service = new SettingsService();
        service.Load();
        service.UpdateProfile(settings =>
        {
            foreach (var property in Free())
            {
                var type = property.PropertyType;
                if (type == typeof(bool)) property.SetValue(settings, !(bool)property.GetValue(settings)!);
                else if (type == typeof(int)) property.SetValue(settings, (int)property.GetValue(settings)! + 1);
                else if (type == typeof(double?)) property.SetValue(settings, 0.125);
                else if (type == typeof(int?)) property.SetValue(settings, 3);
                else if (type == typeof(bool?)) property.SetValue(settings, true);
                else if (property.GetValue(settings) is Dictionary<string, string> map) map[@"\\?\DISPLAY#Key"] = "value";
                else if (property.GetValue(settings) is Dictionary<string, bool> boolMap) boolMap[@"\\?\DISPLAY#Key"] = true;
                else if (property.GetValue(settings) is Dictionary<string, List<string>> pins) pins["111"] = ["g:1", "d:2"];
                else if (property.GetValue(settings) is List<string> list) list.Add("steam:1");
                else if (property.GetValue(settings) is Dictionary<string, System.Text.Json.JsonElement> prefs) prefs["tourSeen"] = System.Text.Json.JsonDocument.Parse("false").RootElement.Clone();
                else Assert.Fail(property.Name + " has a type this test does not set; add it here.");
            }
        });
        var expected = service.Current;

        var reloaded = new SettingsService();
        reloaded.Load();
        var actual = reloaded.Current;
        foreach (var property in Free())
        {
            var want = property.GetValue(expected);
            var got = property.GetValue(actual);
            if (want is Dictionary<string, List<string>> pinned)
            {
                Assert.Equal(pinned, (Dictionary<string, List<string>>)got!);
                continue;
            }
            if (want is Dictionary<string, string> map)
            {
                var gotMap = Assert.IsType<Dictionary<string, string>>(got);
                Assert.True(gotMap.TryGetValue(@"\\?\display#key", out var value) && value == "value", property.Name + " was not kept");
            }
            else if (want is Dictionary<string, bool>)
            {
                var gotMap = Assert.IsType<Dictionary<string, bool>>(got);
                Assert.True(gotMap.TryGetValue(@"\\?\display#key", out var value) && value, property.Name + " was not kept");
            }
            else if (want is List<string> list) Assert.True(list.SequenceEqual((List<string>)got!), property.Name + " was not kept");
            else if (want is Dictionary<string, System.Text.Json.JsonElement>)
                Assert.True(got is Dictionary<string, System.Text.Json.JsonElement> kept && kept.TryGetValue("tourSeen", out var choice) && choice.ValueKind == System.Text.Json.JsonValueKind.False, property.Name + " was not kept");
            else Assert.True(Equals(want, got), $"{property.Name} was not kept: {want} became {got}");
        }
    }

    [Fact]
    public void Library_pins_and_folders_round_trip_through_SetUiPrefs()
    {
        var service = new SettingsService();
        service.Load();
        using var pinsDoc = System.Text.Json.JsonDocument.Parse("""["steam:1245620","steam:814380"]""");
        using var foldersDoc = System.Text.Json.JsonDocument.Parse(
            """[{"id":"f-soulslikes","name":"Soulslikes","gameIds":["steam:814380","steam:1245620"],"collapsed":false},{"id":"f-coop","name":"Co-op","gameIds":["epic:rl"],"collapsed":true}]""");
        service.SetUiPrefs(new Dictionary<string, System.Text.Json.JsonElement>(StringComparer.Ordinal)
        {
            ["favoriteGames"] = pinsDoc.RootElement.Clone(),
            ["libraryFolders"] = foldersDoc.RootElement.Clone(),
        });

        var reloaded = new SettingsService();
        reloaded.Load();
        Assert.True(reloaded.Current.UiPrefs.TryGetValue("favoriteGames", out var pins));
        Assert.Equal(["steam:1245620", "steam:814380"], [.. pins.EnumerateArray().Select(e => e.GetString())]);
        Assert.True(reloaded.Current.UiPrefs.TryGetValue("libraryFolders", out var folders));
        var list = folders.EnumerateArray().ToList();
        Assert.Equal(2, list.Count);
        Assert.Equal("f-soulslikes", list[0].GetProperty("id").GetString());
        Assert.Equal("Soulslikes", list[0].GetProperty("name").GetString());
        Assert.Equal(["steam:814380", "steam:1245620"], [.. list[0].GetProperty("gameIds").EnumerateArray().Select(e => e.GetString())]);
        Assert.False(list[0].GetProperty("collapsed").GetBoolean());
        Assert.Equal("f-coop", list[1].GetProperty("id").GetString());
        Assert.True(list[1].GetProperty("collapsed").GetBoolean());

        using var lastSeenDoc = System.Text.Json.JsonDocument.Parse(System.Text.Json.JsonSerializer.Serialize("2026-12-09T12:34:56.1234567Z"));
        service.SetUiPrefs(new Dictionary<string, System.Text.Json.JsonElement>(StringComparer.Ordinal)
        {
            ["capturesLastSeen"] = lastSeenDoc.RootElement.Clone(),
        });
        var reloadedCaptures = new SettingsService();
        reloadedCaptures.Load();
        Assert.True(reloadedCaptures.Current.UiPrefs.TryGetValue("capturesLastSeen", out var lastSeen));
        Assert.Equal("2026-12-09T12:34:56.1234567Z", lastSeen.GetString());
    }

    [Fact]
    public void The_picked_layouts_round_trip_through_SetUiPrefs()
    {
        var service = new SettingsService();
        service.Load();
        using var layouts = System.Text.Json.JsonDocument.Parse("""{"library":"album"}""");
        service.SetUiPrefs(new Dictionary<string, System.Text.Json.JsonElement>(StringComparer.Ordinal)
        {
            ["layouts"] = layouts.RootElement.Clone(),
        });

        var reloaded = new SettingsService();
        reloaded.Load();
        Assert.True(reloaded.Current.UiPrefs.TryGetValue("layouts", out var kept));
        Assert.Equal("album", kept.GetProperty("library").GetString());
    }


}
