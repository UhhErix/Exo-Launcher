using ExoLauncher.Services;

namespace ExoLauncher.Adapters;

/// <summary>
/// The part of a Steam pass that keeps Steam's quiet values: written while Steam is closed, each with what it held before
/// Exo's first write recorded in Keep (<see cref="Keep.KeepStore"/>, "steam/&lt;account id&gt;"), read back from the disk
/// after the write, written again whenever Steam, an update or Steam Cloud changed one back, and put back by Off or uninstall
/// as it was where it still holds Exo's value (a key that was absent is removed, with a section only Exo added). While quiet is off nothing is written
/// but the put back. The caller decides that Steam is closed; nothing here closes it.
/// Ways it could fail, each with a test: a value overwritten with nothing recorded of it; a record made after the write
/// (a crash between leaves a change that cannot be undone); a record overwritten by a second write with Exo's own value
/// as "before"; a write Steam did not take reported as taken; Off that leaves a key, an added section or a changed byte
/// elsewhere in the file; Off that forgets values it did not put back; quiet written while it is off.
/// </summary>
internal static class StoreQuietPass
{
    internal const string Client = "steam";

    private sealed record Position(string Account, bool Local, string Path);

    private static IEnumerable<Position> Files(string root)
    {
        foreach (var account in StoreQuiet.Accounts(root))
        {
            var id = Path.GetFileName(account);
            yield return new Position(id, false, Path.Combine(account, "7", "remote", "sharedconfig.vdf"));
            yield return new Position(id, true, Path.Combine(account, "config", "localconfig.vdf"));
        }
    }

    private static string Target(bool local, string[] path, string key) =>
        (local ? "local" : "shared") + "|" + string.Join('/', path) + "|" + key;

    private static bool Trusted(Keep.KeepStore store)
    {
        if (store.Unreadable is not null) return false;
        foreach (var (target, held) in store.Held)
        {
            var local = held.File == "local";
            if (held.Other is { Count: > 0 } || held.File is not ("local" or "shared") || target != Target(local, held.Path, held.Key) ||
                !StoreQuiet.Manages(local, held.Path, held.Key) || held.Depth < 1 || held.Depth > held.Path.Length ||
                (held.Absent ? held.Raw.Length != 0 || held.Key == "FriendsUIJSON" : held.Depth != held.Path.Length))
                return false;
            for (var i = 0; i < held.Raw.Length; i++)
            {
                if (held.Raw[i] is '"' or '\0') return false;
                if (held.Raw[i] == '\\' && ++i == held.Raw.Length) return false;
            }
        }
        return true;
    }

    private static bool Matches(Keep.Doc? doc, string key, List<KeyValuePair<string, Keep.KeepHeld>> expected)
    {
        if (doc is not { Version: <= Keep.Version } || !doc.Stores.TryGetValue(key, out var store) || !Trusted(store)) return false;
        foreach (var (target, prior) in expected)
        {
            if (!store.Held.TryGetValue(target, out var now) || now.File != prior.File || now.Key != prior.Key ||
                now.Depth != prior.Depth || now.Absent != prior.Absent || now.Raw != prior.Raw || !now.Path.SequenceEqual(prior.Path))
                return false;
        }
        return true;
    }

    /// <summary>Files needing a write, or null when the journal is unavailable and a retry must stay armed.</summary>
    internal static int? Pending(string root, bool wanted)
    {
        if (wanted)
        {
            var edits = StoreQuiet.SteamEdits(root, out var unavailable);
            return unavailable ? null : edits.Count;
        }
        if (Keep.Load() is not { Version: <= Keep.Version, Stores: { } record }) return null;
        var count = Files(root).Count(file => File.Exists(file.Path) &&
            record.TryGetValue(Client + "/" + file.Account, out var store) && Trusted(store) &&
            store.Held.Values.Any(held => held.File == Name(file.Local)));
        if (count == 0 && record.Any(entry => entry.Key.StartsWith(Client + "/", StringComparison.Ordinal) && !Trusted(entry.Value)))
            return null;
        return count;
    }

    private static string Name(bool local) => local ? "local" : "shared";

