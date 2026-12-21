using System.Text.Json;
using System.Text.RegularExpressions;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// What the bridge lets the page see of a game and of a failure: never a file path (AGENTS.md). Ways this could fail: a new
/// field copies an adapter's string straight across, a local game's program path rides in launchTarget, an exception's own
/// message (a path, a host, a JSON path) is sent as the error.
/// </summary>
public sealed class BridgeToPageTests
{
    private const string Program = @"C:\Users\Someone\Games\Portable Game\game.exe";

    private static GameEntry LocalGame() => new()
    {
        Id = "local:1",
        Title = "Portable Game",
        Store = StoreKind.Local,
        Installed = true,
        Path = @"C:\Users\Someone\Games\Portable Game",
        LaunchTarget = Program,
        Status = @"Ready (C:\Users\Someone\Games\Portable Game)",
        LaunchNote = @"Starts " + Program + " directly.",
        Deps = [@"vcredist at \\server\share\vc.exe", "DirectX"],
        Variants =
        [
            new GameVariant { Id = "local:1", Store = StoreKind.Local, Installed = true, Path = @"C:\Games\x", LaunchTarget = Program, Status = @"D:\x\y.log failed" },
        ],
    };

    [Fact]
    public void ProjectingAFullSteamLibraryKeepsOnlyThePageData()
    {
        var games = Enumerable.Range(1, 219).Select(i => new GameEntry
        {
            Id = $"steam:{9100000 + i}",
            Title = $"The Long Voyage: Chapter {i}",
            Store = StoreKind.Steam,
            Installed = true,
            Owned = true,
            LaunchTarget = (9100000 + i).ToString(),
        }).ToArray();
        static GamePageDto Project(GameEntry game) =>
            WebHostBridge.GameForPage(game, default, static _ => default, display: AntiCheatCheck.PeekDisplay);

        foreach (var game in games) _ = Project(game);
        var cards = new GamePageDto[games.Length];
        var before = GC.GetAllocatedBytesForCurrentThread();
        for (var i = 0; i < games.Length; i++) cards[i] = Project(games[i]);
        var bytes = GC.GetAllocatedBytesForCurrentThread() - before;

        for (var i = 0; i < games.Length; i++)
        {
            Assert.Equal(games[i].Title, cards[i].Title);
            Assert.Equal(games[i].LaunchTarget, cards[i].LaunchTarget);
            Assert.Equal("play", cards[i].PrimaryAction);
            Assert.Equal("unknown", cards[i].AntiCheatClass);
        }
        TestContext.Current.TestOutputHelper?.WriteLine($"219 cards allocated {bytes} bytes");
        Assert.True(bytes <= 400 * cards.Length, $"219 cards allocated {bytes} bytes");
    }

    [Fact]
    public void NoFieldOfAMappedGameCarriesAFilePath()
    {
        var json = JsonSerializer.Serialize(WebHostBridge.GameForPage(LocalGame(), new GameRunState(false, false), _ => new GameRunState(false, false)));
        using var doc = JsonDocument.Parse(json);
        var strings = new List<(string Path, string Value)>();
        Walk(doc.RootElement, "", strings);
        Assert.NotEmpty(strings);
        foreach (var (path, value) in strings)
            Assert.False(Regex.IsMatch(value, @"[A-Za-z]:[\\/]|\\\\"), $"{path} reaches the page with a file path: {value}");
    }

