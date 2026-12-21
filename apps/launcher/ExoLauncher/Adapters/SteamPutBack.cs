using System.Text;
using System.Text.Json.Nodes;
using ExoLauncher.Services;

namespace ExoLauncher.Adapters;

internal static class SteamPutBack
{
    internal sealed record Records(
        Dictionary<string, string> Overlay,
        Dictionary<string, string> OverlayPrior,
        Dictionary<string, string> Input);

    internal static Records Read(JsonNode? settings) => new(
        Strings(settings?["steamOverlay"]),
        Strings(settings?["steamOverlayPrior"]),
        Strings(settings?["steamInput"]));

    internal static bool Pending(JsonNode? settings)
    {
        if (settings is not JsonObject root || InvalidProfiles(root)) return false;
        static bool HasChanges(JsonObject profile) =>
            Strings(profile["steamInput"]).Values.Any(entry => entry.Contains('>')) ||
            Shortcuts(profile).Count > 0 || profile["pendingShortcuts"] is JsonObject;
        return Strings(root["steamOverlayPrior"]).Count > 0 || HasChanges(root) ||
            (root["steamAccounts"] is JsonObject profiles && profiles.Any(p => p.Value is JsonObject values && HasChanges(values)));
    }

    private static bool InvalidProfiles(JsonObject root) =>
        root.TryGetPropertyValue("steamAccounts", out var raw) && raw is not JsonObject;

    private static JsonObject? Profile(JsonObject root, string id, bool single)
    {
        if (root["steamAccounts"] is JsonObject { Count: > 0 } profiles)
            return profiles[id] as JsonObject;
        return single && SteamAccountScope.PriorsBelongTo(id, Strings(root["steamOverlayPrior"]).Keys) ? root : null;
    }

    internal static Dictionary<string, SteamShortcuts.Kept> Shortcuts(JsonNode? settings) =>
        ParseShortcuts(settings?["steamShortcuts"]);

    private static Dictionary<string, SteamShortcuts.Kept> ParseShortcuts(JsonNode? values)
    {
        var record = new Dictionary<string, SteamShortcuts.Kept>(StringComparer.OrdinalIgnoreCase);
        foreach (var (gameId, value) in Strings(values))
            if (value.TrimEnd('!').Split(':') is [var id, var stamp]
                && uint.TryParse(id, System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out var appId)
                && uint.TryParse(stamp, System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out var s))
                record[gameId] = new SteamShortcuts.Kept(appId, s);
        return record;
    }

    internal static (int Written, bool Settled) TakeOutShortcuts(string root, JsonNode? settings, Func<bool> canWrite)
    {
        if (HostMode.IsDisposable || settings is not JsonObject doc || InvalidProfiles(doc)) return (0, false);
        var accounts = StoreQuiet.Accounts(root).ToList();
        var written = 0;
        var settled = false;
        foreach (var account in accounts)
        {
            var id = Path.GetFileName(account);
            if (Profile(doc, id, accounts.Count == 1) is not { } profile) continue;
            var path = Path.Combine(account, "config", "shortcuts.vdf");
            var values = profile["steamShortcuts"];
            var pending = profile["pendingShortcuts"];
            if (values is null && pending is null) continue;
            try
            {
                if (!canWrite() || !SteamShortcutJournal.TryRead(path, out var file)) continue;
                if (pending is not null)
                {
                    if (pending is not JsonObject change || change["before"] is not JsonValue before ||
                        change["after"] is not JsonValue after || !before.TryGetValue<string>(out var original) ||
                        !after.TryGetValue<string>(out var replacement)) continue;
                    var stamp = SteamShortcutJournal.Stamp(file);
                    if (stamp == replacement && change["record"] is JsonObject nextRecord) values = nextRecord;
                    else if (stamp != original) continue;
                }
                var record = ParseShortcuts(values);
                if (values is not null && (values is not JsonObject known || record.Count != known.Count)) continue;
                if (record.Count == 0 && pending is null) continue;
                var expected = file;
                if (file is not null && SteamShortcuts.Plan(file, [], record).File is { } next)
                {
                    if (!SteamOverlayConfig.TryReplace(path, next, overwrite: true,
                            () => canWrite() && SteamShortcutJournal.Matches(path, file) && canWrite() && SteamShortcutJournal.Matches(path, file))) continue;
                    expected = next;
                    written++;
                }
                if (!canWrite() || !SteamShortcutJournal.Matches(path, expected) ||
                    !canWrite() || !SteamShortcutJournal.Matches(path, expected)) continue;
                profile.Remove("steamShortcuts");
                profile.Remove("pendingShortcuts");
                settled = true;
            }
            catch (Exception ex) when (ex is InvalidDataException or IOException or UnauthorizedAccessException)
            {
                AppLog.Warn("Steam: shortcuts retained during cleanup: " + ex.GetType().Name);
            }
        }
        return (written, settled);
    }

    private static Dictionary<string, string> Strings(JsonNode? node)
    {
        var map = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        if (node is not JsonObject values) return map;
        foreach (var (key, value) in values)
            if (value is JsonValue text && text.TryGetValue<string>(out var s)) map[key] = s;
        return map;
    }

