using System.Text.Json;
using ExoLauncher.Adapters;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

internal readonly record struct SteamAccountScope(string Id, bool OnlyAccount)
{
    internal static SteamAccountScope FromConfig(string root, string config)
    {
        var id = Path.GetFileName(Path.GetDirectoryName(Path.GetDirectoryName(config)));
        if (string.IsNullOrEmpty(id) || !id.All(char.IsAsciiDigit))
            throw new InvalidDataException("Steam account settings have no account id.");
        var only = StoreQuiet.Accounts(root).Take(2).ToList() is [var account] && Path.GetFileName(account) == id;
        return new(id, only);
    }

    internal bool CanAdopt(AppSettings settings) =>
        OnlyAccount && settings.SteamAccounts.Count == 0 && PriorsBelongTo(Id, settings.SteamOverlayPrior.Keys);

    internal static bool PriorsBelongTo(string id, IEnumerable<string> keys) =>
        keys.All(key => key.StartsWith(id + "/", StringComparison.Ordinal));

    internal SteamAccountSettings Read(AppSettings settings)
    {
        if (settings.SteamAccounts.TryGetValue(Id, out var raw))
        {
            try
            {
                if (raw.Deserialize(SettingsJsonContext.Default.SteamAccountSettings) is { } profile &&
                    profile is { SteamOverlay: not null, SteamInput: not null, SteamShortcuts: not null, ThroughSteam: not null } &&
                    profile.PendingShortcuts is null or { Record: not null, Dropped: not null, Before.Length: > 0, After.Length: > 0 })
                    return SettingsService.CopySteamAccount(profile);
            }
            catch (JsonException ex) { throw new InvalidDataException("The Steam account record could not be read.", ex); }
            throw new InvalidDataException("The Steam account record is incomplete.");
        }
        if (!CanAdopt(settings)) return new();
        return new()
        {
            SteamOverlay = settings.SteamOverlay,
            SteamInput = settings.SteamInput,
            SteamShortcuts = settings.SteamShortcuts,
            ThroughSteam = settings.ThroughSteam,
        };
    }

    internal void Store(AppSettings settings, SteamAccountSettings profile)
    {
        if (CanAdopt(settings))
        {
            settings.SteamOverlay = new(StringComparer.OrdinalIgnoreCase);
            settings.SteamInput = new(StringComparer.OrdinalIgnoreCase);
            settings.SteamShortcuts = new(StringComparer.OrdinalIgnoreCase);
            settings.ThroughSteam = [];
        }
        settings.SteamAccounts[Id] = JsonSerializer.SerializeToElement(profile, SettingsJsonContext.Default.SteamAccountSettings);
    }
}

internal sealed class SteamAccountWriter(SteamAccountSettings profile, Action<SteamAccountSettings> save)
{
    internal SteamAccountSettings Current { get; private set; } = SettingsService.CopySteamAccount(profile);

    internal void Commit(SteamAccountSettings next)
    {
        var detached = SettingsService.CopySteamAccount(next);
        save(detached);
        Current = detached;
    }

    internal static SteamAccountWriter Open(SettingsService settings, SteamAccountScope scope, AppSettings snapshot)
    {
        static JsonElement Captured(SteamAccountSettings value) =>
            JsonSerializer.SerializeToElement(value, SettingsJsonContext.Default.SteamAccountSettings);

        var adopting = scope.CanAdopt(snapshot);
        var initial = scope.Read(snapshot);
        var expected = Captured(initial);
        return new(initial, next =>
        {
            settings.UpdateSteam(s =>
            {
                if (adopting != scope.CanAdopt(s) || !JsonElement.DeepEquals(expected, Captured(scope.Read(s))))
                    throw new IOException("Steam ownership changed during the save.");
                scope.Store(s, next);
            });
            expected = Captured(next);
            adopting = false;
        });
    }
}
