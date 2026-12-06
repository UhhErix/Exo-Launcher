using System.Text.Json;
using System.Text.Json.Serialization;
using ExoLauncher.Helpers;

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

    /// <summary>Tests only: a record of this test's own, in a new folder, along with the path it lives at.</summary>
    internal static IDisposable RecordForTest(out string path)
    {
        var folder = System.IO.Path.Combine(System.IO.Path.GetTempPath(), "keep-record-" + Guid.NewGuid().ToString("N"));
        path = System.IO.Path.Combine(folder, "keep.json");
        return ForcePathForTest(path);
    }

    /// <summary>Tests only: the record cannot be saved for the rest of this test's flow, until disposed.</summary>
    internal static IDisposable FailSavesForTest()
    {
        var previous = FailingSave.Value;
        FailingSave.Value = true;
        return new Restore(() => FailingSave.Value = previous);
    }

    private static readonly AsyncLocal<bool> FailingSave = new();

    /// <summary>Tests only: the next <paramref name="count"/> reads of the record fail as one another program holds it does, until disposed.</summary>
    internal static IDisposable FailReadsForTest(int count)
    {
        var previous = FailingReads.Value;
        FailingReads.Value = count;
        return new Restore(() => FailingReads.Value = previous);
    }

    private static readonly AsyncLocal<int> FailingReads = new();

    private sealed class Restore(Action undo) : IDisposable
    {
        public void Dispose() => undo();
    }

    internal static string Path => ForcedPath.Value ?? System.IO.Path.Combine(PathHelper.AppDataDir, "keep.json");

    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web)
    {
        WriteIndented = false,
        Converters = { new JsonStringEnumConverter(JsonNamingPolicy.CamelCase) },
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };

    /// <summary>The whole record: what a store client's quiet values held before Exo's first write of each, by client and account ("steam/&lt;account id&gt;").</summary>
    internal sealed class Doc
    {
        public int Version { get; set; } = Keep.Version;
        /// <summary>What a store client's quiet values held before Exo's first write of each, by client and account ("steam/&lt;account id&gt;").</summary>
        public Dictionary<string, KeepStore> Stores { get; set; } = new(StringComparer.Ordinal);
    }

    /// <summary>
    /// One store client's account: every value Exo's quiet wrote into the client's files, with what it held before the first
    /// write (Off returns exactly that). Per PC like the rest of the record; nothing here is synced.
    /// </summary>
    internal sealed class KeepStore
    {
        /// <summary>By target (file, section path and key): what the value held.</summary>
        public Dictionary<string, KeepHeld> Held { get; set; } = new(StringComparer.Ordinal);
    }

    /// <summary>
    /// What one value held before Exo's first write: its text as the file had it (<see cref="Raw"/>), or nothing
    /// (<see cref="Absent"/>, with how many of its sections the file had, so a section Exo added goes with it).
    /// </summary>
    internal sealed class KeepHeld
    {
        public string File { get; set; } = "";
        public string[] Path { get; set; } = [];
        public string Key { get; set; } = "";
        public bool Absent { get; set; }
        public string Raw { get; set; } = "";
        public int Depth { get; set; }
    }

    /// <summary>The record as it is now; an empty one when there is none. An unreadable one is set aside and the last good copy used.</summary>
    internal static Doc Load()
    {
        lock (Gate) return LoadLocked() ?? new Doc();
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
    private static Doc? LoadLocked()
    {
        if (FailingReads.Value > 0)
        {
            FailingReads.Value--;
            AppLog.Warn("Keep: the record couldn't be read: IOException");
            return null;
        }
        foreach (var path in new[] { Path, Path + ".bak" })
        {
            try
            {
                if (!File.Exists(path)) continue;
                var text = File.ReadAllText(path);
                if (text.Length > 0 && JsonSerializer.Deserialize<Doc>(text, Json) is { } doc)
                {
                    if (doc.Version > Version && !NewerSaid)
                    {
                        NewerSaid = true;
                        AppLog.Warn($"Keep: the record was written by a newer Exo (version {doc.Version}), so it is read and never saved over.");
                    }
                    return doc;
                }
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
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
            if (path == Path) SetAside();
        }
        return new Doc();
    }

    private static void SetAside()
    {
        try { if (File.Exists(Path)) File.Move(Path, Path + ".unreadable", overwrite: true); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { /* left where it is */ }
    }

    /// <summary>Changes the record under the lock and saves it; false when it couldn't be read, or is a newer Exo's, or couldn't be saved.</summary>
    internal static bool Update(Action<Doc> change)
    {
        lock (Gate)
        {
            if (LoadLocked() is not { } doc || doc.Version > Version) return false;
            change(doc);
            return SaveLocked(doc);
        }
    }

    private static bool SaveLocked(Doc doc)
    {
        if (FailingSave.Value) return false;
        try
        {
            AtomicFile.WriteJson(Path, doc, Json, flushToDisk: true, backupPath: Path + ".bak");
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
