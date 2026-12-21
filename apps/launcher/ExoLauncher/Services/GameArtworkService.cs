using ExoLauncher.Models;

namespace ExoLauncher.Services;

/// <summary>
/// Card-level artwork workflow. It is deliberately local: custom file names
/// live only in settings.json and no image is sent to a service.
/// </summary>
public sealed class GameArtworkService
{
    public sealed record MutationResult(
        bool Ok,
        bool Cancelled,
        string? Message,
        GameEntry? Game,
        long ArtRevision)
    {
        internal LibraryService.PageSource? Source { get; init; }
    }

    private readonly LibraryService _library;
    private readonly SettingsService _settings;
    private readonly GameCoverImageStore _images;
    private readonly Func<IEnumerable<GameEntry>, IEnumerable<GameEntry>, CancellationToken, Task> _refetch;
    private readonly SemaphoreSlim _mutationGate = new(1, 1);

    internal GameArtworkService(
        LibraryService library,
        SettingsService settings,
        GameCoverImageStore? images = null,
        Func<IEnumerable<GameEntry>, IEnumerable<GameEntry>, CancellationToken, Task>? refetch = null)
    {
        _library = library ?? throw new ArgumentNullException(nameof(library));
        _settings = settings ?? throw new ArgumentNullException(nameof(settings));
        _images = images ?? new GameCoverImageStore();
        _refetch = refetch ?? CoverArtService.RefetchComputedAsync;
    }

