using System.Security.Cryptography;

namespace ExoLauncher.Services;

public sealed partial class DlssSwapService
{
    public sealed record PinnedFile(
        string FileName,
        string Release,
        string Sdk,
        string Version,
        string Display,
        string Repo,
        string Commit,
        string RepoPath,
        long Size,
        string Sha256)
    {
        internal string Url => $"https://{VerifiedGitHubReleaseDownloader.CacheHost}/v1/cache/{Repo}/{Commit}/{RepoPath}";
        internal string Vendor => Repo.StartsWith("NVIDIA", StringComparison.Ordinal) ? "NVIDIA"
            : Repo.StartsWith("intel", StringComparison.Ordinal) ? "Intel" : "AMD";
    }

    private const string DlssRepo = "NVIDIA/DLSS";
    private const string DlssLatest = "374959484e79a640feaba44c93ac8cfb0a03f5b5";
    private const string DlssPrevious = "a291cc7d2cc642a51566f3dfd5376f635cd1b284";
    private const string FfxRepo = "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK";
    private const string FfxLatest = "7539ae8b6568ad29ed78a753404351daf3b5cca7";
    private const string FfxPrevious = "60f4ea81909200d8542eca14dccb2628b763a9a3";
    private const string Ffx31 = "c6efa6bf7f2027b3ec94f28578bb5965eabb9e55";
    private const string XessRepo = "intel/xess";
    private const string XessLatest = "8fe81bdbbaf00b3c1b733fd0d830c333dc84e6f0";
    private const string XessPrevious = "b2e8f705ca9a36586010fe7615a470fcf0608c35";

    private const string DlssPath = "lib/Windows_x86_64/rel/";
    private const string FfxPath = "Kits/FidelityFX/signedbin/";

