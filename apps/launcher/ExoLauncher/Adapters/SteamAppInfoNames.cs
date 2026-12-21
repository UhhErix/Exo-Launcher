using System.Buffers.Binary;
using System.IO.Enumeration;
using System.Security.Cryptography;
using System.Text;

namespace ExoLauncher.Adapters;

/// <summary>
/// Reads Steam's local appinfo (its copy of every app's store record) for names, whole records and launch entries.
/// Two layouts: since November 2026 Steam writes up to 256 shards, <c>appcache/appinfo/appinfo_00.vdf</c> to
/// <c>appinfo_ff.vdf</c> (magic 0x0756442A); older Steam writes one <c>appcache/appinfo.vdf</c> (v41, magic 0x07564429).
/// The shard layout, read off real files (all little-endian):
/// <list type="bullet">
/// <item>Header, 44 bytes: magic, universe, shard index, shard count (256), app count, index size, key count, key table
/// size, data size, then 8 bytes Exo doesn't use. The file is exactly the header, index, key table and data.</item>
/// <item>Index: per app its id, the offset and size of its record in the data, the number of bytes that follow (change
/// number, time, PICS token, hashes, kind and parent; not read), then those bytes.</item>
/// <item>Key table: key count NUL-terminated strings, shared by every record in the shard.</item>
/// <item>Record: a SHA-1 of the rest, then binary KeyValues whose keys are int32 indexes into the key table, as in v41.</item>
/// </list>
/// Which shard holds an app is Steam's own hash (not the id's low byte), so a lookup reads every shard; together they are
/// a few MB. Steam also writes a header alone for a shard with no apps.
/// </summary>
internal static class SteamAppInfoNames
{
    private const uint MagicV41 = 0x07564429;
    private const uint MagicShard = 0x0756442A;
    private const int ShardHeader = 44;
    private const long MaxFileBytes = 256L * 1024 * 1024;
    private static readonly object Gate = new();
    private static readonly TimeSpan ReloadTtl = TimeSpan.FromMinutes(10);
    /// <summary>How soon a catalog read while Steam was writing a shard is read again.</summary>
    internal static readonly TimeSpan PartialTtl = TimeSpan.FromSeconds(15);
    private static bool _partial;
    private static string? _root;
    private static Catalog? _stamp;
    private static DateTime _loadedAtUtc;
    private static string? _failedRoot;
    private static DateTime _retryAtUtc;
    private static bool _trimmed;
    private static Timer? _releaseTimer;
    private static Dictionary<string, Entry> _loaded =
        new Dictionary<string, Entry>(StringComparer.Ordinal);
    private static Dictionary<string, string> _retainedTags =
        new Dictionary<string, string>(StringComparer.Ordinal);

    internal static int LoadedCount => Volatile.Read(ref _loaded).Count;
    internal static int RetainedTagCount => Volatile.Read(ref _retainedTags).Count;

    /// <summary>An app's name, type, parent, <see cref="Tags"/>, and estimated Windows install/download bytes from public depots.</summary>
    public readonly record struct Entry(
        string Name,
        string Type,
        string ParentAppId = "",
        string Tags = "",
        long? SizeBytes = null,
        long? DownloadBytes = null);

    /// <summary>
    /// One of an app's <c>config/launch</c> entries, as Steam offers it in its Play menu. <see cref="Type"/> is Steam's word
    /// ("default", "option1", "none" ...), "" when the entry has none; <see cref="OsList"/> and <see cref="BetaKey"/> come
    /// from the entry's own <c>config</c> ("" when it applies to every OS or branch).
    /// </summary>
    internal sealed record LaunchEntry(
        string Id, string Executable, string Arguments, string Description, string Type, string WorkingDir, string OsList, string BetaKey);

    internal readonly record struct FileStamp(string Name, long Length, long ModifiedUtc);

    internal sealed class Catalog(string folder, FileStamp[] entries)
    {
        internal string Folder => folder;
        internal ReadOnlySpan<FileStamp> Entries => entries;
        internal IEnumerable<string> Paths => entries.Select(file => Path.Combine(folder, file.Name));

        internal bool Matches(Catalog? other) =>
            other is not null && string.Equals(folder, other.Folder, StringComparison.OrdinalIgnoreCase)
            && Entries.SequenceEqual(other.Entries);
    }

    /// <summary>
    /// The files Steam's appinfo is in under <paramref name="steamRoot"/>: the shards when the appinfo folder holds any
    /// (an old appinfo.vdf left beside them is stale), else appinfo.vdf, else none. A folder that can't be listed gives none.
    /// </summary>
    internal static IReadOnlyList<string> Files(string steamRoot) => Inspect(steamRoot)?.Paths.ToArray() ?? [];

    private static readonly EnumerationOptions ShardListing = new() { AttributesToSkip = 0, IgnoreInaccessible = false };

