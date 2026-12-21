using System.Buffers;
using System.Buffers.Binary;
using System.Collections.Concurrent;
using System.Diagnostics;
using System.Globalization;
using System.Text;

namespace ExoLauncher.Services;

internal sealed record CaptureItem(
    string Id,
    string Kind,
    string Game,
    string Name,
    double? DurationMs,
    string SavedAt,
    long SizeBytes,
    string? Thumb,
    string RelPath = "");

internal sealed class CaptureLibrary : IDisposable
{
    private readonly Func<string> _folder;
    private readonly string _thumbsDir;
    private readonly Func<string, bool> _recycle;
    private readonly Func<bool> _gameRunning;
    private readonly Func<string, string, CancellationToken, Task<bool>>? _makeThumb;
    private readonly Action<ProcessStartInfo> _start;
    private readonly Action<string> _deleteFile;
    private readonly Action<string>? _onChanged;

    public CaptureLibrary(
        Func<string> folder,
        string thumbsDir,
        Func<string, bool> recycle,
        Func<bool> gameRunning,
        Func<string, string, CancellationToken, Task<bool>>? makeThumb,
        Action<ProcessStartInfo> start,
        Action<string> deleteFile,
        Action<string>? onChanged = null)
    {
        _folder = folder;
        _thumbsDir = thumbsDir;
        _recycle = recycle;
        _gameRunning = gameRunning;
        _makeThumb = makeThumb;
        _start = start;
        _deleteFile = deleteFile;
        _onChanged = onChanged;
        SweepAbandonedStages();
    }

    internal const int DefaultPage = 60;
    internal const int MaxPage = 200;
    internal const int ThumbWidth = 1280;
    internal const int MaxPngBytes = 64 * 1024 * 1024;
    internal const int MaxPngDimension = 16_384;
    internal const long MaxPngPixels = 64_000_000;
    internal const int MaxSingleRawBytes = 512 * 1024;
    internal const int MaxChunkRawBytes = 512 * 1024;
    internal const int MaxChunks = 200;
    internal const int MaxSingleBase64Chars = ((MaxSingleRawBytes + 2) / 3) * 4;
    internal const int MaxChunkBase64Chars = ((MaxChunkRawBytes + 2) / 3) * 4;
    private const int MaxThumbFailures = 2;
    private const int MaxActiveStages = 8;
    private static readonly TimeSpan StageLifetime = TimeSpan.FromMinutes(30);

