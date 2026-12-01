namespace ExoLauncher.Services;

internal static partial class GameSettings
{
    internal static readonly IReadOnlySet<string> CapLines = new HashSet<string>(StringComparer.Ordinal)
    {
        "FPSLimit", "FrameRateCap", "UseCustomFrameRateCap", "CustomFPS", "maxFps", "CapFps", "MaxFpsInGame",
        "CustomFramerateLimit", "GameplayCustomFramerateLimit",
    };

    internal static bool RetireCapLines(Profile profile)
    {
        lock (Gate)
        {
            var kept = KeptOf(profile.Id);
            var caps = kept.Keys.Where(key => CapLines.Contains(LineNameOf(key))).ToHashSet(StringComparer.Ordinal);
            if (caps.Count == 0) return true;
            if (Busy(profile) || !TryReadAll(profile, out var files) || files.Count == 0) return false;
            var writes = new List<(OpenFile Open, Dictionary<int, string> Edits)>();
            var said = new List<string>();
            foreach (var open in files)
            {
                var edits = new Dictionary<int, string>();
                foreach (var line in open.File.Settings)
                {
                    var key = open.Key + line.Id;
                    if (!caps.Contains(key) || !kept.Remove(key, out var was)) continue;
                    if (line.Value == was.Set) edits[line.Index] = was.Was;
                    said.Add(line.Value == was.Set ? $"{line.Name} back to {was.Was}" : $"{line.Name} changed since, left at {line.Value}");
                }
                if (edits.Count > 0) writes.Add((open, edits));
            }
            var gone = caps.Where(key => kept.ContainsKey(key) && files.Any(open => OfFile(key, open.Key))).ToList();
            foreach (var key in gone)
            {
                kept.Remove(key);
                said.Add($"{LineNameOf(key)} is no longer in the file");
            }
            if (writes.Count > 0)
            {
                if (Commit(profile, writes, kept) is not Committed.Written) return false;
            }
            else if (said.Count > 0 && !Keep.Update(doc =>
                {
                    if (!doc.Games.TryGetValue(profile.Id, out var game)) return;
                    foreach (var key in caps.Where(key => !kept.ContainsKey(key))) game.Entries.Remove(key);
                }))
                return false;
            foreach (var line in said) AppLog.Info($"Game settings: {profile.Title}: Exo's old frame cap line {line}.");
            return caps.All(key => !kept.ContainsKey(key));
        }
    }
}
