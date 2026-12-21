using ExoLauncher.Adapters;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// Ways Steam Family titles can go missing or be shown wrong:
/// - localconfig FamilyGroup: members outside the block count; group 0 (no family) still reads as a
///   family; an unclosed block throws; the account's own id is missing from the set;
/// - family set: titles the account owns itself are labeled family (owned must win); a client-only
///   answer (no Web API list) labels every licensed title family; no family still yields family titles;
/// - manifest LastOwner: the account itself, a stranger, or a malformed id reads as a family lender;
/// - rows: a family DLC, soundtrack or child app becomes a row; a family title already present from
///   its manifest is listed twice; a family row cannot install or is not marked family;
/// - reconcile: a not-installed or downloading title loses its appinfo type, so hygiene drops it.
/// </summary>
public sealed class SteamFamilyLibraryTests
{
    // The shape of localconfig.vdf's FamilyGroup block on a real PC; ids replaced.
    private const string LocalConfig = """
        "UserLocalConfigStore"
        {
          "WebStorage"
          {
            "HintAppsToPreload" ""
          }
          "FamilyGroup"
          {
            "version"   "1"
            "groupid"   "10001"
            "name"    "Family"
            "country"   ""
            "role"    "1"
            "members"
            {
              "0"
              {
                "accountid"   "100"
                "role"    "1"
              }
              "1"
              {
                "accountid"   "200"
                "role"    "1"
              }
              "2"
              {
                "accountid"   "300"
                "role"    "2"
              }
            }
          }
          "friends" { "accountid" "999" }
        }
        """;

    private const string Self = "76561197960265828"; // account 100
    private const string Lender = "76561197960265928"; // account 200

    [Fact]
    public void FamilyMembersAreTheFamilyGroupBlocksOnly()
    {
        Assert.Equal(["100", "200", "300"], SteamPlaytime.ParseFamilyMembers(LocalConfig).Order(StringComparer.Ordinal));
        Assert.Empty(SteamPlaytime.ParseFamilyMembers(LocalConfig.Replace("\"10001\"", "\"0\"", StringComparison.Ordinal)));
        Assert.Empty(SteamPlaytime.ParseFamilyMembers("\"UserLocalConfigStore\" { \"apps\" { } }"));
        Assert.Empty(SteamPlaytime.ParseFamilyMembers("\"FamilyGroup\" { \"groupid\" \"5\" \"members\" {"));
    }

    [Fact]
    public void FamilyMemberNamesAreTheFamilyBlocksOnly()
    {
        var text = LocalConfig
            .Replace("\"accountid\"   \"100\"", "\"accountid\"   \"100\"\n \"name\" \"Me\"", StringComparison.Ordinal)
            .Replace("\"accountid\"   \"200\"", "\"accountid\"   \"200\"\n \"avatar\" \"ab\"\n \"name\" \"Sam \\\"S\\\"\"", StringComparison.Ordinal);

        var names = SteamPlaytime.ParseFamilyMemberNames(text);

        Assert.Equal("Me", names["100"]);
        Assert.Equal("Sam \\\"S\\\"", names["200"]);
        Assert.False(names.ContainsKey("300"));   // no name in its block
        Assert.False(names.ContainsKey("999"));   // a friend, not a member
        Assert.Empty(SteamPlaytime.ParseFamilyMemberNames(text.Replace("\"10001\"", "\"0\"", StringComparison.Ordinal)));
    }

    [Fact]
    public void FamilyTitlesFromTheClientAreLicensedButNotOwnedAndOwnedWins()
    {
        var client = new HashSet<string> { "10", "20", "30" };
        var webApi = new HashSet<string> { "10", "40" };

        Assert.Equal(["20", "30"], Ids(SteamFamilyLibrary.Resolve(null, client, webApi, true, false, null)));
        Assert.Empty(Ids(SteamFamilyLibrary.Resolve(null, client, webApi, false, false, null)));
        Assert.Empty(Ids(SteamFamilyLibrary.Resolve(null, client, null, true, false, null)));
        Assert.Empty(Ids(SteamFamilyLibrary.Resolve(null, null, webApi, true, false, null)));
    }

    private static string[] Ids(SteamFamilyLibrary.Resolved resolved) => resolved.AppIds.Order(StringComparer.Ordinal).ToArray();

    [Theory]
    [InlineData(Lender, true)]
    [InlineData(Self, false)]
    [InlineData("76561197960266128", false)] // account 400, not in the family
    [InlineData("0", false)]
    [InlineData("not-an-id", false)]
    [InlineData(null, false)]
    public void LastOwnerIsALenderOnlyWhenAnotherMember(string? lastOwner, bool expected) =>
        Assert.Equal(expected, SteamAccountLibrary.LastOwnerIsFamilyMember(
            lastOwner, Self, SteamPlaytime.ParseFamilyMembers(LocalConfig)));

