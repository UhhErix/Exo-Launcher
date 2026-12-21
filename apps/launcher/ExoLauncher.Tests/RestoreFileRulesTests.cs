using System.Text;
using System.Text.Json.Nodes;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// What a restore keeps from the backup's files. Ways this could fail: a session the backup held open is restored, so this PC
/// counts it again (another PC's checkpoint, a second credit); an install folder from another PC is restored although it is not
/// on this one (every install then goes to a missing place); a ledger line this Launcher would not write is restored and counted.
/// Fixture folders and minutes are made up.
/// </summary>
public sealed class RestoreFileRulesTests
{
    private static JsonNode Prepared(string name, string json) =>
        JsonNode.Parse(Encoding.UTF8.GetString(LauncherBackup.Prepare(name, Encoding.UTF8.GetBytes(json), null)))!;

    [Fact]
    public void ARestoredPlaytimeFileDropsTheSessionsItHeldOpen()
    {
        var restored = Prepared("playtime.json", "{\"minutes\":{\"steam:1\":5},\"activeSessions\":{\"steam:1\":{\"startUtc\":\"2026-11-09T10:00:00Z\",\"checkpointUtc\":\"2026-11-09T10:30:00Z\"}}}");

        Assert.Equal(5, restored["minutes"]!["steam:1"]!.GetValue<int>());
        Assert.False(restored.AsObject().ContainsKey("activeSessions"));
    }

    [Fact]
    public void AMissingInstallRootIsDroppedAndAnExistingOneKept()
    {
        var missing = Path.Combine(Path.GetTempPath(), "exo-no-such-root-" + Guid.NewGuid().ToString("N"));
        var present = Path.GetTempPath();

        var gone = Prepared("settings.json", new JsonObject { ["defaultInstallRoot"] = missing }.ToJsonString());
        var kept = Prepared("settings.json", new JsonObject { ["defaultInstallRoot"] = present }.ToJsonString());

        Assert.False(gone.AsObject().ContainsKey("defaultInstallRoot"));
        Assert.Equal(present, kept["defaultInstallRoot"]!.GetValue<string>());
    }

    [Fact]
    public void AnInstallRootOnAShareIsDroppedWithoutBeingProbed()
    {
        var share = "\\\\attacker\\share";

        var restored = Prepared("settings.json", new JsonObject { ["defaultInstallRoot"] = share }.ToJsonString());

        Assert.False(restored.AsObject().ContainsKey("defaultInstallRoot"));
    }

    [Fact]
    public void ARiotAccountsPastHoursAreRestoredWholeNeverMixedWithTheOnesHere()
    {
        const string here = "{\"riotSeeds\":{\"riot:valorant@aaaaaaaaaaaaaaaaaaaaaaaa\":{\"minutes\":6000,\"savedUtc\":\"2026-12-10T00:00:00.0000000+00:00\",\"since\":30},\"riot:valorant@bbbbbbbbbbbbbbbbbbbbbbbb\":{\"minutes\":100,\"savedUtc\":\"2026-12-01T00:00:00.0000000+00:00\",\"since\":900}}}";
        const string backup = "{\"riotSeeds\":{\"riot:valorant@aaaaaaaaaaaaaaaaaaaaaaaa\":{\"minutes\":14415,\"savedUtc\":\"2026-12-01T00:00:00.0000000+00:00\",\"since\":500},\"riot:valorant@bbbbbbbbbbbbbbbbbbbbbbbb\":{\"minutes\":9000,\"savedUtc\":\"2026-12-05T00:00:00.0000000+00:00\",\"since\":15},\"riot:league_of_legends@aaaaaaaaaaaaaaaaaaaaaaaa\":{\"minutes\":240,\"savedUtc\":\"2026-12-02T00:00:00.0000000+00:00\",\"since\":0}}}";

        var seeds = JsonNode.Parse(Encoding.UTF8.GetString(LauncherBackup.Prepare("playtime.json", Encoding.UTF8.GetBytes(backup), Encoding.UTF8.GetBytes(here))))!["riotSeeds"]!;

        var kept = seeds["riot:valorant@aaaaaaaaaaaaaaaaaaaaaaaa"]!;
        Assert.Equal((6000, 30), (kept["minutes"]!.GetValue<int>(), kept["since"]!.GetValue<int>()));
        var newer = seeds["riot:valorant@bbbbbbbbbbbbbbbbbbbbbbbb"]!;
        Assert.Equal((9000, 15), (newer["minutes"]!.GetValue<int>(), newer["since"]!.GetValue<int>()));
        Assert.Equal(240, seeds["riot:league_of_legends@aaaaaaaaaaaaaaaaaaaaaaaa"]!["minutes"]!.GetValue<int>());
    }
}
