using System.Collections.Concurrent;
using System.Globalization;
using System.Text.Json;
using ExoLauncher.Adapters;
using ExoLauncher.Adapters.Riot;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

/// <summary>
/// Playtime for every library title: native lifetime readings (Steam, Epic,
/// and GOG) or Exo's own measured sessions, whichever is larger.
/// </summary>
public static class PlaytimeService
{
    private sealed record LocalPlaytimeRow(
        GameEntry Game,
        int? StoreMinutes,
        DateTimeOffset? StoreLastPlayed,
        int ExoMinutes,
        DateTimeOffset? ExoLastPlayed);

    private static readonly object FileGate = new();
    private static readonly ConcurrentDictionary<string, DateTimeOffset> ActiveSessions = new(StringComparer.OrdinalIgnoreCase);
    private static readonly ConcurrentDictionary<string, DateTimeOffset> SessionCheckpoints = new(StringComparer.OrdinalIgnoreCase);
    private static Timer? _checkpointTimer;
    // Set by a restore or import: this run never writes playtime.json again (the restored file is the copy), so the close-time flush cannot undo it.
    private static string? _restoredFileKeptFor;
    // Only ever runs while a game does: each checkpoint rewrites and flushes playtime.json. A crash loses at most this
    // much, and none of it while the game is still running when Exo is back (AdoptSession counts from the checkpoint).
    private static readonly TimeSpan CheckpointEvery = TimeSpan.FromMinutes(5);
    // A figure in playtime.json's Xbox seed: far above any real play time, so a corrupt file can never claim more.
    private const int MaxReportedMinutes = 10_000_000;
    private static Dictionary<string, int>? _exoMinutes;
    private static Dictionary<string, string>? _exoLastPlayed;
    // The Xbox hours seed (converted once from reported-hours.json), and per Xbox game the Exo minutes it already includes.
    private static Dictionary<string, ReportedHours.TitleHours>? _xboxSeeds;
    private static Dictionary<string, int>? _xboxBase;
    internal sealed record ManualSeed(int Minutes, PlaytimeKind Kind);
    private static Dictionary<string, ManualSeed>? _manualSeeds;
    private static Dictionary<string, int>? _manualBase;
    internal sealed record RiotSeed(int Minutes, DateTimeOffset SavedUtc, int Since);
    private static Dictionary<string, RiotSeed>? _riotSeeds;
    private static Func<string?>? _riotAccount;
    // Until the initial document is read successfully, these dictionaries hold
    // only this process's pending contributions and must never replace the file.
    private static bool _exoLoaded;
    private static readonly JsonSerializerOptions IndentedJsonOptions = new() { WriteIndented = true };

    private static string StorePath => Path.Combine(PathHelper.AppDataDir, "playtime.json");

    // What keeps Steam's log from adding a session twice (BackfillSteam): each Steam session Exo counted itself, and the
    // last time in Steam's log already read. Spans older than any session still to be read are dropped.
    internal readonly record struct Span(DateTimeOffset Start, DateTimeOffset End);
    private static Dictionary<string, List<Span>>? _countedSteam;
    private static DateTimeOffset? _steamLogReadTo;
    private static int _steamBackfilling;
    private static Dictionary<string, List<Span>>? _countedRiot;
    private static DateTimeOffset? _riotLogReadTo;
    private static int _riotBackfilling;

    private static Dictionary<string, Dictionary<string, double>>? _weeklyLedger;
    private const int WeeklyLedgerWeeks = 12;
    private const double WeeklyLedgerMaxSeconds = 7 * 24 * 60 * 60;
    private static Dictionary<string, LedgerSpan>? _ledgerSpans;
    private readonly record struct LedgerSpan(string GameId, DateTimeOffset Start, DateTimeOffset End);
    private static Func<DateTimeOffset> _clock = static () => DateTimeOffset.UtcNow;

    // The play sessions this PC counted or was credited for (SessionKey), saved in playtime.json: a pulled entry for one is never added again.
    private static HashSet<string>? _syncedSessions;

    private static DateTimeOffset Utc => _clock();

    internal static void SetClock(Func<DateTimeOffset>? clock)
    {
        lock (FileGate) _clock = clock ?? (static () => DateTimeOffset.UtcNow);
    }

    public static void BeginSession(string gameId)
    {
        if (string.IsNullOrWhiteSpace(gameId)) return;
        lock (FileGate)
        {
            EnsureExoLoaded_NoLock();
            Begin_NoLock(gameId, Utc);
        }
    }

    /// <summary>
    /// Opens a session for a game Exo found running without its own Play: started from its store or a shortcut, or
    /// still running when Exo started again. It counts from the process's own start, but never from before what is
    /// already counted (Exo's last-played stamp is the end of every counted session), so a restart mid-game neither
    /// loses nor counts twice. A session already open is kept.
    /// </summary>
    public static void AdoptSession(string gameId, DateTimeOffset? processStartedAt)
    {
        if (string.IsNullOrWhiteSpace(gameId)) return;
        lock (FileGate)
        {
            if (ActiveSessions.ContainsKey(gameId)) return;
            // First: a session a crash left open is counted through its checkpoint, which moves last played up to it.
            EnsureExoLoaded_NoLock();
            var now = Utc;
            var start = processStartedAt ?? now;
            if (ExoLastPlayed_NoLock(gameId) is { } counted && counted > start)
                start = counted;
            Begin_NoLock(gameId, start > now ? now : start);
        }
    }

    private static void Begin_NoLock(string gameId, DateTimeOffset start)
    {
        ActiveSessions[gameId] = start;
        // Seen running now: an adopted session's time since its process started is already real if Exo then crashes.
        SessionCheckpoints[gameId] = Utc;
        // Last played is the instant play starts. Waiting for EndSession left
        // a just-launched card showing an older reading — its own store's
        // previous session, or a sibling store's, whichever was newer.
        _exoLastPlayed![gameId] = start.ToString("O", CultureInfo.InvariantCulture);
        _checkpointTimer ??= new Timer(
            _ => BackgroundGuard.Run(CheckpointActiveSessions),
            null,
            CheckpointEvery,
            CheckpointEvery);
        SaveExo_NoLock();
    }

    /// <summary>Credits the session through <paramref name="endedAt"/> (now when omitted).</summary>
    public static void EndSession(string gameId, DateTimeOffset? endedAt = null)
    {
        if (string.IsNullOrWhiteSpace(gameId)) return;
        lock (FileGate)
        {
            if (!ActiveSessions.TryRemove(gameId, out var start)) return;
            SessionCheckpoints.TryRemove(gameId, out _);
            StopCheckpointTimerWhenIdle_NoLock();
            EnsureExoLoaded_NoLock();
            var end = endedAt ?? Utc;
            CreditElapsed_NoLock(gameId, start, end);
            _syncedSessions!.Add(SessionKey(gameId, start));
            SaveExo_NoLock();
        }
    }

    // The timer ticks every minute for the life of the process otherwise.
    private static void StopCheckpointTimerWhenIdle_NoLock()
    {
        if (!ActiveSessions.IsEmpty) return;
        _checkpointTimer?.Dispose();
        _checkpointTimer = null;
    }

    /// <summary>Drop an open session without crediting (helper / protocol PIDs that exit immediately).</summary>
    public static void CancelSession(string gameId)
    {
        if (string.IsNullOrWhiteSpace(gameId)) return;
        lock (FileGate)
        {
            if (!ActiveSessions.TryRemove(gameId, out _)) return;
            SessionCheckpoints.TryRemove(gameId, out _);
            StopCheckpointTimerWhenIdle_NoLock();
            EnsureExoLoaded_NoLock();
            SaveExo_NoLock();
        }
    }

    /// <summary>
    /// Drops everything held in memory (open sessions, the loaded document, the Steam read-through mark), as a restart
    /// would. The next use reads the file again, so a test can start from a folder of its own.
    /// </summary>
    internal static void ForgetLoaded()
    {
        lock (FileGate)
        {
            _checkpointTimer?.Dispose();
            _checkpointTimer = null;
            ActiveSessions.Clear();
            SessionCheckpoints.Clear();
            _exoMinutes = null;
            _exoLastPlayed = null;
            _xboxSeeds = null;
            _xboxBase = null;
            _manualSeeds = null;
            _manualBase = null;
            _riotSeeds = null;
            _countedSteam = null;
            _countedRiot = null;
            _weeklyLedger = null;
            _ledgerSpans = null;
            _syncedSessions = null;
            _steamLogReadTo = null;
            _riotLogReadTo = null;
            _exoLoaded = false;
            _restoredFileKeptFor = null;
        }
    }

    /// <summary>A restore or import has written playtime.json: this run keeps its own saves off it (see SaveExo_NoLock).</summary>
    public static void KeepRestoredFile()
    {
        lock (FileGate) _restoredFileKeptFor = PathHelper.AppDataDir;
    }

    /// <summary>Credits active sessions through shutdown and stops the checkpoint timer.</summary>
    public static void FlushActiveSessions()
    {
        foreach (var gameId in ActiveSessions.Keys.ToArray())
            EndSession(gameId);
        lock (FileGate)
        {
            _checkpointTimer?.Dispose();
            _checkpointTimer = null;
            EnsureExoLoaded_NoLock();
            SaveExo_NoLock();
        }
    }

    private static void CheckpointActiveSessions()
    {
        lock (FileGate)
        {
            if (ActiveSessions.IsEmpty)
            {
                StopCheckpointTimerWhenIdle_NoLock();
                return;
            }
            var now = Utc;
            foreach (var gameId in ActiveSessions.Keys)
                SessionCheckpoints[gameId] = now;
            EnsureExoLoaded_NoLock();
            SaveExo_NoLock();
        }
    }

    /// <summary>
    /// Adds the Steam play Exo didn't count itself, from Steam's own log of every game process it starts and stops:
    /// played while Exo was closed, or a game Exo couldn't see. Runs as Exo starts and as a Steam game exits.
    /// </summary>
    public static void BackfillSteam()
    {
        if (Interlocked.Exchange(ref _steamBackfilling, 1) == 1) return;
        try
        {
            if (ResolveSteamRoot() is not { } root) return;
            // From Exo's first install (its data folder's birth): play before it is in Steam's own play time.
            BackfillSteam(SteamGameProcessLog.ReadWithPrevious(root),
                new DateTimeOffset(Directory.GetCreationTimeUtc(PathHelper.AppDataDir), TimeSpan.Zero), TimeZoneInfo.Local);
        }
        catch (Exception ex) { AppLog.Warn("Play time from Steam's log failed: " + ex.GetType().Name); }
        finally { Volatile.Write(ref _steamBackfilling, 0); }
    }

