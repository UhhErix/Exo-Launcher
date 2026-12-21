using System.Text.Json.Serialization;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

internal sealed record GameIncludeDto
{
    [JsonPropertyName("appId")]
    public string? AppId { get; init; }

    [JsonPropertyName("title")]
    public string? Title { get; init; }
}

internal sealed class GameVariantDto
{
    [JsonPropertyName("id")]
    public string Id { get; init; } = "";

    [JsonPropertyName("store")]
    public string Store { get; init; } = "";

    [JsonPropertyName("installed")]
    public bool Installed { get; init; }

    [JsonPropertyName("owned")]
    public bool Owned { get; init; }

    [JsonPropertyName("entitlementState")]
    public EntitlementState EntitlementState { get; init; }

    [JsonPropertyName("updateAvailable")]
    public bool UpdateAvailable { get; init; }

    [JsonPropertyName("canInstall")]
    public bool CanInstall { get; init; }

    [JsonPropertyName("primaryAction")]
    public string? PrimaryAction { get; init; }

    [JsonPropertyName("path")]
    public string? Path { get; init; }

    [JsonPropertyName("launchTarget")]
    public string? LaunchTarget { get; init; }

    [JsonPropertyName("playtimeMinutes")]
    public int PlaytimeMinutes { get; init; }

    [JsonPropertyName("playtimeKind")]
    public string PlaytimeKind { get; init; } = "exact";

    [JsonPropertyName("lastPlayedUtc")]
    public string? LastPlayedUtc { get; init; }

    [JsonPropertyName("status")]
    public string Status { get; init; } = "";

    [JsonPropertyName("isRunning")]
    public bool IsRunning { get; init; }

    [JsonPropertyName("canStop")]
    public bool CanStop { get; init; }

    [JsonPropertyName("playtimeSeedMinutes")]
    public int? PlaytimeSeedMinutes { get; init; }

    [JsonPropertyName("sizeBytes")]
    public long? SizeBytes { get; init; }

    [JsonPropertyName("sizeApproximate")]
    public bool SizeApproximate { get; init; }

    [JsonPropertyName("deps")]
    public string[] Deps { get; init; } = [];

    [JsonPropertyName("launchNote")]
    public string LaunchNote { get; init; } = "";

    [JsonPropertyName("familyShared")]
    public bool FamilyShared { get; init; }

    [JsonPropertyName("sharedBy")]
    public string? SharedBy { get; init; }

    [JsonPropertyName("includes")]
    public GameIncludeDto[]? Includes { get; init; }

    [JsonPropertyName("buyUrl")]
    public string? BuyUrl { get; init; }

    [JsonPropertyName("tags")]
    public string[] Tags { get; init; } = [];

    [JsonPropertyName("antiCheatClass")]
    public string? AntiCheatClass { get; init; }

    internal bool SameAs(GameVariantDto other) =>
        Id == other.Id && Store == other.Store && Installed == other.Installed && Owned == other.Owned &&
        EntitlementState == other.EntitlementState && UpdateAvailable == other.UpdateAvailable &&
        CanInstall == other.CanInstall && PrimaryAction == other.PrimaryAction && Path == other.Path &&
        LaunchTarget == other.LaunchTarget && PlaytimeMinutes == other.PlaytimeMinutes &&
        PlaytimeKind == other.PlaytimeKind && LastPlayedUtc == other.LastPlayedUtc && Status == other.Status &&
        IsRunning == other.IsRunning && CanStop == other.CanStop && PlaytimeSeedMinutes == other.PlaytimeSeedMinutes &&
        SizeBytes == other.SizeBytes && SizeApproximate == other.SizeApproximate &&
        Deps.AsSpan().SequenceEqual(other.Deps) && LaunchNote == other.LaunchNote &&
        FamilyShared == other.FamilyShared && SharedBy == other.SharedBy &&
        (Includes is null) == (other.Includes is null) && Includes.AsSpan().SequenceEqual(other.Includes) &&
        BuyUrl == other.BuyUrl && Tags.AsSpan().SequenceEqual(other.Tags) && AntiCheatClass == other.AntiCheatClass;
}