    /// <summary>
    /// One pass with Steam closed. <paramref name="wanted"/>: Exo's quiet values are put in wherever a file does not hold them.
    /// Not wanted: what the record holds goes back. Returns the files written and the values a write did not take, by key.
    /// </summary>
    internal static (int Written, IReadOnlyList<string> NotTaken) Run(string root, bool wanted)
    {
        if (HostMode.IsDisposable) return (0, []);
        return Run(root, wanted, static () => !ProcessHelper.IsProcessRunning("steam"));
    }

    /// <summary>Check again at each file replacement: Steam may have opened while the originals were being saved.</summary>
    internal static (int Written, IReadOnlyList<string> NotTaken) Run(string root, bool wanted, Func<bool> canWrite)
    {
        if (HostMode.IsDisposable) return (0, []);
        return wanted ? Apply(root, canWrite) : PutBack(root, canWrite);
    }

    private static (int, IReadOnlyList<string>) Apply(string root, Func<bool> canWrite)
    {
        var written = 0;
        var notTaken = new List<string>();
        foreach (var edit in StoreQuiet.SteamEdits(root))
        {
            // Recorded first: a crash after the write must still leave Exo able to put every value back.
            if (!RememberAndWrite(edit, canWrite))
            {
                notTaken.AddRange(edit.Changes.Select(change => change.Key));
                continue;
            }
            written++;
            var back = SteamPlaytime.ReadSharedText(edit.Path) ?? "";
            foreach (var change in edit.Changes)
                if (!Took(back, change)) notTaken.Add(change.Key);
        }
        if (notTaken.Count > 0) AppLog.Warn("Steam: did not keep " + string.Join(", ", notTaken.Distinct()) + " after a write.");
        return (written, notTaken);
    }

    private static bool RememberAndWrite(StoreQuiet.Edit edit, Func<bool> canWrite)
    {
        var key = Client + "/" + edit.Account;
        var held = edit.Changes
            .GroupBy(change => Target(edit.Local, change.Path, change.Key), StringComparer.Ordinal)
            .ToDictionary(group => group.Key, group => Held(edit, group.First()), StringComparer.Ordinal);
        try
        {
            return Keep.Update(doc =>
            {
                var store = doc.Stores.TryGetValue(key, out var existing) ? existing : doc.Stores[key] = new Keep.KeepStore();
                if (!Trusted(store)) throw new InvalidDataException("Invalid Steam quiet settings record.");
                foreach (var (target, was) in held)
                {
                    if (store.Held.TryAdd(target, was) || was.Key != "FriendsUIJSON") continue;
                    var kept = store.Held[target];
                    if (kept.Absent || was.Absent) throw new InvalidDataException("Missing original Steam Friends settings.");
                    if (SteamPutBack.FriendsPriors(SteamPutBack.Unescaped(kept.Raw), SteamPutBack.Unescaped(was.Raw)) is { } priors)
                        kept.Raw = SteamPutBack.Escaped(priors);
                }
                if (!Trusted(store)) throw new InvalidDataException("Invalid original Steam setting.");
            }, () => SteamOverlayConfig.TryWriteUnchanged(edit.Path, edit.Original, edit.Text, canWrite));
        }
        catch (InvalidDataException) { return false; }
    }

    private static bool Took(string text, StoreQuiet.Change change)
    {
        try { return SteamOverlayConfig.Probe(text, change.Path, change.Key).Raw == change.Value; }
        catch (InvalidDataException) { return false; }
    }

    private static Keep.KeepHeld Held(StoreQuiet.Edit edit, StoreQuiet.Change change)
    {
        var (raw, depth) = SteamOverlayConfig.Probe(edit.Original, change.Path, change.Key);
        return new Keep.KeepHeld { File = Name(edit.Local), Path = change.Path, Key = change.Key, Absent = raw is null, Raw = raw ?? "", Depth = depth };
    }