    private static readonly string[] Listed = [".mp4", ".png"];
    private static readonly byte[] PngSignature = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    private static readonly HashSet<string> ReservedDeviceNames = new(StringComparer.OrdinalIgnoreCase)
    {
        "CON", "PRN", "AUX", "NUL",
        "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
        "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    };
    private static readonly uint[] CrcTable = BuildCrcTable();

    private sealed class EditStage(string filePath, int totalChunks, DateTime createdUtc)
    {
        public string FilePath { get; } = filePath;
        public int TotalChunks { get; } = totalChunks;
        public DateTime CreatedUtc { get; } = createdUtc;
        public int NextIndex { get; set; }
        public long BytesWritten { get; set; }
    }

    private readonly ConcurrentDictionary<string, (long Stamp, double? Ms)> _durations = new(StringComparer.OrdinalIgnoreCase);
    private readonly ConcurrentDictionary<string, int> _thumbFailures = new(StringComparer.Ordinal);
    private readonly Dictionary<string, EditStage> _stages = new(StringComparer.Ordinal);
    private readonly Lock _gate = new();
    private readonly Lock _saveGate = new();
    private readonly Lock _stageGate = new();
    private readonly CancellationTokenSource _lifetime = new();
    private List<string> _wanted = [];
    private bool _pumping;

    internal string ThumbsDir => _thumbsDir;

    internal string StageDir => Path.Combine(Path.GetDirectoryName(Path.GetFullPath(_thumbsDir)) ?? Path.GetTempPath(), "edit-stage");

    private string Root => Path.TrimEndingDirectorySeparator(Path.GetFullPath(_folder()));

    internal static string IdOf(string fullPath)
    {
        var hash = 14695981039346656037UL;
        foreach (var b in Encoding.UTF8.GetBytes(fullPath))
        {
            hash ^= b;
            hash *= 1099511628211UL;
        }
        return hash.ToString("x16");
    }

    internal static string KindOf(string path) =>
        string.Equals(Path.GetExtension(path), ".png", StringComparison.OrdinalIgnoreCase) ? "screenshot" : "clip";

    private static uint[] BuildCrcTable()
    {
        var table = new uint[256];
        for (uint n = 0; n < 256; n++)
        {
            var c = n;
            for (var k = 0; k < 8; k++)
                c = (c & 1) != 0 ? 0xEDB88320u ^ (c >> 1) : c >> 1;
            table[n] = c;
        }
        return table;
    }

    private static uint UpdateCrc(uint crc, ReadOnlySpan<byte> data)
    {
        for (var i = 0; i < data.Length; i++)
            crc = CrcTable[(crc ^ data[i]) & 0xFF] ^ (crc >> 8);
        return crc;
    }

    private static bool IsReparseOrLink(FileSystemInfo info)
    {
        try
        {
            info.Refresh();
            if ((info.Attributes & FileAttributes.ReparsePoint) != 0)
                return true;
            return info.ResolveLinkTarget(returnFinalTarget: true) is not null;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or NotSupportedException)
        {
            return true;
        }
    }

    private static bool IsSafeSegment(string segment)
    {
        if (string.IsNullOrEmpty(segment) || segment is "." or "..")
            return false;
        if (segment.EndsWith('.') || segment.EndsWith(' '))
            return false;
        if (segment.IndexOfAny([':', '/', '\\', '\0']) >= 0)
            return false;
        foreach (var ch in segment)
            if (ch < 32)
                return false;
        if (segment.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0)
            return false;
        var dot = segment.IndexOf('.');
        var stem = dot >= 0 ? segment[..dot] : segment;
        return !ReservedDeviceNames.Contains(stem.TrimEnd(' '));
    }

    private List<FileInfo> Files(bool sorted = true) => Files(out _, sorted);

    private List<FileInfo> Files(out bool readable, bool sorted)
    {
        readable = false;
        var root = Root;
        var found = new List<FileInfo>();
        if (!Directory.Exists(root)) return found;
        IEnumerable<string> folders;
        try { folders = Directory.EnumerateDirectories(root).ToList(); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { return found; }
        readable = true;
        foreach (var dir in folders)
        {
            try
            {
                var dirInfo = new DirectoryInfo(dir);
                if (IsReparseOrLink(dirInfo)) continue;
                foreach (var info in dirInfo.EnumerateFiles())
                {
                    if (IsReparseOrLink(info)) continue;
                    if (Listed.Contains(info.Extension, StringComparer.OrdinalIgnoreCase))
                        found.Add(info);
                }
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or InvalidOperationException) { }
        }
        if (sorted)
        {
            found.Sort((a, b) =>
            {
                var byTime = b.CreationTimeUtc.CompareTo(a.CreationTimeUtc);
                return byTime != 0 ? byTime : string.CompareOrdinal(b.FullName, a.FullName);
            });
        }
        return found;
    }

    internal List<FileInfo> ReelSources(HashSet<string> ids) =>
        [.. Files(sorted: false).Where(f => ids.Contains(IdOf(f.FullName)) && KindOf(f.FullName) == "clip")
            .OrderBy(f => f.CreationTimeUtc).ThenBy(f => f.FullName, StringComparer.OrdinalIgnoreCase)];

    internal string? Find(string? id)
    {
        if (id is not { Length: 16 }) return null;
        foreach (var info in Files())
            if (IdOf(info.FullName) == id)
                return info.FullName;
        return null;
    }

    internal CaptureItem? Describe(string path)
    {
        try
        {
            if (string.IsNullOrWhiteSpace(path) || path.IndexOf(':', 2) >= 0) return null;
            var full = Path.GetFullPath(path);
            var root = Root + Path.DirectorySeparatorChar;
            if (!full.StartsWith(root, StringComparison.OrdinalIgnoreCase)) return null;
            var relative = full[root.Length..];
            var parts = relative.Split(Path.DirectorySeparatorChar);
            if (parts.Length != 2 || !IsSafeSegment(parts[0]) || !IsSafeSegment(parts[1])) return null;
            var info = new FileInfo(full);
            if (!info.Exists || info.Directory is null || !info.Directory.Exists) return null;
            if (IsReparseOrLink(info.Directory) || IsReparseOrLink(info)) return null;
            if (!Listed.Contains(info.Extension, StringComparer.OrdinalIgnoreCase)) return null;
            return Map(info, root);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException) { return null; }
    }

    private CaptureItem Map(FileInfo info, string root)
    {
        var id = IdOf(info.FullName);
        var kind = KindOf(info.FullName);
        var relative = info.FullName[root.Length..];
        var game = relative.Split(Path.DirectorySeparatorChar)[0];
        var thumb = id + ".jpg";
        return new CaptureItem(
            id,
            kind,
            string.Equals(game, "Desktop", StringComparison.OrdinalIgnoreCase) ? "" : game,
            Path.GetFileNameWithoutExtension(info.Name),
            kind == "clip" ? Duration(info) : null,
            info.CreationTimeUtc.ToString("o"),
            info.Length,
            File.Exists(Path.Combine(_thumbsDir, thumb)) ? thumb : null,
            relative);
    }

    private double? Duration(FileInfo info)
    {
        var stamp = info.LastWriteTimeUtc.Ticks ^ info.Length;
        if (_durations.TryGetValue(info.FullName, out var known) && known.Stamp == stamp) return known.Ms;
        double? ms = null;
        try
        {
            using var file = new FileStream(info.FullName, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            ms = Mp4DurationMs(file);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or InvalidOperationException) { }
        if (_durations.Count > 4096) _durations.Clear();
        _durations[info.FullName] = (stamp, ms);
        return ms;
    }

    internal static double? Mp4DurationMs(Stream file)
    {
        Span<byte> head = stackalloc byte[16];
        long at = 0, end = file.Length;
        for (var guard = 0; guard < 4096 && at + 8 <= end; guard++)
        {
            file.Position = at;
            if (file.ReadAtLeast(head[..8], 8, false) < 8) return null;
            long size = BinaryPrimitives.ReadUInt32BigEndian(head);
            var type = Encoding.ASCII.GetString(head[4..8]);
            long header = 8;
            if (size == 1)
            {
                if (file.ReadAtLeast(head[8..16], 8, false) < 8) return null;
                size = (long)BinaryPrimitives.ReadUInt64BigEndian(head[8..16]);
                header = 16;
            }
            else if (size == 0) size = end - at;
            if (size < header || at + size > end) return null;
            if (type == "moov")
            {
                end = at + size;
                at += header;
                continue;
            }
            if (type == "mvhd")
            {
                Span<byte> body = stackalloc byte[32];
                var need = (int)Math.Min(body.Length, size - header);
                if (file.ReadAtLeast(body[..need], need, false) < need || need < 20) return null;
                uint scale;
                ulong duration;
                if (body[0] == 1)
                {
                    if (need < 32) return null;
                    scale = BinaryPrimitives.ReadUInt32BigEndian(body[20..]);
                    duration = BinaryPrimitives.ReadUInt64BigEndian(body[24..]);
                }
                else
                {
                    scale = BinaryPrimitives.ReadUInt32BigEndian(body[12..]);
                    duration = BinaryPrimitives.ReadUInt32BigEndian(body[16..]);
                }
                if (scale == 0 || duration == 0) return null;
                var ms = duration * 1000.0 / scale;
                return ms is > 0 and < 7 * 24 * 3600_000.0 ? Math.Round(ms) : null;
            }
            at += size;
        }
        return null;
    }

    internal object List(string? kind, int? offset, int? limit, bool present)
    {
        var files = Files();
        var root = Root + Path.DirectorySeparatorChar;
        var clips = files.Count(f => KindOf(f.FullName) == "clip");
        var totalBytes = files.Sum(f => f.Length);
        var filtered = kind switch
        {
            "clips" => files.Where(f => KindOf(f.FullName) == "clip").ToList(),
            "screenshots" => files.Where(f => KindOf(f.FullName) == "screenshot").ToList(),
            _ => files,
        };
        var skip = Math.Clamp(offset ?? 0, 0, filtered.Count);
        var take = Math.Clamp(limit ?? DefaultPage, 1, MaxPage);
        var page = filtered.Skip(skip).Take(take).ToList();
        var items = page.Select(f => Map(f, root)).ToList();
        var latest = files.Count > 0 ? Map(files[0], root) : null;
        var missing = page.Where((_, i) => items[i].Thumb is null).Select(f => f.FullName).ToList();
        if (latest is { Thumb: null } && !missing.Contains(files[0].FullName, StringComparer.OrdinalIgnoreCase))
            missing.Insert(0, files[0].FullName);
        var waiting = Want(missing);
        return new
        {
            ok = true,
            present,
            folder = Root,
            items,
            latest,
            total = filtered.Count,
            clips,
            screenshots = files.Count - clips,
            totalBytes,
            offset = skip,
            thumbsDir = _thumbsDir,
            thumbsPending = waiting,
            thumbsPaused = waiting > 0 && (_makeThumb is null || _gameRunning()),
        };
    }

    internal object UnseenCount(string? since)
    {
        var files = Files(out var readable, sorted: false);
        if (!readable) return new { ok = false };
        if (long.TryParse(since, NumberStyles.Integer, CultureInfo.InvariantCulture, out var unixMs))
        {
            if (unixMs < DateTimeOffset.MinValue.ToUnixTimeMilliseconds())
                return new { ok = true, count = files.Count };
            if (unixMs > DateTimeOffset.MaxValue.ToUnixTimeMilliseconds())
                return new { ok = true, count = 0 };
            var cutoffUtc = DateTimeOffset.FromUnixTimeMilliseconds(unixMs).UtcDateTime;
            return new { ok = true, count = files.Count(f => f.CreationTimeUtc > cutoffUtc) };
        }
        if (!DateTimeOffset.TryParse(
            since,
            CultureInfo.InvariantCulture,
            DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal,
            out var cutoff))
        {
            return new { ok = true, count = files.Count };
        }
        return new { ok = true, count = files.Count(f => f.CreationTimeUtc > cutoff.UtcDateTime) };
    }

    private int Want(List<string> paths)
    {
        var todo = paths.Where(p => _thumbFailures.GetValueOrDefault(IdOf(p)) < MaxThumbFailures).ToList();
        lock (_gate) _wanted = todo;
        Pump();
        return todo.Count;
    }

    internal void Pump()
    {
        if (_makeThumb is null || _lifetime.IsCancellationRequested) return;
        lock (_gate)
        {
            if (_pumping || _wanted.Count == 0) return;
            _pumping = true;
        }
        BackgroundGuard.QueueAsync(PumpAsync);
    }

    private async Task PumpAsync()
    {
        try
        {
            while (!_lifetime.IsCancellationRequested && !_gameRunning())
            {
                string? path;
                lock (_gate)
                {
                    path = _wanted.Count > 0 ? _wanted[0] : null;
                    if (path is not null) _wanted.RemoveAt(0);
                }
                if (path is null) return;
                var id = IdOf(path);
                var output = Path.Combine(_thumbsDir, id + ".jpg");
                if (File.Exists(output) || !File.Exists(path)) continue;
                var made = false;
                try
                {
                    Directory.CreateDirectory(_thumbsDir);
                    made = await _makeThumb!(path, output, _lifetime.Token).ConfigureAwait(false);
                }
                catch (OperationCanceledException) { return; }
                catch (Exception ex) { AppLog.Debug("Capture thumbnail: " + ex.GetType().Name); }
                if (!made) _thumbFailures.AddOrUpdate(id, 1, (_, n) => n + 1);
            }
        }
        finally
        {
            lock (_gate) _pumping = false;
        }
    }

    internal object Reveal(string? id)
    {
        if (Find(id) is not { } path) return Gone();
        try
        {
            _start(new ProcessStartInfo("explorer.exe", "/select,\"" + path + "\"") { UseShellExecute = true });
            return new { ok = true };
        }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException or IOException)
        {
            return new { ok = false, message = "Exo couldn't open the captures folder." };
        }
    }

    internal object Delete(string? id)
    {
        if (Find(id) is not { } path) return Gone();
        if (!_recycle(path))
            return new { ok = false, message = "Windows couldn't move that capture to the Recycle Bin. It may be open in another app." };
        var hdr = Path.ChangeExtension(path, ".jxr");
        if (KindOf(path) == "screenshot" && File.Exists(hdr) && !IsReparseOrLink(new FileInfo(hdr))) _recycle(hdr);
        Forget(path);
        _onChanged?.Invoke("deleted");
        return new { ok = true };
    }

    internal static bool ValidatePngStream(Stream stream, out string? error)
    {
        error = "The edited image was not valid PNG data.";
        if (!stream.CanSeek || stream.Length < 57 || stream.Length > MaxPngBytes)
            return false;
        stream.Position = 0;
        Span<byte> sig = stackalloc byte[8];
        if (stream.ReadAtLeast(sig, 8, false) < 8 || !sig.SequenceEqual(PngSignature))
            return false;

        var sawIhdr = false;
        var sawIdat = false;
        Span<byte> header = stackalloc byte[8];
        Span<byte> ihdr = stackalloc byte[13];
        Span<byte> crcBytes = stackalloc byte[4];
        var chunkBuf = ArrayPool<byte>.Shared.Rent(8192);
        try
        {
            for (var guard = 0; guard < 16_384 && stream.Position < stream.Length; guard++)
            {
                if (stream.ReadAtLeast(header, 8, false) < 8) return false;
                var len = BinaryPrimitives.ReadUInt32BigEndian(header[..4]);
                var type = header[4..8];
                for (var i = 0; i < 4; i++)
                {
                    var b = type[i];
                    if (!((b >= (byte)'A' && b <= (byte)'Z') || (b >= (byte)'a' && b <= (byte)'z')))
                        return false;
                }
                if (len > int.MaxValue || stream.Position + len + 4 > stream.Length)
                    return false;

                var crc = UpdateCrc(0xFFFFFFFFu, type);
                var isIhdr = type[0] == (byte)'I' && type[1] == (byte)'H' && type[2] == (byte)'D' && type[3] == (byte)'R';
                var isIdat = type[0] == (byte)'I' && type[1] == (byte)'D' && type[2] == (byte)'A' && type[3] == (byte)'T';
                var isIend = type[0] == (byte)'I' && type[1] == (byte)'E' && type[2] == (byte)'N' && type[3] == (byte)'D';

                if (!sawIhdr)
                {
                    if (!isIhdr || len != 13) return false;
                    if (stream.ReadAtLeast(ihdr, 13, false) < 13) return false;
                    crc = UpdateCrc(crc, ihdr);
                    var width = BinaryPrimitives.ReadUInt32BigEndian(ihdr[..4]);
                    var height = BinaryPrimitives.ReadUInt32BigEndian(ihdr[4..8]);
                    var bitDepth = ihdr[8];
                    var colorType = ihdr[9];
                    var compression = ihdr[10];
                    var filter = ihdr[11];
                    var interlace = ihdr[12];
                    if (width == 0 || height == 0 || width > MaxPngDimension || height > MaxPngDimension || (long)width * height > MaxPngPixels)
                    {
                        error = "The edited image dimensions are outside the supported PNG limits.";
                        return false;
                    }
                    var validFormat = colorType switch
                    {
                        0 => bitDepth is 1 or 2 or 4 or 8 or 16,
                        2 => bitDepth is 8 or 16,
                        3 => bitDepth is 1 or 2 or 4 or 8,
                        4 => bitDepth is 8 or 16,
                        6 => bitDepth is 8 or 16,
                        _ => false,
                    };
                    if (!validFormat || compression != 0 || filter != 0 || interlace > 1)
                        return false;
                    sawIhdr = true;
                }
                else
                {
                    if (isIhdr) return false;
                    if (isIdat && len > 0) sawIdat = true;
                    long left = len;
                    while (left > 0)
                    {
                        var take = (int)Math.Min(left, chunkBuf.Length);
                        var got = stream.ReadAtLeast(chunkBuf.AsSpan(0, take), take, false);
                        if (got < take) return false;
                        crc = UpdateCrc(crc, chunkBuf.AsSpan(0, got));
                        left -= got;
                    }
                }

                if (stream.ReadAtLeast(crcBytes, 4, false) < 4) return false;
                var expectedCrc = BinaryPrimitives.ReadUInt32BigEndian(crcBytes);
                if ((crc ^ 0xFFFFFFFFu) != expectedCrc)
                    return false;

                if (isIend)
                {
                    if (len != 0 || !sawIdat || stream.Position != stream.Length)
                        return false;
                    error = null;
                    return true;
                }
            }
            return false;
        }
        finally
        {
            ArrayPool<byte>.Shared.Return(chunkBuf);
        }
    }

    private string? ResolveEditSource(string? id, string? relPath)
    {
        if (!string.IsNullOrWhiteSpace(id) && Find(id) is { } byId)
        {
            if (!string.Equals(Path.GetExtension(byId), ".png", StringComparison.OrdinalIgnoreCase))
                return null;
            var info = new FileInfo(byId);
            if (!info.Exists || info.Directory is null || IsReparseOrLink(info.Directory) || IsReparseOrLink(info))
                return null;
            return info.FullName;
        }
        if (string.IsNullOrWhiteSpace(relPath)) return null;
        if (Path.IsPathRooted(relPath) || relPath.StartsWith('/') || relPath.StartsWith('\\') || relPath.Contains(':'))
            return null;
        var parts = relPath.Split(['\\', '/']);
        if (parts.Length != 2 || !IsSafeSegment(parts[0]) || !IsSafeSegment(parts[1]))
            return null;
        if (!string.Equals(Path.GetExtension(parts[1]), ".png", StringComparison.OrdinalIgnoreCase))
            return null;
        try
        {
            var root = Root;
            var rootPrefix = root + Path.DirectorySeparatorChar;
            var subPath = Path.Combine(root, parts[0]);
            var full = Path.GetFullPath(Path.Combine(subPath, parts[1]));
            if (!full.StartsWith(rootPrefix, StringComparison.OrdinalIgnoreCase))
                return null;
            var dirInfo = new DirectoryInfo(subPath);
            var fileInfo = new FileInfo(full);
            if (!dirInfo.Exists || !fileInfo.Exists)
                return null;
            if (IsReparseOrLink(dirInfo) || IsReparseOrLink(fileInfo))
                return null;
            return fileInfo.FullName;
        }
        catch (Exception ex) when (ex is ArgumentException or NotSupportedException or PathTooLongException or IOException or UnauthorizedAccessException)
        {
            return null;
        }
    }

    private static bool IsValidToken(string? token)
    {
        if (token is not { Length: 32 }) return false;
        foreach (var ch in token)
            if (!((ch >= '0' && ch <= '9') || (ch >= 'a' && ch <= 'f')))
                return false;
        return true;
    }

    private void PruneStaleStagesLocked(DateTime now)
    {
        var expired = _stages.Where(kv => now - kv.Value.CreatedUtc > StageLifetime).Select(kv => kv.Key).ToList();
        foreach (var key in expired)
            if (_stages.Remove(key, out var stage))
                TryDeleteStageFile(stage.FilePath);
    }

    private void TryDeleteStageFile(string path)
    {
        try { _deleteFile(path); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or InvalidOperationException) { }
    }

    private void SweepAbandonedStages()
    {
        try
        {
            var stagePath = Path.GetFullPath(StageDir);
            var parentPath = Path.GetDirectoryName(stagePath);
            if (!string.IsNullOrEmpty(parentPath))
            {
                var parentInfo = new DirectoryInfo(parentPath);
                if (parentInfo.Exists && IsReparseOrLink(parentInfo))
                    return;
            }
            var dirInfo = new DirectoryInfo(stagePath);
            if (!dirInfo.Exists || IsReparseOrLink(dirInfo))
                return;
            foreach (var entry in dirInfo.EnumerateFiles("*.part", SearchOption.TopDirectoryOnly))
            {
                var stem = Path.GetFileNameWithoutExtension(entry.Name);
                if (!IsValidToken(stem) || IsReparseOrLink(entry))
                    continue;
                TryDeleteStageFile(entry.FullName);
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException or PathTooLongException)
        {
        }
    }

    private void EnsureSafeStageDir()
    {
        var stagePath = Path.GetFullPath(StageDir);
        var parentPath = Path.GetDirectoryName(stagePath);
        if (!string.IsNullOrEmpty(parentPath))
        {
            var parentInfo = new DirectoryInfo(parentPath);
            if (parentInfo.Exists && IsReparseOrLink(parentInfo))
                throw new IOException("Staging parent directory is a reparse point.");
        }
        var stageInfo = new DirectoryInfo(stagePath);
        if (stageInfo.Exists && IsReparseOrLink(stageInfo))
            throw new IOException("Staging directory is a reparse point.");
        Directory.CreateDirectory(stagePath);
        stageInfo.Refresh();
        if (!stageInfo.Exists || IsReparseOrLink(stageInfo))
            throw new IOException("Staging directory is a reparse point.");
    }

    internal string WriteEditedExclusive(string resolvedSource, Stream validatedPng)
    {
        lock (_saveGate)
        {
            var dir = Path.GetDirectoryName(resolvedSource)!;
            var dirInfo = new DirectoryInfo(dir);
            if (!dirInfo.Exists || IsReparseOrLink(dirInfo))
                throw new IOException("Capture folder is unavailable.");
            var stem = Path.GetFileNameWithoutExtension(resolvedSource);
            if (!IsSafeSegment(stem))
                throw new IOException("Capture filename is invalid.");

            var tempPath = Path.Combine(dir, $".exo-edit-{Guid.NewGuid():N}.tmp");
            var moved = false;
            try
            {
                using (var temp = new FileStream(tempPath, FileMode.CreateNew, FileAccess.Write, FileShare.None, bufferSize: 65536))
                {
                    validatedPng.Position = 0;
                    validatedPng.CopyTo(temp);
                    temp.Flush(flushToDisk: true);
                }
                for (var n = 1; n <= 9999; n++)
                {
                    var fileName = n == 1 ? $"{stem} edited.png" : $"{stem} edited {n}.png";
                    var candidate = Path.Combine(dir, fileName);
                    try
                    {
                        File.Move(tempPath, candidate, overwrite: false);
                        moved = true;
                        return candidate;
                    }
                    catch (IOException) when (File.Exists(candidate))
                    {
                        continue;
                    }
                }
                throw new IOException("Too many edited copies exist for this capture.");
            }
            finally
            {
                if (!moved) TryDeleteStageFile(tempPath);
            }
        }
    }

    private object FinalizeValidatedPng(string? id, string? relPath, Stream pngStream)
    {
        if (!ValidatePngStream(pngStream, out var pngError))
            return new { ok = false, message = pngError ?? "The edited image was not valid PNG data." };
        var resolved = ResolveEditSource(id, relPath);
        if (resolved is null) return Gone();
        string output;
        try
        {
            output = WriteEditedExclusive(resolved, pngStream);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return new { ok = false, message = "The captures folder can't be written. It may be full or missing; pick another in Capture settings." };
        }
        var item = Describe(output);
        _onChanged?.Invoke("edited");
        return new { ok = true, item };
    }

    internal object CancelEditStage(string? token)
    {
        if (!IsValidToken(token))
            return new { ok = true };
        lock (_stageGate)
        {
            if (_stages.Remove(token!, out var stage))
                TryDeleteStageFile(stage.FilePath);
        }
        return new { ok = true };
    }

    internal object SaveEdit(
        string? id,
        string? relPath,
        string? pngBase64,
        string? token = null,
        int? chunkIndex = null,
        int? totalChunks = null,
        string? chunkBase64 = null,
        bool cancel = false)
    {
        if (cancel)
            return CancelEditStage(token);
        if (totalChunks is not null || chunkIndex is not null || chunkBase64 is not null)
            return SaveEditChunked(id, relPath, token, chunkIndex, totalChunks, chunkBase64);

        if (string.IsNullOrWhiteSpace(pngBase64))
            return new { ok = false, message = "Nothing to save." };
        if (pngBase64.Length > MaxSingleBase64Chars)
            return new { ok = false, message = "The edited image is too large for a single upload." };
        byte[] bytes;
        try { bytes = Convert.FromBase64String(pngBase64); }
        catch (FormatException) { return new { ok = false, message = "The edited image was not valid PNG data." }; }
        if (bytes.Length > MaxSingleRawBytes)
            return new { ok = false, message = "The edited image is too large for a single upload." };
        using var ms = new MemoryStream(bytes, writable: false);
        return FinalizeValidatedPng(id, relPath, ms);
    }

    private object SaveEditChunked(
        string? id,
        string? relPath,
        string? token,
        int? chunkIndex,
        int? totalChunks,
        string? chunkBase64)
    {
        if (totalChunks is not { } total || total < 1 || total > MaxChunks)
            return new { ok = false, message = "The edited image upload is invalid." };
        if (chunkIndex is not { } idx || idx < 0 || idx >= total)
            return new { ok = false, message = "The edited image upload is out of order." };
        if (string.IsNullOrWhiteSpace(chunkBase64))
            return new { ok = false, message = "Nothing to save." };
        if (chunkBase64.Length > MaxChunkBase64Chars)
            return new { ok = false, message = "The edited image chunk is too large." };

        var estimatedBytes = (chunkBase64.Length / 4) * 3;
        if (idx == 0)
        {
            byte[] chunkBytes;
            try { chunkBytes = Convert.FromBase64String(chunkBase64); }
            catch (FormatException) { return new { ok = false, message = "The edited image was not valid PNG data." }; }
            if (chunkBytes.Length == 0 || chunkBytes.Length > MaxChunkRawBytes)
                return new { ok = false, message = "The edited image chunk is too large." };
            if (chunkBytes.Length < 8 || !chunkBytes.AsSpan(0, 8).SequenceEqual(PngSignature))
                return new { ok = false, message = "The edited image was not valid PNG data." };
            if (total == 1)
            {
                using var single = new MemoryStream(chunkBytes, writable: false);
                return FinalizeValidatedPng(id, relPath, single);
            }

            var newToken = Guid.NewGuid().ToString("N");
            var stageFile = Path.Combine(StageDir, newToken + ".part");
            try
            {
                lock (_stageGate)
                {
                    PruneStaleStagesLocked(DateTime.UtcNow);
                    if (_stages.Count >= MaxActiveStages)
                        return new { ok = false, message = "Too many capture edits are saving at once. Try again." };
                    EnsureSafeStageDir();
                    using var fs = new FileStream(stageFile, FileMode.CreateNew, FileAccess.Write, FileShare.None);
                    fs.Write(chunkBytes);
                    _stages[newToken] = new EditStage(stageFile, total, DateTime.UtcNow)
                    {
                        NextIndex = 1,
                        BytesWritten = chunkBytes.Length,
                    };
                }
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
                TryDeleteStageFile(stageFile);
                return new { ok = false, message = "Exo couldn't stage the edited capture." };
            }
            return new { ok = true, token = newToken };
        }

        if (!IsValidToken(token))
            return new { ok = false, message = "The edited image upload session expired." };

        EditStage? finalStage;
        lock (_stageGate)
        {
            if (!_stages.TryGetValue(token!, out var stage) || stage.TotalChunks != total || stage.NextIndex != idx)
            {
                if (_stages.Remove(token!, out var stale))
                    TryDeleteStageFile(stale.FilePath);
                return new { ok = false, message = "The edited image upload is out of order." };
            }
            if (stage.BytesWritten + estimatedBytes > MaxPngBytes)
            {
                _stages.Remove(token!);
                TryDeleteStageFile(stage.FilePath);
                return new { ok = false, message = "The edited image is too large to save." };
            }
            byte[] chunkBytes;
            try { chunkBytes = Convert.FromBase64String(chunkBase64); }
            catch (FormatException)
            {
                _stages.Remove(token!);
                TryDeleteStageFile(stage.FilePath);
                return new { ok = false, message = "The edited image was not valid PNG data." };
            }
            if (chunkBytes.Length > MaxChunkRawBytes || stage.BytesWritten + chunkBytes.Length > MaxPngBytes)
            {
                _stages.Remove(token!);
                TryDeleteStageFile(stage.FilePath);
                return new { ok = false, message = "The edited image is too large to save." };
            }
            try
            {
                EnsureSafeStageDir();
                var stageInfo = new FileInfo(stage.FilePath);
                if (!stageInfo.Exists || IsReparseOrLink(stageInfo))
                    throw new IOException("Staged capture file is invalid.");
                using var fs = new FileStream(stage.FilePath, FileMode.Append, FileAccess.Write, FileShare.None);
                fs.Write(chunkBytes);
                stage.NextIndex++;
                stage.BytesWritten += chunkBytes.Length;
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
                _stages.Remove(token!);
                TryDeleteStageFile(stage.FilePath);
                return new { ok = false, message = "Exo couldn't stage the edited capture." };
            }
            if (idx < total - 1)
                return new { ok = true, token };
            _stages.Remove(token!);
            finalStage = stage;
        }

        try
        {
            EnsureSafeStageDir();
            var finalInfo = new FileInfo(finalStage.FilePath);
            if (!finalInfo.Exists || IsReparseOrLink(finalInfo))
                throw new IOException("Staged capture file is invalid.");
            using var staged = new FileStream(finalStage.FilePath, FileMode.Open, FileAccess.Read, FileShare.None);
            return FinalizeValidatedPng(id, relPath, staged);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return new { ok = false, message = "Exo couldn't read the staged capture edit." };
        }
        finally
        {
            TryDeleteStageFile(finalStage.FilePath);
        }
    }

    internal void Forget(string path)
    {
        _durations.TryRemove(path, out _);
        try { _deleteFile(Path.Combine(_thumbsDir, IdOf(Path.GetFullPath(path)) + ".jpg")); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or InvalidOperationException) { }
    }

    private static object Gone() => new { ok = false, message = "That capture is no longer in the captures folder." };

    public void Dispose()
    {
        lock (_stageGate)
        {
            foreach (var stage in _stages.Values)
                TryDeleteStageFile(stage.FilePath);
            _stages.Clear();
        }
        try { _lifetime.Cancel(); } catch (ObjectDisposedException) { }
        _lifetime.Dispose();
    }
}