    [Theory]
    [InlineData("OwnerSteamID", "76561197960266128")]
    [InlineData("SharedBy", "Some other player")]
    [InlineData("BorrowedFrom", "76561197960265928")]
    [InlineData("LastOwner", "76561197960266128")]
    public void ManifestFieldsCannotClaimAnotherAccountsLicenseWithoutAConfirmedFamily(string field, string owner)
    {
        var fields = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [field] = owner };
        Assert.False(SteamLibraryExtras.ManifestLooksFamilyShared(fields, Self));
    }

    [Theory]
    [InlineData("LastOwner")]
    [InlineData("OwnerSteamID")]
    [InlineData("SharedBy")]
    [InlineData("BorrowedFrom")]
    public void AManifestLenderMustBelongToTheActiveFamily(string field)
    {
        var members = SteamPlaytime.ParseFamilyMembers(LocalConfig);
        var fields = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [field] = Lender };
        Assert.True(SteamLibraryExtras.ManifestLooksFamilyShared(fields, Self, members));
        Assert.False(SteamLibraryExtras.ManifestLooksFamilyShared(fields, null, members));
        fields[field] = Self;
        Assert.False(SteamLibraryExtras.ManifestLooksFamilyShared(fields, Self, members));
        fields[field] = "100";
        Assert.False(SteamLibraryExtras.ManifestLooksFamilyShared(fields, Self, members));
        fields[field] = "76561197960266128";
        Assert.False(SteamLibraryExtras.ManifestLooksFamilyShared(fields, Self, members));
    }

    [Fact]
    public void AnExplicitClientExclusionOutweighsAnOldFamilyManifest()
    {
        var members = SteamPlaytime.ParseFamilyMembers(LocalConfig);
        var fields = new Dictionary<string, string> { ["LastOwner"] = Lender };
        Assert.True(SteamLibraryExtras.ManifestLooksFamilyShared(fields, Self, members, clientDenied: false));
        Assert.False(SteamLibraryExtras.ManifestLooksFamilyShared(fields, Self, members, clientDenied: true));
    }

    [Fact]
    public async Task OnlyTheUnsubscribedInstallOffersBuyAgainAfterReconciliation()
    {
        var client = await SteamClientIpc.QueryOwnedInBatchesAsync(["10", "20", "30", "40"], batch => Task.FromResult(
            SteamClientIpc.ParseOwnedOutput("""{"owned":[10],"unconfirmed":[20,40],"checked":4,"online":true}""", batch)));
        Assert.NotNull(client);
        var members = SteamPlaytime.ParseFamilyMembers(LocalConfig);
        var fields = new Dictionary<string, string> { ["LastOwner"] = Lender };
        GameEntry Installed(string id, bool hasLender) => new()
        {
            Id = "steam:" + id, Title = "Installed " + id, Store = StoreKind.Steam, Installed = true,
            LaunchTarget = id, Status = "Ready", UpdateAvailable = true,
            FamilyShared = hasLender && SteamLibraryExtras.ManifestLooksFamilyShared(fields, Self, members,
                clientDenied: client.Unsubscribed.Contains(id)),
        };
        var rows = LibraryService.ReconcileSteamOwnership([
            Installed("10", false), Installed("20", true), Installed("30", true),
            Installed("40", false), Installed("50", false),
        ], client.Owned, unsubscribed: client.Unsubscribed);
        Assert.Equal(5, rows.Count);
        Assert.True(rows[0].Owned);
        Assert.True(rows[1] is { Owned: true, FamilyShared: true, UpdateAvailable: true });
        Assert.True(rows[2] is { Owned: false, FamilyShared: false, UpdateAvailable: false });
        Assert.Equal("Buy again", rows[2].Status);
        Assert.NotNull(Storefront.BuyUrl(rows[2]));
        foreach (var row in rows.Skip(3))
        {
            Assert.Equal(EntitlementState.Unverified, row.EntitlementState);
            Assert.True(row.UpdateAvailable);
            Assert.False(row.Owned);
            Assert.Null(Storefront.BuyUrl(row));
        }
    }

    [Fact]
    public void FamilyRowsAreGamesOnlyAndInstallThroughSteam()
    {
        var names = new Dictionary<string, SteamAppInfoNames.Entry>
        {
            ["10"] = new("Owned Game", "game"),
            ["20"] = new("Family Game", "game"),
            ["30"] = new("Family Game Soundtrack", "music"),
            ["40"] = new("Family Game Expansion", "dlc", "20"),
            ["50"] = new("Family Game Bonus", "game", "20"),
            ["60"] = new("Installed Family Game", "game"),
        };
        var licensed = new HashSet<string> { "10", "20", "30", "40", "50", "60" };
        var family = SteamFamilyLibrary.Resolve(null, licensed, new HashSet<string> { "10" }, true, false, null).AppIds;

        var rows = SteamAccountLibrary.UninstalledOwnedGames(
            licensed, new HashSet<string> { "60" }, names, licensed, family);

        Assert.Equal(["steam:10", "steam:20"], rows.Select(row => row.Id).Order(StringComparer.Ordinal));
        var owned = rows.Single(row => row.Id == "steam:10");
        var shared = rows.Single(row => row.Id == "steam:20");
        Assert.False(owned.FamilyShared);
        Assert.True(shared.FamilyShared);
        Assert.True(shared is { Installed: false, Owned: true, CanInstall: true, EntitlementState: EntitlementState.Owned });
        Assert.Equal("20", shared.LaunchTarget);
        Assert.StartsWith("Shared through Steam Family.", shared.LaunchNote, StringComparison.Ordinal);
        Assert.True(CatalogHygiene.KeepLibraryEntry(shared, showTools: true));
    }

    [Fact]
    public void ReconcileKeepsTheTypeSoNotInstalledRowsSurviveHygiene()
    {
        var downloading = new GameEntry
        {
            Id = "steam:20",
            Title = "Family Game",
            Store = StoreKind.Steam,
            Installed = false,
            Owned = true,
            FamilyShared = true,
            EntitlementState = EntitlementState.Owned,
            CanInstall = true,
            LaunchTarget = "20",
            SteamAppType = "game",
            LaunchNote = "Shared through Steam Family. Launches through Steam.",
        };

        var row = Assert.Single(LibraryService.ReconcileSteamOwnership([downloading], new HashSet<string> { "20" }));

        Assert.Equal("game", row.SteamAppType);
        Assert.True(row.FamilyShared);
        Assert.Equal(downloading.LaunchNote, row.LaunchNote);
        Assert.True(CatalogHygiene.KeepLibraryEntry(row, showTools: false));
    }
}
