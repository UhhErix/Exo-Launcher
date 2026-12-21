using System.Text;

namespace ExoLauncher.Adapters;

/// <summary>
/// The Steam overlay's per-game switch, where Steam keeps it: the account's
/// <c>userdata/&lt;id&gt;/config/localconfig.vdf</c> ›
/// <c>UserLocalConfigStore/apps/&lt;app&gt;/OverlayAppEnable</c> ("0" off, "1" on,
/// absent = on), at the store's top level: where Steam's own Properties toggle
/// (<c>SteamClient.Apps.ToggleEnableSteamOverlayForApp</c> in steamui) saves it, and
/// the only place it reads. The same key under <c>Software/Valve/Steam/apps</c> (where
/// play time lives) is ignored: a game set off there still got the overlay.
/// Steam holds the file in memory and writes it as it exits, so a change is
/// written only while Steam is closed. The rest of the file is kept byte for byte.
/// </summary>
internal static class SteamOverlayConfig
{
    internal const string Key = "OverlayAppEnable";
    private static readonly string[] AppsPath = ["UserLocalConfigStore", "apps"];

    /// <summary>The <c>apps</c> section of a localconfig.vdf, parsed once for <see cref="Read"/>.</summary>
    internal static SteamKeyValues Apps(string? text) =>
        string.IsNullOrEmpty(text) ? SteamKeyValues.Empty : SteamKeyValues.ParseText(text).Section(string.Join('/', AppsPath));

    /// <summary>
    /// Validate the switches before deciding ownership, even when the plan would only change the journal.
    /// Steam can repeat unrelated keys. Each managed switch and its parents must have one interpretation.
    /// </summary>
    internal static bool TryApps(string? text, out SteamKeyValues apps)
    {
        apps = SteamKeyValues.Empty;
        if (text is null || !SteamPutBack.Complete(text)) return false;
        try
        {
            var root = SteamKeyValues.ParseText(text);
            if (root.Section(AppsPath[0]) == SteamKeyValues.Empty) return false;
            apps = root.UniqueSection(AppsPath);
            return true;
        }
        catch (InvalidDataException) { return false; }
    }

    internal static bool CanManage(SteamKeyValues apps, string id)
    {
        if (id.Length is 0 or > 10 || !id.All(char.IsAsciiDigit)) return false;
        try
        {
            var app = apps.UniqueSection([id]);
            return app.UniqueValue(Key) is null or "0" or "1" &&
                app.UniqueValue(SteamInputConfig.Key) is null or "0" or "1" or "2";
        }
        catch (InvalidDataException) { return false; }
    }

    internal static bool Matches(string text, IReadOnlyDictionary<string, bool> overlays, IReadOnlyDictionary<string, string> input)
    {
        if (!TryApps(text, out var apps)) return false;
        return overlays.All(pair => CanManage(apps, pair.Key) && Read(apps, pair.Key) == pair.Value) &&
            input.All(pair => CanManage(apps, pair.Key) && SteamInputConfig.Read(apps, pair.Key) == (pair.Value.Length == 0 ? null : pair.Value));
    }

    /// <summary>The game's overlay switch; null when Steam has none written (Steam's default, on).</summary>
    internal static bool? Read(SteamKeyValues apps, string appId) =>
        apps.Section(appId).Value(Key) switch { "0" => false, "1" => true, _ => null };

    /// <summary>
    /// Steam's store categories whose features run in the overlay: 35 In-App Purchases (Steam's purchase window),
    /// 36 Online PvP and 38 Online Co-op (Steam's invite window and joining a friend), 44 Remote Play Together.
    /// </summary>
    private static readonly string[] OverlayCategories = ["category_35", "category_36", "category_38", "category_44"];

    /// <summary>
    /// Whether a game needs the overlay: it sells through Steam, plays online with friends or by Remote Play Together, or
    /// Steam Input maps the controller for it (<paramref name="steamInput"/>; Steam Input works through the overlay).
    /// Everything else runs without it: one hook fewer in the game and the frames it costs.
    /// </summary>
    internal static bool Needed(SteamKeyValues app, bool steamInput) =>
        steamInput || OverlayCategories.Any(category => app.Section("common").Section("category").Value(category) is not null);