internal sealed class GamePageDto
{
    [JsonPropertyName("id")]
    public string Id { get; init; } = "";

    [JsonPropertyName("title")]
    public string Title { get; init; } = "";

    [JsonPropertyName("store")]
    public string Store { get; init; } = "";

    [JsonPropertyName("stores")]
    public string[] Stores { get; init; } = [];

    [JsonPropertyName("canonicalTitleKey")]
    public string? CanonicalTitleKey { get; init; }

    [JsonPropertyName("selectedVariantId")]
    public string? SelectedVariantId { get; init; }

    [JsonPropertyName("variants")]
    public GameVariantDto[] Variants { get; init; } = [];

    [JsonPropertyName("installed")]
    public bool Installed { get; init; }

    [JsonPropertyName("owned")]
    public bool Owned { get; init; }

    [JsonPropertyName("entitlementState")]
    public EntitlementState EntitlementState { get; init; }

    [JsonPropertyName("updateAvailable")]
    public bool UpdateAvailable { get; init; }

    [JsonPropertyName("canInstall")]
    public bool CanInstall { get; init; }

    [JsonPropertyName("primaryAction")]
    public string? PrimaryAction { get; init; }

    [JsonPropertyName("path")]
    public string? Path { get; init; }

    [JsonPropertyName("coverUrl")]
    public string? CoverUrl { get; init; }

    [JsonPropertyName("coverSource")]
    public string? CoverSource { get; init; }

    [JsonPropertyName("artRevision")]
    public long ArtRevision { get; init; }

    [JsonPropertyName("playtimeMinutes")]
    public int PlaytimeMinutes { get; init; }

    [JsonPropertyName("playtimeKind")]
    public string PlaytimeKind { get; init; } = "exact";

    [JsonPropertyName("playtimeSeedMinutes")]
    public int? PlaytimeSeedMinutes { get; init; }

    [JsonPropertyName("sizeBytes")]
    public long? SizeBytes { get; init; }

    [JsonPropertyName("sizeApproximate")]
    public bool SizeApproximate { get; init; }

    [JsonPropertyName("status")]
    public string Status { get; init; } = "";

    [JsonPropertyName("deps")]
    public string[] Deps { get; init; } = [];

    [JsonPropertyName("launchNote")]
    public string LaunchNote { get; init; } = "";

    [JsonPropertyName("familyShared")]
    public bool FamilyShared { get; init; }

    [JsonPropertyName("sharedBy")]
    public string? SharedBy { get; init; }

    [JsonPropertyName("launchTarget")]
    public string? LaunchTarget { get; init; }

    [JsonPropertyName("includes")]
    public GameIncludeDto[]? Includes { get; init; }

    [JsonPropertyName("lastPlayedUtc")]
    public string? LastPlayedUtc { get; init; }

    [JsonPropertyName("isAddPortable")]
    public bool IsAddPortable { get; init; }

    [JsonPropertyName("isRunning")]
    public bool IsRunning { get; init; }

    [JsonPropertyName("canStop")]
    public bool CanStop { get; init; }

    [JsonPropertyName("buyUrl")]
    public string? BuyUrl { get; init; }

    [JsonPropertyName("tags")]
    public string[] Tags { get; init; } = [];

    [JsonPropertyName("antiCheatClass")]
    public string? AntiCheatClass { get; init; }

    private bool SameVariants(GameVariantDto[] other)
    {
        if (Variants.Length != other.Length) return false;
        for (var i = 0; i < Variants.Length; i++)
            if (!Variants[i].SameAs(other[i])) return false;
        return true;
    }

