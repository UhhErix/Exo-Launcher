using System.Text;
using ExoLauncher.Helpers;
using Microsoft.Data.Sqlite;

namespace ExoLauncher.Services;

internal static partial class GameGraphicsFeatures
{
    private const string WuWaOldRate = "3", WuWaOldLimit = "120.000000";

    internal static bool RetireWutheringWavesCap(string? stateRoot = null, Func<string, bool>? running = null)
    {
        var root = stateRoot ?? DefaultStateRoot;
        var clean = true;
        lock (Gate)
        {
            var state = LoadState(root);
            var dirty = false;
            foreach (var (gameId, record) in state.Games)
            {
                if (record.FrameCapRetired || !record.EnabledFeatures.Contains(FeatureHiddenSettings)) continue;
                var database = record.FileBackups.Values.FirstOrDefault(entry => Path.GetFileName(entry.OriginalPath).Equals("LocalStorage.db", StringComparison.OrdinalIgnoreCase));
                if (database is null) continue;
                if (running?.Invoke(gameId) == true)
                {
                    clean = false;
                    continue;
                }
                var settings = record.FileBackups.Values.FirstOrDefault(entry => Path.GetFileName(entry.OriginalPath).Equals("GameUserSettings.ini", StringComparison.OrdinalIgnoreCase));
                try
                {
                    RestoreWuWaRate(BackupsDir(root), database);
                    if (settings is not null) RestoreWuWaLimit(BackupsDir(root), settings);
                }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or SqliteException)
                {
                    clean = false;
                    AppLog.Warn($"Graphics features: the old 120 fps lines of {gameId} stay for now: {ex.GetType().Name}");
                    continue;
                }
                record.FrameCapRetired = true;
                dirty = true;
            }
            if (dirty) SaveState(root, state);
        }
        return clean;
    }

    private static void RestoreWuWaRate(string backups, FileBackupRecord entry)
    {
        if (!entry.ExistedBefore) return;
        if (!File.Exists(entry.OriginalPath)) throw new FileNotFoundException("The game's settings database is gone.");
        var original = Path.Combine(backups, entry.BackupRelativePath);
        if (!File.Exists(original)) return;
        var held = ReadWuWaRow(entry.OriginalPath, "CustomFrameRate");
        var was = ReadWuWaRow(original, "CustomFrameRate");
        if (held != WuWaOldRate || was == WuWaOldRate)
        {
            AppLog.Info($"Graphics features: Wuthering Waves' frame rate choice is not Exo's old one, left at {held ?? "unset"}.");
            return;
        }
        if (was is null) DeleteWuWaRow(entry.OriginalPath, "CustomFrameRate");
        else WriteWuWaLocalStorage(entry.OriginalPath, new Dictionary<string, string> { ["CustomFrameRate"] = was });
        AppLog.Info($"Graphics features: Wuthering Waves' frame rate choice back to {was ?? "unset"}.");
    }

    private static void RestoreWuWaLimit(string backups, FileBackupRecord entry)
    {
        if (!entry.ExistedBefore) return;
        if (!File.Exists(entry.OriginalPath)) throw new FileNotFoundException("The game's settings file is gone.");
        var original = Path.Combine(backups, entry.BackupRelativePath);
        if (!File.Exists(original)) return;
        var held = IniValue(entry.OriginalPath, "FrameRateLimit");
        var was = IniValue(original, "FrameRateLimit");
        if (held != WuWaOldLimit || was is null || was == WuWaOldLimit)
        {
            AppLog.Info($"Graphics features: Wuthering Waves' frame rate limit is not Exo's old one, left at {held ?? "unset"}.");
            return;
        }
        PatchIniKeysInPlace(entry.OriginalPath, new Dictionary<string, string> { ["FrameRateLimit"] = was });
        AppLog.Info($"Graphics features: Wuthering Waves' frame rate limit back to {was}.");
    }

    private static string? IniValue(string path, string key) =>
        DecodeText(File.ReadAllBytes(path)).Lines.Select(line => line.Split('=', 2))
            .FirstOrDefault(parts => parts.Length == 2 && parts[0].Trim() == key)?[1];

    private static string? ReadWuWaRow(string path, string key)
    {
        using var connection = OpenWuWa(path, SqliteOpenMode.ReadOnly);
        using var command = connection.CreateCommand();
        command.CommandText = "SELECT value FROM LocalStorage WHERE key = $key LIMIT 1";
        command.Parameters.AddWithValue("$key", key);
        return command.ExecuteScalar()?.ToString();
    }

    private static void DeleteWuWaRow(string path, string key)
    {
        using var connection = OpenWuWa(path, SqliteOpenMode.ReadWrite);
        using var command = connection.CreateCommand();
        command.CommandText = "DELETE FROM LocalStorage WHERE key = $key";
        command.Parameters.AddWithValue("$key", key);
        command.ExecuteNonQuery();
    }

    private static SqliteConnection OpenWuWa(string path, SqliteOpenMode mode)
    {
        var connection = new SqliteConnection(new SqliteConnectionStringBuilder { DataSource = path, Mode = mode, Pooling = false }.ToString());
        connection.Open();
        return connection;
    }

    internal static bool RetireUltraOverrides(string? stateRoot = null)
    {
        var root = stateRoot ?? DefaultStateRoot;
        var clean = true;
        lock (Gate)
        {
            var state = LoadState(root);
            var dirty = false;
            foreach (var (gameId, record) in state.Games.ToList())
            {
                var ultra = record.NvidiaSet.TryGetValue(GraphicsCatalog.LowLatencyState, out var mode) && mode == 2
                    || record.NvidiaSet.TryGetValue(GraphicsCatalog.UltraLowLatency, out var on) && on == 1;
                if (!ultra) continue;
                var ids = new[] { GraphicsCatalog.LowLatencyState, GraphicsCatalog.UltraLowLatency, GraphicsCatalog.PreRenderedFrames }
                    .Where(record.NvidiaSet.ContainsKey).ToList();
                if (!string.IsNullOrEmpty(record.NvidiaProgramExe))
                {
                    if (!NvidiaProfiles.GameProfilesUsable)
                    {
                        clean = false;
                        continue;
                    }
                    var program = MakeGameProgram(record.NvidiaProgramExe, record.NvidiaTitle ?? Path.GetFileNameWithoutExtension(record.NvidiaProgramExe));
                    var held = NvidiaProfiles.ForGameLive(program, ids);
                    var writes = held.Ok
                        ? ids.Where(id => held.After.GetValueOrDefault(id) == record.NvidiaSet[id])
                            .ToDictionary(id => id, id => record.NvidiaBefore.GetValueOrDefault(id))
                        : null;
                    var result = writes is { Count: > 0 } ? NvidiaProfiles.ForGameLive(program, [.. writes.Keys], writes) : held;
                    if (!result.Ok)
                    {
                        clean = false;
                        AppLog.Warn($"Graphics features: Ultra low latency stays in {gameId}'s profile for now: {result.Message}");
                        continue;
                    }
                    AppLog.Info($"Graphics features: Ultra low latency taken out of {record.NvidiaTitle ?? gameId}'s NVIDIA profile ({writes!.Count} of {ids.Count} settings; the rest were changed since).");
                }
                foreach (var id in ids)
                {
                    record.NvidiaSet.Remove(id);
                    record.NvidiaBefore.Remove(id);
                }
                if (record.FileBackups.Count == 0) record.EnabledFeatures.Remove(FeatureReflex);
                if (record.EnabledFeatures.Count == 0 && record.FileBackups.Count == 0 && record.NvidiaSet.Count == 0) state.Games.Remove(gameId);
                dirty = true;
            }
            if (dirty) SaveState(root, state);
        }
        return clean;
    }
}