    /// <summary>
    /// What Exo writes, and its record afterwards. <paramref name="wanted"/>: each installed game's switch as
    /// <see cref="Needed"/> decides it. The record holds each game's switch as Exo set it ("on"/"off", with "?" while
    /// Steam has not taken it yet), or as the player chose it in Properties ("on="/"off=", which wins over the rule); a
    /// game whose switch was changed in Steam itself after Exo set it is the player's from then on ("!"), so Exo never
    /// fights them.
    /// </summary>
    internal static (Dictionary<string, bool> Writes, Dictionary<string, string> Record) Plan(
        SteamKeyValues apps,
        IReadOnlyDictionary<string, bool> wanted,
        IReadOnlyDictionary<string, string> record,
        IReadOnlySet<string>? paused = null)
    {
        var writes = new Dictionary<string, bool>(StringComparer.Ordinal);
        var next = new Dictionary<string, string>(record, StringComparer.OrdinalIgnoreCase);
        foreach (var (appId, want) in wanted)
        {
            if (paused?.Contains(appId) == true) continue;
            var current = Read(apps, appId);
            var kept = record.GetValueOrDefault(appId);
            if (kept is not null && (kept.EndsWith('!') ||
                kept is "on" or "off" or "on=" or "off=" && current is { } changed && changed != kept.StartsWith("on", StringComparison.Ordinal)))
            {
                next[appId] = ((current ?? true) ? "on" : "off") + "!";
                continue;
            }
            var chosen = kept?.TrimEnd('?') is "on=" or "off=";
            var goal = chosen ? kept!.StartsWith("on", StringComparison.Ordinal) : want;
            var word = (goal ? "on" : "off") + (chosen ? "=" : "");
            if ((current ?? true) != goal)
            {
                writes[appId] = goal;
                word += "?";
            }
            next[appId] = word;
        }
        return (writes, next);
    }

    /// <summary>Steam's global in-game overlay switch in localconfig.vdf; true unless explicitly <c>"0"</c>.</summary>
    internal static bool GlobalEnabled(string? localConfigText)
    {
        if (string.IsNullOrEmpty(localConfigText)) return true;
        var root = SteamKeyValues.ParseText(localConfigText).Section("UserLocalConfigStore");
        var value = root.Section("system").Value("EnableGameOverlay")
            ?? root.Section("Software/Valve/Steam").Value("EnableGameOverlay");
        return value != "0";
    }

    internal static string PriorKey(string accountId, string appId) => $"{accountId}/{appId}";

    /// <summary>Records the pre-Exo VDF value (<c>"1"</c>, <c>"0"</c>, or <c>""</c> for absent) once per account/app before editing.</summary>
    internal static void RecordPriors(
        string accountId,
        SteamKeyValues apps,
        IEnumerable<string> appIds,
        IDictionary<string, string> prior)
    {
        if (string.IsNullOrWhiteSpace(accountId)) return;
        foreach (var appId in appIds)
        {
            if (appId.Length is 0 or > 10 || !appId.All(char.IsAsciiDigit)) continue;
            var key = PriorKey(accountId, appId);
            if (prior.ContainsKey(key)) continue;
            prior[key] = Read(apps, appId) switch { true => "1", false => "0", null => "" };
        }
    }

    /// <summary>Reverses Exo's per-app <c>OverlayAppEnable</c> changes for <paramref name="accountId"/> back to pre-Exo VDF state without touching <c>EnableGameOverlay</c>.</summary>
    internal static string Restore(string text, string accountId, IReadOnlyDictionary<string, string> prior)
    {
        if (string.IsNullOrWhiteSpace(accountId)) return text;
        var prefix = accountId + "/";
        foreach (var (key, original) in prior)
        {
            if (!key.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) continue;
            var appId = key[prefix.Length..];
            if (appId.Length is 0 or > 10 || !appId.All(char.IsAsciiDigit)) continue;
            string[] path = [.. AppsPath, appId];
            text = original.Length == 0 ? RemoveValue(text, path, Key) : SetValue(text, path, Key, original);
        }
        return text;
    }