    internal bool SameAs(GamePageDto other) =>
        Id == other.Id && Title == other.Title && Store == other.Store &&
        Stores.AsSpan().SequenceEqual(other.Stores) && CanonicalTitleKey == other.CanonicalTitleKey &&
        SelectedVariantId == other.SelectedVariantId && SameVariants(other.Variants) &&
        Installed == other.Installed && Owned == other.Owned && EntitlementState == other.EntitlementState &&
        UpdateAvailable == other.UpdateAvailable && CanInstall == other.CanInstall &&
        PrimaryAction == other.PrimaryAction && Path == other.Path && CoverUrl == other.CoverUrl &&
        CoverSource == other.CoverSource && ArtRevision == other.ArtRevision &&
        PlaytimeMinutes == other.PlaytimeMinutes && PlaytimeKind == other.PlaytimeKind &&
        PlaytimeSeedMinutes == other.PlaytimeSeedMinutes && SizeBytes == other.SizeBytes &&
        SizeApproximate == other.SizeApproximate && Status == other.Status && Deps.AsSpan().SequenceEqual(other.Deps) &&
        LaunchNote == other.LaunchNote && FamilyShared == other.FamilyShared && SharedBy == other.SharedBy &&
        LaunchTarget == other.LaunchTarget && (Includes is null) == (other.Includes is null) &&
        Includes.AsSpan().SequenceEqual(other.Includes) && LastPlayedUtc == other.LastPlayedUtc &&
        IsAddPortable == other.IsAddPortable && IsRunning == other.IsRunning && CanStop == other.CanStop &&
        BuyUrl == other.BuyUrl && Tags.AsSpan().SequenceEqual(other.Tags) && AntiCheatClass == other.AntiCheatClass;
}

internal sealed class InstallProgressDto
{
    [JsonPropertyName("gameId")]
    public string? GameId { get; init; }

    [JsonPropertyName("phase")]
    public string Phase { get; init; } = "";

    [JsonPropertyName("percent")]
    public double? Percent { get; init; }

    [JsonPropertyName("bytesDownloaded")]
    public long? BytesDownloaded { get; init; }

    [JsonPropertyName("bytesToDownload")]
    public long? BytesToDownload { get; init; }

    [JsonPropertyName("bytesPerSecond")]
    public double? BytesPerSecond { get; init; }

    [JsonPropertyName("status")]
    public string? Status { get; init; }

    [JsonPropertyName("canCancel")]
    public bool CanCancel { get; init; }

    [JsonPropertyName("canPause")]
    public bool CanPause { get; init; }

    [JsonPropertyName("control")]
    public string Control { get; init; } = "none";

    [JsonPropertyName("storeUrl")]
    public string? StoreUrl { get; init; }

    [JsonPropertyName("isActive")]
    public bool IsActive { get; init; }
}

internal sealed record LibraryResponseDto
{
    [JsonPropertyName("accountRevision")]
    public long AccountRevision { get; init; }

    [JsonPropertyName("sequence")]
    public long Sequence { get; init; }

    [JsonPropertyName("games")]
    public IReadOnlyList<GamePageDto> Games { get; init; } = [];

    [JsonPropertyName("count")]
    public int Count { get; init; }

    [JsonPropertyName("stores")]
    public IReadOnlyList<object> Stores { get; init; } = [];

    [JsonPropertyName("progress")]
    public InstallProgressDto? Progress { get; init; }

    [JsonPropertyName("queuedGameIds")]
    public IReadOnlyList<string> QueuedGameIds { get; init; } = [];

    [JsonPropertyName("pausedDownloads")]
    public IReadOnlyList<PausedDownload> PausedDownloads { get; init; } = [];

    [JsonPropertyName("sortMode")]
    public string SortMode { get; init; } = "";

    [JsonPropertyName("recent")]
    public IReadOnlyList<string> Recent { get; init; } = [];

    internal bool SameUpdateAs(LibraryResponseDto? other)
    {
        if (other is null || AccountRevision != other.AccountRevision || Count != other.Count || Games.Count != other.Games.Count)
            return false;
        for (var i = 0; i < Games.Count; i++)
            if (!Games[i].SameAs(other.Games[i])) return false;
        return Recent.SequenceEqual(other.Recent) && Stores.SequenceEqual(other.Stores) &&
            QueuedGameIds.SequenceEqual(other.QueuedGameIds) &&
            PausedDownloads.SequenceEqual(other.PausedDownloads);
    }
}