    internal static void BackfillSteam(string log, DateTimeOffset installedAt, TimeZoneInfo zone)
    {
        var (sessions, readTo) = SteamGameProcessLog.Sessions(log, zone);
        lock (FileGate)
        {
            EnsureExoLoaded_NoLock();
            // Unread, what Exo already counted is unknown.
            if (!_exoLoaded) return;
            var now = Utc;
            var counted = _countedSteam!.ToDictionary(pair => pair.Key, pair => pair.Value.ToList(), StringComparer.OrdinalIgnoreCase);
            foreach (var (gameId, start) in ActiveSessions)
            {
                if (!counted.TryGetValue(gameId, out var spans)) counted[gameId] = spans = [];
                spans.Add(new Span(start, now));
            }
            // The first read: what Exo counted before it kept its sessions is somewhere in Steam's log as well.
            var earlier = _steamLogReadTo is not null ? null : _exoMinutes!
                .Where(pair => pair.Key.StartsWith("steam:", StringComparison.OrdinalIgnoreCase))
                .ToDictionary(pair => pair.Key, pair => pair.Value -
                    (int)_countedSteam!.GetValueOrDefault(pair.Key, []).Sum(span => (span.End - span.Start).TotalMinutes),
                    StringComparer.OrdinalIgnoreCase);
            var changed = false;
            var datedPieces = new List<(string GameId, Span Span)>();
            foreach (var (gameId, minutes, lastEnd) in PlanSteamBackfill(sessions, installedAt, _steamLogReadTo ?? installedAt, counted, earlier, datedPieces))
            {
                _exoMinutes![gameId] = AddMinutes(_exoMinutes.GetValueOrDefault(gameId), minutes);
                if (!(ExoLastPlayed_NoLock(gameId) >= lastEnd))
                    _exoLastPlayed![gameId] = lastEnd.ToString("O", CultureInfo.InvariantCulture);
                AppLog.Info($"Play time: {minutes} min of {gameId} from Steam's log, played while Exo wasn't counting.");
                changed = true;
            }
            foreach (var (gameId, piece) in datedPieces)
                LedgerAddSpanOnce_NoLock(gameId, piece.Start, piece.End);
            if (readTo is { } read && !(_steamLogReadTo >= read))
            {
                _steamLogReadTo = read;
                foreach (var (gameId, spans) in _countedSteam!.ToArray())
                {
                    spans.RemoveAll(span => span.End < read - SteamGameProcessLog.LongestSession);
                    if (spans.Count == 0) _countedSteam!.Remove(gameId);
                }
                changed = true;
            }
            if (changed) SaveExo_NoLock();
        }
    }

    /// <summary>
    /// What Steam's closed sessions add per game: each one ending after <paramref name="readTo"/> (one ending earlier
    /// was read before), from Exo's first install on, less every span Exo counted itself. <paramref name="earlier"/> is
    /// minutes Exo counted before it kept its sessions (the first read only): they are in Steam's log too, so come off.
    /// </summary>
    internal static List<(string GameId, int Minutes, DateTimeOffset LastEnd)> PlanSteamBackfill(
        IEnumerable<SteamGameProcessLog.Session> sessions, DateTimeOffset installedAt, DateTimeOffset readTo,
        IReadOnlyDictionary<string, List<Span>> counted, IReadOnlyDictionary<string, int>? earlier,
        List<(string GameId, Span Span)>? datedPieces = null)
    {
        var found = new Dictionary<string, (double Seconds, DateTimeOffset LastEnd)>(StringComparer.OrdinalIgnoreCase);
        var foundPieces = new Dictionary<string, List<Span>>(StringComparer.OrdinalIgnoreCase);
        foreach (var session in sessions)
        {
            var start = session.StartUtc < installedAt ? installedAt : session.StartUtc;
            if (session.EndUtc <= readTo || session.EndUtc <= start) continue;
            var gameId = "steam:" + session.AppId;
            var pieces = UncountedPieces(start, session.EndUtc, counted.GetValueOrDefault(gameId));
            var seconds = pieces.Sum(piece => (piece.End - piece.Start).TotalSeconds);
            if (seconds <= 0) continue;
            if (!foundPieces.TryGetValue(gameId, out var list)) foundPieces[gameId] = list = [];
            list.AddRange(pieces);
            var sum = found.GetValueOrDefault(gameId);
            found[gameId] = (sum.Seconds + seconds, session.EndUtc > sum.LastEnd ? session.EndUtc : sum.LastEnd);
        }
        var credits = found
            .Select(pair => (GameId: pair.Key,
                Minutes: (int)Math.Floor((pair.Value.Seconds - 60.0 * Math.Max(0, earlier?.GetValueOrDefault(pair.Key) ?? 0)) / 60),
                pair.Value.LastEnd))
            .Where(credit => credit.Minutes > 0)
            .ToList();
        if (datedPieces is not null)
            foreach (var (gameId, pieces) in foundPieces)
                foreach (var piece in pieces)
                    datedPieces.Add((gameId, piece));
        return credits;
    }

    // The part of a Steam session outside every span Exo counted. A piece under a minute is the seconds between Exo's
    // and Steam's own start or exit, not play.
    private static List<Span> UncountedPieces(DateTimeOffset start, DateTimeOffset end, List<Span>? counted)
    {
        var pieces = new List<Span>();
        var from = start;
        foreach (var span in (counted ?? []).Where(span => span.End > start && span.Start < end).OrderBy(span => span.Start))
        {
            Add(span.Start);
            if (span.End > from) from = span.End;
        }
        Add(end);
        return pieces;

        void Add(DateTimeOffset to)
        {
            if ((to - from).TotalSeconds >= 60) pieces.Add(new Span(from, to));
        }
    }

    public static bool BackfillRiot()
    {
        if (Interlocked.Exchange(ref _riotBackfilling, 1) == 1) return false;
        try
        {
            var (sessions, readTo) = RiotClientSessionLog.ReadAllFromDir(RiotClientSessionLog.DefaultLogsDir, TimeZoneInfo.Local);
            return BackfillRiot(sessions, readTo);
        }
        catch (Exception ex)
        {
            AppLog.Warn("Play time from Riot's log failed: " + ex.GetType().Name);
            return false;
        }
        finally { Volatile.Write(ref _riotBackfilling, 0); }
    }

    internal static bool BackfillRiot(string log, TimeZoneInfo zone)
    {
        var (sessions, readTo) = RiotClientSessionLog.ParseLog(log, zone);
        return BackfillRiot(sessions, readTo);
    }

    internal static bool BackfillRiot(IReadOnlyList<RiotClientSessionLog.Session> sessions, DateTimeOffset? readTo)
    {
        lock (FileGate)
        {
            EnsureExoLoaded_NoLock();
            if (!_exoLoaded) return false;
            var now = Utc;
            var counted = _countedRiot!.ToDictionary(pair => pair.Key, pair => pair.Value.ToList(), StringComparer.OrdinalIgnoreCase);
            foreach (var (gameId, start) in ActiveSessions)
            {
                if (!gameId.StartsWith("riot:", StringComparison.OrdinalIgnoreCase)) continue;
                if (!counted.TryGetValue(gameId, out var spans)) counted[gameId] = spans = [];
                spans.Add(new Span(start, now));
            }
            Dictionary<string, (int EarlierMinutes, DateTimeOffset? LastPlayed)>? earlier = _riotLogReadTo is not null ? null : _exoMinutes!
                .Where(pair => pair.Key.StartsWith("riot:", StringComparison.OrdinalIgnoreCase))
                .ToDictionary(
                    pair => pair.Key,
                    pair => (
                        Math.Max(0, pair.Value - (int)_countedRiot!.GetValueOrDefault(pair.Key, []).Sum(span => (span.End - span.Start).TotalMinutes)),
                        ExoLastPlayed_NoLock(pair.Key)),
                    StringComparer.OrdinalIgnoreCase);
            var changed = false;
            var credited = false;
            var datedPieces = new List<(string GameId, Span Span)>();
            var creditedNow = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
            foreach (var (gameId, minutes, lastEnd) in PlanRiotBackfill(sessions, _riotLogReadTo, counted, earlier, datedPieces))
            {
                creditedNow[gameId] = minutes;
                _exoMinutes![gameId] = AddMinutes(_exoMinutes.GetValueOrDefault(gameId), minutes);
                if (!(ExoLastPlayed_NoLock(gameId) >= lastEnd))
                    _exoLastPlayed![gameId] = lastEnd.ToString("O", CultureInfo.InvariantCulture);
                AppLog.Info($"Play time: {minutes} min of {gameId} from Riot Client's log, played while Exo wasn't counting.");
                changed = true;
                credited = true;
            }
            foreach (var (gameId, piece) in datedPieces)
                LedgerAddSpanOnce_NoLock(gameId, piece.Start, piece.End);
            foreach (var (gameId, minutes) in creditedNow)
                AddToRiotSeed_NoLock(
                    gameId,
                    datedPieces.Where(piece => string.Equals(piece.GameId, gameId, StringComparison.OrdinalIgnoreCase)).Select(piece => piece.Span),
                    minutes,
                    wholeMinutes: true);
            if (readTo is { } read && !(_riotLogReadTo >= read))
            {
                _riotLogReadTo = read;
                foreach (var (gameId, spans) in _countedRiot!.ToArray())
                {
                    spans.RemoveAll(span => span.End < read - RiotClientSessionLog.LongestSession);
                    if (spans.Count == 0) _countedRiot!.Remove(gameId);
                }
                changed = true;
            }
            if (changed) SaveExo_NoLock();
            return credited;
        }
    }

    internal static List<(string GameId, int Minutes, DateTimeOffset LastEnd)> PlanRiotBackfill(
        IEnumerable<RiotClientSessionLog.Session> sessions,
        DateTimeOffset? readTo,
        IReadOnlyDictionary<string, List<Span>> counted,
        IReadOnlyDictionary<string, (int EarlierMinutes, DateTimeOffset? LastPlayed)>? earlier,
        List<(string GameId, Span Span)>? datedPieces = null)
    {
        var earlierSeconds = new Dictionary<string, double>(StringComparer.OrdinalIgnoreCase);
        var afterSeconds = new Dictionary<string, double>(StringComparer.OrdinalIgnoreCase);
        var lastEnds = new Dictionary<string, DateTimeOffset>(StringComparer.OrdinalIgnoreCase);
        var foundPieces = new Dictionary<string, List<Span>>(StringComparer.OrdinalIgnoreCase);

        foreach (var session in sessions)
        {
            if (readTo is { } seen && session.EndUtc <= seen) continue;
            if (session.EndUtc <= session.StartUtc) continue;
            var gameId = "riot:" + session.Product;
            var pieces = UncountedPieces(session.StartUtc, session.EndUtc, counted.GetValueOrDefault(gameId));
            var seconds = pieces.Sum(piece => (piece.End - piece.Start).TotalSeconds);
            if (seconds <= 0) continue;
            if (!foundPieces.TryGetValue(gameId, out var list)) foundPieces[gameId] = list = [];
            list.AddRange(pieces);

            var bucket = afterSeconds;
            if (earlier is not null &&
                earlier.TryGetValue(gameId, out var prev) &&
                prev.EarlierMinutes > 0 &&
                (prev.LastPlayed is null || session.EndUtc <= prev.LastPlayed.Value.AddMinutes(2)))
            {
                bucket = earlierSeconds;
            }
            bucket[gameId] = bucket.GetValueOrDefault(gameId) + seconds;
            if (!lastEnds.TryGetValue(gameId, out var prevEnd) || session.EndUtc > prevEnd)
                lastEnds[gameId] = session.EndUtc;
        }

        var credits = new List<(string GameId, int Minutes, DateTimeOffset LastEnd)>();
        foreach (var (gameId, lastEnd) in lastEnds)
        {
            var prevMins = earlier?.GetValueOrDefault(gameId).EarlierMinutes ?? 0;
            var fromEarlier = Math.Max(0.0, earlierSeconds.GetValueOrDefault(gameId) - 60.0 * Math.Max(0, prevMins));
            var totalSeconds = fromEarlier + afterSeconds.GetValueOrDefault(gameId);
            var minutes = (int)Math.Floor(totalSeconds / 60.0);
            if (minutes > 0) credits.Add((gameId, minutes, lastEnd));
        }
        if (datedPieces is not null)
            foreach (var (gameId, pieces) in foundPieces)
                foreach (var piece in pieces)
                    datedPieces.Add((gameId, piece));
        return credits;
    }

