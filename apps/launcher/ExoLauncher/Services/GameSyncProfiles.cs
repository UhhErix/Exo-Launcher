using System.Text.Json;
using ExoLauncher.Helpers;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

internal static class GameSyncProfiles
{
    internal const string Valorant = "riot:valorant";

    internal sealed record Entry(string Title, string Exe, string? Profile, Dictionary<uint, uint?> Before, Dictionary<uint, uint> Set);

    private static readonly Lock Gate = new();
    private static readonly AsyncLocal<string?> ForcedPath = new();

    internal static string StatePath
    {
        get => ForcedPath.Value ?? Path.Combine(PathHelper.AppDataDir, "gpu-sync-games.json");
        set => ForcedPath.Value = value;
    }

    internal static double TopRefresh(GpuProfile.Screen screen) =>
        screen.GdiName is { } gdi && DisplayOutput.RefreshRates(gdi).Rates is { Length: > 0 } rates ? rates[^1] : screen.RefreshHz;

    internal static IReadOnlyDictionary<string, Entry> Entries()
    {
        lock (Gate) return Load() ?? [];
    }

    internal static bool MayWrite(GameEntry game, AntiCheatCheck.Answer antiCheat) =>
        game.Installed && !string.IsNullOrEmpty(game.Path)
        && (game.Id.Equals(Valorant, StringComparison.OrdinalIgnoreCase)
            || !AntiCheatCheck.IsRiot(game) && !antiCheat.Names.Contains(DlssSwapService.RiotVanguard));

    internal static string? Program(GameEntry game)
    {
        if (string.IsNullOrEmpty(game.Path)) return null;
        try
        {
            var exe = game.Id.Equals(Valorant, StringComparison.OrdinalIgnoreCase)
                ? Path.Combine(game.Path, "live", "ShooterGame", "Binaries", "Win64", "VALORANT-Win64-Shipping.exe")
                : GameSettings.ProgramOf(game) ?? GameHdr.MainProgram(game.Path);
            return exe is not null && File.Exists(exe) ? exe : null;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException)
        {
            AppLog.Warn($"Game sync: {game.Title}'s program couldn't be found: {ex.GetType().Name}");
            return null;
        }
    }

    internal static void Apply(IEnumerable<GameEntry> games, bool vrr, double refresh, bool onlyNew = false, Func<GameEntry, AntiCheatCheck.Answer>? antiCheat = null, Func<string, bool>? running = null)
    {
        if (!vrr || !NvidiaProfiles.GameProfilesUsable) return;
        antiCheat ??= AntiCheatCheck.Cached;
        foreach (var game in games.Where(game => game.Installed && !string.IsNullOrEmpty(game.Path)).ToList())
        {
            if (running?.Invoke(game.Id) == true) continue;
            var answer = antiCheat(game);
            var facts = SyncPolicy.FactsFor(game, answer, hasProfile: false);
            var syncClass = SyncPolicy.Decide(facts);
            if (syncClass != SyncClass.Uncapped || !MayWrite(game, answer)) continue;
            if (answer.Kind == AntiCheatCheck.Kind.Unknown && !UncappedGames.Lists(facts.GameId, facts.Title, facts.SteamTags)) continue;
            lock (Gate) Write(game, SyncPolicy.NvidiaValues(syncClass, vrr, refresh), onlyNew);
        }
    }