    internal static bool Complete(string text)
    {
        if (text.AsSpan().Contains('\0')) return false;
        var depth = 0;
        var opened = false;
        var needsValue = false;
        var position = 0;
        while (position < text.Length)
        {
            var c = text[position++];
            if (char.IsWhiteSpace(c)) continue;
            if (c == '/' && position < text.Length && text[position] == '/')
            {
                while (position < text.Length && text[position] != '\n') position++;
                continue;
            }
            if (c == '{')
            {
                if (!needsValue || ++depth > 128) return false;
                opened = true;
                needsValue = false;
                continue;
            }
            if (c == '}')
            {
                if (needsValue || --depth < 0) return false;
                continue;
            }
            if (c == '"')
            {
                while (position < text.Length && text[position] != '"')
                {
                    if (text[position++] == '\\') position++;
                }
                if (position >= text.Length) return false;
                position++;
            }
            else
            {
                while (position < text.Length && !char.IsWhiteSpace(text[position]) && text[position] is not ('{' or '}' or '"'))
                    position++;
            }
            needsValue = !needsValue;
        }
        return opened && depth == 0 && !needsValue;
    }

    internal static (string Text, List<string> Overlay, List<string> Input) Restored(string text, string accountId, bool input, Records records)
    {
        if (!SteamOverlayConfig.TryApps(text, out var apps)) return (text, [], []);
        return Restored(text, accountId, input, records, apps);
    }

    private static (string Text, List<string> Overlay, List<string> Input) Restored(
        string text, string accountId, bool input, Records records, SteamKeyValues apps)
    {
        var prefix = accountId + "/";
        var overlay = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        var settled = new List<string>();
        foreach (var (key, original) in records.OverlayPrior)
        {
            if (!key.StartsWith(prefix, StringComparison.OrdinalIgnoreCase) || original is not ("" or "0" or "1")) continue;
            var appId = key[prefix.Length..];
            if (!SteamOverlayConfig.CanManage(apps, appId) || records.Overlay.GetValueOrDefault(appId)?.TrimEnd('?') is "on=" or "off=") continue;
            bool? before = original switch { "1" => true, "0" => false, _ => null };
            if (SteamOverlayConfig.Read(apps, appId) != before) overlay[key] = original;
            settled.Add(key);
        }
        text = SteamOverlayConfig.Restore(text, accountId, overlay);
        var steamInput = new Dictionary<string, string>(StringComparer.Ordinal);
        var given = new List<string>();
        if (input)
        {
            foreach (var (appId, entry) in records.Input)
            {
                if (!SteamOverlayConfig.CanManage(apps, appId) || SteamInputConfig.Owned(entry, SteamInputConfig.Read(apps, appId), out _) is not { } owned) continue;
                var (prior, _) = owned;
                if (prior is not ("" or "0" or "1" or "2")) continue;
                if (SteamInputConfig.Read(apps, appId) != (prior.Length == 0 ? null : prior)) steamInput[appId] = prior;
                given.Add(appId);
            }
        }
        if (steamInput.Count > 0) text = SteamInputConfig.Write(text, steamInput);
        var restored = apps;
        if ((steamInput.Count != 0 || overlay.Count != 0) && !SteamOverlayConfig.TryApps(text, out restored))
            throw new InvalidDataException("Ambiguous Steam settings after restoration.");
        foreach (var key in settled)
        {
            var prior = records.OverlayPrior[key];
            var id = key[prefix.Length..];
            if (!SteamOverlayConfig.CanManage(restored, id) || restored.Section(id).Value(SteamOverlayConfig.Key) != (prior.Length == 0 ? null : prior))
                throw new InvalidDataException("Steam overlay value did not return to its original state.");
        }
        foreach (var id in given)
        {
            var entry = records.Input[id];
            var prior = entry[..entry.IndexOf('>', StringComparison.Ordinal)];
            if (!SteamOverlayConfig.CanManage(restored, id) || SteamInputConfig.Read(restored, id) != (prior.Length == 0 ? null : prior))
                throw new InvalidDataException("Steam Input value did not return to its original state.");
        }
        return (text, settled, given);
    }

    internal static int Forget(JsonNode settings, IReadOnlyCollection<string> overlay, IReadOnlyCollection<string> input)
    {
        var forgotten = 0;
        if (settings["steamOverlayPrior"] is JsonObject priors)
            foreach (var key in overlay)
                if (priors.Remove(key)) forgotten++;
        if (settings["steamOverlay"] is JsonObject switches)
        {
            var still = Strings(settings["steamOverlayPrior"]).Keys.Select(key => key[(key.IndexOf('/') + 1)..]).ToHashSet(StringComparer.OrdinalIgnoreCase);
            foreach (var key in overlay)
            {
                var appId = key[(key.IndexOf('/') + 1)..];
                if (!still.Contains(appId) && switches.Remove(appId)) forgotten++;
            }
        }
        if (settings["steamInput"] is JsonObject inputs)
            foreach (var appId in input)
                if (inputs.Remove(appId)) forgotten++;
        return forgotten;
    }