    [Fact]
    public void GroupedCopiesProjectIndependentActionsAndDetails()
    {
        const string title = "My Adventure";
        var shared = new GameEntry
        {
            Id = "steam:9401842", Title = title, Store = StoreKind.Steam,
            Installed = true, Owned = true, FamilyShared = true, SharedBy = "Sam",
            EntitlementState = EntitlementState.Owned, LaunchTarget = "9401842",
            LaunchNote = "Start through Steam.", Deps = ["Steam client", "DirectX"],
            Includes = [new IncludedGame("400", "Another Adventure")],
            PlaytimeMinutes = 70, SizeBytes = 3456, LastPlayedUtc = DateTimeOffset.UnixEpoch,
        };
        var local = new GameEntry
        {
            Id = "local:other", Title = title, Store = StoreKind.Local,
            Installed = true, PlaytimeMinutes = 32, PlaytimeSeedMinutes = 27, PlaytimeKind = PlaytimeKind.Estimated,
            LaunchTarget = Program, LaunchNote = "Start locally.", Status = "Ready to play",
        };
        var sale = new GameEntry
        {
            Id = "riot:valorant", Title = title, Store = StoreKind.Riot, Owned = false, SharedBy = "Stale lender",
            LaunchTarget = "valorant", EntitlementState = EntitlementState.NotOwned,
        };
        var card = Assert.Single(LibraryService.GroupVariants([shared, local, sale]));
        var seen = new HashSet<string>();
        var page = WebHostBridge.GameForPage(card, default, item => new GameRunState(item.Id == local.Id, false),
            copy => { seen.Add(copy.Id); return null; });
        Assert.Equal(102, page.PlaytimeMinutes);
        var copies = JsonSerializer.SerializeToElement(page).GetProperty("variants").EnumerateArray()
            .ToDictionary(copy => copy.GetProperty("id").GetString()!);
        var steam = copies[shared.Id];
        Assert.True(steam.GetProperty("familyShared").GetBoolean());
        Assert.Equal("Sam", steam.GetProperty("sharedBy").GetString());
        Assert.Equal(3456, steam.GetProperty("sizeBytes").GetInt64());
        Assert.False(steam.GetProperty("sizeApproximate").GetBoolean());
        Assert.Equal("Steam client", steam.GetProperty("deps")[0].GetString());
        Assert.Equal("Another Adventure", steam.GetProperty("includes")[0].GetProperty("title").GetString());
        Assert.Equal("Start through Steam.", steam.GetProperty("launchNote").GetString());
        Assert.Equal(70, steam.GetProperty("playtimeMinutes").GetInt32());
        Assert.Null(steam.GetProperty("buyUrl").GetString());
        var portable = copies[local.Id];
        Assert.Null(portable.GetProperty("launchTarget").GetString());
        Assert.Equal("Start locally.", portable.GetProperty("launchNote").GetString());
        Assert.True(portable.GetProperty("isRunning").GetBoolean());
        Assert.Equal(27, portable.GetProperty("playtimeSeedMinutes").GetInt32());
        Assert.Equal("estimated", portable.GetProperty("playtimeKind").GetString());
        Assert.Equal(JsonValueKind.Null, portable.GetProperty("includes").ValueKind);
        Assert.Equal(JsonValueKind.Null, portable.GetProperty("sizeBytes").ValueKind);
        Assert.Empty(portable.GetProperty("tags").EnumerateArray());
        var riot = copies[sale.Id];
        Assert.Null(riot.GetProperty("sharedBy").GetString());
        Assert.False(riot.GetProperty("familyShared").GetBoolean());
        Assert.Equal("competitivePvpOnline", riot.GetProperty("antiCheatClass").GetString());
        Assert.Equal("https://playvalorant.com/", riot.GetProperty("buyUrl").GetString());
        Assert.True(seen.SetEquals(copies.Keys));
    }

    [Fact]
    public void GroupedDetailsNeverForwardPathsOrCredentialsThroughPurchaseLinksOrNestedFields()
    {
        const string rejected = "PrivateAccount";
        var unsafeGame = new GameEntry
        {
            Id = "epic:catalog:entry", Store = StoreKind.Epic, Title = "Adventure", Owned = false,
            FamilyShared = true, SharedBy = @"C:\Users\PrivateAccount\Lender",
            LaunchTarget = "https://example.org/launch?access_token=PrivateAccount",
            LaunchNote = "Bearer PrivateAccount", Status = "Missing //server/share/PrivateAccount",
            Deps = [@"Start C:\PrivateAccount\missing.exe", "DirectX", "File://server/share/PrivateAccount"],
            Includes = [new IncludedGame("200", @"D:\PrivateAccount\Game"), new IncludedGame(@"E:\PrivateAccount", "Another")],
        };
        var safe = new GameEntry { Id = "steam:400", Store = StoreKind.Steam, Title = unsafeGame.Title };
        var grouped = Assert.Single(LibraryService.GroupVariants([safe, unsafeGame]));
        foreach (var game in new[] { unsafeGame, grouped })
        {
            var page = WebHostBridge.GameForPage(game, default, static _ => default, static _ => null);
            var json = JsonSerializer.Serialize(page);
            Assert.DoesNotContain(rejected, Uri.UnescapeDataString(json), StringComparison.OrdinalIgnoreCase);
            Assert.Contains("DirectX", json, StringComparison.Ordinal);
        }
        Assert.Null(WebHostBridge.PageTarget("file:///C:/Users/Player/Folder"));
        Assert.Null(WebHostBridge.PageTarget("steam://run/400?access_token=PrivateAccount"));
        Assert.Null(WebHostBridge.PageTarget("custom:C%3A%5CUsers%5CPrivateAccount"));
        Assert.Equal("steam://rungameid/400", WebHostBridge.PageTarget("steam://rungameid/400"));
    }

