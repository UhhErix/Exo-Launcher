using System.Security.Cryptography;
using ExoLauncher.Adapters;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

internal static class SteamShortcutJournal
{
    internal static string Stamp(byte[]? file) => file is null ? "absent" : Convert.ToHexString(SHA256.HashData(file));

    internal static bool TryRead(string path, out byte[]? bytes)
    {
        bytes = null;
        try
        {
            File.GetAttributes(path);
            bytes = SteamAppInfoNames.ReadShared(path);
            return bytes is not null;
        }
        catch (FileNotFoundException) { return true; }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { return false; }
    }

    internal static bool Matches(string path, byte[]? expected) =>
        TryRead(path, out var bytes) && (expected is null ? bytes is null : bytes is not null && bytes.AsSpan().SequenceEqual(expected));

    private static SteamAccountSettings Landed(SteamAccountSettings profile, SteamShortcutChange change) => profile with
    {
        SteamShortcuts = change.Record,
        ThroughSteam = [.. profile.ThroughSteam.Except(change.Dropped, StringComparer.OrdinalIgnoreCase)],
        PendingShortcuts = null,
    };

    internal static bool Recover(SteamAccountWriter account, string path, Func<bool> canWrite)
    {
        if (account.Current.PendingShortcuts is not { } change) return true;
        if (!canWrite() || !TryRead(path, out var file)) return false;
        var stamp = Stamp(file);
        if (stamp != change.Before && stamp != change.After) return false;
        if (!canWrite() || !Matches(path, file)) return false;
        account.Commit(stamp == change.After
            ? Landed(account.Current, change)
            : account.Current with { PendingShortcuts = null });
        return true;
    }

    internal static bool RecoverForPass(SteamAccountWriter account, string path, Func<bool> canWrite)
    {
        if (Recover(account, path, canWrite)) return true;
        if (account.Current.PendingShortcuts is not { } change || !canWrite() || !TryRead(path, out var file)) return false;
        var stamp = Stamp(file);
        if (stamp == change.Before || stamp == change.After) return false;
        try { _ = SteamShortcuts.Plan(file, [], new Dictionary<string, SteamShortcuts.Kept>()); }
        catch (InvalidDataException) { return false; }
        if (!canWrite() || !Matches(path, file) || !canWrite() || !Matches(path, file)) return false;
        var current = account.Current;
        var uncertain = change.Record.Keys.Except(current.SteamShortcuts.Keys, StringComparer.OrdinalIgnoreCase);
        account.Commit(current with
        {
            PendingShortcuts = null,
            ThroughSteam = [.. current.ThroughSteam.Except(uncertain, StringComparer.OrdinalIgnoreCase)],
        });
        AppLog.Warn("Steam shortcuts changed during recovery. Unconfirmed additions were left in Steam's control.");
        return true;
    }

    internal static bool Apply(SteamAccountWriter account, string config, WebHostBridge.ShortcutPlan plan,
        Dictionary<string, string> record, Func<bool> canWrite)
    {
        var before = account.Current;
        if (before.PendingShortcuts is not null) return false;
        var live = before.RemovedShortcuts.Any(record.ContainsKey)
            ? before with { RemovedShortcuts = [.. before.RemovedShortcuts.Where(id => !record.ContainsKey(id))] }
            : before;
        var change = new SteamShortcutChange
        {
            Before = Stamp(plan.Original),
            After = Stamp(plan.File),
            Record = record,
            Dropped = plan.Dropped,
        };
        if (plan.File is null)
        {
            if (!WebHostBridge.TryWriteShortcuts(config, plan, canWrite)) return false;
            if (plan.Dropped.Count == 0 && ReferenceEquals(before, live) &&
                record.Count == before.SteamShortcuts.Count &&
                record.All(e => before.SteamShortcuts.GetValueOrDefault(e.Key) == e.Value)) return true;
        }
        else
        {
            var path = Path.Combine(Path.GetDirectoryName(config)!, "shortcuts.vdf");
            if (!canWrite() || !Matches(path, plan.Original)) return false;
            account.Commit(live with { PendingShortcuts = change });
            if (!WebHostBridge.TryWriteShortcuts(config, plan, canWrite))
            {
                account.Commit(live);
                return false;
            }
        }
        account.Commit(Landed(live, change));
        return true;
    }
}
