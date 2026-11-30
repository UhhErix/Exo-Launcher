namespace ExoLauncher.Helpers;

public static class VersionLabel
{
    public static string Of(string? version) => (version ?? "").Trim().TrimStart('v').Split('+')[0];
}