    /// <summary>Target per-app overlay states after applying explicit player opt-ins and Steam overrides over <paramref name="wanted"/>.</summary>
    internal static Dictionary<string, bool> EffectiveGoals(
        IReadOnlyDictionary<string, bool> wanted,
        IReadOnlyDictionary<string, string> record)
    {
        var goals = new Dictionary<string, bool>(StringComparer.Ordinal);
        foreach (var (appId, want) in wanted)
        {
            var entry = record.GetValueOrDefault(appId)?.TrimEnd('?');
            if (entry is "on!" or "off!") continue;
            goals[appId] = entry is "on=" or "off=" ? entry == "on=" : want;
        }
        return goals;
    }

    /// <summary>Per-app writes needed for an account's VDF to match <paramref name="goals"/>.</summary>
    internal static Dictionary<string, bool> WritesForAccount(
        SteamKeyValues apps,
        IReadOnlyDictionary<string, bool> goals)
    {
        var writes = new Dictionary<string, bool>(StringComparer.Ordinal);
        foreach (var (appId, goal) in goals)
        {
            if ((Read(apps, appId) ?? true) != goal)
                writes[appId] = goal;
        }
        return writes;
    }

    /// <summary>
    /// The file with each game's switch set. A missing game or section is added in
    /// Steam's own layout (tabs, one key per line); nothing else changes.
    /// </summary>
    internal static string Write(string text, IReadOnlyDictionary<string, bool> apps)
    {
        foreach (var (appId, on) in apps)
        {
            if (appId.Length is 0 or > 10 || !appId.All(char.IsAsciiDigit)) throw new ArgumentException("Not a Steam app id.", nameof(apps));
            text = SetValue(text, [.. AppsPath, appId], Key, on ? "1" : "0");
        }
        return text;
    }

    /// <summary>The VDF text with <paramref name="key"/> under <paramref name="path"/> set to <paramref name="value"/> (escaped as Steam writes it).</summary>
    internal static string SetValue(string text, string[] path, string key, string value)
    {
        // Each pass adds one missing section; the path is at most six deep.
        for (var pass = 0; pass <= path.Length; pass++)
        {
            var scan = Scan(text, path, key);
            if (scan.ValueStart >= 0)
                return string.Concat(text.AsSpan(0, scan.ValueStart), scan.Quoted ? value : $"\"{value}\"", text.AsSpan(scan.ValueEnd));
            var depth = scan.Depth;
            var indent = new string('\t', depth);
            if (depth == path.Length)
                return text.Insert(scan.InsertAt, $"{indent}\"{key}\"\t\t\"{value}\"\n");
            text = text.Insert(scan.InsertAt, $"{indent}\"{path[depth]}\"\n{indent}{{\n{indent}}}\n");
        }
        throw new InvalidDataException("localconfig.vdf did not take the section.");
    }

    /// <summary>The VDF text without <paramref name="key"/>'s entry under <paramref name="path"/> (unchanged when it isn't there).</summary>
    internal static string RemoveValue(string text, string[] path, string key)
    {
        var scan = Scan(text, path, key);
        if (scan.ValueStart < 0) return text;
        var quote = scan.Quoted ? 1 : 0;
        return RemovePair(text, scan.KeyStart, scan.KeyEnd, scan.ValueStart - quote, scan.ValueEnd + quote);
    }

    private static string RemovePair(string text, int keyStart, int keyEnd, int valueStart, int valueEnd)
    {
        if (!text.AsSpan(keyEnd, valueStart - keyEnd).IsWhiteSpace())
            return text.Remove(valueStart, valueEnd - valueStart).Remove(keyStart, keyEnd - keyStart);
        var line = text.LastIndexOf('\n', keyStart) + 1;
        var end = text.IndexOf('\n', valueEnd);
        end = end < 0 ? text.Length : end + 1;
        if (text.AsSpan(line, keyStart - line).IsWhiteSpace() && text.AsSpan(valueEnd, end - valueEnd).IsWhiteSpace())
            return text.Remove(line, end - line);
        if (keyStart > 0 && valueEnd < text.Length && !char.IsWhiteSpace(text[keyStart - 1]) && !char.IsWhiteSpace(text[valueEnd]))
            return string.Concat(text.AsSpan(0, keyStart), " ", text.AsSpan(valueEnd));
        return text.Remove(keyStart, valueEnd - keyStart);
    }