internal sealed class GameGetReplyDto
{
    [JsonPropertyName("accountRevision")]
    public long AccountRevision { get; init; }

    [JsonPropertyName("ok")]
    public bool Ok { get; init; }

    [JsonPropertyName("game")]
    public GamePageDto? Game { get; init; }

    [JsonPropertyName("message")]
    public string? Message { get; init; }
}

internal sealed class GameAchievementItemDto
{
    [JsonPropertyName("id")]
    public string Id { get; init; } = "";

    [JsonPropertyName("name")]
    public string Name { get; init; } = "";

    [JsonPropertyName("description")]
    public string Description { get; init; } = "";

    [JsonPropertyName("iconUrl")]
    public string? IconUrl { get; init; }

    [JsonPropertyName("unlocked")]
    public bool Unlocked { get; init; }

    [JsonPropertyName("unlockedAtUtc")]
    public string? UnlockedAtUtc { get; init; }

    [JsonPropertyName("globalUnlockPercent")]
    public double? GlobalUnlockPercent { get; init; }

    [JsonPropertyName("hidden")]
    public bool Hidden { get; init; }
}

internal sealed class GameExtrasDto
{
    [JsonPropertyName("coverageRevision")]
    public long CoverageRevision { get; init; }

    [JsonPropertyName("accountRevision")]
    public long AccountRevision { get; init; }

    [JsonPropertyName("ok")]
    public bool Ok { get; init; }

    [JsonPropertyName("achievementsUnlocked")]
    public int? AchievementsUnlocked { get; init; }

    [JsonPropertyName("achievementsTotal")]
    public int? AchievementsTotal { get; init; }

    [JsonPropertyName("message")]
    public string? Message { get; init; }

    [JsonPropertyName("achievements")]
    public GameAchievementItemDto[]? Achievements { get; init; }

    [JsonPropertyName("downloadBytes")]
    public long? DownloadBytes { get; init; }

    [JsonPropertyName("installLocation")]
    public string? InstallLocation { get; init; }
}

internal sealed class GameDetailNewsDto
{
    [JsonPropertyName("title")]
    public string Title { get; init; } = "";

    [JsonPropertyName("dateUtc")]
    public string? DateUtc { get; init; }

    [JsonPropertyName("url")]
    public string Url { get; init; } = "";
}

internal sealed class GameDetailAchievementDto
{
    [JsonPropertyName("name")]
    public string Name { get; init; } = "";

    [JsonPropertyName("globalUnlockPercent")]
    public double? GlobalUnlockPercent { get; init; }

    [JsonPropertyName("unlockedAtUtc")]
    public string? UnlockedAtUtc { get; init; }
}

internal sealed class GameDetailsDto
{
    [JsonPropertyName("coverageRevision")]
    public long CoverageRevision { get; init; }

    [JsonPropertyName("accountRevision")]
    public long AccountRevision { get; init; }

    [JsonPropertyName("ok")]
    public bool Ok { get; init; }

    [JsonPropertyName("id")]
    public string Id { get; init; } = "";

    [JsonPropertyName("pending")]
    public bool Pending { get; init; }

    [JsonPropertyName("stale")]
    public bool Stale { get; init; }

    [JsonPropertyName("message")]
    public string? Message { get; init; }

    [JsonPropertyName("fetchedAtUtc")]
    public string? FetchedAtUtc { get; init; }

    [JsonPropertyName("newsFetchedAtUtc")]
    public string? NewsFetchedAtUtc { get; init; }

    [JsonPropertyName("firstSeenUtc")]
    public string? FirstSeenUtc { get; init; }

    [JsonPropertyName("description")]
    public string? Description { get; init; }

    [JsonPropertyName("developer")]
    public string? Developer { get; init; }

    [JsonPropertyName("publisher")]
    public string? Publisher { get; init; }