    public static void SetManualSeed(string gameId, int? minutes, PlaytimeKind kind = PlaytimeKind.Estimated)
    {
        if (string.IsNullOrWhiteSpace(gameId)) return;
        lock (FileGate)
        {
            EnsureExoLoaded_NoLock();
            if (minutes is null or <= 0)
            {
                var removed = _manualSeeds!.Remove(gameId);
                removed |= _manualBase!.Remove(gameId);
                if (removed) SaveExo_NoLock();
                return;
            }
            var clamped = Math.Clamp(minutes.Value, 1, MaxReportedMinutes);
            _manualSeeds![gameId] = new ManualSeed(clamped, kind);
            _manualBase![gameId] = _exoMinutes!.GetValueOrDefault(gameId);
            SaveExo_NoLock();
        }
    }

    public static int? GetManualSeedMinutes(string gameId)
    {
        if (string.IsNullOrWhiteSpace(gameId)) return null;
        lock (FileGate)
        {
            EnsureExoLoaded_NoLock();
            return _manualSeeds!.TryGetValue(gameId, out var seed) ? seed.Minutes : null;
        }
    }

    internal static void SetRiotAccountSource(Func<string?>? source)
    {
        lock (FileGate) _riotAccount = source;
    }

    private static string? RiotAccountKey()
    {
        var source = _riotAccount;
        var key = source is null ? RiotAccounts.ReadLive(RiotAccounts.LiveDataDir)?.Key : source();
        return RiotAccounts.IsKey(key) ? key : null;
    }

    private static string RiotSeedKey(string gameId, string accountKey) => gameId + "@" + accountKey;

    public static string? SetPastHours(string gameId, int? minutes)
    {
        if (string.IsNullOrWhiteSpace(gameId)) return null;
        var account = gameId.StartsWith("riot:", StringComparison.OrdinalIgnoreCase) ? RiotAccountKey() : null;
        var clearing = minutes is null or <= 0;
        if (account is null || (clearing && GetRiotPastHoursMinutes(gameId, account) is null))
        {
            SetManualSeed(gameId, minutes);
            return null;
        }
        SetRiotPastHours(gameId, account, minutes);
        return account;
    }    public static void SetRiotPastHours(string gameId, string accountKey, int? minutes)
    {
        if (string.IsNullOrWhiteSpace(gameId) || !RiotAccounts.IsKey(accountKey)) return;
        lock (FileGate)
        {
            EnsureExoLoaded_NoLock();
            var key = RiotSeedKey(gameId, accountKey);
            if (minutes is null or <= 0)
            {
                if (_riotSeeds!.Remove(key)) SaveExo_NoLock();
                return;
            }
            var clamped = Math.Clamp(minutes.Value, 1, MaxReportedMinutes);
            if (_riotSeeds!.TryGetValue(key, out var kept) && kept.Minutes == clamped) return;
            _riotSeeds[key] = new RiotSeed(clamped, Utc, 0);
            SaveExo_NoLock();
        }
    }

    public static int? GetRiotPastHoursMinutes(string gameId, string accountKey)
    {
        if (string.IsNullOrWhiteSpace(gameId) || !RiotAccounts.IsKey(accountKey)) return null;
        lock (FileGate)
        {
            EnsureExoLoaded_NoLock();
            return _riotSeeds!.TryGetValue(RiotSeedKey(gameId, accountKey), out var seed) ? seed.Minutes : null;
        }
    }

    private static void AddToRiotSeed_NoLock(string gameId, IEnumerable<Span> pieces, int atMost, bool wholeMinutes)
    {
        if (_riotSeeds!.Count == 0 || atMost <= 0 || RiotAccountKey() is not { } account) return;
        var key = RiotSeedKey(gameId, account);
        if (!_riotSeeds.TryGetValue(key, out var seed)) return;
        var seconds = pieces.Sum(piece =>
            Math.Max(0.0, (piece.End - (piece.Start > seed.SavedUtc ? piece.Start : seed.SavedUtc)).TotalSeconds));
        var counted = wholeMinutes ? (int)Math.Floor(seconds / 60.0) : MinutesOf(TimeSpan.FromSeconds(seconds));
        var minutes = Math.Min(atMost, counted);
        if (minutes > 0) _riotSeeds[key] = seed with { Since = AddMinutes(seed.Since, minutes) };
    }    private static DateTimeOffset? ExoLastPlayed_NoLock(string gameId) =>
        _exoLastPlayed!.TryGetValue(gameId, out var raw) &&
        DateTimeOffset.TryParse(raw, CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out var at) ? at : null;

    /// <summary>
    /// Attach the best known playtime / last-played to each game.
    /// <paramref name="steamAccountMinutes"/> is Steam Web API playtime_forever by app id.
    /// </summary>
    public static IReadOnlyList<GameEntry> Enrich(
        IReadOnlyList<GameEntry> games,
        IReadOnlyDictionary<string, int>? steamAccountMinutes = null,
        IReadOnlyDictionary<string, int>? epicMinutesOverride = null)
    {
        if (games.Count == 0) return games;

        var steamRoot = ResolveSteamRoot();
        IReadOnlyDictionary<string, SteamPlaytime.Entry> steam = steamRoot is null
            ? new Dictionary<string, SteamPlaytime.Entry>()
            : SteamPlaytime.LoadHours(steamRoot, allAccounts: true);
        var (gogSnapshot, galaxyRows) = LoadGalaxyPlaytimeTogether();
        var gog = gogSnapshot.Minutes;
        var gogLast = gogSnapshot.LastPlayed;
        var riotLast = RiotLastPlayed.LoadAll();
        var epicLast = EpicEglLastPlayed.LoadAll();
        Dictionary<string, int> exo;
        Dictionary<string, string> exoLast;
        List<ReportedHours.TitleHours> xboxSeeds;
        Dictionary<string, ManualSeed> manualSeeds;
        Dictionary<string, int> manualBase;
        Dictionary<string, RiotSeed> riotSeeds;
        lock (FileGate)
        {
            EnsureExoLoaded_NoLock();
            exo = new Dictionary<string, int>(_exoMinutes!, StringComparer.OrdinalIgnoreCase);
            exoLast = new Dictionary<string, string>(_exoLastPlayed!, StringComparer.OrdinalIgnoreCase);
            xboxSeeds = _xboxSeeds!.Values.ToList();
            manualSeeds = new Dictionary<string, ManualSeed>(_manualSeeds!, StringComparer.OrdinalIgnoreCase);
            manualBase = new Dictionary<string, int>(_manualBase!, StringComparer.OrdinalIgnoreCase);
            riotSeeds = new Dictionary<string, RiotSeed>(_riotSeeds!, StringComparer.OrdinalIgnoreCase);
        }
        var riotAccount = riotSeeds.Count > 0 && games.Any(g => g.Store == StoreKind.Riot) ? RiotAccountKey() : null;

        var epicMinutes = epicMinutesOverride ?? EpicPlaytime.GetCachedMinutes();
        var now = Utc;
        var rows = games.Select(g =>
        {
            // The store figure is only what this method reads itself: an incoming value may be
            // an earlier pass's Galaxy, tracker or Exo figure (painted or cached rows), never
            // trusted as the store's.
            int? storeMins = null;
            DateTimeOffset? storeLast = g.LastPlayedUtc;

            if (g.Store == StoreKind.Steam)
            {
                if (!string.IsNullOrWhiteSpace(g.LaunchTarget) && steam.TryGetValue(g.LaunchTarget, out var se))
                {
                    if (se.Minutes > 0)
                    {
                        storeMins = se.Minutes;
                        if (se.LastPlayedUtc is not null) storeLast = se.LastPlayedUtc;
                    }
                }
                var account = SteamOwnedPlaytime.MinutesFor(g, steamAccountMinutes);
                if (account > (storeMins ?? 0)) storeMins = account;
            }
            else if (g.Store == StoreKind.Gog)
            {
                var gogId = ExtractGogId(g);
                if (gogId is not null && gog.TryGetValue(gogId, out var gm) && gm > 0)
                    storeMins = gm;
                if (gogId is not null && gogLast.TryGetValue(gogId, out var gl) &&
                    (storeLast is null || gl > storeLast))
                    storeLast = gl;
            }
            else if (g.Store == StoreKind.Riot)
            {
                foreach (var product in RiotProductKeys(g))
                {
                    if (riotLast.TryGetValue(product, out var rl) &&
                        (storeLast is null || rl > storeLast))
                        storeLast = rl;
                }
            }
            else if (g.Store == StoreKind.Epic &&
                     g.EntitlementState is not EntitlementState.Unverified and not EntitlementState.NotOwned)
            {
                var reading = EpicPlaytime.MinutesFor(g, epicMinutes);
                storeMins = reading > 0 ? reading : null;
                foreach (var key in EpicPlaytime.ArtifactKeys(g))
                {
                    if (epicLast.TryGetValue(key, out var el) &&
                        (storeLast is null || el > storeLast))
                        storeLast = el;
                }
            }

            // Epic's launcher writes local wall-clock with a Z suffix, so east
            // of UTC last-played can arrive a few hours in the future. Drop only
            // impossible stamps; clamp a small skew to now so the UI is not blank.
            if (storeLast > now.AddHours(36)) storeLast = null;
            else if (storeLast > now) storeLast = now;

            exo.TryGetValue(g.Id, out var exoMins);
            DateTimeOffset? exoPlayed = null;
            if (exoLast.TryGetValue(g.Id, out var raw) &&
                DateTimeOffset.TryParse(raw, CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out var parsed))
                exoPlayed = parsed;

            return new LocalPlaytimeRow(g, storeMins, storeLast, exoMins, exoPlayed);
        }).ToList();

        return rows.Select(row =>
        {
            // Every row stays store-local: one store's counter is never copied
            // onto another store's entry. Combining the same game across stores
            // is the grouped card's job (LibraryService.GroupVariants), which
            // reads these store-local values and never feeds its total back in.
            // The store's own figure, else GOG Galaxy's for that store (ReportedPlaytime).
            var xboxTitle = ReportedPlaytime.XboxFor(row.Game, xboxSeeds,
                row.Game.Store == StoreKind.Xbox && xboxSeeds.Count > 0 ? XboxGameConfig.Read(row.Game.Path)?.IdentityName : null);
            var xbox = xboxTitle is null ? null : XboxSeedReading(row.Game.Id, xboxTitle);
            var galaxy = GalaxyPlatformTimes.Find(row.Game, galaxyRows);
            var pick = ReportedPlaytime.Pick(
                row.StoreMinutes is > 0 ? new(row.StoreMinutes.Value, ReportedPlaytime.Source.Store)
                    : xbox is { } seeded ? new(seeded.Minutes, ReportedPlaytime.Source.Xbox) : null,
                galaxy is null ? null : new(galaxy.Minutes, ReportedPlaytime.Source.Galaxy));
            int? best;
            PlaytimeKind kind;
            int? seedMinutes = null;
            var hasNativeStore = row.Game.Store is StoreKind.Steam or StoreKind.Epic or StoreKind.Gog;
            if (row.Game.Store == StoreKind.Riot && riotAccount is not null &&
                riotSeeds.TryGetValue(RiotSeedKey(row.Game.Id, riotAccount), out var riotSeed))
            {
                best = AddMinutes(riotSeed.Minutes, riotSeed.Since);
                kind = PlaytimeKind.Estimated;
                seedMinutes = riotSeed.Minutes;
            }
            else if (!hasNativeStore && manualSeeds.TryGetValue(row.Game.Id, out var manualSeed))
            {
                var baseMins = manualBase.GetValueOrDefault(row.Game.Id);
                var since = Math.Max(0, row.ExoMinutes - baseMins);
                best = AddMinutes(manualSeed.Minutes, since);
                kind = manualSeed.Kind;
                seedMinutes = manualSeed.Minutes;
            }
            else if (pick is { From: ReportedPlaytime.Source.Xbox } xboxPick)
            {
                best = xboxPick.Minutes > 0 ? xboxPick.Minutes : null;
                kind = PlaytimeKind.Exact;
            }
            else if (pick is { From: ReportedPlaytime.Source.Store })
            {
                var most = Math.Max(pick.Minutes, row.ExoMinutes);
                best = most > 0 ? most : null;
                kind = PlaytimeKind.Exact;
            }
            else if (pick is { From: ReportedPlaytime.Source.Galaxy })
            {
                if (row.ExoMinutes > pick.Minutes)
                {
                    best = row.ExoMinutes;
                    kind = row.Game.Store == StoreKind.Riot ? PlaytimeKind.Tracked : PlaytimeKind.Exact;
                }
                else
                {
                    best = pick.Minutes;
                    kind = row.Game.Store == StoreKind.Riot ? PlaytimeKind.LowerBound : PlaytimeKind.Exact;
                }
            }
            else if (row.ExoMinutes > 0)
            {
                best = row.ExoMinutes;
                kind = row.Game.Store == StoreKind.Riot ? PlaytimeKind.Tracked : PlaytimeKind.Exact;
            }
            else
            {
                best = null;
                kind = PlaytimeKind.Exact;
            }
            var effectiveLast = new[] { row.StoreLastPlayed, row.ExoLastPlayed, xbox?.LastPlayedUtc, galaxy?.LastPlayedUtc }
                .Where(value => value is not null && value <= now.AddHours(36))
                .Select(value => value!.Value)
                .DefaultIfEmpty()
                .Max();
            DateTimeOffset? effectiveLastPlayed = effectiveLast == default ? null : effectiveLast;

            if (best == row.Game.PlaytimeMinutes &&
                kind == row.Game.PlaytimeKind &&
                seedMinutes == row.Game.PlaytimeSeedMinutes &&
                effectiveLastPlayed == row.Game.LastPlayedUtc)
                return row.Game;

            return row.Game.WithPlaytime(best, effectiveLastPlayed, kind, seedMinutes);
        }).ToList();
    }

