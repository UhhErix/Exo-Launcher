using System.Text.RegularExpressions;

namespace ExoLauncher.Services;

internal static class GraphicsService
{
    internal static IReadOnlyList<string> Vendors(IEnumerable<string> adapters)
    {
        var names = adapters.ToList();
        return [.. new[] { "nvidia", "amd", "intel" }.Where(vendor => names.Any(name => Maker(name) == vendor))
            .OrderByDescending(vendor => names.Any(name => Maker(name) == vendor && Discrete(name)))];
    }

    internal static string? Maker(string adapter) =>
        adapter.Contains("NVIDIA", StringComparison.OrdinalIgnoreCase) ? "nvidia"
        : Regex.IsMatch(adapter, @"\b(AMD|Radeon)\b", RegexOptions.IgnoreCase) ? "amd"
        : Regex.IsMatch(adapter, @"\bIntel\b", RegexOptions.IgnoreCase) && Regex.IsMatch(adapter, @"\b(Arc|Iris|UHD|HD|Graphics)\b", RegexOptions.IgnoreCase) ? "intel"
        : null;

    internal static bool Discrete(string adapter) => Maker(adapter) switch
    {
        "nvidia" => true,
        "amd" => Regex.IsMatch(adapter, @"\b(?:RX|PRO|VII)\b", RegexOptions.IgnoreCase) && !Regex.IsMatch(adapter, @"\bGraphics\s*$", RegexOptions.IgnoreCase),
        "intel" => Regex.IsMatch(adapter, @"\bArc\b.*\b[AB]\d{3}", RegexOptions.IgnoreCase),
        _ => false,
    };
}