    [Fact]
    public void ChangingThePreferredStoreKeepsTheLibraryCardIdAndTheCombinedHours()
    {
        var steam = new GameEntry { Id = "steam:400", Title = "Adventure", Store = StoreKind.Steam, Installed = true, Owned = true, PlaytimeMinutes = 64 };
        var local = new GameEntry { Id = "local:one", Title = steam.Title, Store = StoreKind.Local, Installed = true, Owned = true, PlaytimeMinutes = 35 };
        var card = Assert.Single(LibraryService.GroupVariants([steam, local]));
        var other = card.Variants.Single(variant => variant.Id != card.Id);
        var preferred = LibraryService.SelectPreferredSource(card,
            new Dictionary<string, string> { [card.CanonicalTitleKey!] = other.Id });
        Assert.Equal(other.Id, preferred.Id);
        var stable = LibraryService.LibraryCardForPage(preferred);
        Assert.Equal(card.Id, stable.Id);
        Assert.Equal(card.Store, stable.Store);
        Assert.Equal(99, stable.PlaytimeMinutes);
        Assert.Same(card.Variants, stable.Variants);
        Assert.Same(card, LibraryService.LibraryCardForPage(card));
    }

    [Fact]
    public void AStoreIdStillReachesThePage()
    {
        var steam = new GameEntry { Id = "steam:620", Title = "Portal 2", Store = StoreKind.Steam, LaunchTarget = "620", Status = "Ready" };
        var json = JsonSerializer.Serialize(WebHostBridge.GameForPage(steam, new GameRunState(false, false), _ => new GameRunState(false, false)));
        using var doc = JsonDocument.Parse(json);
        Assert.Equal("620", doc.RootElement.GetProperty("launchTarget").GetString());
        Assert.Equal("Ready", doc.RootElement.GetProperty("status").GetString());
    }

    [Fact]
    public void ATextWithAPathInItIsDroppedWholeAndOtherTextStays()
    {
        Assert.Equal("", WebHostBridge.PageText(@"Could not read C:\Program Files\Some Game\a.dll next to the game."));
        Assert.Equal("", WebHostBridge.PageText(@"Missing \\server\share\x"));
        Assert.Equal("Ready to play", WebHostBridge.PageText("Ready to play"));
        Assert.Equal("", WebHostBridge.PageText(null));
    }

    private static Exception Thrown(Action what)
    {
        try { what(); } catch (Exception ex) { return ex; }
        throw new InvalidOperationException("nothing was thrown");
    }

    // Stands for a service: Exo's own code throwing a sentence it wrote for the player.
    private static void ExoServiceFails(string sentence) => throw new InvalidOperationException(sentence);

    [Fact]
    public void AnInvalidOperationExoThrewKeepsItsSentenceButTheSameTypeFromAFrameworkDoesNot()
    {
        const string generic = "Exo could not finish that.";
        Assert.Equal("Windows doesn't see the Xbox controller. Connect it and try again.",
            WebHostBridge.UserMessage(Thrown(() => ExoServiceFails("Windows doesn't see the Xbox controller. Connect it and try again.")), generic));
        Assert.Equal("That backup is not Exo's.",
            WebHostBridge.UserMessage(Thrown(() => throw new InvalidDataException("That backup is not Exo's.")), generic));
        // The same exception types thrown by the framework say nothing of their own.
        var frameworkInvalidOperation = Thrown(() => new List<int>().First());
        Assert.IsType<InvalidOperationException>(frameworkInvalidOperation);
        Assert.Equal(generic, WebHostBridge.UserMessage(frameworkInvalidOperation, generic));
        var frameworkInvalidData = Thrown(() => new System.IO.Compression.ZipArchive(new MemoryStream([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24])));
        Assert.IsType<InvalidDataException>(frameworkInvalidData);
        Assert.Equal(generic, WebHostBridge.UserMessage(frameworkInvalidData, generic));
    }

    [Fact]
    public void ASentenceExoThrewStillLosesAPathTheUserNameOrAToken()
    {
        const string generic = "Exo could not finish that.";
        Assert.Equal(generic, WebHostBridge.UserMessage(Thrown(() => ExoServiceFails(@"Cannot use C:\Users\Someone\x here.")), generic));
        Assert.Equal(generic, WebHostBridge.UserMessage(Thrown(() => ExoServiceFails("Could not open the folder of " + Environment.UserName + ".")), generic));
        Assert.Equal(generic, WebHostBridge.UserMessage(Thrown(() => ExoServiceFails("The sign-in 0123456789abcdef0123456789abcdef0123 was refused.")), generic));
        Assert.Equal(generic, WebHostBridge.UserMessage(Thrown(() => ExoServiceFails("")), generic));
    }

