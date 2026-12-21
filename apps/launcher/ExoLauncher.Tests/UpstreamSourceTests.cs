using System.Net;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class UpstreamSourceTests
{
    private const string Commit = "374959484e79a640feaba44c93ac8cfb0a03f5b5";

    [Theory]
    [InlineData(
        "https://updates.getexo.app/v1/cache/NVIDIA/DLSS/374959484e79a640feaba44c93ac8cfb0a03f5b5/lib/Windows_x86_64/rel/nvngx_dlss.dll",
        "https://raw.githubusercontent.com/NVIDIA/DLSS/374959484e79a640feaba44c93ac8cfb0a03f5b5/lib/Windows_x86_64/rel/nvngx_dlss.dll")]
    [InlineData(
        "https://updates.getexo.app/v1/cache/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/7539ae8b6568ad29ed78a753404351daf3b5cca7/Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_dx12.dll",
        "https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/7539ae8b6568ad29ed78a753404351daf3b5cca7/Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_dx12.dll")]
    [InlineData(
        "https://updates.getexo.app/v1/cache/intel/xess/8fe81bdbbaf00b3c1b733fd0d830c333dc84e6f0/bin/libxess.dll",
        "https://raw.githubusercontent.com/intel/xess/8fe81bdbbaf00b3c1b733fd0d830c333dc84e6f0/bin/libxess.dll")]
    public void MapsPinnedCommitCacheUrlToVendorRawUpstream(string cacheUrl, string expectedUpstream)
    {
        var upstream = UpstreamSource.UpstreamOf(cacheUrl);
        Assert.NotNull(upstream);
        Assert.Equal(expectedUpstream, upstream!.AbsoluteUri);
        Assert.Equal([expectedUpstream, cacheUrl], UpstreamSource.SourcesFor(cacheUrl).ToArray());
    }

    [Theory]
    [InlineData("https://updates.getexo.app/v1/cache/exo/dlss-swapper/catalog.json")]
    [InlineData("https://updates.getexo.app/v1/cache/dlss-swapper-downloads.beeradmoore.com/dlss/test.zip")]
    [InlineData("https://updates.getexo.app/v1/cache/NVIDIA/DLSS/releases/latest")]
    [InlineData("https://updates.getexo.app/v1/cache/NVIDIA/DLSS/commits/v310.9.1")]
    [InlineData("https://updates.getexo.app/v1/cache/NVIDIA/DLSS/contents/lib/Windows_x86_64/rel?ref=374959484e79a640feaba44c93ac8cfb0a03f5b5")]
    [InlineData("https://updates.getexo.app/v1/cache/attacker/evil/374959484e79a640feaba44c93ac8cfb0a03f5b5/nvngx_dlss.dll")]
    [InlineData("https://updates.getexo.app/v1/cache/NVIDIA/DLSS/../evil")]
    [InlineData("https://example.com/v1/cache/NVIDIA/DLSS/374959484e79a640feaba44c93ac8cfb0a03f5b5/lib/Windows_x86_64/rel/nvngx_dlss.dll")]
    public void NonPinnedThirdPartyOrTraversalUrlsDoNotMapToUpstream(string url)
    {
        Assert.Null(UpstreamSource.UpstreamOf(url));
        Assert.Equal([url], UpstreamSource.SourcesFor(url).ToArray());
    }

    [Theory]
    [InlineData("https://raw.githubusercontent.com/NVIDIA/DLSS/" + Commit + "/lib/Windows_x86_64/rel/nvngx_dlss.dll", true)]
    [InlineData("https://api.github.com/repos/NVIDIA/DLSS/releases/latest", false)]
    [InlineData("https://dlss-swapper-downloads.beeradmoore.com/dlss/test.zip", false)]
    [InlineData("https://raw.githubusercontent.com/attacker/evil/" + Commit + "/nvngx_dlss.dll", false)]
    [InlineData("http://raw.githubusercontent.com/NVIDIA/DLSS/" + Commit + "/lib/Windows_x86_64/rel/nvngx_dlss.dll", false)]
    [InlineData("https://raw.githubusercontent.com:8443/NVIDIA/DLSS/" + Commit + "/lib/Windows_x86_64/rel/nvngx_dlss.dll", false)]
    [InlineData("https://user@raw.githubusercontent.com/NVIDIA/DLSS/" + Commit + "/lib/Windows_x86_64/rel/nvngx_dlss.dll", false)]
    [InlineData("https://evil.example/nvngx_dlss.dll", false)]
    public void IsUpstreamHopAllowsOnlyOfficialVendorRawHttpsUrls(string url, bool allowed) =>
        Assert.Equal(allowed, UpstreamSource.IsUpstreamHop(new Uri(url)));

    [Fact]
    public async Task GetAsyncRefusesCrossHostAndCrossRepoRedirects()
    {
        var origin = $"https://raw.githubusercontent.com/NVIDIA/DLSS/{Commit}/lib/Windows_x86_64/rel/nvngx_dlss.dll";
        string[] maliciousTargets =
        [
            "https://evil.example/nvngx_dlss.dll",
            "https://updates.getexo.app/v1/cache/NVIDIA/DLSS/other",
            $"https://raw.githubusercontent.com/intel/xess/{Commit}/bin/libxess.dll",
            $"https://raw.githubusercontent.com/attacker/repo/{Commit}/nvngx_dlss.dll",
            $"http://raw.githubusercontent.com/NVIDIA/DLSS/{Commit}/lib/Windows_x86_64/rel/nvngx_dlss.dll",
        ];

        foreach (var target in maliciousTargets)
        {
            using var handler = new RedirectHandler(target);
            using var client = ExoHttp.Create(TimeSpan.FromSeconds(10), handler);
            await Assert.ThrowsAsync<InvalidDataException>(() =>
                UpstreamSource.GetAsync(client, origin, UpstreamSource.IsUpstreamHop, TestContext.Current.CancellationToken));
        }

        var sameRepoTarget = $"https://raw.githubusercontent.com/NVIDIA/DLSS/{Commit}/lib/Windows_x86_64/rel/nvngx_dlss.dll";
        using (var okHandler = new RedirectHandler(sameRepoTarget, secondResponseOk: true))
        using (var okClient = ExoHttp.Create(TimeSpan.FromSeconds(10), okHandler))
        using (var response = await UpstreamSource.GetAsync(okClient, origin, UpstreamSource.IsUpstreamHop, TestContext.Current.CancellationToken))
        {
            Assert.Equal(HttpStatusCode.OK, response.StatusCode);
        }
    }

    private sealed class RedirectHandler(string location, bool secondResponseOk = false) : HttpMessageHandler
    {
        private int _calls;

        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            if (_calls++ == 0)
            {
                var redirect = new HttpResponseMessage(HttpStatusCode.Found);
                redirect.Headers.Location = new Uri(location, UriKind.Absolute);
                return Task.FromResult(redirect);
            }
            return Task.FromResult(new HttpResponseMessage(secondResponseOk ? HttpStatusCode.OK : HttpStatusCode.Forbidden));
        }
    }
}