namespace ExoLauncher.Helpers;

internal static class WebViewTrustPolicy
{
    internal const string TrustedAppHost = "app.exo-launcher.local";
    internal const string MouseHost = "mouse.exo-launcher.local";

    internal static bool IsTrustedAppUri(string? value)
    {
        if (string.IsNullOrWhiteSpace(value)
            || !Uri.TryCreate(value, UriKind.Absolute, out var uri))
        {
            return false;
        }

        return string.Equals(uri.Scheme, Uri.UriSchemeHttps, StringComparison.OrdinalIgnoreCase)
            && string.Equals(uri.IdnHost, TrustedAppHost, StringComparison.OrdinalIgnoreCase)
            && uri.IsDefaultPort
            && string.IsNullOrEmpty(uri.UserInfo);
    }

    internal static bool IsTrustedBridgeSource(string? value)
    {
        if (!IsTrustedAppUri(value) || !Uri.TryCreate(value, UriKind.Absolute, out var uri)) return false;
        var path = NormalizePath(uri.AbsolutePath);
        return !IsRestrictedPrefix(path, "/mouse")
            && !IsRestrictedPrefix(path, "/pay");
    }

    private static string NormalizePath(string rawPath)
    {
        var current = rawPath;
        for (var pass = 0; pass < 3; pass++)
        {
            var next = Uri.UnescapeDataString(current).Replace('\\', '/');
            if (string.Equals(next, current, StringComparison.Ordinal)) break;
            current = next;
        }
        current = current.Replace('\\', '/');
        var stack = new List<string>();
        foreach (var part in current.Split('/', StringSplitOptions.RemoveEmptyEntries))
        {
            if (part == ".") continue;
            if (part == "..")
            {
                if (stack.Count > 0) stack.RemoveAt(stack.Count - 1);
                continue;
            }
            stack.Add(part);
        }
        return "/" + string.Join('/', stack);
    }

    private static bool IsRestrictedPrefix(string path, string prefix) =>
        path.Equals(prefix, StringComparison.OrdinalIgnoreCase)
        || (path.StartsWith(prefix, StringComparison.OrdinalIgnoreCase) && path.Length > prefix.Length && path[prefix.Length] == '/');
}