    /// <summary>
    /// What the file holds for <paramref name="key"/> under <paramref name="path"/>, as written (the text between the quotes,
    /// escapes kept), or null when the key is absent; and how many of the path's sections the file has (all of them when the
    /// key is there). What a put back needs to return the file to exactly what it was.
    /// </summary>
    internal static (string? Raw, int Depth) Probe(string text, string[] path, string key)
    {
        var scan = Scan(text, path, key);
        return scan.ValueStart >= 0 ? (text[scan.ValueStart..scan.ValueEnd], path.Length) : (null, scan.Depth);
    }

    /// <summary>
    /// The VDF text without the section at <paramref name="path"/> when it is empty (the block <see cref="SetValue"/> adds,
    /// its two braces and nothing between); unchanged when it holds anything or isn't there.
    /// </summary>
    internal static string RemoveEmptySection(string text, string[] path)
    {
        if (path.Length == 0) return text;
        var block = Scan(text, path, null);
        if (block.ValueStart < 0 || !text.AsSpan(block.ValueStart + 1, block.ValueEnd - block.ValueStart - 2).IsWhiteSpace()) return text;
        return RemovePair(text, block.KeyStart, block.KeyEnd, block.ValueStart, block.ValueEnd);
    }

    private readonly record struct Location(int ValueStart, int ValueEnd, int Depth, int InsertAt,
        int KeyStart = -1, int KeyEnd = -1, bool Quoted = false);

    // A null key locates the section itself, including both braces. Scalar spans omit the quotes.
    // Scan to the end: a second matching ancestor can follow the first section's closing brace.
    private static Location Scan(string text, string[] path, string? key)
    {
        var depth = 0;
        var matched = 0;
        // matched follows the open sections; deepest remembers them after they close.
        var deepest = 0;
        var close = text.Length;
        var position = 0;
        Location? found = null;
        while (Next(text, ref position))
        {
            if (text[position] == '}')
            {
                if (depth == 0) throw new InvalidDataException("Unexpected end of a Steam settings section.");
                if (depth == matched)
                {
                    if (matched == deepest) close = position;
                    if (key is null && matched == path.Length && found is { } block)
                        found = block with { ValueEnd = position + 1 };
                    matched--;
                }
                depth--;
                position++;
                continue;
            }

            var keyStart = position;
            if (text[position] == '{') throw new InvalidDataException("Missing Steam settings key.");
            var start = keyStart + (text[position] == '"' ? 1 : 0);
            var end = TokenEnd(text, ref position);
            var keyEnd = position;
            if (!Next(text, ref position) || text[position] == '}') throw new InvalidDataException("Missing Steam settings value.");
            var open = text[position] == '{';
            var valueStart = position;
            var quoted = text[position] == '"';
            if (open) position++;
            else TokenEnd(text, ref position);
            var expected = depth < path.Length ? path[depth] : key;
            if (depth == matched && expected is not null && KeyEquals(text, keyStart, start, end, expected))
            {
                if (open != (depth < path.Length) || depth < deepest || found is not null)
                    throw new InvalidDataException("Ambiguous Steam settings path.");
                if (open)
                {
                    deepest = ++matched;
                    if (matched == path.Length && key is null)
                        found = new(valueStart, -1, matched, -1, keyStart, keyEnd);
                }
                else
                {
                    var quote = quoted ? 1 : 0;
                    found = new(valueStart + quote, position - quote, matched, -1, keyStart, keyEnd, quoted);
                }
            }
            if (open && ++depth > 128) throw new InvalidDataException("Steam settings are nested too deeply.");
        }
        if (depth != 0) throw new InvalidDataException("Steam settings end inside a section.");
        return found ?? new Location(-1, -1, deepest, InsertPoint(text, close));
    }

    private static bool KeyEquals(string text, int keyStart, int start, int end, string expected)
    {
        var name = text.AsSpan(start, end - start);
        return start != keyStart && name.Contains('\\')
            ? SteamKeyValues.ReadToken(text, ref keyStart).Equals(expected, StringComparison.OrdinalIgnoreCase)
            : name.Equals(expected, StringComparison.OrdinalIgnoreCase);
    }