    internal static readonly PinnedFile[] PinnedFiles =
    [
        new("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", DlssRepo, DlssLatest, DlssPath + "nvngx_dlss.dll", 58956912, "3975567b8943c53acce397f2b72380092f84f162d00b0d2c7d08a1025c563983"),
        new("nvngx_dlss.dll", "dlss-310.7.0", "DLSS 310.7.0", "310.7.0.0", "310.7.0", DlssRepo, DlssPrevious, DlssPath + "nvngx_dlss.dll", 58977904, "be6e434a94ca32499515eb62ca0e6c274526055d568d0426e4c652dcdfb6ee6e"),
        new("nvngx_dlssd.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", DlssRepo, DlssLatest, DlssPath + "nvngx_dlssd.dll", 48343664, "4bc7ea5fcb2f32cf86bc2cb072e8d2860914a0be511cbdcb2fc206c1d9d83b80"),
        new("nvngx_dlssd.dll", "dlss-310.7.0", "DLSS 310.7.0", "310.7.0.0", "310.7.0", DlssRepo, DlssPrevious, DlssPath + "nvngx_dlssd.dll", 40946800, "f4e97624f70fbb769acb11ebd751b512ecc9463d4bd6aef04896d3956e6084a0"),
        new("nvngx_dlssg.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", DlssRepo, DlssLatest, DlssPath + "nvngx_dlssg.dll", 7460976, "ff6e90eb78b827927dff5b4ecc6b1c870c2e9bca29ed9f48c7d348cc9e170b82"),
        new("nvngx_dlssg.dll", "dlss-310.7.0", "DLSS 310.7.0", "310.7.0.0", "310.7.0", DlssRepo, DlssPrevious, DlssPath + "nvngx_dlssg.dll", 7519856, "135eaf0733c1e37381a8c28abcf7a862404a54132b81787c04e35d09efc5e36f"),

        new("amd_fidelityfx_dx12.dll", "fsr-1.1.4", "FidelityFX SDK 1.1.4", "1.0.1.41314", "3.1.4", FfxRepo, Ffx31, "PrebuiltSignedDLL/amd_fidelityfx_dx12.dll", 6675664, "12a5081257ec95b0b53ad51b4a87fb3c03f97fe0bbb59f9496968f8d50ef93a6"),
        new("amd_fidelityfx_vk.dll", "fsr-1.1.4", "FidelityFX SDK 1.1.4", "1.0.1.41314", "3.1.4", FfxRepo, Ffx31, "PrebuiltSignedDLL/amd_fidelityfx_vk.dll", 9332432, "a1624cc4238fef046f30c4d80ce3f47be63fc5f5373f49e3ee9edb9960f54c78"),

        new("amd_fidelityfx_loader_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "2.3.0.4555", "2.4.0", FfxRepo, FfxLatest, FfxPath + "amd_fidelityfx_loader_dx12.dll", 39184, "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb"),
        new("amd_fidelityfx_loader_dx12.dll", "fsr-2.3.0", "FidelityFX SDK 2.3.0", "2.3.0.2740", "2.3.0", FfxRepo, FfxPrevious, FfxPath + "amd_fidelityfx_loader_dx12.dll", 26376, "e2d85aa05a9bd9ed8b38935fdf5199372cca6f74c12015143bb6f945ee1608aa"),
        new("amd_fidelityfx_upscaler_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "4.1.2.4555", "4.1.2", FfxRepo, FfxLatest, FfxPath + "amd_fidelityfx_upscaler_dx12.dll", 57664272, "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace"),
        new("amd_fidelityfx_upscaler_dx12.dll", "fsr-2.3.0", "FidelityFX SDK 2.3.0", "4.1.1.2740", "4.1.1", FfxRepo, FfxPrevious, FfxPath + "amd_fidelityfx_upscaler_dx12.dll", 28761864, "d0dcccc74a43c44ba435b7a369b456e0970d8a4464e4bd683119b374f2c9fb46"),
        new("amd_fidelityfx_framegeneration_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "4.0.2.4555", "4.0.2", FfxRepo, FfxLatest, FfxPath + "amd_fidelityfx_framegeneration_dx12.dll", 29679376, "e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6"),
        new("amd_fidelityfx_framegeneration_dx12.dll", "fsr-2.3.0", "FidelityFX SDK 2.3.0", "4.0.1.2740", "4.0.1", FfxRepo, FfxPrevious, FfxPath + "amd_fidelityfx_framegeneration_dx12.dll", 40085776, "02297beedd285e822d3a64f314cf00faf378dcec0edc47ff0c4dd71b3a8c2f18"),
        new("amd_fidelityfx_denoiser_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "1.2.1.4555", "1.2.1", FfxRepo, FfxLatest, FfxPath + "amd_fidelityfx_denoiser_dx12.dll", 8993552, "4ca5182d5c8a855441e0c82673716e4776f9afcfadfdb4225d2fc6113b0f853c"),
        new("amd_fidelityfx_denoiser_dx12.dll", "fsr-2.3.0", "FidelityFX SDK 2.3.0", "1.2.0.2740", "1.2.0", FfxRepo, FfxPrevious, FfxPath + "amd_fidelityfx_denoiser_dx12.dll", 13782280, "48f1e5888ba6a0a3d59a98b9751e37c392b0f7b8c223d0082d5c1f40642879d3"),
        new("amd_fidelityfx_radiancecache_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "0.9.0.4555", "0.9.0", FfxRepo, FfxLatest, FfxPath + "amd_fidelityfx_radiancecache_dx12.dll", 800528, "c87394ebf928e681cd66bea3a3a90e9ce43d0b8682fc8a404ba4512b38d88f50"),
        new("amd_fidelityfx_radiancecache_dx12.dll", "fsr-2.3.0", "FidelityFX SDK 2.3.0", "0.9.0.2740", "0.9.0", FfxRepo, FfxPrevious, FfxPath + "amd_fidelityfx_radiancecache_dx12.dll", 798992, "256db18d924c8cd38923d04e3ecd210695d3f0f796b240eab9663ad4d54e31a0"),

        new("libxess.dll", "xess-3.0.2", "XeSS SDK 3.0.2", "2.0.2.68", "2.0.2.68", XessRepo, XessLatest, "bin/libxess.dll", 77795704, "251659dd84a3e84de67c886a4186e01f3eca49b00641906fe38bb6b807e5d5b7"),
        new("libxess_dx11.dll", "xess-3.0.2", "XeSS SDK 3.0.2", "2.0.2.68", "2.0.2.68", XessRepo, XessLatest, "bin/libxess_dx11.dll", 156016, "c7cfe86f0c9d94e4fb3696d3cd5035e2bbb6a8b1b0572f8b7395a4cdfd0c625e"),
        new("libxess_fg.dll", "xess-3.0.2", "XeSS SDK 3.0.2", "1.3.1.78", "1.3.1.78", XessRepo, XessLatest, "bin/libxess_fg.dll", 22957432, "ec5e0c65e075570c6ede72618bb666d0be0c2e10b2ea9762c0fe8cb8e375ab27"),
        new("libxess_fg.dll", "xess-2.1.1", "XeSS SDK 2.1.1", "1.2.2.118", "1.2.2.118", XessRepo, XessPrevious, "bin/libxess_fg.dll", 47119216, "e042a111df5e4d3e5fe9d1779b54890f42a54d3ea47487673b07003b931f2568"),
        new("libxell.dll", "xess-3.0.2", "XeSS SDK 3.0.2", "1.3.2.10", "1.3.2.10", XessRepo, XessLatest, "bin/libxell.dll", 415368, "d2030dcd694fda8f2ec7e044b13e6db8f0b56d4ba9113a5efad334e3f3ded8c7"),
        new("libxell.dll", "xess-2.1.1", "XeSS SDK 2.1.1", "1.2.1.13", "1.2.1.13", XessRepo, XessPrevious, "bin/libxell.dll", 360312, "7d1133af79d1ef02e214a91680d6622037583eee09b0667544bb92e3553118a9"),
    ];

    private static readonly string[][] CoupledFiles =
    [
        ["amd_fidelityfx_loader_dx12.dll", "amd_fidelityfx_upscaler_dx12.dll", "amd_fidelityfx_framegeneration_dx12.dll",
         "amd_fidelityfx_denoiser_dx12.dll", "amd_fidelityfx_radiancecache_dx12.dll"],
        ["libxess_fg.dll", "libxell.dll"],
        ["nvngx_dlss.dll", "nvngx_dlssg.dll", "nvngx_dlssd.dll"],
        ["amd_fidelityfx_dx12.dll", "amd_fidelityfx_vk.dll"],
    ];

    internal static PinnedFile? LatestFor(string fileName) =>
        AllReleases.FirstOrDefault(file => file.FileName.Equals(fileName, StringComparison.OrdinalIgnoreCase));

    internal static bool IsCompiledInPin(PinnedFile file) =>
        PinnedFiles.Any(pin =>
            pin.FileName.Equals(file.FileName, StringComparison.OrdinalIgnoreCase) &&
            pin.Size == file.Size &&
            pin.Sha256.Equals(file.Sha256, StringComparison.OrdinalIgnoreCase));

    private IReadOnlyList<PinnedFile> EffectiveReleasesFor(string fileName) =>
        EffectiveReleases.Where(file => file.FileName.Equals(fileName, StringComparison.OrdinalIgnoreCase)).ToList();

    private PinnedFile? EffectiveLatestFor(string fileName) =>
        EffectiveReleases.FirstOrDefault(file => file.FileName.Equals(fileName, StringComparison.OrdinalIgnoreCase));

    private PinnedFile? EffectiveFindPinned(string fileName, string release) =>
        EffectiveReleases.FirstOrDefault(file =>
            file.FileName.Equals(fileName, StringComparison.OrdinalIgnoreCase) &&
            file.Release.Equals(release, StringComparison.OrdinalIgnoreCase));

    internal static IEnumerable<string> CoupledWith(string fileName) =>
        CoupledFiles.FirstOrDefault(set => set.Contains(fileName, StringComparer.OrdinalIgnoreCase))
            ?.Where(name => !name.Equals(fileName, StringComparison.OrdinalIgnoreCase)) ?? [];

    private static string PinnedCachePath(PinnedFile file, string? cacheRoot = null) =>
        Path.Combine(cacheRoot ?? CacheRoot, "pinned", file.Sha256[..16], file.FileName);

    internal static bool IsAllowedDownloadUrl(string url) =>
        AllReleases.Any(file => file.Url.Equals(url, StringComparison.Ordinal));

    private static readonly SemaphoreSlim DownloadGate = new(1, 1);

    private async Task<IReadOnlyDictionary<PinnedFile, string>> EnsurePinnedAsync(
        IEnumerable<PinnedFile> wanted,
        CancellationToken ct)
    {
        var result = new Dictionary<PinnedFile, string>();
        await DownloadGate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            foreach (var file in wanted.Distinct())
            {
                ct.ThrowIfCancellationRequested();
                var dest = PinnedCachePath(file, CacheRootPath);
                if (!IsVerifiedReplacement(dest, file))
                {
                    TryDelete(dest);
                    Directory.CreateDirectory(Path.GetDirectoryName(dest)!);
                    if (!TryAdoptLegacyCache(file, dest, CacheRootPath))
                    {
                        AppLog.Info($"Upscaler download: vendor={file.Vendor}; file={file.FileName}; release={file.Release}; bytes={file.Size}.");
                        await DownloadToFileAsync(file.Url, dest, file.Size, ct, path => IsVerifiedReplacement(path, file, requireOnlineRevocation: true)).ConfigureAwait(false);
                    }
                    if (!IsVerifiedReplacement(dest, file))
                    {
                        TryDelete(dest);
                        throw new InvalidDataException($"{file.FileName} from {file.Sdk} did not match its published SHA-256 or signature.");
                    }
                }
                result[file] = dest;
            }
            PruneCache(CacheRootPath);
        }
        finally
        {
            DownloadGate.Release();
        }
        return result;
    }

    internal bool IsVerifiedReplacement(string path, PinnedFile file, bool requireOnlineRevocation = false)
    {
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
            return IsVerifiedReplacementStream(stream, path, file, requireOnlineRevocation);
        }
        catch { return false; }
    }

    internal bool IsVerifiedReplacementStream(FileStream stream, string path, PinnedFile file, bool requireOnlineRevocation = false)
    {
        try
        {
            if (stream.Length != file.Size) return false;
            var compiledPin = IsCompiledInPin(file);
            var strictRevocation = requireOnlineRevocation || !compiledPin;
            var trusted = ReplacementVerifier is not null
                ? ReplacementVerifier(path, file.FileName, strictRevocation)
                : IsTrustedReplacementHandle(stream, path, file.FileName, strictRevocation, allowOfflineFallback: compiledPin && !requireOnlineRevocation);
            if (!trusted || CompareVersions(FileVersion(path), file.Version) != 0) return false;
            var sha = StreamSha256(stream);
            return sha is not null && file.Sha256.Equals(sha, StringComparison.OrdinalIgnoreCase);
        }
        catch { return false; }
    }

    internal static bool IsVerifiedPinned(string path, PinnedFile file, bool requireOnlineRevocation = false)
    {
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
            if (stream.Length != file.Size) return false;
            var compiledPin = IsCompiledInPin(file);
            var strictRevocation = requireOnlineRevocation || !compiledPin;
            if (!IsTrustedReplacementHandle(stream, path, file.FileName, strictRevocation, allowOfflineFallback: compiledPin && !requireOnlineRevocation) ||
                CompareVersions(TryFileVersion(path), file.Version) != 0)
                return false;
            var sha = StreamSha256(stream);
            return sha is not null && file.Sha256.Equals(sha, StringComparison.OrdinalIgnoreCase);
        }
        catch { return false; }
    }

    internal static string? StreamSha256(Stream stream)
    {
        try
        {
            stream.Position = 0;
            return Convert.ToHexString(SHA256.HashData(stream));
        }
        catch
        {
            return null;
        }
    }

    private static bool TryAdoptLegacyCache(PinnedFile file, string dest, string cacheRoot)
    {
        try
        {
            var pinnedRoot = Path.Combine(cacheRoot, "pinned");
            foreach (var candidate in Directory.EnumerateFiles(cacheRoot, file.FileName, SearchOption.AllDirectories))
            {
                if (candidate.StartsWith(pinnedRoot, StringComparison.OrdinalIgnoreCase)) continue;
                if (file.Sha256.Length == 0 || new FileInfo(candidate).Length != file.Size) continue;
                if (!file.Sha256.Equals(FileSha256(candidate), StringComparison.OrdinalIgnoreCase)) continue;
                File.Copy(candidate, dest, overwrite: true);
                return true;
            }
        }
        catch (Exception ex) { AppLog.Debug("Upscaler legacy cache skipped: " + ex.Message); }
        return false;
    }

    private static void PruneCache(string cacheRoot)
    {
        try
        {
            if (!Directory.Exists(cacheRoot)) return;
            var keep = AllReleases.Select(file => Path.GetFullPath(PinnedCachePath(file, cacheRoot)))
                .ToHashSet(StringComparer.OrdinalIgnoreCase);
            var pinnedDir = Path.Combine(cacheRoot, "pinned");
            if (!Directory.Exists(pinnedDir)) return;
            foreach (var sub in Directory.GetDirectories(pinnedDir))
                if (!Directory.EnumerateFiles(sub).Any(path => keep.Contains(Path.GetFullPath(path))))
                    DeletionGate.DeleteDirectory(sub, recursive: true);
        }
        catch (Exception ex) { AppLog.Debug("Upscaler cache prune skipped: " + ex.Message); }
    }

    internal static async Task DownloadToFileAsync(string url, string destination, long expectedSize, CancellationToken ct, Func<string, bool>? check = null, HttpClient? http = null)
    {
        if (!DownloadAllowed(url))
            throw new InvalidDataException("Exo only downloads the upscaler files it has pinned.");
        Exception? last = null;
        foreach (var source in UpstreamSource.SourcesFor(url))
        {
            ct.ThrowIfCancellationRequested();
            var upstream = source != url;
            try
            {
                await DownloadOnceAsync(http ?? Http, source, upstream, destination, expectedSize, check, ct).ConfigureAwait(false);
                return;
            }
            catch (Exception ex) when (ex is not OperationCanceledException || !ct.IsCancellationRequested)
            {
                last = ex;
            }
            if (upstream) AppLog.Info($"Upscaler download: upstream {new Uri(source).Host} failed ({last!.Message}); using Exo's cache.");
        }
        throw last ?? new InvalidDataException("The download failed.");
    }

    private static async Task DownloadOnceAsync(HttpClient http, string url, bool upstream, string destination, long expectedSize, Func<string, bool>? check, CancellationToken ct)
    {
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(ct);
        deadline.CancelAfter(TimeSpan.FromMinutes(8));
        using var inactivity = CancellationTokenSource.CreateLinkedTokenSource(deadline.Token);
        var idle = TimeSpan.FromSeconds(30);
        inactivity.CancelAfter(idle);
        var token = inactivity.Token;
        var destDir = Path.GetDirectoryName(Path.GetFullPath(destination))!;
        var stageDir = Path.Combine(destDir, ".stage-" + Guid.NewGuid().ToString("N"));
        var temp = Path.Combine(stageDir, Path.GetFileName(destination));
        try
        {
            Directory.CreateDirectory(stageDir);
            using var response = upstream
                ? await UpstreamSource.GetAsync(http, url, UpstreamSource.IsUpstreamHop, token).ConfigureAwait(false)
                : await GetAllowedAsync(http, url, token).ConfigureAwait(false);
            response.EnsureSuccessStatusCode();
            if (response.Content.Headers.ContentLength is { } length && length != expectedSize)
                throw new InvalidDataException("The vendor's file is not the size Exo expects.");
            await using (var input = await response.Content.ReadAsStreamAsync(token).ConfigureAwait(false))
            await using (var output = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None,
                             128 * 1024, FileOptions.Asynchronous | FileOptions.SequentialScan))
            {
                var buffer = new byte[128 * 1024];
                long total = 0;
                int read;
                while ((read = await input.ReadAsync(buffer, token).ConfigureAwait(false)) > 0)
                {
                    inactivity.CancelAfter(idle);
                    total += read;
                    if (total > expectedSize)
                        throw new InvalidDataException("The vendor's file is larger than Exo expects.");
                    await output.WriteAsync(buffer.AsMemory(0, read), token).ConfigureAwait(false);
                }
                if (total != expectedSize)
                    throw new InvalidDataException("The download ended before the whole file arrived.");
                await output.FlushAsync(token).ConfigureAwait(false);
            }
            if (check is not null && !check(temp))
                throw new InvalidDataException("The downloaded file did not match what Exo expects.");
            File.Move(temp, destination, overwrite: true);
        }
        catch (OperationCanceledException ex) when (!ct.IsCancellationRequested && inactivity.IsCancellationRequested)
        {
            throw new TimeoutException("The download stalled. Try again.", ex);
        }
        finally
        {
            try { if (Directory.Exists(stageDir)) DeletionGate.DeleteDirectory(stageDir, recursive: true); }
            catch { }
        }
    }

    internal static bool DownloadAllowed(string url) => IsAllowedDownloadUrl(url);

    private static async Task<HttpResponseMessage> GetAllowedAsync(HttpClient http, string url, CancellationToken ct)
    {
        var origin = new Uri(url);
        var current = origin;
        for (var hop = 0; ; hop++)
        {
            if (!DownloadAllowed(current.AbsoluteUri) || (hop > 0 && !UpstreamSource.IsAllowedRedirect(origin, current)))
                throw new InvalidDataException("Exo only downloads the upscaler files it has pinned.");
            var response = await http.GetAsync(current, HttpCompletionOption.ResponseHeadersRead, ct).ConfigureAwait(false);
            if ((int)response.StatusCode is < 300 or > 399 || response.Headers.Location is null) return response;
            var next = new Uri(current, response.Headers.Location);
            response.Dispose();
            if (hop >= 3) throw new InvalidDataException("The download was redirected too often.");
            current = next;
        }
    }

    private static readonly HttpClient Http = CreateHttp();

    private static HttpClient CreateHttp()
    {
        var http = ExoHttp.Create(TimeSpan.FromMinutes(8), new SocketsHttpHandler { AllowAutoRedirect = false });
        http.DefaultRequestHeaders.UserAgent.Add(new System.Net.Http.Headers.ProductInfoHeaderValue("ExoLauncher", "1.0"));
        return http;
    }

    internal static string? FileSha256(string path)
    {
        try
        {
            using var fs = File.OpenRead(path);
            return Convert.ToHexString(SHA256.HashData(fs));
        }
        catch
        {
            return null;
        }
    }
}