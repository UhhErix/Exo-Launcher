using System.Text.Json;
using System.Text.Json.Serialization;
using ExoLauncher.Adapters;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

/// <summary>
/// Last-good library snapshot so the grid can paint before a cold store scan
/// finishes. Scoped to the account tags that produced it.
/// </summary>
internal static class LibraryDiskCache
{
    private const int CurrentVersion = 6;
    internal const long MaxCacheBytes = 32L * 1024 * 1024;
    internal const int MaxGameRows = 50_000;
    internal const int MaxVariantsPerGame = 32;
    private static readonly JsonSerializerOptions JsonOpts = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
        WriteIndented = false,
        Converters = { new JsonStringEnumConverter(JsonNamingPolicy.CamelCase) },
    };

    private static readonly Guid Writer = Guid.NewGuid();

    internal sealed record SteamStamp(Guid Process, long Revision, Guid Session)
    {
        internal bool Matches(SteamStamp? live) => live is not null &&
            (Process != live.Process || Revision == live.Revision) && Session == live.Session;
    }

    internal static SteamStamp? CaptureSteam()
    {
        var (revision, session) = SteamCommunityGames.ObserveCredentials();
        return session is { } id ? new(Writer, revision, id) : null;
    }

    public static IReadOnlyList<GameEntry>? TryLoad(IReadOnlyDictionary<string, string?> scopes) =>
        TryLoad(scopes, scopes.ContainsKey("steam") ? CaptureSteam() : null);

    internal static IReadOnlyList<GameEntry>? TryLoad(IReadOnlyDictionary<string, string?> scopes, SteamStamp? steam)
    {
        try
        {
            var path = PathHelper.LibraryCachePath;
            if (!File.Exists(path)) return null;
            using var input = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read,
                bufferSize: 64 * 1024, FileOptions.SequentialScan);
            if (input.Length > MaxCacheBytes) return null;
            using var bounded = new ByteBudgetStream(input, MaxCacheBytes, leaveOpen: true);
            var snapshot = JsonSerializer.Deserialize<Snapshot>(bounded, JsonOpts);
            if (snapshot?.Version != CurrentVersion || snapshot.Games is null || snapshot.Games.Count == 0)
                return null;
            if (!ScopesMatch(snapshot.Scopes, scopes)) return null;
            if (scopes.ContainsKey("steam") && (snapshot.Steam?.Matches(steam) != true || !snapshot.Steam.Matches(CaptureSteam()))) return null;
            if (snapshot.SavedAtUtc > DateTimeOffset.UtcNow || DateTimeOffset.UtcNow - snapshot.SavedAtUtc > TimeSpan.FromDays(14))
                return null;
            return snapshot.Games.Select(ToEntry).Where(game => game is not null).Cast<GameEntry>().ToList();
        }
        catch (Exception ex)
        {
            AppLog.Debug("Library disk cache load failed: " + ex.Message);
            return null;
        }
    }

    private static readonly object SaveGate = new();
    private static readonly object QueueGate = new();
    private static (IReadOnlyList<GameEntry> Games, IReadOnlyDictionary<string, string?> Scopes, SteamStamp? Steam)? _pendingSave;
    private static Task _activeSave = Task.CompletedTask;

    /// <summary>
    /// Enqueues a non-blocking coalesced disk cache write on the thread pool: repeated calls before a write finishes keep
    /// only the newest snapshot, and writes serialize under <see cref="SaveGate"/> so files are never torn.
    /// </summary>
    internal static void QueueSave(IReadOnlyList<GameEntry> games, IReadOnlyDictionary<string, string?> scopes, SteamStamp? steam)
    {
        var gamesCopy = games.ToArray();
        var scopesCopy = new Dictionary<string, string?>(scopes, StringComparer.OrdinalIgnoreCase);
        lock (QueueGate)
        {
            _pendingSave = (gamesCopy, scopesCopy, steam);
            if (_activeSave.IsCompleted)
                _activeSave = Task.Run(DrainQueuedSaves);
        }
    }

    /// <summary>Waits briefly for an in-flight <see cref="QueueSave"/> write during clean shutdown.</summary>
    internal static void FlushPending(TimeSpan timeout)
    {
        Task active;
        lock (QueueGate) active = _activeSave;
        try { active.Wait(timeout); }
        catch { /* disk cache is best-effort */ }
    }

    private static void DrainQueuedSaves()
    {
        while (true)
        {
            (IReadOnlyList<GameEntry> Games, IReadOnlyDictionary<string, string?> Scopes, SteamStamp? Steam) next;
            lock (QueueGate)
            {
                if (_pendingSave is not { } pending)
                {
                    _activeSave = Task.CompletedTask;
                    return;
                }
                _pendingSave = null;
                next = pending;
            }
            Save(next.Games, next.Scopes, next.Steam);
        }
    }

    public static void Save(IReadOnlyList<GameEntry> games, IReadOnlyDictionary<string, string?> scopes) =>
        Save(games, scopes, scopes.ContainsKey("steam") ? CaptureSteam() : null);

    private static void Save(IReadOnlyList<GameEntry> games, IReadOnlyDictionary<string, string?> scopes, SteamStamp? steam)
    {
        lock (SaveGate)
        {
            string? temp = null;
            try
            {
                if (scopes.ContainsKey("steam") && steam?.Matches(CaptureSteam()) != true) return;
                if (games.Count > MaxGameRows || games.Any(game => game.Variants.Count > MaxVariantsPerGame))
                    throw new InvalidDataException("Library cache row budget exceeded.");
                var snapshot = new Snapshot
                {
                    Version = CurrentVersion,
                    Steam = steam,
                    SavedAtUtc = DateTimeOffset.UtcNow,
                    Scopes = scopes.ToDictionary(pair => pair.Key, pair => pair.Value, StringComparer.OrdinalIgnoreCase),
                    Games = games.Select(FromEntry).ToList(),
                };
                var path = PathHelper.LibraryCachePath;
                Directory.CreateDirectory(Path.GetDirectoryName(path)!);
                temp = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
                using (var output = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None,
                    bufferSize: 64 * 1024, FileOptions.SequentialScan))
                {
                    using var bounded = new ByteBudgetStream(output, MaxCacheBytes, leaveOpen: true);
                    JsonSerializer.Serialize(bounded, snapshot, JsonOpts);
                    output.Flush(flushToDisk: true);
                }
                File.Move(temp, path, overwrite: true);
                temp = null;
            }
            catch (Exception ex)
            {
                AppLog.Debug("Library disk cache save failed: " + ex.Message);
            }
            finally { if (temp is not null) try { DeletionGate.DeleteFile(temp); } catch { } }
        }
    }

    private static bool ScopesMatch(
        Dictionary<string, string?>? saved,
        IReadOnlyDictionary<string, string?> current)
    {
        if (saved is null || saved.Count != current.Count) return false;
        foreach (var pair in current)
        {
            if (!saved.TryGetValue(pair.Key, out var previous) ||
                !string.Equals(previous, pair.Value, StringComparison.Ordinal))
                return false;
        }

        return true;
    }

    private static CachedGame FromEntry(GameEntry game) => new()
    {
        Id = game.Id,
        Title = game.Title,
        Store = game.Store.ToString(),
        Installed = game.Installed,
        Owned = game.Owned,
        FamilyShared = game.FamilyShared,
        SharedBy = game.SharedBy,
        EntitlementState = game.EntitlementState,
        UpdateAvailable = game.UpdateAvailable,
        CanInstall = game.CanInstall,
        Path = game.Path,
        CoverUrl = game.CoverUrl,
        CoverSource = game.CoverSource,
        PlaytimeMinutes = game.PlaytimeMinutes,
        PlaytimeKind = game.PlaytimeKind,
        PlaytimeSeedMinutes = game.PlaytimeSeedMinutes,
        SizeBytes = game.SizeBytes,
        Status = game.Status,
        LaunchNote = game.LaunchNote,
        LaunchTarget = game.LaunchTarget,
        ParentAppId = game.ParentAppId,
        Includes = game.Includes,
        SteamAppType = game.SteamAppType,
        LastPlayedUtc = game.LastPlayedUtc,
        CanonicalTitleKey = game.CanonicalTitleKey,
        SelectedVariantId = game.SelectedVariantId,
        Variants = game.Variants.Select(variant => new CachedVariant
        {
            Id = variant.Id,
            Store = variant.Store.ToString(),
            Installed = variant.Installed,
            Owned = variant.Owned,
            FamilyShared = variant.FamilyShared,
            SharedBy = variant.SharedBy,
            EntitlementState = variant.EntitlementState,
            UpdateAvailable = variant.UpdateAvailable,
            CanInstall = variant.CanInstall,
            Path = variant.Path,
            LaunchTarget = variant.LaunchTarget,
            SteamAppType = variant.SteamAppType,
            ParentAppId = variant.ParentAppId,
            PlaytimeMinutes = variant.PlaytimeMinutes,
            PlaytimeKind = variant.PlaytimeKind,
            LastPlayedUtc = variant.LastPlayedUtc,
            Status = variant.Status,
            PlaytimeSeedMinutes = variant.PlaytimeSeedMinutes,
            SizeBytes = variant.SizeBytes,
            Deps = variant.Deps,
            LaunchNote = variant.LaunchNote,
            Includes = variant.Includes,
        }).ToList(),
    };

    private static GameEntry? ToEntry(CachedGame game)
    {
        if (string.IsNullOrWhiteSpace(game.Id) || string.IsNullOrWhiteSpace(game.Title))
            return null;
        if (!Enum.TryParse<StoreKind>(game.Store, ignoreCase: true, out var store))
            return null;
        return new GameEntry
        {
            Id = game.Id,
            Title = game.Title,
            Store = store,
            Installed = game.Installed,
            Owned = game.Owned,
            FamilyShared = game.FamilyShared,
            SharedBy = game.SharedBy,
            EntitlementState = game.EntitlementState,
            UpdateAvailable = game.UpdateAvailable,
            CanInstall = game.CanInstall,
            Path = game.Path,
            CoverUrl = game.CoverUrl,
            CoverSource = game.CoverSource,
            PlaytimeMinutes = game.PlaytimeMinutes,
            PlaytimeKind = game.PlaytimeKind,
            PlaytimeSeedMinutes = game.PlaytimeSeedMinutes,
            SizeBytes = game.SizeBytes,
            Status = string.IsNullOrWhiteSpace(game.Status) ? "Ready" : game.Status,
            LaunchNote = game.LaunchNote ?? string.Empty,
            LaunchTarget = game.LaunchTarget,
            ParentAppId = game.ParentAppId,
            Includes = game.Includes,
            SteamAppType = game.SteamAppType,
            LastPlayedUtc = game.LastPlayedUtc,
            CanonicalTitleKey = game.CanonicalTitleKey,
            SelectedVariantId = game.SelectedVariantId,
            Variants = (game.Variants ?? []).Select(ToVariant).Where(v => v is not null).Cast<GameVariant>().ToList(),
        };
    }

    private static GameVariant? ToVariant(CachedVariant variant)
    {
        if (string.IsNullOrWhiteSpace(variant.Id)) return null;
        if (!Enum.TryParse<StoreKind>(variant.Store, ignoreCase: true, out var store))
            return null;
        return new GameVariant
        {
            Id = variant.Id,
            Store = store,
            Installed = variant.Installed,
            Owned = variant.Owned,
            FamilyShared = variant.FamilyShared,
            SharedBy = variant.SharedBy,
            EntitlementState = variant.EntitlementState,
            UpdateAvailable = variant.UpdateAvailable,
            CanInstall = variant.CanInstall,
            Path = variant.Path,
            LaunchTarget = variant.LaunchTarget,
            SteamAppType = variant.SteamAppType,
            ParentAppId = variant.ParentAppId,
            PlaytimeMinutes = variant.PlaytimeMinutes,
            PlaytimeKind = variant.PlaytimeKind,
            LastPlayedUtc = variant.LastPlayedUtc,
            Status = string.IsNullOrWhiteSpace(variant.Status) ? "Ready" : variant.Status,
            PlaytimeSeedMinutes = variant.PlaytimeSeedMinutes,
            SizeBytes = variant.SizeBytes,
            Deps = variant.Deps,
            LaunchNote = variant.LaunchNote,
            Includes = variant.Includes,
        };
    }

    private sealed class Snapshot
    {
        public int Version { get; set; }
        public DateTimeOffset SavedAtUtc { get; set; }
        public SteamStamp? Steam { get; set; }
        public Dictionary<string, string?> Scopes { get; set; } = new(StringComparer.OrdinalIgnoreCase);
        [JsonConverter(typeof(GameListConverter))]
        public List<CachedGame> Games { get; set; } = [];
    }

    private sealed class CachedGame
    {
        public string Id { get; set; } = "";
        public string Title { get; set; } = "";
        public string Store { get; set; } = "";
        public bool Installed { get; set; }
        public bool Owned { get; set; }
        public bool FamilyShared { get; set; }
        public string? SharedBy { get; set; }
        public EntitlementState EntitlementState { get; set; } = EntitlementState.Unknown;
        public bool UpdateAvailable { get; set; }
        public bool CanInstall { get; set; }
        public string? Path { get; set; }
        public string? CoverUrl { get; set; }
        public string? CoverSource { get; set; }
        public int? PlaytimeMinutes { get; set; }
        public PlaytimeKind PlaytimeKind { get; set; } = PlaytimeKind.Exact;
        public int? PlaytimeSeedMinutes { get; set; }
        public long? SizeBytes { get; set; }
        public string? Status { get; set; }
        public string? LaunchNote { get; set; }
        public string? LaunchTarget { get; set; }
        public string? ParentAppId { get; set; }
        public string? SteamAppType { get; set; }
        public IReadOnlyList<IncludedGame>? Includes { get; set; }
        public DateTimeOffset? LastPlayedUtc { get; set; }
        public string? CanonicalTitleKey { get; set; }
        public string? SelectedVariantId { get; set; }
        [JsonConverter(typeof(VariantListConverter))]
        public List<CachedVariant>? Variants { get; set; }
    }

    private sealed class CachedVariant
    {
        public string Id { get; set; } = "";
        public string Store { get; set; } = "";
        public bool Installed { get; set; }
        public bool Owned { get; set; }
        public bool FamilyShared { get; set; }
        public string? SharedBy { get; set; }
        public EntitlementState EntitlementState { get; set; } = EntitlementState.Unknown;
        public bool UpdateAvailable { get; set; }
        public bool CanInstall { get; set; }
        public string? Path { get; set; }
        public string? LaunchTarget { get; set; }
        public string? SteamAppType { get; set; }
        public string? ParentAppId { get; set; }
        public int? PlaytimeMinutes { get; set; }
        public PlaytimeKind PlaytimeKind { get; set; } = PlaytimeKind.Exact;
        public DateTimeOffset? LastPlayedUtc { get; set; }
        public string? Status { get; set; }
        public int? PlaytimeSeedMinutes { get; set; }
        public long? SizeBytes { get; set; }
        public IReadOnlyList<string>? Deps { get; set; }
        public string? LaunchNote { get; set; }
        public IReadOnlyList<IncludedGame>? Includes { get; set; }
    }

    private abstract class BoundedListConverter<T>(int maximum) : JsonConverter<List<T>> where T : class
    {
        public override List<T> Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            if (reader.TokenType != JsonTokenType.StartArray) throw new JsonException("Invalid cache rows.");
            var rows = new List<T>();
            while (reader.Read())
            {
                if (reader.TokenType == JsonTokenType.EndArray) return rows;
                if (rows.Count >= maximum) throw new JsonException("Cache row budget exceeded.");
                rows.Add(JsonSerializer.Deserialize<T>(ref reader, options) ?? throw new JsonException("Null cache row."));
            }
            throw new JsonException("Incomplete cache rows.");
        }
        public override void Write(Utf8JsonWriter writer, List<T> value, JsonSerializerOptions options)
        {
            if (value.Count > maximum) throw new JsonException("Cache row budget exceeded.");
            writer.WriteStartArray();
            foreach (var row in value) JsonSerializer.Serialize(writer, row, options);
            writer.WriteEndArray();
        }
    }
    private sealed class GameListConverter() : BoundedListConverter<CachedGame>(MaxGameRows);
    private sealed class VariantListConverter() : BoundedListConverter<CachedVariant>(MaxVariantsPerGame);
}
