namespace ExoLauncher.Services;

internal static class DriverIdentity
{
    internal static Func<string?> Read { get; set; } = FromRegistry;

    internal static string? Current()
    {
        string? read;
        try { read = Read(); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException) { return null; }
        return string.IsNullOrWhiteSpace(read) || read.Trim('|').Length == 0 ? null : read;
    }

    private static string FromRegistry()
    {
        var adapters = GpuCapability.DisplayDrivers();
        return Of("nvidia", adapters) is { Length: > 0 } nvidia ? nvidia : string.Join('|', adapters.Select(adapter => adapter.Version));
    }

    internal static string Of(string vendor, IEnumerable<(string Name, string Version)> adapters) =>
        string.Join('|', adapters
            .Where(adapter => adapter.Name.Contains(vendor, StringComparison.OrdinalIgnoreCase) && adapter.Version.Length > 0)
            .Select(adapter => adapter.Version)
            .Distinct(StringComparer.OrdinalIgnoreCase)
            .Order(StringComparer.OrdinalIgnoreCase));
}
