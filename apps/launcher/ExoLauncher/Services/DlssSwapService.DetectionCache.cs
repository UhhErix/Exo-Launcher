using System.Text.Json;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

public sealed partial class DlssSwapService
{
    internal sealed class DetectionStatusCache
    {
        private const int SchemaVersion = 7;
        private const long MaximumCacheBytes = 4L * 1024 * 1024;
        private const int MaximumFilesPerGame = 64;
        private readonly string _path;
        private readonly string _appVersion;
        private readonly int _maximumEntries;
        private readonly Func<DateTime> _utcNow;
        private readonly object _gate = new();
        private Dictionary<string, CachedGame> _entries = new(StringComparer.OrdinalIgnoreCase);
        private bool _loaded;

        internal void Clear()
        {
            lock (_gate)
            {
                DeletionGate.DeleteFile(_path);
                _entries.Clear();
                _loaded = true;
            }
        }

        private sealed class CacheEnvelope
        {
            public CacheEnvelope() { }
            public int Schema { get; set; }
            public string AppVersion { get; set; } = string.Empty;
            public List<CachedGame> Entries { get; set; } = [];
        }

        private sealed class CachedGame
        {
            public CachedGame() { }
            public string Key { get; set; } = string.Empty;
            public string Root { get; set; } = string.Empty;
            public long RootLastWriteUtcTicks { get; set; }
            public long UpdatedUtcTicks { get; set; }
            public string? AntiCheat { get; set; }
            public List<CachedDll> Files { get; set; } = [];
        }

        private sealed class CachedDll
        {
            public CachedDll() { }
            public string RelativePath { get; set; } = string.Empty;
            public string FullPath { get; set; } = string.Empty;
            public string FileName { get; set; } = string.Empty;
            public string Kind { get; set; } = string.Empty;
            public long Length { get; set; }
            public long LastWriteUtcTicks { get; set; }
            public string Sidecars { get; set; } = string.Empty;
            public string? CurrentVersion { get; set; }
            public string? SignedBy { get; set; }
            public bool VendorSigned { get; set; }
            public string? SkipReason { get; set; }
            public string Origin { get; set; } = "shipped";
            public string? OriginalVersion { get; set; }
            public string? OriginalState { get; set; }
            public string? MatchedRelease { get; set; }
        }

        internal DetectionStatusCache(
            string path,
            string appVersion,
            int maximumEntries = 256,
            Func<DateTime>? utcNow = null)
        {
            _path = Path.GetFullPath(path);
            _appVersion = appVersion;
            _maximumEntries = Math.Clamp(maximumEntries, 1, 1024);
            _utcNow = utcNow ?? (() => DateTime.UtcNow);
        }

        internal HashSet<string> FileNames()
        {
            lock (_gate)
            {
                EnsureLoaded();
                return _entries.Values.SelectMany(entry => entry.Files).Select(file => file.FileName.ToLowerInvariant()).ToHashSet();
            }
        }

        internal ScanResult? TryGet(GameEntry game, out bool stale)
        {
            stale = false;
            var root = ResolveInstallRoot(game.Path);
            if (root is null) return null;
            var key = GameCacheKey(game);
            lock (_gate)
            {
                EnsureLoaded();
                if (!_entries.TryGetValue(key, out var entry)) return null;
                if (!EntryMatches(entry, root))
                {
                    _entries.Remove(key);
                    TryWriteDisk();
                    return null;
                }
                stale = _utcNow().Ticks - entry.UpdatedUtcTicks > TimeSpan.FromMinutes(5).Ticks;
                return new ScanResult(entry.Files.Select(file => new DetectedDll(
                    file.FullPath,
                    file.RelativePath,
                    file.FileName,
                    file.Kind,
                    file.CurrentVersion,
                    file.SignedBy,
                    file.VendorSigned,
                    file.SkipReason,
                    file.Origin,
                    file.OriginalVersion,
                    file.OriginalState,
                    file.MatchedRelease)).ToList(), entry.AntiCheat);
            }
        }

