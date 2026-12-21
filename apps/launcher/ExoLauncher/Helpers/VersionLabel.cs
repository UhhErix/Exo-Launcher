namespace ExoLauncher.Helpers;

public static class VersionLabel
{
    public static string Of(string? version)
    {
        var shown = (version ?? "").Trim();
        if (shown.Length == 0) return "";
        if (shown.StartsWith("Beta ", StringComparison.OrdinalIgnoreCase))
            return "Beta " + shown[5..].TrimStart().TrimStart('v', 'V').Split('+')[0];
        if (shown[0] is 'v' or 'V') shown = shown[1..];
        shown = shown.Split('+')[0];
        var core = shown.Split('-')[0];
        var parts = core.Split('.');
        if (parts.Length >= 2 &&
            parts[0] == "0" &&
            uint.TryParse(parts[1], out var minor) &&
            (minor > 0 || (parts.Length >= 3 && uint.TryParse(parts[2], out var patch) && patch > 0)))
            return "Beta " + shown;
        return shown;
    }

    public static string ProductName(string? version)
    {
        var label = Of(version);
        return label.StartsWith("Beta ", StringComparison.Ordinal) ? "Exo Launcher " + label : "Exo Launcher";
    }
}