    [JsonPropertyName("releaseDate")]
    public string? ReleaseDate { get; init; }

    [JsonPropertyName("storeUrl")]
    public string? StoreUrl { get; init; }

    [JsonPropertyName("genres")]
    public string[] Genres { get; init; } = [];

    [JsonPropertyName("tags")]
    public string[] Tags { get; init; } = [];

    [JsonPropertyName("modes")]
    public string[] Modes { get; init; } = [];

    [JsonPropertyName("metacriticScore")]
    public int? MetacriticScore { get; init; }

    [JsonPropertyName("metacriticUrl")]
    public string? MetacriticUrl { get; init; }

    [JsonPropertyName("steamReviewLabel")]
    public string? SteamReviewLabel { get; init; }

    [JsonPropertyName("steamReviewPositive")]
    public int? SteamReviewPositive { get; init; }

    [JsonPropertyName("steamReviewTotal")]
    public int? SteamReviewTotal { get; init; }

    [JsonPropertyName("ratingSource")]
    public string? RatingSource { get; init; }

    [JsonPropertyName("ratingSummary")]
    public string? RatingSummary { get; init; }

    [JsonPropertyName("howLongLabel")]
    public string? HowLongLabel { get; init; }

    [JsonPropertyName("howLongSource")]
    public string? HowLongSource { get; init; }

    [JsonPropertyName("howLongUrl")]
    public string? HowLongUrl { get; init; }

    [JsonPropertyName("screenshots")]
    public string[] Screenshots { get; init; } = [];

    [JsonPropertyName("controllerSupport")]
    public string? ControllerSupport { get; init; }

    [JsonPropertyName("cloudSaves")]
    public bool? CloudSaves { get; init; }

    [JsonPropertyName("news")]
    public GameDetailNewsDto[] News { get; init; } = [];

    [JsonPropertyName("achievementsUnlocked")]
    public int? AchievementsUnlocked { get; init; }

    [JsonPropertyName("achievementsTotal")]
    public int? AchievementsTotal { get; init; }

    [JsonPropertyName("recentAchievements")]
    public GameDetailAchievementDto[] RecentAchievements { get; init; } = [];

    [JsonPropertyName("addedToLibraryUtc")]
    public string? AddedToLibraryUtc { get; init; }

    [JsonPropertyName("firstPlayedUtc")]
    public string? FirstPlayedUtc { get; init; }

    [JsonPropertyName("lastPlayedUtc")]
    public string? LastPlayedUtc { get; init; }

    [JsonPropertyName("playtimeLastTwoWeeksMinutes")]
    public int? PlaytimeLastTwoWeeksMinutes { get; init; }

    [JsonPropertyName("playtimeWeeks")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int[]? PlaytimeWeeks { get; init; }

    [JsonPropertyName("installFolder")]
    public string? InstallFolder { get; init; }

    [JsonPropertyName("installSizeBytes")]
    public long? InstallSizeBytes { get; init; }

    [JsonPropertyName("installLastUpdatedUtc")]
    public string? InstallLastUpdatedUtc { get; init; }

    [JsonPropertyName("buildId")]
    public string? BuildId { get; init; }

    [JsonPropertyName("friendsWhoOwn")]
    public string[] FriendsWhoOwn { get; init; } = [];

    [JsonPropertyName("friendsRecentlyPlayed")]
    public string[] FriendsRecentlyPlayed { get; init; } = [];

    [JsonPropertyName("source")]
    public string? Source { get; init; }
}

internal sealed class ShellBootstrapDto
{
    [JsonPropertyName("ok")]
    public bool Ok { get; init; }

    [JsonPropertyName("artBase")]
    public object ArtBase { get; init; } = new();

    [JsonPropertyName("settings")]
    public object Settings { get; init; } = new();

    [JsonPropertyName("library")]
    public object Library { get; init; } = new();

    [JsonPropertyName("musicPlayback")]
    public object MusicPlayback { get; init; } = new();

}
