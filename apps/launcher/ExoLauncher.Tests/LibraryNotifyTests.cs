using System.Text.Json;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// Ways a library update could go unheard: one listener that throws stops the ones after it (a multicast delegate
/// does), or hides the failure from the log so nobody learns the shell stopped refreshing.
/// </summary>
public sealed class LibraryNotifyTests
{
    [Fact]
    public void AListenerThatThrowsDoesNotStopTheOnesAfterIt()
    {
        var heard = new List<string>();
        Action? listeners = () => heard.Add("first");
        listeners += () => throw new InvalidOperationException("broken");
        listeners += () => heard.Add("third");

        LibraryService.NotifyEach(listeners);

        Assert.Equal(["first", "third"], heard);
    }

    [Fact]
    public void NoListenersIsNotAnError() => LibraryService.NotifyEach(null);

    private static LibraryResponseDto Update(string first = "one", string second = "two",
        string store = "steam", string paused = "paused", string queued = "queued") => new()
    {
        Count = 2,
        Games =
        [
            new GamePageDto
            {
                Id = first,
                Stores = ["steam", "gog"],
                Tags = ["action", "racing"],
                Variants =
                [
                    new GameVariantDto
                    {
                        Id = "copy", Tags = ["racing"], Deps = ["Steam client"],
                        Includes = [new GameIncludeDto { AppId = "21", Title = "Another" }],
                    },
                ],
                Includes = [new GameIncludeDto { AppId = "12", Title = "Original" }],
            },
            new GamePageDto { Id = second }
        ],
        Stores = [new { store, signedIn = true }],
        QueuedGameIds = [queued],
        PausedDownloads = [new PausedDownload("game", "Title", "steam", "pause", false, paused)],
    };

    [Fact]
    public void SuppressingARepeatRequiresEveryPublishedGameFieldToMatch()
    {
        var before = Update();
        Assert.False(before.SameUpdateAs(null));
        Assert.True(before.SameUpdateAs(Update()));
        foreach (var select in new Func<GamePageDto, object>[]
                 { g => g, g => g.Variants[0], g => g.Includes![0], g => g.Variants[0].Includes![0] })
        {
            var sample = select(before.Games[0]);
            foreach (var property in sample.GetType().GetProperties().Where(p => p.CanWrite))
            {
                var after = Update();
                var type = Nullable.GetUnderlyingType(property.PropertyType) ?? property.PropertyType;
                object changed = type == typeof(bool) ? true :
                    type == typeof(string) ? "different" :
                    type == typeof(int) ? 12 :
                    type == typeof(long) ? 12L :
                    type == typeof(EntitlementState) ? EntitlementState.Owned :
                    type == typeof(string[]) ? new[] { "different", "entries" } :
                    type == typeof(GameVariantDto[]) ? new GameVariantDto[] { new() { Id = "another" } } :
                    type == typeof(GameIncludeDto[]) ? new GameIncludeDto[] { new() { Title = "Remaster" } } :
                    throw new InvalidOperationException($"Missing mutation for {property}");
                property.SetValue(select(after.Games[0]), changed);
                var field = $"{sample.GetType().Name}.{property.Name}";
                Assert.NotEqual(JsonSerializer.Serialize(before), JsonSerializer.Serialize(after));
                Assert.False(before.SameUpdateAs(after), field);
                Assert.False(after.SameUpdateAs(before), field);
            }
        }
    }

    [Fact]
    public void ReorderingCardsOrChangingOnlyAStoreOrTransferMustReachTheLibrary()
    {
        var before = Update();
        foreach (var next in new[]
        {
            Update("two", "one"), Update(second: "last"), Update(store: "gog"),
            Update(paused: "restart"), Update(queued: "next"),
        })
        {
            Assert.False(before.SameUpdateAs(next));
            Assert.False(next.SameUpdateAs(before));
        }
        var swapped = Update();
        Array.Reverse(swapped.Games[0].Tags);
        Assert.False(swapped.SameUpdateAs(before));
    }
}