    private static void Write(GameEntry game, IReadOnlyList<GameSettings.NvidiaValue> values, bool onlyNew)
    {
        if (Load() is not { } all) return;
        all.TryGetValue(game.Id, out var earlier);
        if (onlyNew && earlier is not null) return;
        if (Program(game) is not { } exe) return;
        var program = Of(exe, game.Title);
        var wanted = values.Where(value => value.Value is not null && SyncPolicy.NvidiaIds.Contains(value.Id)).ToDictionary(value => value.Id, value => value.Value!.Value);
        var held = NvidiaProfiles.ForGameLive(program, [.. wanted.Keys]);
        if (!held.Ok)
        {
            AppLog.Warn($"Game sync: {game.Title}'s NVIDIA profile couldn't be read: {held.Message}");
            return;
        }
        var kept = earlier is not null && earlier.Exe.Equals(exe, StringComparison.OrdinalIgnoreCase) ? earlier : null;
        var before = GpuProfile.MergeBackup(kept?.Before, held.After, wanted.Keys);
        var set = new Dictionary<uint, uint>(kept?.Set ?? []);
        foreach (var (id, value) in wanted) set[id] = value;
        all[game.Id] = new Entry(game.Title, exe, held.Profile, before, set);
        if (!Save(all)) return;
        var written = NvidiaProfiles.ForGameLive(program, [.. wanted.Keys], wanted.ToDictionary(item => item.Key, item => (uint?)item.Value));
        if (!written.Ok)
        {
            if (earlier is null) all.Remove(game.Id); else all[game.Id] = earlier;
            Save(all);
            AppLog.Warn($"Game sync: the driver refused {game.Title}'s uncapped profile: {written.Message}");
            return;
        }
        foreach (var id in written.Skipped ?? [])
        {
            set.Remove(id);
            before.Remove(id);
        }
        if (set.Count == 0) all.Remove(game.Id);
        else all[game.Id] = new Entry(game.Title, exe, written.Profile, before, set);
        Save(all);
        AppLog.Info($"Game sync: {game.Title} is uncapped: driver V-Sync off and no frame cap in its own profile.");
    }

    internal static void Restore()
    {
        if (!NvidiaProfiles.GameProfilesUsable) return;
        lock (Gate)
        {
            if (Load() is not { Count: > 0 } all) return;
            foreach (var (gameId, entry) in all.ToList())
            {
                var program = Of(entry.Exe, entry.Title);
                var held = NvidiaProfiles.ForGameLive(program, [.. entry.Set.Keys]);
                if (!held.Ok)
                {
                    AppLog.Warn($"Game sync: {entry.Title}'s NVIDIA profile couldn't be put back yet: {held.Message}");
                    continue;
                }
                var writes = new Dictionary<uint, uint?>();
                foreach (var (id, value) in entry.Set)
                {
                    var before = entry.Before.GetValueOrDefault(id);
                    if (GameSettings.HandOverNvidiaBefore(entry.Exe, id, value, before)) continue;
                    if (held.After.GetValueOrDefault(id) == value) writes[id] = before;
                }
                if (writes.Count > 0 && NvidiaProfiles.ForGameLive(program, [.. writes.Keys], writes) is { Ok: false } refused)
                {
                    AppLog.Warn($"Game sync: the driver didn't take back {entry.Title}'s values: {refused.Message}");
                    continue;
                }
                all.Remove(gameId);
                AppLog.Info($"Game sync: {entry.Title}'s NVIDIA profile put back ({writes.Count} of {entry.Set.Count} settings; the rest were changed since or belong to its Optimize).");
            }
            Save(all);
        }
    }

    private static NvidiaProfiles.GameProgram Of(string exe, string title) => new(exe, title, "", (_, _) => true);

    private static Dictionary<string, Entry>? Load()
    {
        try
        {
            return File.Exists(StatePath)
                ? new(JsonSerializer.Deserialize<Dictionary<string, Entry>>(File.ReadAllText(StatePath)) ?? [], StringComparer.OrdinalIgnoreCase)
                : new(StringComparer.OrdinalIgnoreCase);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException)
        {
            AppLog.Warn("Game sync record unreadable, so nothing is changed: " + ex.GetType().Name);
            return null;
        }
    }

    private static bool Save(Dictionary<string, Entry> all)
    {
        try
        {
            if (all.Count == 0)
            {
                if (File.Exists(StatePath)) DeletionGate.DeleteFile(StatePath);
                return true;
            }
            Directory.CreateDirectory(Path.GetDirectoryName(StatePath)!);
            AtomicFile.WriteAllText(StatePath, JsonSerializer.Serialize(all));
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn("Game sync record not saved: " + ex.GetType().Name);
            return false;
        }
    }
}