    private static bool Next(string text, ref int position)
    {
        while (position < text.Length)
        {
            if (char.IsWhiteSpace(text[position])) { position++; continue; }
            if (text[position] != '/' || position + 1 == text.Length || text[position + 1] != '/') return true;
            while (position < text.Length && text[position] != '\n') position++;
        }
        return false;
    }

    /// <summary>The start of the line that holds <paramref name="at"/> (a closing brace), so a new line goes above it.</summary>
    private static int InsertPoint(string text, int at)
    {
        var lineStart = at;
        while (lineStart > 0 && text[lineStart - 1] is '\t' or ' ') lineStart--;
        if (lineStart > 0 && text[lineStart - 1] == '\n') return lineStart;
        // A brace that shares its line: break the line first by inserting at the brace itself.
        return at;
    }

    /// <summary>Moves past one token and returns the end of its content (before a closing quote).</summary>
    private static int TokenEnd(string text, ref int position)
    {
        if (text[position] != '"')
        {
            while (position < text.Length && !char.IsWhiteSpace(text[position]) && text[position] is not ('{' or '}' or '"')) position++;
            return position;
        }
        position++;
        while (position < text.Length && text[position] != '"')
            position += text[position] == '\\' && position + 1 < text.Length ? 2 : 1;
        if (position == text.Length) throw new InvalidDataException("Steam settings end inside a quoted value.");
        return position++;
    }

    private static int _skipLogged;

    /// <summary>
    /// Writes the file next to itself and swaps it in, so Steam never reads half of it. The one writer of localconfig.vdf:
    /// the overlay, Steam Input and the quiet settings all come here, so a test instance (<see cref="HostMode"/>) leaves it.
    /// </summary>
    internal static void WriteFile(string path, string text)
    {
        if (HostMode.IsDisposable)
        {
            if (System.Threading.Interlocked.Exchange(ref _skipLogged, 1) == 0)
                AppLog.Info("Steam: a test instance leaves localconfig.vdf and its other Steam files alone.");
            return;
        }
        TryReplace(path, Encoding.UTF8.GetBytes(text), overwrite: true, static () => true);
    }

    private static readonly UTF8Encoding StrictUtf8 = new(false, true);

    internal static bool TryWriteUnchanged(string path, string original, string next, Func<bool> canWrite)
    {
        if (HostMode.IsDisposable || !SteamPutBack.Complete(original) || !SteamPutBack.Complete(next) ||
            !canWrite() || !SourceStillMatches(path, original, out var preamble)) return false;
        byte[] bytes;
        try { bytes = StrictUtf8.GetBytes(preamble ? "\ufeff" + next : next); }
        catch (EncoderFallbackException) { return false; }
        return TryReplace(path, bytes, overwrite: true,
            () => canWrite() && SourceStillMatches(path, original, out var now) && now == preamble);
    }

    internal static bool SourceStillMatches(string path, string original) => SourceStillMatches(path, original, out _);

    private static bool SourceStillMatches(string path, string original, out bool preamble)
    {
        preamble = false;
        try
        {
            using var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read | FileShare.Delete);
            using var reader = new StreamReader(file, StrictUtf8, detectEncodingFromByteOrderMarks: false);
            var text = reader.ReadToEnd();
            preamble = text.StartsWith('\ufeff');
            return text.AsSpan(preamble ? 1 : 0).SequenceEqual(original);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or DecoderFallbackException) { return false; }
    }

    internal static bool TryReplace(string path, byte[] bytes, bool overwrite, Func<bool> canWrite)
    {
        if (HostMode.IsDisposable) return false;
        var tmp = path + "." + Guid.NewGuid().ToString("N") + ".exo-tmp";
        var staged = new FileStream(tmp, FileMode.CreateNew, FileAccess.Write, FileShare.None);
        try
        {
            using (staged) staged.Write(bytes);
            if (!canWrite()) return false;
            File.Move(tmp, path, overwrite);
            return true;
        }
        finally
        {
            if (File.Exists(tmp)) DeletionGate.DeleteFile(tmp);
        }
    }
}
