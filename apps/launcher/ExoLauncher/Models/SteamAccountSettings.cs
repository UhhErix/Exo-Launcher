namespace ExoLauncher.Models;

internal sealed record SteamAccountSettings
{
    public Dictionary<string, string> SteamOverlay { get; init; } = new(StringComparer.OrdinalIgnoreCase);
    public Dictionary<string, string> SteamInput { get; init; } = new(StringComparer.OrdinalIgnoreCase);
    public Dictionary<string, string> SteamShortcuts { get; init; } = new(StringComparer.OrdinalIgnoreCase);
    public List<string> ThroughSteam { get; init; } = [];
    public List<string> RemovedShortcuts { get; init; } = [];
    public SteamShortcutChange? PendingShortcuts { get; init; }
}

internal sealed record SteamShortcutChange
{
    public string Before { get; init; } = "";
    public string After { get; init; } = "";
    public Dictionary<string, string> Record { get; init; } = new(StringComparer.OrdinalIgnoreCase);
    public List<string> Dropped { get; init; } = [];
}
