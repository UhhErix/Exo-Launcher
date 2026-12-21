using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class GenreLabelTests
{
    [Theory]
    [InlineData("shooter", "Shooter")]
    [InlineData("driving", "Driving")]
    [InlineData("action rpg", "Action RPG")]
    [InlineData("hack and slash", "Hack and Slash")]
    [InlineData("shoot 'em up", "Shoot 'em Up")]
    [InlineData("Free to Play", "Free to Play")]
    [InlineData("MMORPG", "MMORPG")]
    [InlineData("eSports", "eSports")]
    [InlineData("  battle   royale ", "Battle Royale")]
    public void AGenreReadsAsALabel(string genre, string label) =>
        Assert.Equal(label, GameDetailsParsers.GenreLabel(genre));

    [Theory]
    [InlineData("Psyonix LLC", "Psyonix")]
    [InlineData("Valve Corporation", "Valve")]
    [InlineData("Square Enix Co., Ltd.", "Square Enix")]
    [InlineData("Bandai Namco Entertainment Inc., FromSoftware Inc.", "Bandai Namco Entertainment, FromSoftware")]
    [InlineData("Mojang AB", "Mojang")]
    [InlineData("Treyarch, Raven Software, Beenox", "Treyarch, Raven Software, Beenox")]
    [InlineData("Riot Games", "Riot Games")]
    [InlineData("Inc.", "Inc.")]
    [InlineData("IO Interactive A/S", "IO Interactive")]
    [InlineData("Ghost Ship Games ApS", "Ghost Ship Games")]
    [InlineData("Paradox Interactive AB (publ)", "Paradox Interactive")]
    [InlineData("505 Games S.p.A.", "505 Games")]
    [InlineData("Bohemia Interactive a.s.", "Bohemia Interactive")]
    [InlineData("Warhorse Studios s.r.o.", "Warhorse Studios")]
    [InlineData("Remedy Entertainment Plc", "Remedy Entertainment")]
    [InlineData("Funcom Oslo AS", "Funcom Oslo")]
    [InlineData("Housemarque Oy", "Housemarque")]
    [InlineData("Keen Games GmbH & Co. KG", "Keen Games")]
    [InlineData("Guerrilla Games B.V., Sony Interactive Entertainment LLC", "Guerrilla Games, Sony Interactive Entertainment")]
    public void AStudioReadsWithoutItsLegalForm(string names, string label) =>
        Assert.Equal(label, GameDetailsParsers.CompanyLabel(names));

    [Fact]
    public void TheDetailsSentToTheInterfaceCarryCleanLabels()
    {
        var dto = WebHostBridge.MapGameDetails(new GameDetailsRecord
        {
            Id = "riot:valorant",
            Ok = true,
            Genres = ["shooter", "Shooter", " ", "tactical fps"],
            Developer = "Psyonix LLC",
            Publisher = "  ",
        });

        Assert.Equal(["Shooter", "Tactical FPS"], dto.Genres);
        Assert.Equal("Psyonix", dto.Developer);
        Assert.Null(dto.Publisher);
    }
}