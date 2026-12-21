using System.Globalization;
using System.Text.Json;

namespace ExoLauncher.Services;

public sealed partial class WebHostBridge
{
    private async Task<object> ReadPlayerPageAsync(string? id, bool details, long request)
    {
        object Failure(string message) => details
            ? new GameDetailsDto { Ok = false, Id = id ?? "", Message = message }
            : new GameExtrasDto { Ok = false, Message = message };
        if (string.IsNullOrWhiteSpace(id)) return Failure("Missing game id.");
        if (_requestSession.Value is not { } session) return Failure("Connection closed.");
        lock (_broadcastGate)
        {
            if (!ReferenceEquals(_delivery.Find(session.Transport), session)) return Failure("Connection closed.");
            if (request <= (details ? session.DetailsOrder : session.ExtrasOrder))
                return Failure("A newer page request took its place.");
            session.PageOrder = Math.Max(session.PageOrder, request);
            if (details) session.DetailsOrder = request;
            else session.ExtrasOrder = request;
        }
        await Task.CompletedTask.ConfigureAwait(ConfigureAwaitOptions.ForceYielding);
        long? account = null;
        for (var attempt = 0; attempt < 4 && !_detached; attempt++)
        {
            if (_services.Library.ReadPageSource(id) is not { } source) return Failure("Game not found.");
            account ??= source.Version.AccountRevision;
            if (account != source.Version.AccountRevision) break;
            var game = source.Game;
            lock (_broadcastGate)
            {
                if (!ReferenceEquals(_delivery.Find(session.Transport), session)) return Failure("Connection closed.");
                if (request != (details ? session.DetailsOrder : session.ExtrasOrder))
                    return Failure("A newer page request took its place.");
                if (request == session.PageOrder) session.PageId = game.Id;
                if (details)
                {
                    if (session.DetailsId != game.Id) session.DeferredDetails = null;
                    session.DetailsId = game.Id;
                    _services.GameDetails.SelectPage(session, game.Id);
                }
                else
                {
                    if (session.ExtrasId != game.Id) session.DeferredAwards = null;
                    session.ExtrasId = game.Id;
                }
            }
            var awards = _services.Achievements.ReadPage(game.Id);
            object reply = details
                ? PageDetails(source, awards, _services.GameDetails.Get(game, awards.Entries, session))
                : PageExtras(source, awards);
            if (!CurrentPage(source, awards)) continue;
            if (!details)
            {
                if (_bannerAsked.TryAdd(game.Id, 0)) _ = WarmBannerAsync(game.Id);
                if (game.PlaytimeMinutes > 0 || game.LastPlayedUtc is not null)
                    _services.Achievements.RefreshInBackgroundIfStale(game, awards.Summary);
            }
            return reply;
        }
        return Failure("The library changed. Open the game again.");
    }

    private bool CurrentPage(LibraryService.PageSource source, AchievementService.PageState awards) =>
        !_detached && _services.Library.RevalidatePageSource(source) && _services.Achievements.IsCurrent(awards) &&
        _services.Library.IsCurrentLibrary(source.Version, allowNewCovers: true);

    private static GameDetailsDto PageDetails(LibraryService.PageSource source, AchievementService.PageState awards,
        GameDetailsRecord facts)
    {
        if (awards.Summary is { } summary)
        {
            facts.AchievementsTotal = summary.Total;
            facts.AchievementsUnlocked = summary.Unlocked;
        }
        return MapGameDetails(facts, accountRevision: source.Version.AccountRevision, coverageRevision: awards.CoverageRevision);
    }

    private sealed record PageUpdate(string Id, GameDetailsRecord? Metadata);

    private void OnGameDetailsRefreshed(GameDetailsRecord record) => PublishPageUpdate(new(record.Id, record));

    private void OnAchievementsChanged(string gameId) => PublishPageUpdate(new(gameId, null));

    private void ResumePageUpdates(ClientSession session)
    {
        PageUpdate? details, awards;
        lock (_broadcastGate)
        {
            details = session.DeferredDetails;
            awards = session.PageId is { } id ? new PageUpdate(id, null) : null;
            session.DeferredAwards = awards;
        }
        if (details is null && awards is null) return;
        BackgroundGuard.Queue(() =>
        {
            if (awards is not null) PublishPageUpdate(awards, session);
            if (details is not null) PublishPageUpdate(details, session);
        });
    }

