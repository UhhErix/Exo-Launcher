using System.Text.Json;
using System.Text.Json.Serialization;

namespace ExoLauncher.Services;

/// <summary>
/// Keep: the one record of what Exo wrote into a store client's files, so a quiet pass can put every value back as it was.
/// This file is the record and its store: keep.json in Exo's data folder, per PC (it goes into the backup, and is never
/// merged into another PC by sync: paths and device ids mean nothing there). Each entry is one value Exo wrote: what it
/// replaced (<see cref="KeepHeld"/>).
/// Ways it could fail, each with a test: a half-written file or an empty one drops every other account's undo data (saved
/// beside, flushed, then swapped in with a copy of the last good one kept; an unreadable file is set aside, never read as
/// "nothing kept"; one another program holds is neither set aside nor saved over); two writers lose each other's change
/// (one lock); a newer Exo's record is read and never saved over.
/// </summary>
internal static class Keep
{
    internal const int Version = 1;

    private static readonly Lock Gate = new();

    /// <summary>A record written by a newer Exo was found and said so already.</summary>
    private static bool NewerSaid;

    private static readonly AsyncLocal<string?> ForcedPath = new();

    /// <summary>Tests only: the record lives at this path for the rest of this test's flow, until disposed.</summary>
    internal static IDisposable ForcePathForTest(string path)
    {
        var previous = ForcedPath.Value;
        ForcedPath.Value = path;
        return new Restore(() => ForcedPath.Value = previous);
    }

    private sealed class Restore(Action undo) : IDisposable
    {
        public void Dispose() => undo();
    }