    /// <summary>
    /// The path must come from WebHostBridge's native file picker. The React RPC
    /// accepts only a game id and has no parameter capable of carrying a path.
    /// </summary>
    internal async Task<MutationResult> ReplaceAsync(
        string gameId,
        string pickedPath,
        CancellationToken ct = default,
        LibraryService.PageSource? pickedFor = null)
    {
        await _mutationGate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            var card = EligibleCard(gameId, out var error, out var source);
            if (card is null) return Failure(error!);
            if (pickedFor is { } original && !_library.SameArtworkTarget(original, source))
                return Failure("The library changed while choosing the cover.");
            var imported = await _images.ImportAsync(pickedPath, ct).ConfigureAwait(false);
            if (!imported.Ok || imported.FileName is null)
                return Failure(imported.Message ?? "That cover could not be used.");

            try
            {
                return await CommitCoverAsync(source, imported.FileName, ct).ConfigureAwait(false);
            }
            finally
            {
                if (imported.Created) DeleteUnreferenced([imported.FileName]);
            }
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug("Custom cover replace failed: " + ex.GetType().Name);
            return Failure("Cover could not be replaced.");
        }
        finally
        {
            _mutationGate.Release();
        }
    }

    public async Task<MutationResult> ResetAsync(string gameId, CancellationToken ct = default)
    {
        await _mutationGate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            var card = EligibleCard(gameId, out var error, out var source);
            if (card is null) return Failure(error!);
            return await CommitCoverAsync(source, null, ct).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug("Custom cover reset failed: " + ex.GetType().Name);
            return Failure("Cover could not be reset.");
        }
        finally
        {
            _mutationGate.Release();
        }
    }

    private async Task<MutationResult> CommitCoverAsync(LibraryService.PageSource source, string? fileName, CancellationToken ct)
    {
        IReadOnlyCollection<string> previous = [];
        var committed = false;
        void Commit(IReadOnlyList<string> ids, Func<bool> current)
        {
            previous = _settings.CommitCustomCoverImages(ids, fileName, current);
            committed = true;
        }

        try
        {
            var changed = await _library.PublishArtworkChangeAsync(source.Game.Id, fileName is null, ct, source, Commit)
                .ConfigureAwait(false);
            var message = fileName is null ? "Cover reset." : "Cover replaced.";
            return changed is null && committed ? new(true, false, message, null, 0) : Success(changed, message);
        }
        finally
        {
            if (committed) DeleteUnreferenced(previous);
        }
    }

    public async Task<MutationResult> RefetchAsync(string gameId, CancellationToken ct = default)
    {
        await _mutationGate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            var card = EligibleCard(gameId, out var error, out var source);
            if (card is null) return Failure(error!);
            if (!_library.TryReadArtworkSources(source, out var sources, out var library))
                return Failure("The library changed while refreshing artwork.");
            await _refetch(sources, library, ct).ConfigureAwait(false);
            var changed = await _library.PublishArtworkChangeAsync(
                card.Id,
                recomputeComputedCovers: true,
                ct, source).ConfigureAwait(false);
            AppLog.Info("Artwork refetch gameId=" + card.Id);
            return Success(changed, "Artwork refreshed.");
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug("Artwork refetch failed: " + ex.GetType().Name);
            return Failure("Artwork could not be refreshed.");
        }
        finally
        {
            _mutationGate.Release();
        }
    }

    /// <summary>
    /// Library › Refresh covers: fetches the store's art again for every card,
    /// installed or not, one at a time. Covers you chose yourself stay. Each
    /// card publishes as it lands, so the grid fills in while it runs.
    /// </summary>
    /// <summary>Every card's computed cover fetched again, but for <paramref name="skip"/> (the games the user hid: nothing shows them in the Library).</summary>
    public async Task<int> RefetchAllAsync(IReadOnlySet<string>? skip = null, CancellationToken ct = default)
    {
        await _mutationGate.WaitAsync(ct).ConfigureAwait(false);
        var refreshed = 0;
        try
        {
            var batch = await _library.ReadArtworkBatchAsync(skip, ct).ConfigureAwait(false);
            var initial = batch.Cards;
            foreach (var (id, original) in initial)
            {
                var fetched = false;
                try
                {
                    for (var attempt = 0; attempt < 3; attempt++)
                    {
                        ct.ThrowIfCancellationRequested();
                        if (!_library.IsCurrentLibrary(batch.Version, allowNewCovers: true))
                            batch = await _library.ReadArtworkBatchAsync(skip, ct).ConfigureAwait(false);
                        if (batch.Version.AccountRevision != original.Version.AccountRevision) return refreshed;
                        if (!batch.Cards.TryGetValue(id, out var source) || !_library.SameArtworkTarget(original, source)) break;
                        if (!fetched)
                        {
                            if (!_library.RevalidatePageSource(source)) continue;
                            await _refetch(LibraryService.ArtworkTargets(source), batch.Library, ct).ConfigureAwait(false);
                            fetched = true;
                        }
                        if (await _library.PublishArtworkChangeAsync(id, true, ct, source, notifyOnly: true).ConfigureAwait(false) is null)
                            continue;
                        refreshed++;
                        break;
                    }
                }
                catch (OperationCanceledException) when (ct.IsCancellationRequested) { throw; }
                catch (Exception ex) { AppLog.Debug($"Artwork refetch failed for {id}: {ex.GetType().Name}"); }
            }
            AppLog.Info($"Artwork refetch all: {refreshed} of {initial.Count} covers.");
            return refreshed;
        }
        finally
        {
            _mutationGate.Release();
        }
    }

    private GameEntry? EligibleCard(string gameId, out string? error, out LibraryService.PageSource source)
    {
        source = default;
        error = null;
        if (string.IsNullOrWhiteSpace(gameId))
        {
            error = "Missing game id.";
            return null;
        }
        var card = _library.FindVisualCard(gameId, out source);
        if (card is null)
        {
            error = "That title is not in your library.";
            return null;
        }
        if (string.Equals(card.Id, "local:add", StringComparison.OrdinalIgnoreCase) ||
            (!card.Owned && !card.Installed))
        {
            error = "Artwork controls are available for library titles.";
            return null;
        }
        return card;
    }

    private void DeleteUnreferenced(IEnumerable<string> fileNames)
    {
        var referenced = _settings.CustomCoverImageFiles();
        foreach (var fileName in fileNames)
        {
            if (!referenced.Contains(fileName)) _images.Delete(fileName);
        }
    }

    private static MutationResult Success(LibraryService.PageSource? changed, string message) => changed is not { } source
        ? Failure("The library changed while artwork was being updated.")
        : new MutationResult(true, false, message, source.Game, source.Game.ArtRevision) { Source = source };

    private static MutationResult Failure(string message) => new(false, false, message, null, 0);
}
