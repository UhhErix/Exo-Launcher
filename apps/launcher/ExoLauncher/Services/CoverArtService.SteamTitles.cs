using System.Text.Json;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

public static partial class CoverArtService
{
    internal sealed class SteamTitleMap(string? path = null)
    {
        private readonly record struct Mapping(string Value, string? Title = null);
        private readonly ArtworkCache<Mapping> _entries = new();
        private readonly Lock _gate = new();
        private readonly Lock _writer = new();
        private bool _loaded;
        private bool _changed;
        private string FilePath => path ?? Path.Combine(CacheRoot, "title-steam-map.json");

        private void Load()
        {
            if (_loaded) return;
            try
            {
                using var input = File.OpenRead(FilePath);
                using var doc = JsonDocument.Parse(input);
                var saved = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
                foreach (var property in doc.RootElement.EnumerateObject())
                {
                    if (property.Value.ValueKind == JsonValueKind.String && property.Value.GetString() is { Length: > 0 } text)
                        saved[property.Name] = text;
                }

                foreach (var (key, value) in saved)
                {
                    if (key.StartsWith(GameTitleBindingPrefix, StringComparison.OrdinalIgnoreCase)) continue;
                    if (key.StartsWith('!'))
                    {
                        if (IsActiveNegativeCache(value)) _entries.TryAdd(key, new(value));
                    }
                    else if (IsUsableAppId(value))
                        _entries.TryAdd(key, new(value, saved.GetValueOrDefault(GameTitleBindingKey(key))));
                }
            }
            catch (Exception ex) when (ex is FileNotFoundException or DirectoryNotFoundException) { }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
                AppLog.Debug("Steam title map temporarily unavailable: " + ex.GetType().Name);
                return;
            }
            catch (Exception ex) when (ex is JsonException or InvalidOperationException)
            {
                AppLog.Debug("Steam title map unreadable: " + ex.GetType().Name);
            }
            foreach (var (key, id) in SeedTitleSteamIds)
                if (IsUsableAppId(id)) _entries.Set(key, new(id));
            _loaded = true;
        }

        private void Set(string key, Mapping entry)
        {
            if (_entries.TryGetValue(key, out var previous) && previous == entry) return;
            _entries.Set(key, entry);
            _changed = true;
        }

        internal string? Find(GameEntry game, string[] keys)
        {
            lock (_gate)
            {
                Load();
                var hasId = _entries.TryGetValue(game.Id, out var existing) && IsUsableAppId(existing.Value);
                foreach (var key in keys)
                {
                    if (!SeedTitleSteamIds.TryGetValue(key, out var seed) || !IsUsableAppId(seed)) continue;
                    if (hasId && existing.Value != seed) InvalidateSlugPortrait(game.Id);
                    Set(game.Id, new(seed, NormalizedTitleBinding(game.Title)));
                    Set(key, new(seed));
                    return seed;
                }

                if (hasId)
                {
                    var expected = NormalizedTitleBinding(game.Title);
                    if (expected.Length > 0)
                    {
                        if (existing.Title == expected) return existing.Value;
                        if (existing.Title is null && Confirmed(keys, existing.Value))
                        {
                            Set(game.Id, new(existing.Value, expected));
                            return existing.Value;
                        }
                    }
                    _entries.Remove(game.Id);
                    _changed = true;
                    InvalidateSlugPortrait(game.Id);
                }

                foreach (var key in keys)
                {
                    if (!_entries.TryGetValue(key, out var byTitle) || !IsUsableAppId(byTitle.Value)) continue;
                    Set(game.Id, new(byTitle.Value, NormalizedTitleBinding(game.Title)));
                    return byTitle.Value;
                }
                return null;
            }
        }

        private bool Confirmed(string[] keys, string id)
        {
            foreach (var key in keys)
                if (_entries.TryGetValue(key, out var byTitle) && byTitle.Value == id) return true;
            return false;
        }

        internal void Bind(GameEntry game, string id, string[]? keys = null)
        {
            lock (_gate)
            {
                Load();
                Set(game.Id, new(id, NormalizedTitleBinding(game.Title)));
                if (keys is null) return;
                foreach (var key in keys) Set(key, new(id));
            }
        }

        internal void RememberMiss(string key, DateTimeOffset now)
        {
            lock (_gate)
            {
                Load();
                Set("!" + key, new("0:" + now.ToUnixTimeSeconds()));
            }
        }

        internal bool Suppressed(string[] keys, DateTimeOffset now)
        {
            lock (_gate)
            {
                Load();
                foreach (var key in keys)
                    if (_entries.TryGetValue("!" + key, out var miss) && IsActiveNegativeCache(miss.Value, now)) return true;
                return false;
            }
        }

        internal void ForgetMiss(string[] keys)
        {
            lock (_gate)
            {
                Load();
                foreach (var key in keys) _changed |= _entries.Remove("!" + key);
            }
        }

        internal void Save()
        {
            lock (_writer)
            {
                Dictionary<string, string> snapshot;
                lock (_gate)
                {
                    if (!_changed) return;
                    Load();
                    if (!_loaded) return;
                    snapshot = new(_entries.Count, StringComparer.OrdinalIgnoreCase);
                    foreach (var (key, entry) in _entries.Entries)
                    {
                        if (key.StartsWith('!') && !IsActiveNegativeCache(entry.Value)) continue;
                        snapshot[key] = entry.Value;
                        if (entry.Title is { Length: > 0 }) snapshot[GameTitleBindingKey(key)] = entry.Title;
                    }
                    _changed = false;
                }
                try { AtomicFile.WriteJson(FilePath, snapshot); }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException)
                {
                    lock (_gate) _changed = true;
                    AppLog.Debug("Steam title map not saved: " + ex.GetType().Name);
                }
            }
        }
    }
}