    [Fact]
    public void TenRealServiceSentencesPassAsWrittenWhenExoThrowsThem()
    {
        // Ten of the plain sentences Exo's services throw today (picked from the code), thrown from Exo code, through the same check.
        string[] sentences =
        [
            "Windows doesn't see the Xbox controller. Connect it and try again.",
            "Exo doesn't read this controller yet.",
            "Exo couldn't open the controller.",
            "Legendary did not start.",
            "gogdl did not start.",
            "Exo Capture did not start.",
            "Exo Capture is not running.",
            "Update redirected too many times.",
            "Windows did not start the verified installer.",
            "Your graphics driver didn't answer. Try again.",
        ];
        foreach (var sentence in sentences)
            Assert.Equal(sentence, WebHostBridge.UserMessage(Thrown(() => ExoServiceFails(sentence)), "generic"));
    }

    [Fact]
    public void OtherExceptionsSayNothingOfTheirOwn()
    {
        const string generic = "Exo could not finish that.";
        foreach (Exception other in new Exception[]
        {
            new IOException(@"The process cannot access 'C:\Users\Someone\a.db'."),
            new JsonException("The JSON value could not be converted. Path: $.secret.name"),
            new System.Runtime.InteropServices.COMException(@"Cannot find D:\z\q.dll", unchecked((int)0x80070002)),
            new ArgumentException("Value cannot be null. (Parameter 'token')"),
            new InvalidOperationException("never thrown, so not known to be Exo's"),
        })
            Assert.Equal(generic, WebHostBridge.UserMessage(other, generic));
    }
    [Fact]
    public void CommonWindowsFailuresSayWhatHappenedAndWhatToDo()
    {
        Assert.Equal(WebHostBridge.DriveFull, WebHostBridge.UserMessage(new IOException(@"There is not enough space on the disk. : 'D:\x'", unchecked((int)0x80070070)), "g"));
        Assert.Equal(WebHostBridge.NoInternet, WebHostBridge.UserMessage(new HttpRequestException("No such host is known. (internal.example:443)"), "g"));
        Assert.Equal(WebHostBridge.FileInUse, WebHostBridge.UserMessage(new IOException(@"sharing violation on 'C:\Games\x.pak'", unchecked((int)0x80070020)), "g"));
        Assert.Equal(WebHostBridge.FileInUse, WebHostBridge.UserMessage(new IOException("lock violation", unchecked((int)0x80070021)), "g"));
        Assert.Equal(WebHostBridge.AccessRefused, WebHostBridge.UserMessage(new UnauthorizedAccessException(@"Access to 'C:\x' is denied."), "g"));
        Assert.Equal(WebHostBridge.AccessRefused, WebHostBridge.UserMessage(new System.ComponentModel.Win32Exception(5), "g"));
        Assert.Equal(WebHostBridge.PromptDeclined, WebHostBridge.UserMessage(new System.ComponentModel.Win32Exception(1223), "g"));
        Assert.Equal(WebHostBridge.TookTooLong, WebHostBridge.UserMessage(new TimeoutException(@"Timed out at \\server\x"), "g"));
        Assert.Equal("g", WebHostBridge.UserMessage(new System.ComponentModel.Win32Exception(2), "g"));
        // None of them carries a path, a host or the exception's own words, so each passes the page's own filter.
        foreach (var line in new[] { WebHostBridge.DriveFull, WebHostBridge.FileInUse, WebHostBridge.AccessRefused, WebHostBridge.PromptDeclined, WebHostBridge.NoInternet, WebHostBridge.TookTooLong })
            Assert.Equal(line, WebHostBridge.Safe(line));
    }

    [Theory]
    [InlineData("Sale details at https://store.steampowered.com/app/620/ today", "Sale details at https://store.steampowered.com/app/620/ today")]
    [InlineData("See http://example.com/Users/a/b", "See http://example.com/Users/a/b")]
    [InlineData(@"Open \\server\share\games", "")]
    [InlineData("Open //server/share/games", "")]
    [InlineData("Saved in C:/Users/Someone/Games", "")]
    [InlineData("Saved in /Users/Someone/Games", "")]
    [InlineData("Saved in ~/Games/x", "")]
    public void AUrlIsNotAPathButSharesAndProfilePathsAre(string text, string expected) =>
        Assert.Equal(expected, WebHostBridge.PageText(text));

    private static void Walk(JsonElement e, string path, List<(string, string)> into)
    {
        switch (e.ValueKind)
        {
            case JsonValueKind.String: into.Add((path, e.GetString()!)); break;
            case JsonValueKind.Object: foreach (var p in e.EnumerateObject()) Walk(p.Value, path + "." + p.Name, into); break;
            case JsonValueKind.Array: var i = 0; foreach (var x in e.EnumerateArray()) Walk(x, path + "[" + i++ + "]", into); break;
        }
    }
}