    private static (int, IReadOnlyList<string>) PutBack(string root, Func<bool> canWrite)
    {
        var written = 0;
        var notBack = new List<string>();
        if (Keep.Load() is not { Version: <= Keep.Version, Stores: { } record }) return (0, ["keep.json"]);
        foreach (var file in Files(root))
        {
            var key = Client + "/" + file.Account;
            if (!record.TryGetValue(key, out var store)) continue;
            if (!Trusted(store))
            {
                notBack.Add("keep.json");
                continue;
            }
            var mine = store.Held.Where(entry => entry.Value.File == Name(file.Local)).ToList();
            if (mine.Count == 0 || !File.Exists(file.Path)) continue;
            if (SteamPlaytime.ReadSharedText(file.Path) is not { Length: > 0 } text || !StoreQuiet.HasRoot(text, file.Local))
            {
                notBack.AddRange(mine.Select(entry => entry.Value.Key));
                continue;
            }
            string next;
            List<string> settled;
            try { (next, settled) = Settled(text, mine); }
            catch (InvalidDataException)
            {
                notBack.AddRange(mine.Select(entry => entry.Value.Key));
                continue;
            }
            if (next != text)
            {
                if (!SteamOverlayConfig.TryWriteUnchanged(file.Path, text, next,
                        () => canWrite() && Matches(Keep.Load(), key, mine)))
                {
                    notBack.AddRange(mine.Select(entry => entry.Value.Key));
                    continue;
                }
                written++;
            }
            var back = SteamPlaytime.ReadSharedText(file.Path) ?? "";
            if (back != next || !canWrite())
            {
                notBack.AddRange(mine.Select(entry => entry.Value.Key));
                continue;
            }
            // Only a successful merge settles Friends. Two identical broken JSON values can also compare equal.
            var done = mine.Where(entry => settled.Contains(entry.Key) ||
                (entry.Value.Key != "FriendsUIJSON" && Holds(back, entry.Value))).Select(entry => entry.Key).ToList();
            notBack.AddRange(mine.Where(entry => !done.Contains(entry.Key)).Select(entry => entry.Value.Key));
            if (done.Count == 0) continue;
            // Check both snapshots under the journal lock before releasing a single original.
            if (!Keep.Update(doc =>
            {
                if (!doc.Stores.TryGetValue(key, out var kept)) return;
                foreach (var target in done) kept.Held.Remove(target);
                if (kept.Held.Count == 0 && kept.Other is not { Count: > 0 }) doc.Stores.Remove(key);
            }, guard: doc => Matches(doc, key, mine) && SteamOverlayConfig.SourceStillMatches(file.Path, back)))
                notBack.AddRange(mine.Select(entry => entry.Value.Key));
        }
        if (notBack.Count > 0) AppLog.Warn("Steam: did not put back " + string.Join(", ", notBack.Distinct()) + "; Exo tries again when Steam is closed.");
        return (written, notBack);
    }

    internal static (string Text, List<string> Settled) Settled(string text, IReadOnlyList<KeyValuePair<string, Keep.KeepHeld>> held)
    {
        var settled = new List<string>();
        var back = new List<Keep.KeepHeld>();
        foreach (var (target, value) in held)
        {
            string? now;
            try { now = SteamOverlayConfig.Probe(text, value.Path, value.Key).Raw; }
            catch (InvalidDataException) { continue; }
            if (value.Key == "FriendsUIJSON")
            {
                if (now is not null)
                {
                    if (value.Absent || SteamPutBack.FriendsBack(SteamPutBack.Unescaped(now), SteamPutBack.Unescaped(value.Raw)) is not { } merged)
                        continue;
                    text = SteamOverlayConfig.SetValue(text, value.Path, value.Key, SteamPutBack.Escaped(merged));
                }
                settled.Add(target);
            }
            else if (now is null || now != StoreQuiet.Written(value.Key)) settled.Add(target);
            else back.Add(value);
        }
        return (Restored(text, back), settled);
    }

    /// <summary>The text with every recorded value as it was: the old text back, or the key (and a section only Exo added) gone.</summary>
    internal static string Restored(string text, IEnumerable<Keep.KeepHeld> held)
    {
        foreach (var value in held)
        {
            if (!value.Absent)
            {
                text = SteamOverlayConfig.SetValue(text, value.Path, value.Key, value.Raw);
                continue;
            }
            text = SteamOverlayConfig.RemoveValue(text, value.Path, value.Key);
            for (var depth = value.Path.Length; depth > value.Depth; depth--)
                text = SteamOverlayConfig.RemoveEmptySection(text, value.Path[..depth]);
        }
        return text;
    }

    private static bool Holds(string text, Keep.KeepHeld value)
    {
        try
        {
            var raw = SteamOverlayConfig.Probe(text, value.Path, value.Key).Raw;
            return value.Absent ? raw is null : raw == value.Raw;
        }
        catch (InvalidDataException) { return false; }
    }
}