        internal void Store(GameEntry game, ScanResult scan)
        {
            var root = ResolveInstallRoot(game.Path);
            if (root is null || scan.Files.Count > MaximumFilesPerGame) return;
            CachedGame snapshot;
            try
            {
                snapshot = BuildEntry(game, root, scan, _utcNow());
            }
            catch
            {
                return;
            }

            lock (_gate)
            {
                EnsureLoaded();
                if (_entries.TryGetValue(snapshot.Key, out var existing) && SameFingerprint(existing, snapshot))
                {
                    existing.UpdatedUtcTicks = snapshot.UpdatedUtcTicks;
                    return;
                }
                _entries[snapshot.Key] = snapshot;
                foreach (var old in _entries.Values
                             .OrderByDescending(entry => entry.UpdatedUtcTicks)
                             .Skip(_maximumEntries)
                             .ToList())
                    _entries.Remove(old.Key);
                TryWriteDisk();
            }
        }

        private static string GameCacheKey(GameEntry game) =>
            game.Store.ToString().ToLowerInvariant() + "|" + game.Id.Trim();

        private static string SidecarFingerprint(string full)
        {
            static string One(string path)
            {
                var info = new FileInfo(path);
                return info.Exists ? info.Length + ":" + info.LastWriteTimeUtc.Ticks : "-";
            }
            return string.Join('|',
                One(full + SwapperBackupSuffix),
                One(full + BackupSuffix),
                One(full + WrittenSuffix),
                One(full + StaleSuffix));
        }

        private static CachedGame BuildEntry(GameEntry game, string root, ScanResult scan, DateTime now)
        {
            var fullRoot = Path.TrimEndingDirectorySeparator(Path.GetFullPath(root));
            var files = new List<CachedDll>(scan.Files.Count);
            foreach (var item in scan.Files)
            {
                var full = Path.GetFullPath(item.Path);
                if (!IsSafeGamePath(fullRoot, full) ||
                    !IsDestName(item.FileName) ||
                    !string.Equals(Path.GetFileName(full), item.FileName, StringComparison.OrdinalIgnoreCase))
                    throw new InvalidDataException("Detected DLL escaped its game root.");
                var info = new FileInfo(full);
                if (!info.Exists) throw new FileNotFoundException("Detected DLL disappeared.", full);
                files.Add(new CachedDll
                {
                    RelativePath = Path.GetRelativePath(fullRoot, full),
                    FullPath = full,
                    FileName = item.FileName,
                    Kind = item.Kind,
                    Length = info.Length,
                    LastWriteUtcTicks = info.LastWriteTimeUtc.Ticks,
                    Sidecars = SidecarFingerprint(full),
                    CurrentVersion = item.CurrentVersion,
                    SignedBy = item.SignedBy,
                    VendorSigned = item.VendorSigned,
                    SkipReason = item.SkipReason,
                    Origin = item.Origin,
                    OriginalVersion = item.OriginalVersion,
                    OriginalState = item.OriginalState,
                    MatchedRelease = item.MatchedRelease,
                });
            }

            return new CachedGame
            {
                Key = GameCacheKey(game),
                Root = fullRoot,
                RootLastWriteUtcTicks = Directory.GetLastWriteTimeUtc(fullRoot).Ticks,
                UpdatedUtcTicks = now.Ticks,
                AntiCheat = scan.AntiCheat,
                Files = files,
            };
        }

