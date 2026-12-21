namespace ExoLauncher.Services;

internal static class UpstreamSource
{
    internal const string GitHubRaw = "raw.githubusercontent.com";

    private static readonly string CachePrefix = $"https://{VerifiedGitHubReleaseDownloader.CacheHost}/v1/cache/";

    private static readonly HashSet<string> AllowedVendorRepos = new(StringComparer.OrdinalIgnoreCase)
    {
        "NVIDIA/DLSS",
        "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK",
        "intel/xess",
    };

    internal static Uri? UpstreamOf(string cacheUrl)
    {
        if (!cacheUrl.StartsWith(CachePrefix, StringComparison.Ordinal)) return null;
        var rest = cacheUrl[CachePrefix.Length..];
        if (rest.Contains('?') || rest.Contains('#')) return null;
        var parts = rest.Split('/');
        if (parts.Length < 4 || parts.Any(part => part.Length == 0 || part is "." or "..")) return null;
        if (parts[0].Contains('.') || parts[0].Equals("exo", StringComparison.OrdinalIgnoreCase)) return null;

        var repo = parts[0] + "/" + parts[1];
        if (!AllowedVendorRepos.Contains(repo)) return null;
        var commit = parts[2];
        if (commit.Length != 40 || !commit.All(char.IsAsciiHexDigit)) return null;
        var tail = parts[2..];
        return Build(GitHubRaw, $"{repo}/{string.Join('/', tail)}");
    }

    internal static bool IsUpstreamHop(Uri uri) =>
        uri.IsAbsoluteUri && uri.Scheme == Uri.UriSchemeHttps && uri.IsDefaultPort && string.IsNullOrEmpty(uri.UserInfo) &&
        uri.Host.Equals(GitHubRaw, StringComparison.OrdinalIgnoreCase) &&
        VendorRepoPrefixOf(uri) is not null;

    internal static bool IsAllowedRedirect(Uri origin, Uri next)
    {
        if (!next.IsAbsoluteUri || next.Scheme != Uri.UriSchemeHttps || !next.IsDefaultPort || !string.IsNullOrEmpty(next.UserInfo))
            return false;
        if (!next.Host.Equals(origin.Host, StringComparison.OrdinalIgnoreCase))
            return false;
        if (origin.Host.Equals(GitHubRaw, StringComparison.OrdinalIgnoreCase))
        {
            var originRepo = VendorRepoPrefixOf(origin);
            var nextRepo = VendorRepoPrefixOf(next);
            return originRepo is not null && originRepo.Equals(nextRepo, StringComparison.OrdinalIgnoreCase);
        }
        return true;
    }

    internal static string? VendorRepoPrefixOf(Uri uri)
    {
        var segments = uri.AbsolutePath.Trim('/').Split('/');
        if (segments.Length < 4 || segments.Any(part => part.Length == 0 || part is "." or "..")) return null;
        var repo = segments[0] + "/" + segments[1];
        return AllowedVendorRepos.Contains(repo) ? repo : null;
    }

    internal static IEnumerable<string> SourcesFor(string cacheUrl)
    {
        if (UpstreamOf(cacheUrl) is { } upstream) yield return upstream.AbsoluteUri;
        yield return cacheUrl;
    }

    internal static async Task<HttpResponseMessage> GetAsync(HttpClient http, string url, Func<Uri, bool> allowed, CancellationToken ct)
    {
        var origin = new Uri(url);
        var current = origin;
        for (var hop = 0; ; hop++)
        {
            if (!allowed(current) || (hop > 0 && !IsAllowedRedirect(origin, current)))
                throw new InvalidDataException("Exo only downloads the upscaler files it has pinned.");
            using var request = new HttpRequestMessage(HttpMethod.Get, current);
            var response = await http.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, ct).ConfigureAwait(false);
            if ((int)response.StatusCode is < 300 or > 399 || response.Headers.Location is null) return response;
            var next = new Uri(current, response.Headers.Location);
            response.Dispose();
            if (hop >= 3) throw new InvalidDataException("The download was redirected too often.");
            current = next;
        }
    }

    private static Uri Build(string host, string path) => new($"https://{host}/{path}", UriKind.Absolute);
}