    /// <summary>
    /// Take names, sizes and write times from one directory listing. Compare the sorted entries directly on the next
    /// lookup so that checking for new evidence doesn't need to open every shard.
    /// </summary>
    internal static Catalog? Inspect(string? steamRoot)
    {
        if (string.IsNullOrWhiteSpace(steamRoot)) return null;
        var folder = Path.Combine(steamRoot, "appcache", "appinfo");
        try
        {
            var listing = new FileSystemEnumerable<FileStamp>(folder,
                static (ref FileSystemEntry file) => new(file.FileName.ToString(), file.Length, file.LastWriteTimeUtc.Ticks),
                ShardListing)
            {
                ShouldIncludePredicate = static (ref FileSystemEntry file) => !file.IsDirectory && IsShardName(file.FileName),
            };
            var shards = listing.ToArray();
            if (shards.Length > 0)
            {
                Array.Sort(shards, static (a, b) => StringComparer.OrdinalIgnoreCase.Compare(a.Name, b.Name));
                return new(folder, shards);
            }
        }
        catch (DirectoryNotFoundException) { }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return null;
        }
        return InspectFile(Path.Combine(steamRoot, "appcache", "appinfo.vdf"));
    }

    internal static Catalog? InspectFile(string path)
    {
        var file = new FileInfo(path);
        return file.Exists ? new(file.DirectoryName!, [new(file.Name, file.Length, file.LastWriteTimeUtc.Ticks)]) : null;
    }

    private static bool IsShardName(ReadOnlySpan<char> name) =>
        name.Length == "appinfo_00.vdf".Length && name.StartsWith("appinfo_", StringComparison.OrdinalIgnoreCase) &&
        name.EndsWith(".vdf", StringComparison.OrdinalIgnoreCase) && Uri.IsHexDigit(name[8]) && Uri.IsHexDigit(name[9]);

    /// <summary>A file read while Steam may be writing it; null when unreadable, over 256 MB or outside the selected apps.</summary>
    internal static byte[]? ReadShared(string path, IReadOnlySet<uint>? appIds = null)
    {
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete, bufferSize: 1);
            var length = stream.Length;
            if (length > MaxFileBytes) return null;
            Span<byte> prefix = stackalloc byte[appIds is null ? 0 : Math.Min(4096, (int)length)];
            if (appIds is not null)
            {
                stream.ReadExactly(prefix);
                if (!MayContain(prefix, appIds)) return null;
            }
            var bytes = new byte[(int)length];
            prefix.CopyTo(bytes);
            stream.ReadExactly(bytes.AsSpan(prefix.Length));
            return bytes;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return null;
        }
    }

    private static bool MayContain(ReadOnlySpan<byte> prefix, IReadOnlySet<uint> appIds)
    {
        if (prefix.Length < ShardHeader || BinaryPrimitives.ReadUInt32LittleEndian(prefix) != MagicShard) return true;
        var size = BinaryPrimitives.ReadUInt32LittleEndian(prefix[20..]);
        if (size > prefix.Length - ShardHeader) return true;
        var index = prefix.Slice(ShardHeader, (int)size);
        while (!index.IsEmpty)
            if (NextRecord(ref index) is not { } record || appIds.Contains(record.AppId)) return true;
        return false;
    }

    private readonly record struct ShardRecord(uint AppId, uint Offset, uint Size);

    private static ShardRecord? NextRecord(ref ReadOnlySpan<byte> index)
    {
        if (index.Length < 16) return null;
        var more = BinaryPrimitives.ReadUInt32LittleEndian(index[12..]);
        if (more > index.Length - 16) return null;
        var record = new ShardRecord(BinaryPrimitives.ReadUInt32LittleEndian(index),
            BinaryPrimitives.ReadUInt32LittleEndian(index[4..]), BinaryPrimitives.ReadUInt32LittleEndian(index[8..]));
        index = index[(16 + (int)more)..];
        return record;
    }

    /// <summary>The names, types and parents of every app Steam has a record of under <paramref name="steamRoot"/>.</summary>
    public static IReadOnlyDictionary<string, Entry> Load(string? steamRoot)
        => LoadAt(steamRoot, DateTime.UtcNow);

    /// <summary>
    /// An app's genres and modes from the catalog the last library scan read (<see cref="Load"/>), as the page words them;
    /// none before a scan or for an app Steam has no record of. Reads only what is in memory.
    /// </summary>
    internal static string[] TagsOf(ReadOnlySpan<char> appId)
    {
        var tags = Volatile.Read(ref _retainedTags);
        if (tags.GetAlternateLookup<ReadOnlySpan<char>>().TryGetValue(appId, out var retained))
            return SteamAppTags.Split(retained);
        var loaded = Volatile.Read(ref _loaded);
        return loaded.GetAlternateLookup<ReadOnlySpan<char>>().TryGetValue(appId, out var entry) ? SteamAppTags.Split(entry.Tags) : [];
    }

    internal static void RetainOnly(IReadOnlySet<string> wantedAppIds)
    {
        lock (Gate)
        {
            var current = _loaded;
            if (current.Count > 0)
            {
                RetainTags(current, wantedAppIds);
                Volatile.Write(ref _loaded, new Dictionary<string, Entry>(StringComparer.Ordinal));
                _stamp = null;
                _trimmed = true;
            }
            _releaseTimer?.Change(Timeout.Infinite, Timeout.Infinite);
        }
    }

    private static void RetainTags(Dictionary<string, Entry> catalog, IReadOnlyCollection<string> ids)
    {
        var tags = new Dictionary<string, string>(Math.Min(ids.Count, catalog.Count), StringComparer.Ordinal);
        foreach (var id in ids)
            if (catalog.TryGetValue(id, out var entry) && entry.Tags.Length > 0)
                tags[id] = entry.Tags;
        Volatile.Write(ref _retainedTags, tags);
    }

    private static void ReleaseIdleCatalog()
    {
        lock (Gate)
        {
            if (_loaded.Count == 0) return;
            Volatile.Write(ref _loaded, new Dictionary<string, Entry>(StringComparer.Ordinal));
            _stamp = null;
            _trimmed = true;
        }
    }

    internal static IReadOnlyDictionary<string, Entry> LoadAt(string? steamRoot, DateTime nowUtc)
    {
        lock (Gate)
        {
            if (Inspect(steamRoot) is not { } stamp) return new Dictionary<string, Entry>(StringComparer.Ordinal);
            var sameRoot = string.Equals(_root, steamRoot, StringComparison.OrdinalIgnoreCase);
            if (string.Equals(_failedRoot, steamRoot, StringComparison.OrdinalIgnoreCase) && nowUtc < _retryAtUtc)
                return sameRoot ? _loaded : new Dictionary<string, Entry>(StringComparer.Ordinal);
            if (sameRoot && !_trimmed && !_partial && stamp.Matches(_stamp))
            {
                ArmReleaseTimerLocked();
                return _loaded;
            }
            // Steam rewrites appinfo while running. Re-parsing several MB on every 30s library scan is what made Steam
            // miss the 25s adapter timeout. Keep a short TTL even when the files moved; a catalog missing a shard Steam was
            // writing (a cold load keeps the rest) is read again soon instead.
            if (sameRoot && !_trimmed && _loaded.Count > 0 && nowUtc - _loadedAtUtc < (_partial ? PartialTtl : ReloadTtl))
            {
                ArmReleaseTimerLocked();
                return _loaded;
            }
            var partial = false;
            try
            {
                var parsed = new Dictionary<string, Entry>(StringComparer.Ordinal);
                foreach (var file in stamp.Paths)
                {
                    var bytes = ReadShared(file) ?? throw new IOException("Steam appinfo can't be read.");
                    if (!IsKnownFormat(bytes))
                        throw new InvalidDataException("Steam appinfo header is incomplete or unsupported.");
                    // A file Steam is still writing: keep what an earlier whole read had.
                    if (ParseInto(bytes, parsed)) continue;
                    if (sameRoot && _loaded.Count > 0 && !_partial)
                        throw new InvalidDataException("Steam appinfo ended before its last record.");
                    partial = true;
                }
                if (parsed.Count == 0 && _loaded.Count > 0 && sameRoot)
                    throw new InvalidDataException("Steam appinfo did not contain a complete catalog.");
                Volatile.Write(ref _loaded, parsed);
                if (_retainedTags.Count != 0) RetainTags(parsed, sameRoot ? _retainedTags.Keys : []);
                _trimmed = false;
                AppLog.Debug($"Steam appinfo: {parsed.Count} names from {stamp.Entries.Length} file(s){(partial ? ", some mid-write" : "")}.");
            }
            catch
            {
                _failedRoot = steamRoot;
                _retryAtUtc = nowUtc + TimeSpan.FromSeconds(2);
                return sameRoot ? _loaded : new Dictionary<string, Entry>(StringComparer.Ordinal);
            }
            _root = steamRoot;
            _stamp = stamp;
            _loadedAtUtc = nowUtc;
            _partial = partial;
            _failedRoot = null;
            _retryAtUtc = default;
            ArmReleaseTimerLocked();
            return _loaded;
        }
    }

    private static void ArmReleaseTimerLocked()
    {
        _releaseTimer ??= new Timer(_ => BackgroundGuard.Run(ReleaseIdleCatalog), null, Timeout.Infinite, Timeout.Infinite);
        _releaseTimer.Change(TimeSpan.FromSeconds(60), Timeout.InfiniteTimeSpan);
    }

    /// <summary>The names, types and parents in one file (either layout). What was read before a damaged record is kept.</summary>
    internal static IReadOnlyDictionary<string, Entry> Parse(byte[] data)
    {
        var result = new Dictionary<string, Entry>(StringComparer.Ordinal);
        ParseInto(data, result);
        return result;
    }

    /// <summary>Adds one file's names to <paramref name="result"/>; false when the file isn't whole.</summary>
    private static bool ParseInto(byte[] data, Dictionary<string, Entry> result)
    {
        Keys? keys = null;
        return EachRecord(data, (appId, start, end, table) =>
        {
            keys ??= new Keys(table);
            if (keys.Common < 0 || keys.Name < 0) return Visit.Next;
            var reader = new RecordReader(data.AsSpan(start, end - start), table.Length);
            var found = new Found();
            WalkDict(ref reader, table, keys, Section.Other, found);
            if (!reader.Complete) return Visit.Invalid;
            if (!string.IsNullOrWhiteSpace(found.Name))
                result[appId.ToString(System.Globalization.CultureInfo.InvariantCulture)] = new Entry(
                    found.Name.Trim(),
                    found.Type?.Trim() ?? "",
                    found.ParentAppId?.Trim() ?? "",
                    SteamAppTags.Words(found.Tags),
                    found.TotalSizeBytes > 0 ? found.TotalSizeBytes : null,
                    found.TotalDownloadBytes > 0 ? found.TotalDownloadBytes : null);
            return Visit.Next;
        });
    }

    internal static bool IsKnownFormat(byte[] data) =>
        data.Length >= 16 && BinaryPrimitives.ReadUInt32LittleEndian(data) is MagicV41 or MagicShard;

    /// <summary>
    /// Keep whole records or only protection and launch fields. Either way a broken branch makes the file incomplete.
    /// </summary>
    internal static bool EachApp(byte[] data, Action<uint, SteamKeyValues> each, bool protectionOnly = false) =>
        EachRecord(data, (appId, start, end, table) =>
        {
            var app = ReadRecord(data, start, end, table, protectionOnly ? View.Root : View.Full);
            if (app is null) return Visit.Invalid;
            each(appId, app);
            return Visit.Next;
        });

    /// <summary>
    /// The whole record (<c>common</c>, <c>extended</c>, <c>depots</c> ...) of each
    /// requested app, for a game's Properties. Apps not in the file are left out.
    /// </summary>
    internal static Dictionary<uint, SteamKeyValues> ReadApps(byte[] data, IReadOnlySet<uint> appIds)
    {
        var result = new Dictionary<uint, SteamKeyValues>();
        if (appIds.Count != 0 && MayContain(data, appIds)) ReadAppsInto(data, appIds, result);
        return result;
    }

    private static void ReadAppsInto(byte[] data, IReadOnlySet<uint> appIds, Dictionary<uint, SteamKeyValues> result)
    {
        EachRecord(data, (appId, start, end, table) =>
        {
            if (appIds.Contains(appId) && !result.ContainsKey(appId) && ReadRecord(data, start, end, table) is { } app)
                result[appId] = app;
            return result.Count < appIds.Count ? Visit.Next : Visit.FoundAll;
        });
    }

    /// <summary>
    /// The whole record of each requested app from every appinfo file under <paramref name="steamRoot"/>. Apps Steam has
    /// no record of, and files that can't be read, are left out.
    /// </summary>
    internal static Dictionary<uint, SteamKeyValues> ReadApps(string steamRoot, IReadOnlySet<uint> appIds)
    {
        var result = new Dictionary<uint, SteamKeyValues>();
        if (appIds.Count == 0 || Inspect(steamRoot) is not { } catalog) return result;
        foreach (var file in catalog.Paths)
        {
            if (ReadShared(file, appIds) is { } bytes) ReadAppsInto(bytes, appIds, result);
            if (result.Count == appIds.Count) break;
        }
        return result;
    }

    /// <summary>An app's <c>config/launch</c> entries in Steam's order; an entry without a program is left out.</summary>
    internal static IReadOnlyList<LaunchEntry> LaunchEntries(SteamKeyValues app)
    {
        var entries = new List<LaunchEntry>();
        foreach (var (id, entry) in app.Section("config/launch").Sections)
        {
            var executable = entry.Value("executable")?.Trim() ?? "";
            if (executable.Length == 0) continue;
            var description = entry.Value("description")?.Trim();
            if (string.IsNullOrEmpty(description)) description = entry.Section("description_loc").Value("english")?.Trim() ?? "";
            var config = entry.Section("config");
            entries.Add(new LaunchEntry(
                id,
                executable,
                entry.Value("arguments")?.Trim() ?? "",
                description,
                entry.Value("type")?.Trim() ?? "",
                entry.Value("workingdir")?.Trim() ?? "",
                config.Value("oslist")?.Trim() ?? "",
                config.Value("betakey")?.Trim() ?? ""));
        }
        return entries;
    }

    /// <summary>
    /// The Play-menu entry that starts the game without its anti-cheat, as Steam itself offers it (NBA 2K26: the default is
    /// <c>start_protected_game.exe</c>, Easy Anti-Cheat's bootstrapper, and option1 "NBA 2K26 without EAC (offline only)" is
    /// <c>NBA2K26.exe</c>). <see cref="Option"/> is Steam's own word for it ("option1"), what <c>steam://launch</c> takes.
    /// </summary>
    internal sealed record AntiCheatFreeLaunch(string Option, string Description, string Executable);

    /// <summary>
    /// The entry of <paramref name="entries"/> that avoids the anti-cheat, or null. Only for a game with more than one
    /// Windows entry for every branch (an entry tied to a beta applies only there): a protected one, first in Steam's order
    /// (its program the anti-cheat's bootstrapper, or the other's words saying it is without), and another named by
    /// Steam's "optionN" whose program is not a bootstrapper, whose words never name the anti-cheat as on, and with
    /// positive evidence it skips it: its words say so ("without EAC", "no anti-cheat"), or the protected entry's program
    /// is the bootstrapper this one does not run. "Offline" alone is no evidence ("Play offline with EAC" keeps it), and
    /// an entry that only runs another program (an editor, a benchmark) beside a plain game is not one.
    /// </summary>
    internal static AntiCheatFreeLaunch? WithoutAntiCheat(IReadOnlyList<LaunchEntry> entries)
    {
        var usable = entries.Where(entry => entry.BetaKey.Length == 0 && entry.Type != "none" &&
                (entry.OsList.Length == 0 || entry.OsList.Contains("windows", StringComparison.OrdinalIgnoreCase)) &&
                entry.Executable.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
            .ToList();
        if (usable.Count < 2) return null;
        var main = usable.FirstOrDefault(entry => entry.Type is "default" or "") ?? usable[0];
        foreach (var entry in usable)
        {
            if (ReferenceEquals(entry, main) || !IsOption(entry.Type) || IsAntiCheatBootstrapper(entry.Executable) || SaysWithAntiCheat(entry.Description)) continue;
            if (SaysWithoutAntiCheat(entry.Description) || IsAntiCheatBootstrapper(main.Executable))
                return new AntiCheatFreeLaunch(entry.Type, entry.Description, entry.Executable);
        }
        return null;
    }

    private static bool IsOption(string type) =>
        type.Length is > 6 and <= 9 && type.StartsWith("option", StringComparison.Ordinal) && type[6..].All(char.IsAsciiDigit) && type[6] != '0';

    /// <summary>A program whose only job is to start the anti-cheat and then the game.</summary>
    internal static bool IsAntiCheatBootstrapper(string executable)
    {
        var name = Path.GetFileNameWithoutExtension(executable.Replace('\\', '/').Split('/')[^1]);
        return name.Equals("start_protected_game", StringComparison.OrdinalIgnoreCase) ||
               name.Contains("EasyAntiCheat", StringComparison.OrdinalIgnoreCase) ||
               name.Contains("BattlEye", StringComparison.OrdinalIgnoreCase) ||
               name.EndsWith("_BE", StringComparison.OrdinalIgnoreCase) ||
               name.EndsWith("_EAC", StringComparison.OrdinalIgnoreCase) ||
               name.Equals("BELauncher", StringComparison.OrdinalIgnoreCase) ||
               name.Equals("EACLauncher", StringComparison.OrdinalIgnoreCase);
    }

    private static readonly System.Text.RegularExpressions.Regex AntiCheatWord = new(
        @"(?<![a-z])(EAC|easy\s*anti-?cheat|anti-?cheat|BattlEye)(?![a-z])",
        System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.CultureInvariant);

    private static readonly System.Text.RegularExpressions.Regex WithoutWord = new(
        @"(?<![a-z])(without|no|disabled?|off)(?![a-z])[^.]{0,40}?(?<![a-z])(EAC|easy\s*anti-?cheat|anti-?cheat|BattlEye)(?![a-z])",
        System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.CultureInvariant);

    internal static bool SaysWithoutAntiCheat(string description) => WithoutWord.IsMatch(description);

    /// <summary>Names an anti-cheat and does not say it is without it ("Play with EasyAntiCheat", "Play offline with EAC").</summary>
    private static bool SaysWithAntiCheat(string description) => AntiCheatWord.IsMatch(description) && !SaysWithoutAntiCheat(description);

    /// <summary>One record's key values; the record's single root is "appinfo", and callers read below it.</summary>
    private static SteamKeyValues? ReadRecord(byte[] data, int start, int end, string[] table, View view = View.Full)
    {
        var record = new SteamKeyValues();
        var reader = new RecordReader(data.AsSpan(start, end - start), table.Length);
        ReadSection(ref reader, table, record, view);
        if (!reader.Complete) return null;
        return record.Keys.Count == 1 ? record.Section(record.Keys[0]) : record;
    }

    private enum Visit { Next, FoundAll, Invalid }

    private delegate Visit RecordVisitor(uint appId, int start, int end, string[] table);

    /// <summary>
    /// Walks records until <paramref name="visit"/> stops or finds a bad record. False when the file isn't of a
    /// layout Exo reads or isn't whole (Steam is writing it); records before the damage have been visited.
    /// </summary>
    private static bool EachRecord(byte[] data, RecordVisitor visit)
    {
        if (data.Length < 16) return false;
        return BinaryPrimitives.ReadUInt32LittleEndian(data) switch
        {
            MagicV41 => EachRecordV41(data, visit),
            MagicShard => EachRecordShard(data, visit),
            _ => false,
        };
    }

    private static bool EachRecordV41(byte[] data, RecordVisitor visit)
    {
        var tableOffset = BinaryPrimitives.ReadInt64LittleEndian(data.AsSpan(8));
        if (tableOffset < 16 || tableOffset >= data.Length) return false;
        var endOfApps = (int)tableOffset;
        if (data.Length - endOfApps < 4) return false;
        var count = BinaryPrimitives.ReadInt32LittleEndian(data.AsSpan(endOfApps));
        var table = ReadStringTable(data.AsSpan(endOfApps + 4), count, exact: false);
        if (table.Length == 0) return false;
        var pos = 16;
        while (pos + 4 <= endOfApps)
        {
            var appId = BinaryPrimitives.ReadUInt32LittleEndian(data.AsSpan(pos));
            pos += 4;
            if (appId == 0) return true;
            if (pos + 4 > endOfApps) return false;
            var size = BinaryPrimitives.ReadUInt32LittleEndian(data.AsSpan(pos));
            pos += 4;
            var blobEnd = pos + (long)size;
            if (blobEnd > endOfApps || pos + 60 > blobEnd) return false;
            var outcome = visit(appId, pos + 60, (int)blobEnd, table);
            if (outcome != Visit.Next) return outcome == Visit.FoundAll;
            pos = (int)blobEnd;
        }
        return false;
    }

    private static bool EachRecordShard(byte[] data, RecordVisitor visit)
    {
        if (data.Length < ShardHeader) return false;
        uint U(int at) => BinaryPrimitives.ReadUInt32LittleEndian(data.AsSpan(at));
        var shard = U(8);
        var shards = U(12);
        var apps = U(16);
        long indexSize = U(20), keyCount = U(24), keySize = U(28), dataSize = U(32);
        if (shards is 0 or > 65536 || shard >= shards || keyCount > int.MaxValue) return false;
        if (ShardHeader + indexSize + keySize + dataSize != data.Length) return false;
        if (keyCount == 0) return apps == 0 && data.Length == ShardHeader;
        var indexEnd = ShardHeader + (int)indexSize;
        var keysEnd = indexEnd + (int)keySize;
        var table = ReadStringTable(data.AsSpan(indexEnd, (int)keySize), (int)keyCount, exact: true);
        if (table.Length == 0) return false;
        ReadOnlySpan<byte> index = data.AsSpan(ShardHeader, (int)indexSize);
        Span<byte> hash = stackalloc byte[SHA1.HashSizeInBytes];
        for (var i = 0u; i < apps; i++)
        {
            if (NextRecord(ref index) is not { } record || record.Size <= hash.Length || (long)record.Offset + record.Size > dataSize)
                return false;
            var start = keysEnd + (int)record.Offset;
            // The record opens with a SHA-1 of the rest: one that doesn't match is a record Steam is still writing.
            SHA1.HashData(data.AsSpan(start + hash.Length, (int)record.Size - hash.Length), hash);
            if (!hash.SequenceEqual(data.AsSpan(start, hash.Length))) return false;
            var outcome = visit(record.AppId, start + hash.Length, start + (int)record.Size, table);
            if (outcome != Visit.Next) return outcome == Visit.FoundAll;
        }
        return index.IsEmpty;
    }

    // The appinfo root can hold 32 nested sections. Steam may write one more end marker after that root closes.
    // A valid hash covers the bytes alone; every reader must also finish at a section boundary.
    private ref struct RecordReader(ReadOnlySpan<byte> data, int keyCount)
    {
        private ReadOnlySpan<byte> _remaining = data;
        private int _depth = data.IsEmpty || data[0] == 8 ? -1 : 0;
        internal byte Kind { get; private set; }
        internal int Key { get; private set; }
        internal ReadOnlySpan<byte> Value { get; private set; }
        internal readonly bool Complete => _remaining.IsEmpty && _depth == 0;

        internal bool Next()
        {
            if (_remaining.IsEmpty) return false;
            Kind = _remaining[0];
            if (Kind == 8)
            {
                _remaining = _remaining[1..];
                if (_depth > 0) _depth--;
                return false;
            }
            if (_remaining.Length < 5) return Invalid();
            Key = BinaryPrimitives.ReadInt32LittleEndian(_remaining[1..]);
            if ((uint)Key >= (uint)keyCount) return Invalid();
            _remaining = _remaining[5..];
            switch (Kind)
            {
                case 0:
                    if (++_depth > 33) return Invalid();
                    return true;
                case 1:
                    var nul = _remaining.IndexOf((byte)0);
                    if (nul < 0) return Invalid();
                    Value = _remaining[..nul];
                    _remaining = _remaining[(nul + 1)..];
                    return true;
                case 5:
                    for (var i = 0; i + 1 < _remaining.Length; i += 2)
                    {
                        if (_remaining[i] != 0 || _remaining[i + 1] != 0) continue;
                        _remaining = _remaining[(i + 2)..];
                        return true;
                    }
                    return Invalid();
                case 2 or 3 or 4 or 6 or 7 or 10:
                    var size = Kind is 7 or 10 ? 8 : 4;
                    if (_remaining.Length < size) return Invalid();
                    Value = _remaining[..size];
                    _remaining = _remaining[size..];
                    return true;
                default:
                    return Invalid();
            }
        }

        internal void SkipSection()
        {
            while (Next())
                if (Kind == 0) SkipSection();
        }

        private bool Invalid()
        {
            _remaining = default;
            _depth = -1;
            return false;
        }
    }

    private enum View { Full, Root, App, Common, Config, Extended, Skip }

    private static View EvidenceField(View parent, string key) => parent switch
    {
        View.Root => key.Equals("appinfo", StringComparison.OrdinalIgnoreCase) ? View.App : View.Full,
        View.App when key.Equals("common", StringComparison.OrdinalIgnoreCase) => View.Common,
        View.App when key.Equals("config", StringComparison.OrdinalIgnoreCase) => View.Config,
        View.App when key.Equals("extended", StringComparison.OrdinalIgnoreCase) => View.Extended,
        View.Common when key.Equals("category", StringComparison.OrdinalIgnoreCase) ||
                         key.Equals("steam_deck_compatibility", StringComparison.OrdinalIgnoreCase) => View.Full,
        View.Config when key.Equals("launch", StringComparison.OrdinalIgnoreCase) => View.Full,
        View.Extended when key.Equals("anti_cheat_support_url", StringComparison.OrdinalIgnoreCase) => View.Full,
        _ => View.Skip,
    };

    private static void ReadSection(ref RecordReader reader, string[] table, SteamKeyValues into, View view)
    {
        while (reader.Next())
        {
            var key = table[reader.Key];
            var child = view == View.Full ? View.Full : EvidenceField(view, key);
            if (child == View.Skip)
            {
                // FromAppInfo also needs to distinguish an empty common section from one containing only unrelated keys.
                if (view == View.Common && reader.Kind is 0 or 1 or 2 or 7 or 10 && into.Keys.Count == 0) into.Set(key, "");
                if (reader.Kind == 0) reader.SkipSection();
                continue;
            }
            switch (reader.Kind)
            {
                case 0:
                    ReadSection(ref reader, table, into.Add(key), child);
                    break;
                case 1:
                    into.Set(key, Encoding.UTF8.GetString(reader.Value));
                    break;
                case 2:
                    into.Set(key, BinaryPrimitives.ReadInt32LittleEndian(reader.Value).ToString(System.Globalization.CultureInfo.InvariantCulture));
                    break;
                case 7:
                case 10:
                    into.Set(key, reader.Kind == 7
                        ? BinaryPrimitives.ReadUInt64LittleEndian(reader.Value).ToString(System.Globalization.CultureInfo.InvariantCulture)
                        : BinaryPrimitives.ReadInt64LittleEndian(reader.Value).ToString(System.Globalization.CultureInfo.InvariantCulture));
                    break;
            }
        }
    }

    /// <summary>The key table's indexes of the keys a name read looks for (-1: not in this file).</summary>
    private sealed class Keys
    {
        public readonly int Common = -1, Name = -1, Type = -1, ParentAppId = -1, Parent = -1, Genres = -1, Category = -1;
        public readonly int Depots = -1, Config = -1, OsList = -1, OsArch = -1, Language = -1, LowViolence = -1;
        public readonly int Optional = -1, DlcAppId = -1, SharedInstall = -1, Manifests = -1, Public = -1, Size = -1;
        public readonly int Download = -1, MaxSize = -1;

        // Later writes win in this backwards walk, so a repeated name still refers to its first index.
        // Steam uses both parent and the older parentappid for a DLC's base game.
        public Keys(string[] table)
        {
            for (var i = table.Length - 1; i >= 0; i--)
            {
                switch (table[i])
                {
                    case "common": Common = i; break;
                    case "name": Name = i; break;
                    case "type": Type = i; break;
                    case "parentappid": ParentAppId = i; break;
                    case "parent": Parent = i; break;
                    case "genres": Genres = i; break;
                    case "category": Category = i; break;
                    case "depots": Depots = i; break;
                    case "config": Config = i; break;
                    case "oslist": OsList = i; break;
                    case "osarch": OsArch = i; break;
                    case "language": Language = i; break;
                    case "lowviolence": LowViolence = i; break;
                    case "optional": Optional = i; break;
                    case "dlcappid": DlcAppId = i; break;
                    case "sharedinstall": SharedInstall = i; break;
                    case "manifests": Manifests = i; break;
                    case "public": Public = i; break;
                    case "size": Size = i; break;
                    case "download": Download = i; break;
                    case "maxsize": MaxSize = i; break;
                }
            }
        }
    }

    /// <summary>What one record's <c>common</c> and <c>depots</c> say.</summary>
    private sealed class Found
    {
        public string? Name, Type, ParentAppId;
        public uint Tags;
        public List<long>? DepotSizes;
        public long TotalSizeBytes;
        public long TotalDownloadBytes;

        public void AddDepot(long diskBytes, long downloadBytes)
        {
            if (diskBytes <= 0) return;
            DepotSizes ??= [];
            // Depots of identical size are regional/buyer variants of the same content.
            if (DepotSizes.Contains(diskBytes)) return;
            DepotSizes.Add(diskBytes);
            TotalSizeBytes += diskBytes;
            if (downloadBytes > 0) TotalDownloadBytes += downloadBytes;
        }
    }

    private struct DepotInfo
    {
        public bool Excluded;
        public long PublicSize;
        public long PublicDownload;
        public long MaxSize;
    }

    private enum Section { Other, Common, Genres, Category, Depots }
    private enum DepotSection { Root, Config, Manifests, Public, Other }

    private static void WalkDict(ref RecordReader reader, string[] table, Keys keys, Section section, Found found)
    {
        var inCommon = section == Section.Common;
        while (reader.Next())
        {
            var key = reader.Key;
            switch (reader.Kind)
            {
                case 0:
                    if (section == Section.Depots && IsDepotKey(table, key))
                    {
                        var depot = new DepotInfo();
                        WalkDepot(ref reader, keys, ref depot, DepotSection.Root);
                        if (!depot.Excluded)
                        {
                            var disk = depot.PublicSize > 0 ? depot.PublicSize : depot.MaxSize;
                            if (disk > 0) found.AddDepot(disk, depot.PublicDownload);
                        }
                        break;
                    }
                    var inner = key == keys.Common ? Section.Common
                        : key == keys.Depots && section == Section.Other ? Section.Depots
                        : inCommon && key == keys.Genres ? Section.Genres
                        : inCommon && key == keys.Category ? Section.Category
                        : Section.Other;
                    WalkDict(ref reader, table, keys, inner, found);
                    break;
                case 1:
                    var bytes = reader.Value;
                    if (section == Section.Genres)
                    {
                        if (int.TryParse(bytes, System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out var genre))
                            found.Tags |= SteamAppTags.Genre(genre);
                    }
                    else if (section == Section.Category)
                    {
                        if (Encoding.UTF8.GetString(bytes).Trim() != "0") AddCategory(found, table, key);
                    }
                    else if (inCommon)
                    {
                        if (key == keys.Name && found.Name is null) found.Name = Encoding.UTF8.GetString(bytes);
                        else if (key == keys.Type && found.Type is null) found.Type = Encoding.UTF8.GetString(bytes);
                        else if (IsParentKey(key, keys.ParentAppId, keys.Parent) && found.ParentAppId is null)
                        {
                            var parent = Encoding.UTF8.GetString(bytes).Trim();
                            if (parent.Length > 0 && parent != "0") found.ParentAppId = parent;
                        }
                    }
                    break;
                case 2:
                    var number = BinaryPrimitives.ReadUInt32LittleEndian(reader.Value);
                    if (section == Section.Genres) found.Tags |= SteamAppTags.Genre((int)number);
                    else if (section == Section.Category && number != 0) AddCategory(found, table, key);
                    if (inCommon && IsParentKey(key, keys.ParentAppId, keys.Parent) && found.ParentAppId is null && number != 0)
                        found.ParentAppId = number.ToString();
                    break;
            }
        }
    }

    private static void WalkDepot(ref RecordReader reader, Keys keys, ref DepotInfo depot, DepotSection section)
    {
        while (reader.Next())
        {
            var key = reader.Key;
            switch (reader.Kind)
            {
                case 0:
                    var inner = section switch
                    {
                        DepotSection.Root when key == keys.Config => DepotSection.Config,
                        DepotSection.Root when key == keys.Manifests => DepotSection.Manifests,
                        DepotSection.Manifests when key == keys.Public => DepotSection.Public,
                        _ => DepotSection.Other,
                    };
                    WalkDepot(ref reader, keys, ref depot, inner);
                    break;
                case 1:
                    var bytes = reader.Value;
                    if (section == DepotSection.Root)
                    {
                        if (key == keys.DlcAppId || key == keys.SharedInstall)
                        {
                            var value = Encoding.UTF8.GetString(bytes).Trim();
                            if (value.Length > 0 && value != "0") depot.Excluded = true;
                        }
                        else if (key == keys.MaxSize && TryParsePositiveLong(Encoding.UTF8.GetString(bytes), out var maxSize))
                            depot.MaxSize = maxSize;
                    }
                    else if (section == DepotSection.Config)
                    {
                        if (key != keys.OsList && key != keys.OsArch && key != keys.Language && key != keys.LowViolence && key != keys.Optional) break;
                        var value = Encoding.UTF8.GetString(bytes).Trim();
                        if (key == keys.OsList && value.Length > 0 && !value.Contains("windows", StringComparison.OrdinalIgnoreCase))
                            depot.Excluded = true;
                        else if (key == keys.OsArch && value == "32")
                            depot.Excluded = true;
                        else if (key == keys.Language && value.Length > 0 && !value.Equals("english", StringComparison.OrdinalIgnoreCase))
                            depot.Excluded = true;
                        else if ((key == keys.LowViolence || key == keys.Optional) && value == "1")
                            depot.Excluded = true;
                    }
                    else if (section == DepotSection.Public)
                    {
                        if (key == keys.Size && TryParsePositiveLong(Encoding.UTF8.GetString(bytes), out var sz))
                            depot.PublicSize = sz;
                        else if (key == keys.Download && TryParsePositiveLong(Encoding.UTF8.GetString(bytes), out var dl))
                            depot.PublicDownload = dl;
                    }
                    break;
                case 2:
                    var number = BinaryPrimitives.ReadUInt32LittleEndian(reader.Value);
                    if (section == DepotSection.Root)
                    {
                        if ((key == keys.DlcAppId || key == keys.SharedInstall) && number != 0)
                            depot.Excluded = true;
                        else if (key == keys.MaxSize && number > 0)
                            depot.MaxSize = number;
                    }
                    else if (section == DepotSection.Config)
                    {
                        if (key == keys.OsArch && number == 32) depot.Excluded = true;
                        else if ((key == keys.LowViolence || key == keys.Optional) && number == 1) depot.Excluded = true;
                    }
                    else if (section == DepotSection.Public)
                    {
                        if (key == keys.Size && number > 0) depot.PublicSize = number;
                        else if (key == keys.Download && number > 0) depot.PublicDownload = number;
                    }
                    break;
                case 7:
                case 10:
                    var wide = reader.Kind == 7
                        ? (long)Math.Min((ulong)long.MaxValue, BinaryPrimitives.ReadUInt64LittleEndian(reader.Value))
                        : BinaryPrimitives.ReadInt64LittleEndian(reader.Value);
                    if (wide > 0)
                    {
                        if (section == DepotSection.Root && key == keys.MaxSize) depot.MaxSize = wide;
                        else if (section == DepotSection.Public && key == keys.Size) depot.PublicSize = wide;
                        else if (section == DepotSection.Public && key == keys.Download) depot.PublicDownload = wide;
                    }
                    break;
            }
        }
    }

    private static bool IsDepotKey(string[] table, int key)
    {
        if (key < 0 || key >= table.Length) return false;
        var name = table[key];
        if (name.Length == 0 || name.Length > 10) return false;
        foreach (var ch in name)
            if (ch is < '0' or > '9') return false;
        return true;
    }

    private static bool TryParsePositiveLong(string value, out long parsed) =>
        long.TryParse(value.Trim(), System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out parsed) && parsed > 0;

    /// <summary>A category is its key ("category_9"), set to 1.</summary>
    private static void AddCategory(Found found, string[] table, int key)
    {
        if (key >= 0 && key < table.Length && table[key].StartsWith("category_", StringComparison.Ordinal) &&
            int.TryParse(table[key].AsSpan("category_".Length), System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out var category))
            found.Tags |= SteamAppTags.Category(category);
    }

    private static bool IsParentKey(int key, int parentAppIdIdx, int parentIdx) =>
        (parentAppIdIdx >= 0 && key == parentAppIdIdx) || (parentIdx >= 0 && key == parentIdx);

    private static string[] ReadStringTable(ReadOnlySpan<byte> bytes, int count, bool exact)
    {
        if (count is < 1 or > 1_000_000 || count > bytes.Length) return [];
        var table = new string[count];
        for (var i = 0; i < count; i++)
        {
            var end = bytes.IndexOf((byte)0);
            if (end < 0) return [];
            table[i] = Encoding.UTF8.GetString(bytes[..end]);
            bytes = bytes[(end + 1)..];
        }
        return exact && !bytes.IsEmpty ? [] : table;
    }
}