        private static bool EntryMatches(CachedGame entry, string currentRoot)
        {
            try
            {
                var fullRoot = Path.TrimEndingDirectorySeparator(Path.GetFullPath(currentRoot));
                if (!string.Equals(entry.Root, fullRoot, StringComparison.OrdinalIgnoreCase) || !Directory.Exists(fullRoot))
                    return false;
                if (Directory.GetLastWriteTimeUtc(fullRoot).Ticks != entry.RootLastWriteUtcTicks)
                    return false;
                if (entry.Files.Count > MaximumFilesPerGame)
                    return false;
                foreach (var file in entry.Files)
                {
                    if (string.IsNullOrWhiteSpace(file.RelativePath) ||
                        !IsDestName(file.FileName) ||
                        !IsSafeGamePath(fullRoot, file.FullPath))
                        return false;
                    var expectedFull = Path.GetFullPath(Path.Combine(fullRoot, file.RelativePath));
                    if (!string.Equals(expectedFull, file.FullPath, StringComparison.OrdinalIgnoreCase))
                        return false;
                    var info = new FileInfo(file.FullPath);
                    if (!info.Exists || info.Length != file.Length || info.LastWriteTimeUtc.Ticks != file.LastWriteUtcTicks)
                        return false;
                    if (!string.Equals(SidecarFingerprint(file.FullPath), file.Sidecars, StringComparison.Ordinal))
                        return false;
                }
                return true;
            }
            catch
            {
                return false;
            }
        }

        private static bool SameFingerprint(CachedGame left, CachedGame right)
        {
            if (!string.Equals(left.Root, right.Root, StringComparison.OrdinalIgnoreCase) ||
                left.RootLastWriteUtcTicks != right.RootLastWriteUtcTicks ||
                !string.Equals(left.AntiCheat, right.AntiCheat, StringComparison.Ordinal) ||
                left.Files.Count != right.Files.Count)
                return false;
            for (var i = 0; i < left.Files.Count; i++)
            {
                var a = left.Files[i];
                var b = right.Files[i];
                if (!string.Equals(a.FullPath, b.FullPath, StringComparison.OrdinalIgnoreCase) ||
                    a.Length != b.Length ||
                    a.LastWriteUtcTicks != b.LastWriteUtcTicks ||
                    !string.Equals(a.Sidecars, b.Sidecars, StringComparison.Ordinal) ||
                    !string.Equals(a.CurrentVersion, b.CurrentVersion, StringComparison.Ordinal) ||
                    !string.Equals(a.SignedBy, b.SignedBy, StringComparison.Ordinal) ||
                    a.VendorSigned != b.VendorSigned ||
                    !string.Equals(a.Origin, b.Origin, StringComparison.Ordinal) ||
                    !string.Equals(a.MatchedRelease, b.MatchedRelease, StringComparison.Ordinal))
                    return false;
            }
            return true;
        }

        private void EnsureLoaded()
        {
            if (_loaded) return;
            _loaded = true;
            try
            {
                if (!File.Exists(_path)) return;
                var info = new FileInfo(_path);
                if (info.Length <= 0 || info.Length > MaximumCacheBytes) return;
                var envelope = JsonSerializer.Deserialize<CacheEnvelope>(File.ReadAllText(_path));
                if (envelope is null || envelope.Schema != SchemaVersion ||
                    !string.Equals(envelope.AppVersion, _appVersion, StringComparison.Ordinal))
                    return;
                foreach (var entry in envelope.Entries.Take(_maximumEntries))
                {
                    if (!string.IsNullOrWhiteSpace(entry.Key) && !string.IsNullOrWhiteSpace(entry.Root))
                        _entries[entry.Key] = entry;
                }
            }
            catch (Exception ex)
            {
                AppLog.Debug("Upscaler status cache ignored: " + ex.Message);
                _entries.Clear();
            }
        }

        private void WriteDisk()
        {
            var envelope = new CacheEnvelope
            {
                Schema = SchemaVersion,
                AppVersion = _appVersion,
                Entries = _entries.Values.OrderByDescending(e => e.UpdatedUtcTicks).Take(_maximumEntries).ToList(),
            };
            var dir = Path.GetDirectoryName(_path);
            if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
            AtomicFile.WriteAllText(_path, JsonSerializer.Serialize(envelope));
        }

        private void TryWriteDisk()
        {
            try { WriteDisk(); }
            catch (Exception ex) { AppLog.Debug("Upscaler status cache write skipped: " + ex.Message); }
        }
    }
}