    internal static (int Written, int Forgotten) Run(string root, JsonNode? settings, Func<bool> canWrite)
    {
        if (HostMode.IsDisposable || settings is not JsonObject doc || InvalidProfiles(doc)) return (0, 0);
        var accounts = StoreQuiet.Accounts(root).ToList();
        var written = 0;
        var forgotten = 0;
        foreach (var account in accounts)
        {
            var id = Path.GetFileName(account);
            var profile = Profile(doc, id, accounts.Count == 1);
            var scoped = profile is not null && profile != doc;
            if (doc["steamAccounts"] is JsonObject { Count: > 0 } && !scoped) continue;
            var path = Path.Combine(account, "config", "localconfig.vdf");
            if (!canWrite() || SteamPlaytime.ReadSharedText(path) is not { Length: > 0 } text ||
                !SteamOverlayConfig.TryApps(text, out var apps)) continue;
            try
            {
                var records = Read(profile ?? doc) with { OverlayPrior = Strings(doc["steamOverlayPrior"]) };
                foreach (var key in records.OverlayPrior.Keys.ToArray())
                {
                    if (!key.StartsWith(id + "/", StringComparison.Ordinal)) continue;
                    var appId = key[(id.Length + 1)..];
                    var entry = records.Overlay.GetValueOrDefault(appId)?.TrimEnd('?');
                    if (entry is not ("on" or "off") || SteamOverlayConfig.Read(apps, appId) != (entry == "on"))
                        records.OverlayPrior.Remove(key);
                }
                var (next, overlay, input) = Restored(text, id, profile is not null, records, apps);
                if (next != text)
                {
                    if (!SteamOverlayConfig.TryWriteUnchanged(path, text, next, canWrite)) continue;
                    written++;
                }
                if (!canWrite() || SteamPlaytime.ReadSharedText(path) != next ||
                    !canWrite() || !SteamOverlayConfig.SourceStillMatches(path, next)) continue;
                if (!scoped)
                {
                    forgotten += Forget(doc, overlay, input);
                    continue;
                }
                foreach (var key in overlay)
                {
                    if (doc["steamOverlayPrior"] is JsonObject priors && priors.Remove(key)) forgotten++;
                    if (profile!["steamOverlay"] is JsonObject choices && choices.Remove(key[(id.Length + 1)..])) forgotten++;
                }
                if (profile!["steamInput"] is JsonObject inputs)
                    foreach (var appId in input)
                        if (inputs.Remove(appId)) forgotten++;
            }
            catch (Exception ex) when (ex is InvalidDataException or IOException or UnauthorizedAccessException)
            {
                AppLog.Warn("Steam: settings retained during cleanup: " + ex.GetType().Name);
            }
        }
        return (written, forgotten);
    }

    internal static string Unescaped(string raw)
    {
        var text = new StringBuilder(raw.Length);
        for (var i = 0; i < raw.Length; i++)
        {
            if (raw[i] != '\\' || i + 1 == raw.Length)
            {
                text.Append(raw[i]);
                continue;
            }
            var next = raw[++i];
            text.Append(next switch { 'n' => '\n', 't' => '\t', _ => next });
        }
        return text.ToString();
    }

    internal static string Escaped(string text) => text.Replace("\\", "\\\\").Replace("\"", "\\\"");

    internal static string? FriendsPriors(string recorded, string fresh)
    {
        var kept = StoreQuiet.FriendsSettings(recorded);
        var now = StoreQuiet.FriendsSettings(fresh);
        var added = false;
        foreach (var (key, value) in now)
        {
            if (kept.ContainsKey(key) || !(key.StartsWith("bNotifications_", StringComparison.Ordinal) || key.StartsWith("bSounds_", StringComparison.Ordinal))) continue;
            kept[key] = value?.DeepClone();
            added = true;
        }
        return added ? kept.ToJsonString() : null;
    }

    internal static string? FriendsBack(string current, string original)
    {
        try
        {
            var now = StoreQuiet.FriendsSettings(current);
            var before = StoreQuiet.FriendsSettings(original);
            var keys = now.Select(entry => entry.Key).Concat(before.Select(entry => entry.Key)).Distinct(StringComparer.Ordinal)
                .Where(key => key.StartsWith("bNotifications_", StringComparison.Ordinal) || key.StartsWith("bSounds_", StringComparison.Ordinal) || key == "nChatFlashMode")
                .ToList();
            foreach (var key in keys)
            {
                var quiet = key == "nChatFlashMode"
                    ? now[key] is JsonValue mode && mode.TryGetValue<int>(out var flash) && flash == 2
                    : now[key] is JsonValue on && on.TryGetValue<bool>(out var value) && !value;
                if (!quiet) continue;
                if (before.TryGetPropertyValue(key, out var was)) now[key] = was?.DeepClone();
                else if (key == "nChatFlashMode") now.Remove(key);
            }
            return now.ToJsonString();
        }
        catch (InvalidDataException) { return null; }
    }
}