    private void PublishPageUpdate(PageUpdate update, ClientSession? replay = null)
    {
        for (var attempt = 0; attempt < 4 && !_detached; attempt++)
        {
            if (_services.Library.ReadPageSource(update.Id) is not { } source) return;
            var id = source.Game.Id;
            var awards = _services.Achievements.ReadPage(id);
            object data;
            if (update.Metadata is { } shared)
            {
                var facts = shared.Copy();
                _services.GameDetails.ApplyLocalFacts(facts, source.Game, awards.Entries);
                data = new { id, details = PageDetails(source, awards, facts) };
            }
            else
            {
                data = new
                {
                    id, unlocked = awards.Summary?.Unlocked ?? 0, total = awards.Summary?.Total ?? 0,
                    accountRevision = source.Version.AccountRevision, coverageRevision = awards.CoverageRevision,
                };
            }
            var sent = WithCurrentVersion(source.Version, true, () => CurrentPage(source, awards), () =>
            {
                if (!_services.Achievements.IsCurrentRevision(awards)) return DeliveryResult.Retry;
                var delivery = _delivery;
                if (replay is not null)
                {
                    if (!ReferenceEquals(delivery.Current, replay) &&
                        !(delivery.CandidateActive && ReferenceEquals(delivery.Next, replay)))
                        return DeliveryResult.Retired;
                    if (!ReferenceEquals(update.Metadata is null ? replay.DeferredAwards : replay.DeferredDetails, update))
                        return DeliveryResult.Retired;
                    Deliver(replay);
                }
                else
                {
                    if (delivery.Current is { } current) Deliver(current);
                    if (delivery.Next is { } candidate)
                    {
                        if (delivery.CandidateActive) Deliver(candidate);
                        else if (update.Metadata is not null && candidate.DetailsId == id)
                            candidate.DeferredDetails = update;
                        else if (update.Metadata is null && (candidate.ExtrasId == id || candidate.DetailsId == id))
                            candidate.DeferredAwards = update;
                    }
                }
                return DeliveryResult.Delivered;
            });
            if (sent != DeliveryResult.Retry) return;

            void Deliver(ClientSession target)
            {
                if (update.Metadata is not null && target.DeferredDetails?.Id == id) target.DeferredDetails = null;
                if (update.Metadata is null && target.DeferredAwards?.Id == id) target.DeferredAwards = null;
                if (update.Metadata is null) PostSessionEvent(target, "game.achievements", data);
                else PostSessionEvent(target, "game.detailsUpdated", data);
            }
        }
    }

    internal static GameDetailsDto MapGameDetails(GameDetailsRecord record, DateTimeOffset? now = null,
        long accountRevision = 0, long coverageRevision = 0) => new()
    {
        AccountRevision = accountRevision,
        CoverageRevision = coverageRevision,
        Ok = record.Ok,
        Id = record.Id,
        Pending = record.Pending,
        Stale = record.Stale,
        Message = record.Message,
        FetchedAtUtc = UtcText(record.FetchedAtUtc),
        NewsFetchedAtUtc = UtcText(record.NewsFetchedAtUtc),
        FirstSeenUtc = UtcText(record.FirstSeenUtc),
        Description = record.Description,
        Developer = GameDetailsParsers.CompanyLabel(record.Developer),
        Publisher = GameDetailsParsers.CompanyLabel(record.Publisher),
        ReleaseDate = record.ReleaseDate,
        StoreUrl = record.StoreUrl,
        Genres = GameDetailsParsers.GenreLabels(record.Genres),
        Tags = record.Tags.ToArray(),
        Modes = record.Modes.ToArray(),
        MetacriticScore = record.MetacriticScore,
        MetacriticUrl = record.MetacriticUrl,
        SteamReviewLabel = record.SteamReviewLabel,
        SteamReviewPositive = record.SteamReviewPositive,
        SteamReviewTotal = record.SteamReviewTotal,
        RatingSource = record.RatingSource,
        RatingSummary = record.RatingSummary,
        HowLongLabel = record.HowLongLabel,
        HowLongSource = record.HowLongSource,
        HowLongUrl = record.HowLongUrl,
        Screenshots = record.Screenshots.ToArray(),
        ControllerSupport = record.ControllerSupport,
        CloudSaves = record.CloudSaves,
        News = record.News.Select(news => new GameDetailNewsDto
        {
            Title = news.Title,
            DateUtc = UtcText(news.DateUtc),
            Url = news.Url,
        }).ToArray(),
        AchievementsUnlocked = record.AchievementsUnlocked,
        AchievementsTotal = record.AchievementsTotal,
        RecentAchievements = record.RecentAchievements.Select(achievement => new GameDetailAchievementDto
        {
            Name = achievement.Name,
            GlobalUnlockPercent = achievement.GlobalUnlockPercent,
            UnlockedAtUtc = UtcText(achievement.UnlockedAtUtc),
        }).ToArray(),
        AddedToLibraryUtc = UtcText(record.AddedToLibraryUtc),
        FirstPlayedUtc = UtcText(record.FirstPlayedUtc),
        LastPlayedUtc = UtcText(record.LastPlayedUtc),
        PlaytimeLastTwoWeeksMinutes = record.PlaytimeLastTwoWeeksMinutes,
        PlaytimeWeeks = PlaytimeService.WeeklyMinutesOrNull(record.Id, now ?? DateTimeOffset.UtcNow),
        InstallFolder = record.InstallFolder,
        InstallSizeBytes = record.InstallSizeBytes,
        InstallLastUpdatedUtc = UtcText(record.InstallLastUpdatedUtc),
        BuildId = record.BuildId,
        FriendsWhoOwn = record.FriendsWhoOwn.ToArray(),
        FriendsRecentlyPlayed = record.FriendsRecentlyPlayed.ToArray(),
        Source = string.IsNullOrWhiteSpace(record.Source) ? null : record.Source,
    };

    private static string? UtcText(DateTimeOffset? value) =>
        value is { } at ? at.ToUniversalTime().ToString("o", CultureInfo.InvariantCulture) : null;
}
