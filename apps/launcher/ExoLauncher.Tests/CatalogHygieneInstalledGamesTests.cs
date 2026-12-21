using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// A game the player has installed is never hidden from the Library by an ordinary word in its name. Ways this could fail:
/// - "Blueprint Tycoon", "Shader Wars" or "Editor Simulator" from GOG, Epic or a local folder vanish because the Unreal
///   Marketplace list holds the words blueprint, shader and editor;
/// - the exemption is too wide and Unreal Engine itself, or an uninstalled marketplace asset, appears among the games.
/// </summary>
public sealed class CatalogHygieneInstalledGamesTests
{
    [Theory]
    [InlineData(StoreKind.Gog)]
    [InlineData(StoreKind.Epic)]
    [InlineData(StoreKind.Local)]
    [InlineData(StoreKind.Steam)]
    public void AnInstalledGameWithAMarkerWordInItsNameStaysInTheLibrary(StoreKind store)
    {
        foreach (var title in new[] { "Blueprint Tycoon", "Shader Wars", "Editor Simulator", "Template Wars" })
        {
            var game = new GameEntry { Id = store + ":" + title, Title = title, Store = store, Installed = true, Owned = true };
            Assert.True(CatalogHygiene.KeepLibraryEntry(game, showTools: false), store + " " + title);
        }
    }

    [Fact]
    public void AnEpicRowThatIsInstalledIsKeptAndAnUninstalledMarketplaceAssetIsNot()
    {
        Assert.True(CatalogHygiene.KeepEpicRow("Blueprint Tycoon", ["games"], installed: true));
        Assert.False(CatalogHygiene.KeepEpicRow("Blueprint Starter Kit", ["games"], installed: false));
    }

    [Fact]
    public void OnlyMultiwordMarketplacePhrasesCanIgnoreInternalWhitespace()
    {
        foreach (var installed in new[] { false, true })
        {
            foreach (var gap in new[] { "", " ", "   ", "\t", "\r\n", "\u00a0", "\u2007", "\u202f", "\u3000" })
            {
                Assert.True(CatalogHygiene.IsMarketplaceOrEngineTitle("Custom AcTor" + gap + "Locker", installed));
                Assert.True(CatalogHygiene.IsMarketplaceOrEngineTitle("a i" + gap + "for" + gap + "NPC", installed));
                Assert.Equal(!installed, CatalogHygiene.IsMarketplaceOrEngineTitle("MySTARTER" + gap + "Game", installed));
                Assert.Equal(!installed && gap.EndsWith(' '), CatalogHygiene.IsMarketplaceOrEngineTitle("A" + gap + "tool", installed));
                if (gap.Length > 0)
                    Assert.False(CatalogHygiene.IsMarketplaceOrEngineTitle("Plu" + gap + "gin", installed));
            }
            foreach (var gap in new[] { ".", "-", "\u200b", "™", "_" })
                Assert.False(CatalogHygiene.IsMarketplaceOrEngineTitle("Actor" + gap + "Locker", installed));
        }
    }

    [Fact]
    public void FilteringAnOrdinaryTitleDoesNotAllocatePerMarketplaceTerm()
    {
        var names = Enumerable.Range(0, 256).Select(i => "The Great Adventure " + i).ToArray();
        foreach (var name in names) Assert.False(CatalogHygiene.IsMarketplaceOrEngineTitle(name));
        var before = GC.GetAllocatedBytesForCurrentThread();
        var found = 0;
        foreach (var name in names)
            if (CatalogHygiene.IsMarketplaceOrEngineTitle(name)) found++;
        var bytes = GC.GetAllocatedBytesForCurrentThread() - before;
        Assert.Equal(0, found);
        Assert.True(bytes < 256 * 1024, $"Catalog filtering allocated {bytes} bytes for {names.Length} titles");
    }

    [Fact]
    public void OwnedExtrasMatchCompleteWordsAndSuffixesAtTitleBoundaries()
    {
        foreach (var pad in new[] { "", "   ", "...", "—", "\u3000" })
        foreach (var gap in new[] { " ", " :: ", "™", "-", "…", "\r\n", "/.", "\u00a0" })
        foreach (var game in new[] { "A", "F1", "第4章", "École", new string('a', 254), new string('b', 255), new string('x', 4096) })
        {
            var stem = pad + game + gap;
            Assert.True(CatalogHygiene.IsOwnedExtraTitle(stem + "BONUS" + gap + "content" + pad));
            Assert.True(CatalogHygiene.IsOwnedExtraTitle(stem + "ART" + gap + "book" + gap + "Edition" + pad));
            Assert.True(CatalogHygiene.IsOwnedExtraTitle(stem + "Trailer" + pad));
            Assert.True(CatalogHygiene.IsOwnedExtraTitle(stem + "OST" + pad));
            Assert.False(CatalogHygiene.IsOwnedExtraTitle(stem + "Trailer" + gap + "Park" + pad));
            Assert.False(CatalogHygiene.IsOwnedExtraTitle(stem + "Cost" + pad));
            Assert.False(CatalogHygiene.IsOwnedExtraTitle(stem + "Art" + gap + "Bookstore" + pad));
        }
    }

    [Fact]
    public void TheEnginesOwnNamesAreHiddenEvenWhenInstalled()
    {
        var engine = new GameEntry { Id = "epic:ue", Title = "Unreal Engine 5.4", Store = StoreKind.Epic, Installed = true, Owned = true };
        Assert.False(CatalogHygiene.KeepLibraryEntry(engine, showTools: false));
        Assert.False(CatalogHygiene.KeepEpicRow("Unreal Engine 5.4", ["engines"], installed: true));
    }

    [Fact]
    public void AnUninstalledOwnedMarketplaceAssetStaysOutOfTheLibrary()
    {
        var asset = new GameEntry { Id = "epic:asset", Title = "Blueprint Starter Kit", Store = StoreKind.Epic, Installed = false, Owned = true };
        Assert.False(CatalogHygiene.KeepLibraryEntry(asset, showTools: false));
    }
}