    internal static string Path => ForcedPath.Value ?? System.IO.Path.Combine(PathHelper.AppDataDir, "keep.json");

    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web)
    {
        WriteIndented = false,
        AllowDuplicateProperties = false,
        RespectNullableAnnotations = true,
        Converters = { new JsonStringEnumConverter(JsonNamingPolicy.CamelCase) },
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };

    /// <summary>The whole record: what a store client's quiet values held before Exo's first write of each, by client and account ("steam/&lt;account id&gt;").</summary>
    internal sealed class Doc
    {
        [JsonRequired] public int Version { get; set; } = Keep.Version;
        /// <summary>What a store client's quiet values held before Exo's first write of each, by client and account ("steam/&lt;account id&gt;").</summary>
        [JsonIgnore] public Dictionary<string, KeepStore> Stores { get; } = new(StringComparer.Ordinal);
        [JsonExtensionData] public Dictionary<string, JsonElement>? Other { get; set; }

        [JsonRequired, JsonPropertyName("stores")]
        public Dictionary<string, JsonElement> StoreData
        {
            get => Stores.ToDictionary(e => e.Key, e => e.Value.Unreadable ?? JsonSerializer.SerializeToElement(e.Value, Json));
            set
            {
                Stores.Clear();
                foreach (var (key, data) in value) Stores[key] = KeepStore.Read(data);
            }
        }
    }

    /// <summary>
    /// One store client's account: every value Exo's quiet wrote into the client's files, with what it held before the first
    /// write (Off returns exactly that). Per PC like the rest of the record; nothing here is synced.
    /// </summary>
    internal sealed class KeepStore
    {
        /// <summary>By target (file, section path and key): what the value held.</summary>
        [JsonRequired] public Dictionary<string, KeepHeld> Held { get; set; } = new(StringComparer.Ordinal);
        [JsonExtensionData] public Dictionary<string, JsonElement>? Other { get; set; }
        internal JsonElement? Unreadable { get; private init; }

        internal static KeepStore Read(JsonElement data)
        {
            try
            {
                if (data.Deserialize<KeepStore>(Json) is { } store && store.Held.Values.All(value => value is not null))
                    return store;
            }
            catch (JsonException) { }
            return new KeepStore { Unreadable = data };
        }
    }

    /// <summary>
    /// What one value held before Exo's first write: its text as the file had it (<see cref="Raw"/>), or nothing
    /// (<see cref="Absent"/>, with how many of its sections the file had, so a section Exo added goes with it).
    /// </summary>
    internal sealed class KeepHeld
    {
        [JsonRequired] public string File { get; set; } = "";
        [JsonRequired] public string[] Path { get; set; } = [];
        [JsonRequired] public string Key { get; set; } = "";
        [JsonRequired] public bool Absent { get; set; }
        [JsonRequired] public string Raw { get; set; } = "";
        [JsonRequired] public int Depth { get; set; }
        [JsonExtensionData] public Dictionary<string, JsonElement>? Other { get; set; }
    }

    /// <summary>An empty record when none exists, null when locked. A damaged file falls back to the last good copy.</summary>
    internal static Doc? Load()
    {
        lock (Gate) return LoadLocked();
    }

    /// <summary>
    /// Whether the record can be read at all: false when another program holds it, which means an empty document is not "nothing
    /// kept" and nothing may be written over what it holds.
    /// </summary>
    internal static bool Available()
    {
        lock (Gate) return LoadLocked() is not null;
    }

    /// <summary>
    /// The record as it is now, or null when it is there but cannot be read at all (another program holds it): nothing is then
    /// known about it, so nothing is set aside and nothing is saved over it. An unreadable one (empty, not JSON) is set aside
    /// and the last good copy used; a newer Exo's is returned as it is, never saved over.
    /// </summary>
    private static Doc? LoadLocked() => LoadLocked(out _);

    /// <summary>A backup may be the only valid source. When it is, the primary must still be absent at promotion.</summary>
    private readonly record struct Snapshot(string Name, byte[] Bytes);

    private static Doc? LoadLocked(out Snapshot? original)
    {
        original = null;
        foreach (var path in new[] { Path, Path + ".bak" })
        {
            try
            {
                if (!File.Exists(path)) continue;
                var bytes = File.ReadAllBytes(path);
                if (bytes.Length > 0)
                {
                    using var reader = new StreamReader(new MemoryStream(bytes), new System.Text.UTF8Encoding(false, true));
                    var doc = ReadRecord(reader.ReadToEnd());
                    if (doc is null) return null;
                    original = new Snapshot(path, bytes);
                    if (doc.Version > Version && !NewerSaid)
                    {
                        NewerSaid = true;
                        AppLog.Warn($"Keep: the record was written by a newer Exo (version {doc.Version}), so it is read and never saved over.");
                    }
                    return doc;
                }
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Text.DecoderFallbackException)
            {
                // Held by another program: what it holds is unknown, so neither the last good copy nor an empty one stands in for it.
                AppLog.Warn($"Keep: the record couldn't be read: {ex.GetType().Name}");
                return null;
            }
            catch (JsonException ex)
            {
                AppLog.Warn($"Keep: the record couldn't be read: {ex.GetType().Name}");
            }
            // Set aside, never overwritten as if there had been nothing: the next save keeps the last good copy beside it.
            if (path != Path || !SetAside()) return null;
        }
        return File.Exists(Path + ".unreadable") ? null : new Doc();
    }

    private static Doc? ReadRecord(string text)
    {
        using var json = JsonDocument.Parse(text);
        try
        {
            return json.RootElement.Deserialize<Doc>(Json) is { Version: >= 1 } doc ? doc : null;
        }
        catch (JsonException ex)
        {
            AppLog.Warn($"Keep: the record has missing or invalid fields: {ex.GetType().Name}");
            return null;
        }
    }

    private static bool SetAside()
    {
        try
        {
            File.Move(Path, Path + ".unreadable", overwrite: true);
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"Keep: couldn't set aside the unreadable record: {ex.GetType().Name}");
            return false;
        }
    }

    /// <summary>Save originals first; undo only this attempt if the guarded replacement fails or is refused.</summary>
    internal static bool Update(Action<Doc> change, Func<bool>? apply = null, Func<Doc, bool>? guard = null)
    {
        lock (Gate)
        {
            if (LoadLocked(out var before) is not { } doc || doc.Version > Version || guard?.Invoke(doc) == false) return false;
            change(doc);
            var written = JsonSerializer.SerializeToUtf8Bytes(doc, Json);
            if (!SaveLocked(written, before)) return false;
            if (apply is null) return true;
            var committed = false;
            try
            {
                committed = apply();
                return committed;
            }
            finally
            {
                if (!committed && !SaveLocked(before?.Bytes ?? JsonSerializer.SerializeToUtf8Bytes(new Doc(), Json),
                        new Snapshot(Path, written), rotateBackup: false))
                    AppLog.Warn("Keep: couldn't remove an uncommitted change.");
            }
        }
    }

    private static bool SaveLocked(byte[] bytes, Snapshot? source, bool rotateBackup = true)
    {
        try
        {
            AtomicFile.WriteAllBytes(Path, bytes, flushToDisk: true, backupPath: rotateBackup ? Path + ".bak" : null,
                beforePromote: _ =>
                {
                    if ((source?.Name != Path && File.Exists(Path)) ||
                        (source is null && File.Exists(Path + ".bak")) ||
                        (source is { } expected && !File.ReadAllBytes(expected.Name).AsSpan().SequenceEqual(expected.Bytes)))
                        throw new IOException("Keep changed before replacement.");
                });
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"Keep: the record couldn't be saved: {ex.GetType().Name}");
            return false;
        }
    }

    internal static string ExoVersion { get; } = typeof(Keep).Assembly.GetName().Version?.ToString(3) ?? "";
}