    private static (GogPlaytime.Snapshot Gog, IReadOnlyList<GalaxyPlatformTimes.Row> Platform) LoadGalaxyPlaytimeTogether()
    {
        return GogPlaytime.LoadWithPlatformTimes();
    }

    private static string? ExtractGogId(GameEntry g)
    {
        if (g.Id.StartsWith("gog:", StringComparison.OrdinalIgnoreCase))
            return g.Id["gog:".Length..];
        return null;
    }

    private static string? ExtractRiotProduct(GameEntry g)
    {
        if (!string.IsNullOrWhiteSpace(g.LaunchTarget))
            return g.LaunchTarget.Trim().ToLowerInvariant();
        if (g.Id.StartsWith("riot:", StringComparison.OrdinalIgnoreCase))
            return g.Id["riot:".Length..].Trim().ToLowerInvariant();
        return null;
    }

    private static IEnumerable<string> RiotProductKeys(GameEntry g)
    {
        var product = ExtractRiotProduct(g);
        if (string.IsNullOrWhiteSpace(product)) yield break;
        yield return product;
        if (product is "league_of_legends")
        {
            yield return "leagueoflegends";
            yield return "lol";
        }
    }

    private static string? ResolveSteamRoot()
    {
        try
        {
            using var key = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(@"Software\Valve\Steam");
            var path = key?.GetValue("SteamPath") as string;
            if (!string.IsNullOrWhiteSpace(path) && Directory.Exists(path))
                return path.Replace('/', Path.DirectorySeparatorChar);
        }
        catch { /* */ }
        return new[]
        {
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), "Steam"),
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "Steam"),
        }.FirstOrDefault(Directory.Exists);
    }

    private static void EnsureExoLoaded_NoLock()
    {
        if (_exoLoaded) return;
        _exoMinutes ??= new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        _exoLastPlayed ??= new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        _xboxSeeds ??= new Dictionary<string, ReportedHours.TitleHours>(StringComparer.OrdinalIgnoreCase);
        _xboxBase ??= new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        _manualSeeds ??= new Dictionary<string, ManualSeed>(StringComparer.OrdinalIgnoreCase);
        _manualBase ??= new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        _riotSeeds ??= new Dictionary<string, RiotSeed>(StringComparer.OrdinalIgnoreCase);
        _countedSteam ??= new Dictionary<string, List<Span>>(StringComparer.OrdinalIgnoreCase);
        _countedRiot ??= new Dictionary<string, List<Span>>(StringComparer.OrdinalIgnoreCase);
        _weeklyLedger ??= new Dictionary<string, Dictionary<string, double>>(StringComparer.OrdinalIgnoreCase);
        _ledgerSpans ??= new Dictionary<string, LedgerSpan>(StringComparer.Ordinal);
        _syncedSessions ??= new HashSet<string>(StringComparer.Ordinal);
        try
        {
            string json;
            try { json = File.ReadAllText(StorePath); }
            catch (FileNotFoundException) { _exoLoaded = true; ConvertReportedHours_NoLock(); return; }
            catch (DirectoryNotFoundException) { _exoLoaded = true; ConvertReportedHours_NoLock(); return; }
            using var doc = JsonDocument.Parse(json);
            var loadedMinutes = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
            var loadedLast = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            var recoveredSessions = new List<(string Id, DateTimeOffset Start, DateTimeOffset End)>();
            if (doc.RootElement.TryGetProperty("minutes", out var mins) &&
                mins.ValueKind == JsonValueKind.Object)
            {
                foreach (var p in mins.EnumerateObject())
                {
                    if (p.Value.TryGetInt32(out var n) && n > 0)
                        loadedMinutes[p.Name] = n;
                }
            }
            if (doc.RootElement.TryGetProperty("lastPlayed", out var last) &&
                last.ValueKind == JsonValueKind.Object)
            {
                foreach (var p in last.EnumerateObject())
                {
                    if (p.Value.ValueKind != JsonValueKind.String) continue;
                    var s = p.Value.GetString();
                    if (!string.IsNullOrWhiteSpace(s))
                        loadedLast[p.Name] = s;
                }
            }
            if (doc.RootElement.TryGetProperty("activeSessions", out var active) &&
                active.ValueKind == JsonValueKind.Object)
            {
                var now = Utc;
                foreach (var session in active.EnumerateObject())
                {
                    if (!TryReadStamp(session.Value, "startUtc", out var start) ||
                        !TryReadStamp(session.Value, "checkpointUtc", out var checkpoint))
                        continue;
                    // A checkpoint is the last time Exo actually observed the
                    // session. Never credit the unknown period after a crash.
                    if (checkpoint < start || checkpoint > now.AddMinutes(5) || checkpoint - start > TimeSpan.FromDays(7))
                        continue;
                    recoveredSessions.Add((session.Name, start, checkpoint));
                }
            }
            var loadedCounted = new Dictionary<string, List<Span>>(StringComparer.OrdinalIgnoreCase);
            if (doc.RootElement.TryGetProperty("countedSteamSessions", out var counted) &&
                counted.ValueKind == JsonValueKind.Object)
            {
                foreach (var game in counted.EnumerateObject())
                {
                    if (game.Value.ValueKind != JsonValueKind.Array) continue;
                    var spans = new List<Span>();
                    foreach (var span in game.Value.EnumerateArray())
                        if (TryReadStamp(span, "startUtc", out var start) && TryReadStamp(span, "endUtc", out var end) && end > start)
                            spans.Add(new Span(start, end));
                    if (spans.Count > 0) loadedCounted[game.Name] = spans;
                }
            }
            var loadedCountedRiot = new Dictionary<string, List<Span>>(StringComparer.OrdinalIgnoreCase);
            if (doc.RootElement.TryGetProperty("countedRiotSessions", out var countedRiot) &&
                countedRiot.ValueKind == JsonValueKind.Object)
            {
                foreach (var game in countedRiot.EnumerateObject())
                {
                    if (game.Value.ValueKind != JsonValueKind.Array) continue;
                    var spans = new List<Span>();
                    foreach (var span in game.Value.EnumerateArray())
                        if (TryReadStamp(span, "startUtc", out var start) && TryReadStamp(span, "endUtc", out var end) && end > start)
                            spans.Add(new Span(start, end));
                    if (spans.Count > 0) loadedCountedRiot[game.Name] = spans;
                }
            }
            Dictionary<string, Dictionary<string, double>>? loadedWeekly = null;
            var droppedWeeks = 0;
            if (doc.RootElement.TryGetProperty("weeklyLedger", out var ledger) &&
                ledger.ValueKind == JsonValueKind.Object)
            {
                loadedWeekly = new Dictionary<string, Dictionary<string, double>>(StringComparer.OrdinalIgnoreCase);
                foreach (var game in ledger.EnumerateObject())
                {
                    if (game.Value.ValueKind != JsonValueKind.Object)
                    {
                        droppedWeeks++;
                        continue;
                    }
                    var weeks = new Dictionary<string, double>(StringComparer.Ordinal);
                    foreach (var week in game.Value.EnumerateObject())
                    {
                        if (!TryReadLedgerSeconds(week.Value, out var seconds) || !TryWeekStart(week.Name, out _))
                        {
                            droppedWeeks++;
                            continue;
                        }
                        weeks[week.Name] = seconds;
                    }
                    if (weeks.Count > 0) loadedWeekly[game.Name] = weeks;
                }
            }
            if (droppedWeeks > 0)
                AppLog.Warn($"Play time: dropped {droppedWeeks} unreadable week(s) from the weekly ledger; the rest of playtime.json is kept.");
            var loadedLedgerSpans = new Dictionary<string, LedgerSpan>(StringComparer.Ordinal);
            var hasLedgerSpans = doc.RootElement.TryGetProperty("ledgerSpans", out var spansNode) &&
                spansNode.ValueKind == JsonValueKind.Array;
            if (hasLedgerSpans)
            {
                var droppedSpans = 0;
                foreach (var span in spansNode.EnumerateArray())
                {
                    if (span.ValueKind != JsonValueKind.Object)
                    {
                        droppedSpans++;
                        continue;
                    }
                    var gameId = ReadText(span, "gameId");
                    if (string.IsNullOrWhiteSpace(gameId) ||
                        !TryReadStamp(span, "startUtc", out var spanStart) ||
                        !TryReadStamp(span, "endUtc", out var spanEnd) || spanEnd <= spanStart)
                    {
                        droppedSpans++;
                        continue;
                    }
                    loadedLedgerSpans[LedgerSpanKey(gameId, spanStart, spanEnd)] = new LedgerSpan(gameId, spanStart, spanEnd);
                }
                if (droppedSpans > 0)
                    AppLog.Warn($"Play time: dropped {droppedSpans} unreadable dated session(s) from playtime.json; the rest is kept.");
            }
            var loadedManualSeeds = new Dictionary<string, ManualSeed>(StringComparer.OrdinalIgnoreCase);
            if (doc.RootElement.TryGetProperty("manualSeeds", out var mSeeds) && mSeeds.ValueKind == JsonValueKind.Object)
            {
                foreach (var p in mSeeds.EnumerateObject())
                {
                    if (p.Value.ValueKind != JsonValueKind.Object) continue;
                    if (!p.Value.TryGetProperty("minutes", out var mNode) || !mNode.TryGetInt32(out var seedMins) || seedMins <= 0 || seedMins > MaxReportedMinutes)
                        continue;
                    var seedKind = ParsePlaytimeKind(ReadText(p.Value, "kind"), PlaytimeKind.Estimated);
                    loadedManualSeeds[p.Name] = new ManualSeed(seedMins, seedKind);
                }
            }
            var loadedRiotSeeds = new Dictionary<string, RiotSeed>(StringComparer.OrdinalIgnoreCase);
            if (doc.RootElement.TryGetProperty("riotSeeds", out var rSeeds) && rSeeds.ValueKind == JsonValueKind.Object)
            {
                foreach (var p in rSeeds.EnumerateObject())
                {
                    if (p.Value.ValueKind != JsonValueKind.Object) continue;
                    if (!p.Value.TryGetProperty("minutes", out var mNode) || !mNode.TryGetInt32(out var pastMins) || pastMins <= 0 || pastMins > MaxReportedMinutes)
                        continue;
                    if (!TryReadStamp(p.Value, "savedUtc", out var savedAt)) continue;
                    var sinceMins = p.Value.TryGetProperty("since", out var sNode) && sNode.TryGetInt32(out var readSince) ? Math.Clamp(readSince, 0, MaxReportedMinutes) : 0;
                    loadedRiotSeeds[p.Name] = new RiotSeed(pastMins, savedAt, sinceMins);
                }
            }
            var loadedManualBase = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
            if (doc.RootElement.TryGetProperty("manualBase", out var mBases) && mBases.ValueKind == JsonValueKind.Object)
            {
                foreach (var p in mBases.EnumerateObject())
                    if (p.Value.TryGetInt32(out var n) && n >= 0) loadedManualBase[p.Name] = n;
            }
            var loadedSeeds = new Dictionary<string, ReportedHours.TitleHours>(StringComparer.OrdinalIgnoreCase);
            if (doc.RootElement.TryGetProperty("xboxSeeds", out var seeds) && seeds.ValueKind == JsonValueKind.Array)
            {
                foreach (var seed in seeds.EnumerateArray())
                {
                    if (seed.ValueKind != JsonValueKind.Object) continue;
                    var titleId = ReadText(seed, "titleId");
                    var name = ReadText(seed, "name");
                    if (string.IsNullOrWhiteSpace(titleId) || string.IsNullOrWhiteSpace(name) ||
                        !seed.TryGetProperty("minutes", out var minutesNode) || !minutesNode.TryGetInt32(out var seedMinutes) || seedMinutes <= 0)
                        continue;
                    DateTimeOffset? lastPlayed = TryReadStamp(seed, "lastPlayedUtc", out var at) ? at : null;
                    loadedSeeds[titleId] = new ReportedHours.TitleHours(titleId, name, ReadText(seed, "pfn"), seedMinutes, lastPlayed);
                }
            }
            var loadedBase = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
            if (doc.RootElement.TryGetProperty("xboxBase", out var bases) && bases.ValueKind == JsonValueKind.Object)
            {
                foreach (var p in bases.EnumerateObject())
                    if (p.Value.TryGetInt32(out var n) && n >= 0) loadedBase[p.Name] = n;
            }
            var loadedSynced = new HashSet<string>(StringComparer.Ordinal);
            if (doc.RootElement.TryGetProperty("syncedSessions", out var synced) && synced.ValueKind == JsonValueKind.Array)
                foreach (var key in synced.EnumerateArray())
                    if (key.ValueKind == JsonValueKind.String && key.GetString() is { Length: > 0 } text) loadedSynced.Add(text);
            // Publish only a fully parsed baseline, then add contributions made
            // while the original was temporarily unavailable exactly once.
            var pendingMinutes = _exoMinutes;
            var pendingLast = _exoLastPlayed;
            var pendingCounted = _countedSteam;
            var pendingCountedRiot = _countedRiot;
            var pendingManualSeeds = _manualSeeds;
            var pendingManualBase = _manualBase;
            var pendingRiotSeeds = _riotSeeds;
            var pendingSynced = _syncedSessions!;
            var pendingWeekly = _weeklyLedger;
            var pendingLedgerSpans = _ledgerSpans;
            _exoMinutes = loadedMinutes;
            _exoLastPlayed = loadedLast;
            _countedSteam = loadedCounted;
            _countedRiot = loadedCountedRiot;
            _weeklyLedger = loadedWeekly ?? new Dictionary<string, Dictionary<string, double>>(StringComparer.OrdinalIgnoreCase);
            _ledgerSpans = loadedLedgerSpans;
            var seededWeekly = loadedWeekly is null;
            if (seededWeekly)
            {
                foreach (var (gameId, spans) in loadedCounted)
                    foreach (var span in spans) LedgerAddSpanOnce_NoLock(gameId, span.Start, span.End);
                foreach (var (gameId, spans) in loadedCountedRiot)
                    foreach (var span in spans) LedgerAddSpanOnce_NoLock(gameId, span.Start, span.End);
            }
            else if (!hasLedgerSpans)
            {
                foreach (var (gameId, spans) in loadedCounted)
                    foreach (var span in spans) _ledgerSpans.TryAdd(LedgerSpanKey(gameId, span.Start, span.End), new LedgerSpan(gameId, span.Start, span.End));
                foreach (var (gameId, spans) in loadedCountedRiot)
                    foreach (var span in spans) _ledgerSpans.TryAdd(LedgerSpanKey(gameId, span.Start, span.End), new LedgerSpan(gameId, span.Start, span.End));
            }
            foreach (var (gameId, weeks) in pendingWeekly)
            {
                if (!_weeklyLedger.TryGetValue(gameId, out var loaded)) _weeklyLedger[gameId] = loaded = new(StringComparer.Ordinal);
                foreach (var (week, seconds) in weeks)
                    loaded[week] = loaded.GetValueOrDefault(week) + seconds;
            }
            if (pendingLedgerSpans is not null)
                foreach (var (key, span) in pendingLedgerSpans)
                    _ledgerSpans.TryAdd(key, span);
            _syncedSessions = loadedSynced;
            _syncedSessions.UnionWith(pendingSynced);
            _xboxSeeds = loadedSeeds;
            _xboxBase = loadedBase;
            _manualSeeds = loadedManualSeeds;
            _manualBase = loadedManualBase;
            foreach (var (gameId, seed) in pendingManualSeeds) _manualSeeds[gameId] = seed;
            foreach (var (gameId, baseMins) in pendingManualBase) _manualBase[gameId] = baseMins;
            _riotSeeds = loadedRiotSeeds;
            foreach (var (seedKey, seed) in pendingRiotSeeds) _riotSeeds[seedKey] = seed;
            _steamLogReadTo = TryReadStamp(doc.RootElement, "steamLogReadTo", out var readTo) ? readTo : null;
            _riotLogReadTo = TryReadStamp(doc.RootElement, "riotLogReadTo", out var riotReadTo) ? riotReadTo : null;
            foreach (var session in recoveredSessions)
            {
                CreditElapsed_NoLock(session.Id, session.Start, session.End);
                _syncedSessions.Add(SessionKey(session.Id, session.Start));
            }
            foreach (var (gameId, spans) in pendingCounted)
            {
                if (!_countedSteam.TryGetValue(gameId, out var loaded)) _countedSteam[gameId] = loaded = [];
                loaded.AddRange(spans);
            }
            foreach (var (gameId, spans) in pendingCountedRiot)
            {
                if (!_countedRiot.TryGetValue(gameId, out var loaded)) _countedRiot[gameId] = loaded = [];
                loaded.AddRange(spans);
            }
            foreach (var pair in pendingMinutes)
                _exoMinutes[pair.Key] = AddMinutes(_exoMinutes.GetValueOrDefault(pair.Key), pair.Value);
            foreach (var pair in pendingLast)
                if (!_exoLastPlayed.TryGetValue(pair.Key, out var previous) ||
                    !DateTimeOffset.TryParse(previous, out var previousAt) ||
                    DateTimeOffset.TryParse(pair.Value, out var pendingAt) && pendingAt > previousAt)
                    _exoLastPlayed[pair.Key] = pair.Value;
            // A session counted before minutes were rounded (1 min 56 s stored as 1) is still that long in its span.
            var lifted = false;
            foreach (var (gameId, spans) in _countedSteam)
            {
                var kept = MinutesKept(_exoMinutes.GetValueOrDefault(gameId), spans);
                if (kept <= _exoMinutes.GetValueOrDefault(gameId)) continue;
                _exoMinutes[gameId] = kept;
                lifted = true;
            }
            _exoLoaded = true;
            var pruned = PruneLedger_NoLock();
            ConvertReportedHours_NoLock();
            if (lifted || pruned || seededWeekly || recoveredSessions.Count > 0 || pendingMinutes.Count > 0 || pendingLast.Count > 0 || pendingCounted.Count > 0 || pendingCountedRiot.Count > 0 || pendingManualSeeds.Count > 0 || pendingRiotSeeds.Count > 0)
                SaveExo_NoLock();
        }
        catch (Exception ex) when (ex is JsonException or InvalidOperationException or FormatException)
        {
            // Content that can never parse. Move it aside and keep saving from
            // what this session has; staying unloaded silently dropped every
            // later playtime save. A locked or busy file still retries.
            AppLog.Warn("playtime.json could not be read: " + ex.GetType().Name);
            if (PathHelper.MoveAsideUnreadable(StorePath))
            {
                _exoLoaded = true;
                SaveExo_NoLock();
            }
        }
        catch (Exception ex)
        {
            AppLog.Warn("playtime.json load failed: " + ex.Message);
        }
    }

    /// <summary>
    /// Moves the Xbox hours in reported-hours.json into the seed, once. A title already in the seed keeps its figure, so a
    /// second conversion adds nothing. The file is removed only after the seed is saved; if the save fails it stays for the next try.
    /// </summary>
    private static void ConvertReportedHours_NoLock()
    {
        var document = ReportedHours.TryRead();
        if (document is null) return;
        foreach (var title in document.Xbox)
        {
            if (!_xboxSeeds!.TryAdd(title.TitleId, title)) continue;
        }
        if (SaveExo_NoLock()) ReportedHours.Remove();
    }

    private static string RequiredText(System.Text.Json.Nodes.JsonObject node, string name) =>
        node[name] is System.Text.Json.Nodes.JsonValue value && value.TryGetValue(out string? text) && !string.IsNullOrEmpty(text) ? text : throw new FormatException(name + " is missing.");

    private static int RequiredMinutes(System.Text.Json.Nodes.JsonObject node) =>
        node["minutes"] is System.Text.Json.Nodes.JsonValue value && value.TryGetValue(out int minutes) && minutes >= 0 && minutes <= MaxReportedMinutes ? minutes : throw new FormatException("minutes is missing or too large.");

    /// <summary>A Xbox hours seed another PC of this account converted: added once, and a title already seeded here keeps its figure.</summary>
    internal static void AddSyncedSeed(string value)
    {
        var node = System.Text.Json.Nodes.JsonNode.Parse(value)?.AsObject() ?? throw new FormatException("Not a seed.");
        var last = node["lastPlayed"]?.GetValue<string>();
        var title = new ReportedHours.TitleHours(
            RequiredText(node, "title"),
            RequiredText(node, "name"),
            node["pfn"]?.GetValue<string>(),
            RequiredMinutes(node),
            last is null ? null : DateTimeOffset.Parse(last, CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind));
        lock (FileGate)
        {
            EnsureExoLoaded_NoLock();
            if (_xboxSeeds!.TryAdd(title.TitleId, title)) SaveExo_NoLock();
        }
    }

    /// <summary>
    /// A Xbox game's lifetime: the seed's minutes for its title plus the Exo minutes measured since the seed was first
    /// matched to this game. The seed already counts the Exo minutes before that, so nothing is counted twice.
    /// </summary>
    private static (int Minutes, DateTimeOffset? LastPlayedUtc)? XboxSeedReading(string gameId, ReportedHours.TitleHours title)
    {
        lock (FileGate)
        {
            EnsureExoLoaded_NoLock();
            if (!_xboxBase!.ContainsKey(gameId))
            {
                _xboxBase[gameId] = _exoMinutes!.GetValueOrDefault(gameId);
                SaveExo_NoLock();
            }
            var since = Math.Max(0, _exoMinutes!.GetValueOrDefault(gameId) - _xboxBase[gameId]);
            return (title.Minutes + since, title.LastPlayedUtc);
        }
    }

    private static string? ReadText(JsonElement node, string name) =>
        node.ValueKind == JsonValueKind.Object &&
        node.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString() : null;

    private static bool SaveExo_NoLock()
    {
        if (!_exoLoaded) return false;
        if (_restoredFileKeptFor == PathHelper.AppDataDir)
        {
            AppLog.Info("Play time: a change after the restore is not written; the restored playtime.json stays.");
            return false;
        }
        try
        {
            Directory.CreateDirectory(PathHelper.AppDataDir);
            PruneLedger_NoLock();
            var payload = new
            {
                minutes = _exoMinutes,
                lastPlayed = _exoLastPlayed,
                xboxSeeds = _xboxSeeds!.Values.Select(seed => new
                {
                    titleId = seed.TitleId,
                    name = seed.Name,
                    pfn = seed.Pfn,
                    minutes = seed.Minutes,
                    lastPlayedUtc = seed.LastPlayedUtc?.ToString("O", CultureInfo.InvariantCulture),
                }).ToArray(),
                xboxBase = _xboxBase,
                manualSeeds = _manualSeeds!.ToDictionary(
                    pair => pair.Key,
                    pair => new
                    {
                        minutes = pair.Value.Minutes,
                        kind = FormatPlaytimeKind(pair.Value.Kind),
                    },
                    StringComparer.OrdinalIgnoreCase),
                manualBase = _manualBase,
                riotSeeds = _riotSeeds!.ToDictionary(
                    pair => pair.Key,
                    pair => new
                    {
                        minutes = pair.Value.Minutes,
                        savedUtc = pair.Value.SavedUtc.ToString("O", CultureInfo.InvariantCulture),
                        since = pair.Value.Since,
                    },
                    StringComparer.OrdinalIgnoreCase),
                syncedSessions = _syncedSessions!.Order(StringComparer.Ordinal).ToArray(),
                activeSessions = ActiveSessions.ToDictionary(
                    pair => pair.Key,
                    pair => new
                    {
                        startUtc = pair.Value.ToString("O", CultureInfo.InvariantCulture),
                        checkpointUtc = SessionCheckpoints
                            .GetValueOrDefault(pair.Key, pair.Value)
                            .ToString("O", CultureInfo.InvariantCulture),
                    },
                    StringComparer.OrdinalIgnoreCase),
                countedSteamSessions = _countedSteam!.ToDictionary(
                    pair => pair.Key,
                    pair => pair.Value.Select(span => new
                    {
                        startUtc = span.Start.ToString("O", CultureInfo.InvariantCulture),
                        endUtc = span.End.ToString("O", CultureInfo.InvariantCulture),
                    }).ToArray(),
                    StringComparer.OrdinalIgnoreCase),
                steamLogReadTo = _steamLogReadTo?.ToString("O", CultureInfo.InvariantCulture),
                countedRiotSessions = _countedRiot!.ToDictionary(
                    pair => pair.Key,
                    pair => pair.Value.Select(span => new
                    {
                        startUtc = span.Start.ToString("O", CultureInfo.InvariantCulture),
                        endUtc = span.End.ToString("O", CultureInfo.InvariantCulture),
                    }).ToArray(),
                    StringComparer.OrdinalIgnoreCase),
                riotLogReadTo = _riotLogReadTo?.ToString("O", CultureInfo.InvariantCulture),
                weeklyLedger = _weeklyLedger!.ToDictionary(
                    pair => pair.Key,
                    pair => pair.Value,
                    StringComparer.OrdinalIgnoreCase),
                ledgerSpans = _ledgerSpans!.Values
                    .OrderBy(span => span.Start)
                    .ThenBy(span => span.GameId, StringComparer.Ordinal)
                    .Select(span => new
                    {
                        gameId = span.GameId,
                        startUtc = span.Start.ToString("O", CultureInfo.InvariantCulture),
                        endUtc = span.End.ToString("O", CultureInfo.InvariantCulture),
                    })
                    .ToArray(),
            };
            var json = JsonSerializer.Serialize(payload, IndentedJsonOptions);
            var tmp = StorePath + "." + Guid.NewGuid().ToString("N") + ".tmp";
            try
            {
                using (var stream = new FileStream(tmp, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                using (var writer = new StreamWriter(stream))
                {
                    writer.Write(json);
                    writer.Flush();
                    stream.Flush(flushToDisk: true);
                }
                File.Move(tmp, StorePath, overwrite: true);
            }
            finally
            {
                try { DeletionGate.DeleteFile(tmp); } catch { /* preserve the original if cleanup also fails */ }
            }
            return true;
        }
        catch (Exception ex)
        {
            AppLog.Warn("playtime.json save failed: " + ex.Message);
            return false;
        }
    }

    /// <summary>
    /// Identifies one play session by game and start. This PC's own entry and another PC's copy of it carry the same
    /// start, so the key matches on both sides.
    /// </summary>
    internal static string SessionKey(string gameId, DateTimeOffset start) =>
        gameId + "|" + start.ToUniversalTime().ToString("O", CultureInfo.InvariantCulture);

    private static void CreditElapsed_NoLock(
        string gameId,
        DateTimeOffset start,
        DateTimeOffset end)
    {
        var minutes = MinutesOf(end - start);
        if (minutes <= 0) return;
        _exoMinutes![gameId] = AddMinutes(_exoMinutes.GetValueOrDefault(gameId), minutes);
        _exoLastPlayed![gameId] = end.ToString("O", CultureInfo.InvariantCulture);
        LedgerAddSpanOnce_NoLock(gameId, start, end);
        if (gameId.StartsWith("steam:", StringComparison.OrdinalIgnoreCase))
        {
            if (!_countedSteam!.TryGetValue(gameId, out var spans)) _countedSteam[gameId] = spans = [];
            spans.Add(new Span(start, end));
        }
        else if (gameId.StartsWith("riot:", StringComparison.OrdinalIgnoreCase))
        {
            if (!_countedRiot!.TryGetValue(gameId, out var spans)) _countedRiot[gameId] = spans = [];
            spans.Add(new Span(start, end));
            AddToRiotSeed_NoLock(gameId, [new Span(start, end)], minutes, wholeMinutes: false);
        }
    }

    internal static string FormatPlaytimeKind(PlaytimeKind kind) => kind switch
    {
        PlaytimeKind.LowerBound => "lowerBound",
        PlaytimeKind.Estimated => "estimated",
        PlaytimeKind.Tracked => "tracked",
        _ => "exact",
    };

    internal static PlaytimeKind ParsePlaytimeKind(string? raw, PlaytimeKind fallback = PlaytimeKind.Exact) => raw?.Trim().ToLowerInvariant() switch
    {
        "exact" => PlaytimeKind.Exact,
        "lowerbound" => PlaytimeKind.LowerBound,
        "estimated" => PlaytimeKind.Estimated,
        "tracked" => PlaytimeKind.Tracked,
        _ => fallback,
    };

    private static bool TryReadStamp(JsonElement node, string name, out DateTimeOffset value)
    {
        value = default;
        return node.ValueKind == JsonValueKind.Object && node.TryGetProperty(name, out var raw) &&
               raw.ValueKind == JsonValueKind.String &&
               DateTimeOffset.TryParse(raw.GetString(), CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out value);
    }

    /// <summary>Rounded, not cut: 1 min 56 s is 2 minutes, as Steam counts it, and from 30 s it is a minute.</summary>
    internal static int MinutesOf(TimeSpan elapsed) =>
        elapsed <= TimeSpan.Zero ? 0 : (int)Math.Round(elapsed.TotalMinutes, MidpointRounding.AwayFromZero);

    internal static List<Span> DatedSpans(string gameId)
    {
        var spans = new List<Span>();
        if (string.IsNullOrWhiteSpace(gameId)) return spans;
        lock (FileGate)
        {
            EnsureExoLoaded_NoLock();
            if (_countedSteam!.TryGetValue(gameId, out var steam)) spans.AddRange(steam);
            if (_countedRiot!.TryGetValue(gameId, out var riot)) spans.AddRange(riot);
        }
        return spans;
    }

    internal static DateTimeOffset WeekStart(DateTimeOffset at)
    {
        var utc = at.ToUniversalTime();
        var day = new DateTimeOffset(utc.Year, utc.Month, utc.Day, 0, 0, 0, TimeSpan.Zero);
        var back = ((int)day.DayOfWeek + 6) % 7;
        return day.AddDays(-back);
    }

    private static string WeekKey(DateTimeOffset at)
    {
        var utc = at.ToUniversalTime().UtcDateTime;
        return ISOWeek.GetYear(utc).ToString("D4", CultureInfo.InvariantCulture) +
            "-W" + ISOWeek.GetWeekOfYear(utc).ToString("D2", CultureInfo.InvariantCulture);
    }

    private static bool TryReadLedgerSeconds(JsonElement value, out double seconds)
    {
        seconds = 0;
        if (value.ValueKind != JsonValueKind.Number || !value.TryGetDouble(out var read)) return false;
        if (!double.IsFinite(read) || read <= 0 || read > WeeklyLedgerMaxSeconds) return false;
        seconds = read;
        return true;
    }

    private static bool TryWeekStart(string key, out DateTimeOffset start)
    {
        start = default;
        if (key.Length != 8 || key[4] != '-' || key[5] != 'W') return false;
        if (!int.TryParse(key.AsSpan(0, 4), NumberStyles.None, CultureInfo.InvariantCulture, out var year) ||
            !int.TryParse(key.AsSpan(6, 2), NumberStyles.None, CultureInfo.InvariantCulture, out var week))
            return false;
        if (year < 1 || year > 9999 || week < 1 || week > ISOWeek.GetWeeksInYear(year)) return false;
        try
        {
            start = new DateTimeOffset(DateTime.SpecifyKind(ISOWeek.ToDateTime(year, week, DayOfWeek.Monday), DateTimeKind.Utc));
            return true;
        }
        catch (ArgumentOutOfRangeException) { return false; }
    }

    private static string LedgerSpanKey(string gameId, DateTimeOffset start, DateTimeOffset end) =>
        gameId + "|" + start.ToUniversalTime().ToUnixTimeSeconds().ToString(CultureInfo.InvariantCulture) +
        "|" + end.ToUniversalTime().ToUnixTimeSeconds().ToString(CultureInfo.InvariantCulture);

    private static void LedgerAddSpanOnce_NoLock(string gameId, DateTimeOffset start, DateTimeOffset end)
    {
        if (string.IsNullOrWhiteSpace(gameId) || end <= start) return;
        _ledgerSpans ??= new Dictionary<string, LedgerSpan>(StringComparer.Ordinal);
        var span = new LedgerSpan(gameId, start.ToUniversalTime(), end.ToUniversalTime());
        if (!_ledgerSpans.TryAdd(LedgerSpanKey(span.GameId, span.Start, span.End), span)) return;
        LedgerAddSpan_NoLock(span.GameId, span.Start, span.End);
    }

    private static void LedgerAddSpan_NoLock(string gameId, DateTimeOffset start, DateTimeOffset end)
    {
        if (string.IsNullOrWhiteSpace(gameId) || end <= start) return;
        _weeklyLedger ??= new Dictionary<string, Dictionary<string, double>>(StringComparer.OrdinalIgnoreCase);
        if (!_weeklyLedger.TryGetValue(gameId, out var weeks))
            _weeklyLedger[gameId] = weeks = new Dictionary<string, double>(StringComparer.Ordinal);
        var at = start.ToUniversalTime();
        var until = end.ToUniversalTime();
        while (at < until)
        {
            var week = WeekStart(at);
            var edge = week.AddDays(7);
            var part = until < edge ? until : edge;
            var key = WeekKey(at);
            weeks[key] = weeks.GetValueOrDefault(key) + (part - at).TotalSeconds;
            at = part;
        }
    }

    private static bool PruneLedger_NoLock()
    {
        var cutoff = WeekStart(Utc).AddDays(-7 * (WeeklyLedgerWeeks - 1));
        var changed = false;
        var ledger = _weeklyLedger!;
        foreach (var (gameId, weeks) in ledger.ToArray())
        {
            foreach (var key in weeks.Keys.ToArray())
                if (!TryWeekStart(key, out var weekStart) || weekStart < cutoff)
                {
                    weeks.Remove(key);
                    changed = true;
                }
            if (weeks.Count == 0)
            {
                ledger.Remove(gameId);
                changed = true;
            }
        }
        if (_ledgerSpans is not null)
        {
            foreach (var (key, span) in _ledgerSpans.ToArray())
                if (span.End < cutoff)
                {
                    _ledgerSpans.Remove(key);
                    changed = true;
                }
        }
        return changed;
    }

    private static int[] LedgerMinutes(string gameId, DateTimeOffset now, int weeks)
    {
        weeks = Math.Max(1, weeks);
        var buckets = new double[weeks];
        var current = WeekStart(now);
        if (_weeklyLedger!.TryGetValue(gameId, out var ledger))
            foreach (var (key, seconds) in ledger)
                if (TryWeekStart(key, out var week))
                {
                    var index = (int)((week - current).TotalDays / 7) + (weeks - 1);
                    if (index >= 0 && index < weeks) buckets[index] += seconds / 60.0;
                }
        var minutes = new int[weeks];
        for (var i = 0; i < weeks; i++) minutes[i] = (int)Math.Round(buckets[i], MidpointRounding.AwayFromZero);
        return minutes;
    }

    internal static int[]? WeeklyMinutesOrNull(string gameId, DateTimeOffset now)
    {
        if (string.IsNullOrWhiteSpace(gameId)) return null;
        lock (FileGate)
        {
            EnsureExoLoaded_NoLock();
            var weeks = LedgerMinutes(gameId, now, 8);
            return weeks.Any(minutes => minutes > 0) ? weeks : null;
        }
    }

    /// <summary>
    /// What to keep for a Steam game Exo counted: the stored total, or the rounded length of those spans when a
    /// session was cut to the minute below. A larger total (Steam's log for time Exo wasn't counting) stays.
    /// </summary>
    internal static int MinutesKept(int stored, IReadOnlyList<Span> counted)
    {
        var fromSpans = 0;
        foreach (var span in counted)
            fromSpans = AddMinutes(fromSpans, MinutesOf(span.End - span.Start));
        return Math.Max(stored, fromSpans);
    }

    private static int AddMinutes(int current, int added) =>
        (int)Math.Clamp((long)current + added, 0L, int.MaxValue);
}

/// <summary>
/// Riot Client only publishes last-session timestamps locally (no lifetime minutes).
/// </summary>
internal static class RiotLastPlayed
{
    public static Dictionary<string, DateTimeOffset> LoadAll()
    {
        var map = new Dictionary<string, DateTimeOffset>(StringComparer.OrdinalIgnoreCase);
        foreach (var path in CandidateSettings())
        {
            try
            {
                if (!File.Exists(path)) continue;
                var text = File.ReadAllText(path);
                // Only the last-session-timestamp block (not patch-notes / affinity).
                ReadLastSessionBlock(text, map);
            }
            catch (Exception ex)
            {
                AppLog.Debug("Riot last-played parse failed: " + ex.Message);
            }
        }
        return map;
    }

    private static IEnumerable<string> CandidateSettings()
    {
        var local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        yield return Path.Combine(local, "Riot Games", "Riot Client", "Config", "RiotClientSettings.yaml");
        yield return Path.Combine(local, "Riot Games", "VALORANT", "Config", "RiotClientSettings.yaml");
        yield return Path.Combine(local, "Riot Games", "League of Legends", "Config", "RiotClientSettings.yaml");
        yield return Path.Combine(local, "Riot Games", "League of Legends", "Config", "LeagueClientSettings.yaml");
    }

    /// <summary>Public for tests — any friend's Riot YAML shape, quoted or not.</summary>
    internal static void ReadLastSessionBlock(string text, IDictionary<string, DateTimeOffset> map)
    {
        var blockIdx = text.IndexOf("last-session-timestamp:", StringComparison.OrdinalIgnoreCase);
        if (blockIdx < 0) return;

        var lineStart = blockIdx;
        while (lineStart > 0 && text[lineStart - 1] is not '\n' and not '\r')
            lineStart--;
        var keyIndent = LeadingIndent(text.AsSpan(lineStart, blockIdx - lineStart));

        var afterKey = text.IndexOf('\n', blockIdx);
        if (afterKey < 0) return;
        var cursor = afterKey + 1;
        var body = new System.Text.StringBuilder();
        while (cursor < text.Length)
        {
            var end = text.IndexOf('\n', cursor);
            if (end < 0) end = text.Length;
            var line = text[cursor..end];
            var trimmed = line.TrimEnd('\r');
            if (!string.IsNullOrWhiteSpace(trimmed) && LeadingIndent(trimmed) <= keyIndent)
                break;
            body.Append(trimmed);
            body.Append('\n');
            cursor = end + 1;
        }

        var block = body.ToString();
        foreach (System.Text.RegularExpressions.Match m in
                 System.Text.RegularExpressions.Regex.Matches(
                     block,
                     @"(?im)^\s*([a-z0-9_]+)\.(?:live|pbe)\s*:\s*[""']?(\d{9,})[""']?"))
            AddLastSession(map, m.Groups[1].Value, m.Groups[2].Value);

        foreach (System.Text.RegularExpressions.Match m in
                 System.Text.RegularExpressions.Regex.Matches(
                     block,
                     @"(?im)^\s*([a-z0-9_]+)\s*:\s*(?:#.*)?\r?\n[ \t]+(?:live|pbe)\s*:\s*[""']?(\d{9,})[""']?"))
            AddLastSession(map, m.Groups[1].Value, m.Groups[2].Value);
    }

    private static void AddLastSession(
        IDictionary<string, DateTimeOffset> map, string productRaw, string digits)
    {
        var product = productRaw.Trim().ToLowerInvariant();
        if (!TryUnixTimestamp(digits, out var when)) return;
        if (!map.TryGetValue(product, out var cur) || when > cur)
            map[product] = when;
    }

    private static bool TryUnixTimestamp(string digits, out DateTimeOffset when)
    {
        when = default;
        if (!long.TryParse(digits, out var unix) || unix <= 0) return false;
        try
        {
            when = unix > 9_999_999_999L
                ? DateTimeOffset.FromUnixTimeMilliseconds(unix)
                : DateTimeOffset.FromUnixTimeSeconds(unix);
            return true;
        }
        catch
        {
            return false;
        }
    }

    private static int LeadingIndent(ReadOnlySpan<char> line)
    {
        var n = 0;
        foreach (var c in line)
        {
            if (c == ' ') n++;
            else if (c == '\t') n += 2;
            else break;
        }
        return n;
    }
}

/// <summary>
/// Last-launched stamp from Epic Games Launcher's GameUserSettings.ini.
/// Lifetime hours still come from Epic's playtime API once a session exists.
/// </summary>
internal static class EpicEglLastPlayed
{
    public static Dictionary<string, DateTimeOffset> LoadAll()
    {
        var map = new Dictionary<string, DateTimeOffset>(StringComparer.OrdinalIgnoreCase);
        // testhost must not inherit this machine's EGL last-played into fixtures.
        var entry = System.Reflection.Assembly.GetEntryAssembly()?.GetName().Name;
        if (entry is not null &&
            entry.Contains("testhost", StringComparison.OrdinalIgnoreCase))
            return map;
        foreach (var path in EpicPlaytime.EglRememberMeIniCandidates())
        {
            try
            {
                if (!File.Exists(path)) continue;
                foreach (var line in File.ReadLines(path))
                {
                    var trimmed = line.Trim();
                    if (!trimmed.StartsWith("LastPlayedGame=", StringComparison.OrdinalIgnoreCase))
                        continue;
                    var value = trimmed["LastPlayedGame=".Length..].Trim().Trim('"');
                    if (!TryParseLastPlayedGame(value, out var app, out var when)) continue;
                    foreach (var key in EpicLastPlayedKeys(value, app))
                    {
                        if (!map.TryGetValue(key, out var cur) || when > cur)
                            map[key] = when;
                    }
                }
            }
            catch (Exception ex)
            {
                AppLog.Debug("Epic EGL last-played parse failed: " + ex.Message);
            }
        }
        return map;
    }

    internal static bool TryParseLastPlayedGame(string? value, out string app, out DateTimeOffset when)
    {
        app = "";
        when = default;
        if (string.IsNullOrWhiteSpace(value)) return false;
        var comma = value.LastIndexOf(',');
        if (comma <= 0 || comma >= value.Length - 1) return false;
        var left = value[..comma].Trim();
        var stamp = value[(comma + 1)..].Trim();
        var colon = left.LastIndexOf(':');
        app = (colon >= 0 ? left[(colon + 1)..] : left).Trim();
        if (string.IsNullOrWhiteSpace(app) || app.Length > 128) return false;
        return DateTimeOffset.TryParse(
            stamp, CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out when);
    }

    internal static IEnumerable<string> EpicLastPlayedKeys(string raw, string app)
    {
        yield return app;
        var comma = raw.LastIndexOf(',');
        var left = comma > 0 ? raw[..comma].Trim() : raw.Trim();
        foreach (var part in left.Split(':', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            if (part.Length > 0 && part.Length <= 128) yield return part;
        }
    }
}

/// <summary>
/// One shared Galaxy snapshot for adapter discovery and playtime enrichment.
/// SQLite is preferred; bounded legacy JSON is a compatibility fallback.
/// </summary>
internal static class GogPlaytime
{
    internal sealed record Snapshot(IReadOnlyDictionary<string, int> Minutes, IReadOnlyDictionary<string, DateTimeOffset> LastPlayed);
    private static readonly object CacheGate = new();
    private static Snapshot? _cached;
    private static string? _cacheKey;
    private static long _cacheUntil;
    internal const int JsonEntryLimit = 2048, JsonDepthLimit = 3, JsonFileLimit = 256;
    internal const long JsonByteLimit = 16 * 1024 * 1024;

    public static Dictionary<string, int> LoadAll() => new(LoadWithPlatformTimes().Gog.Minutes, StringComparer.Ordinal);

    internal static Snapshot LoadSnapshot() => LoadWithPlatformTimes().Gog;

    internal static (Snapshot Gog, IReadOnlyList<GalaxyPlatformTimes.Row> Platform) LoadWithPlatformTimes()
    {
        var databases = GogGalaxySqlite.CandidateDatabasePaths().ToArray();
        var roots = CandidateRoots().ToArray();
        var dbKey = GalaxyPlatformTimes.DatabaseCacheKey(databases);
        var gogKey = dbKey + "|" + string.Join('|', roots);
        var now = Environment.TickCount64;
        lock (CacheGate)
        {
            if (_cached is not null && _cacheKey == gogKey && now < _cacheUntil &&
                GalaxyPlatformTimes.TryGetCached(dbKey, now, out var cachedPlatform))
                return (_cached, cachedPlatform);

            var gogMap = new Dictionary<string, int>(StringComparer.Ordinal);
            var gogLastPlayed = new Dictionary<string, DateTimeOffset>(StringComparer.Ordinal);
            var platformRows = new List<GalaxyPlatformTimes.Row>();
            var sqliteAvailable = false;
            foreach (var path in databases)
            {
                try
                {
                    if (!File.Exists(path)) continue;
                    var combined = GogGalaxySqlite.ReadCombined(path);
                    sqliteAvailable = true;
                    foreach (var row in combined.GogTimes)
                    {
                        if (!gogMap.TryGetValue(row.ProductId, out var current) || row.Minutes > current)
                            gogMap[row.ProductId] = row.Minutes;
                        if (row.LastPlayedUtc is { } last && (!gogLastPlayed.TryGetValue(row.ProductId, out var currentLast) || last > currentLast))
                            gogLastPlayed[row.ProductId] = last;
                    }
                    platformRows.AddRange(combined.PlatformRows);
                }
                catch (Exception ex)
                {
                    AppLog.Debug("Galaxy hours unreadable: " + ex.GetType().Name);
                }
            }

            var gogSnapshot = sqliteAvailable
                ? new Snapshot(gogMap, gogLastPlayed)
                : ReadSnapshot(Array.Empty<string>(), roots);
            _cacheKey = gogKey;
            _cacheUntil = now + 30_000;
            _cached = gogSnapshot;
            GalaxyPlatformTimes.SeedCache(dbKey, now, platformRows);
            return (gogSnapshot, platformRows);
        }
    }

    internal static Snapshot LoadSnapshot(IEnumerable<string> databasePaths, IEnumerable<string> jsonRoots, long now)
    {
        var databases = databasePaths.ToArray();
        var roots = jsonRoots.ToArray();
        static string Stamp(string path)
        {
            try { var file = new FileInfo(path); return file.Exists ? $"{path}:{file.Length}:{file.LastWriteTimeUtc.Ticks}" : path + ":missing"; }
            catch { return path + ":unavailable"; }
        }
        var key = string.Join('|', databases.SelectMany(path => new[] { Stamp(path), Stamp(path + "-wal") }).Concat(roots));
        lock (CacheGate)
        {
            if (_cached is not null && _cacheKey == key && now < _cacheUntil) return _cached;
            var next = ReadSnapshot(databases, roots);
            _cacheKey = key;
            _cacheUntil = now + 30_000;
            return _cached = next;
        }
    }

    internal static Snapshot ReadSnapshot(IEnumerable<string> databases, IEnumerable<string> roots)
    {
        var map = new Dictionary<string, int>(StringComparer.Ordinal);
        var lastPlayed = new Dictionary<string, DateTimeOffset>(StringComparer.Ordinal);
        var sqliteAvailable = false;
        foreach (var path in databases)
        {
            try
            {
                if (!File.Exists(path)) continue;
                var rows = GogGalaxySqlite.ReadGameTimes(path);
                sqliteAvailable = true;
                foreach (var row in rows)
                {
                    if (!map.TryGetValue(row.ProductId, out var current) || row.Minutes > current) map[row.ProductId] = row.Minutes;
                    if (row.LastPlayedUtc is { } last && (!lastPlayed.TryGetValue(row.ProductId, out var currentLast) || last > currentLast))
                        lastPlayed[row.ProductId] = last;
                }
            }
            catch { /* Missing/corrupt/older Galaxy database: bounded compatibility fallback. */ }
        }
        if (sqliteAvailable) return new(map, lastPlayed);
        var files = 0;
        long bytes = 0;
        foreach (var root in roots)
        {
            try
            {
                if (!Directory.Exists(root)) continue;
                foreach (var file in Adapters.BoundedFileTree.EnumerateFiles(root, JsonEntryLimit, JsonDepthLimit))
                {
                    if (!Path.GetExtension(file).Equals(".json", StringComparison.OrdinalIgnoreCase)) continue;
                    if (++files > JsonFileLimit) return new(map, lastPlayed);
                    try
                    {
                        using var stream = File.OpenRead(file);
                        if (stream.Length is < 2 or > 2_000_000) continue;
                        bytes += stream.Length;
                        if (bytes > JsonByteLimit) return new(map, lastPlayed);
                        var buffer = new byte[(int)stream.Length];
                        stream.ReadExactly(buffer);
                        var text = System.Text.Encoding.UTF8.GetString(buffer);
                        if (!text.Contains("timeSpentInGame", StringComparison.OrdinalIgnoreCase) &&
                            !text.Contains("playtime", StringComparison.OrdinalIgnoreCase))
                            continue;
                        TryParseFile(map, text, file);
                    }
                    catch { /* skip */ }
                }
            }
            catch { /* skip root */ }
        }
        return new(map, lastPlayed);
    }

    private static IEnumerable<string> CandidateRoots()
    {
        var local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        var prog = Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData);
        yield return Path.Combine(prog, "GOG.com", "Galaxy", "storage");
        yield return Path.Combine(local, "GOG.com", "Galaxy", "storage");
        yield return Path.Combine(local, "GOG.com", "Galaxy", "webcache");
    }

    private static void TryParseFile(Dictionary<string, int> map, string text, string path)
    {
        using var doc = JsonDocument.Parse(text, new JsonDocumentOptions { MaxDepth = 32 });
        var root = doc.RootElement;
        // Heroic / Galaxy shapes: { "productId": "123", "playtime": 3600 } (seconds)
        // or nested timeSpentInGame in seconds.
        var id = GuessProductId(root, path);
        var seconds = ReadSeconds(root);
        if (id is null || seconds is null or <= 0) return;
        var mins = (int)Math.Clamp(seconds.Value / 60, 1, int.MaxValue);
        if (!map.TryGetValue(id, out var cur) || mins > cur)
            map[id] = mins;
    }

    private static string? GuessProductId(JsonElement root, string path)
    {
        foreach (var key in new[] { "productId", "product_id", "gameId", "game_id", "id" })
        {
            if (root.TryGetProperty(key, out var el))
            {
                var s = el.ValueKind == JsonValueKind.Number
                    ? el.GetRawText()
                    : el.GetString();
                if (!string.IsNullOrWhiteSpace(s) && s.All(char.IsDigit))
                    return s;
            }
        }
        var name = Path.GetFileNameWithoutExtension(path);
        return name.All(char.IsDigit) ? name : null;
    }

    private static long? ReadSeconds(JsonElement root)
    {
        foreach (var key in new[] { "timeSpentInGame", "playtime", "playTime", "totalPlayTime" })
        {
            if (!root.TryGetProperty(key, out var el)) continue;
            if (el.ValueKind == JsonValueKind.Number && el.TryGetInt64(out var n) && n > 0)
                return n;
            if (el.ValueKind == JsonValueKind.String &&
                long.TryParse(el.GetString(), out n) && n > 0)
                return n;
        }
        return null;
    }
}
