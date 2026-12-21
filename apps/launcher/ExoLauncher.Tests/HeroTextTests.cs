using System.Net;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Security.Cryptography;
using System.Text;
using ExoLauncher.Models;
using ExoLauncher.Services;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace ExoLauncher.Tests;

[Collection("CoverCacheStatics")]
public sealed class HeroTextTests : IDisposable
{
    private readonly List<string> _files = [];
    private readonly List<string> _asked = [];
    private readonly HashSet<string> _worded = [];

    public HeroTextTests() =>
        CoverArtService.ArtTextOverride = (path, _) =>
            Task.FromResult<bool?>(_worded.Contains(Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(path)))));

    public void Dispose()
    {
        CoverArtService.ArtTextOverride = null;
        foreach (var file in _files) { try { DeletionGate.DeleteFile(file); } catch (IOException) { } }
    }

    private async Task<byte[]> Worded(int seed, int width, int height)
    {
        var bytes = await HeroQualityUpgradeTests.Banner(seed, width, height);
        _worded.Add(Convert.ToHexString(SHA256.HashData(bytes)));
        return bytes;
    }

    private (GameEntry Game, string AppId, string Hero) SteamGame()
    {
        var appId = (8_000_000 + Random.Shared.Next(1, 900_000)).ToString();
        var game = new GameEntry { Id = "steam:" + appId, Title = "Cronos", Store = StoreKind.Steam, LaunchTarget = appId, Installed = true };
        Directory.CreateDirectory(CoverArtService.CacheRoot);
        var hero = Path.Combine(CoverArtService.CacheRoot, CoverArtService.WideArtFileName(game.Id));
        _files.AddRange([hero, CoverArtService.HeroTextStamp(game), CoverArtService.HeroTextDone(game),
            CoverArtService.HeroQualityStamp(appId), CoverArtService.HeroNoGainStamp(appId)]);
        return (game, appId, hero);
    }

    private HttpClient Steam(string appId, Dictionary<string, byte[]> files) =>
        ExoHttp.Create(TimeSpan.FromSeconds(10), new StubHandler(request =>
        {
            var uri = request.RequestUri!;
            lock (_asked) _asked.Add(uri.AbsoluteUri);
            if (uri.Host == "api.steampowered.com") return StoreItem(appId, files.Keys);
            return files.TryGetValue(Path.GetFileName(uri.AbsolutePath), out var bytes)
                ? new HttpResponseMessage(HttpStatusCode.OK) { Content = new ByteArrayContent(bytes) { Headers = { ContentType = new("image/jpeg") } } }
                : new HttpResponseMessage(HttpStatusCode.NotFound);
        }));

    private static HttpResponseMessage StoreItem(string appId, IEnumerable<string> names)
    {
        var kinds = new Dictionary<string, string>
        {
            ["library_hero_2x.jpg"] = "library_hero_2x",
            ["library_hero.jpg"] = "library_hero",
            ["page_bg_raw.jpg"] = "raw_page_background",
        };
        var assets = string.Concat(names.Where(kinds.ContainsKey).Select(name => ",\"" + kinds[name] + "\":\"" + name + "\""));
        return new HttpResponseMessage(HttpStatusCode.OK)
        {
            Content = new StringContent(
                "{\"response\":{\"store_items\":[{\"assets\":{\"asset_url_format\":\"steam/apps/" + appId + "/${FILENAME}?t=1\"" + assets + "}}]}}",
                Encoding.UTF8,
                "application/json"),
        };
    }

    [Fact]
    public async Task AFreshBannerPassesOverArtWithWordsForTheNextCleanSource()
    {
        var (game, appId, hero) = SteamGame();
        var worded = await Worded(1, 3840, 1240);
        var clean = await HeroQualityUpgradeTests.Banner(2, 1438, 810);
        using var http = Steam(appId, new() { ["library_hero_2x.jpg"] = worded, ["page_bg_raw.jpg"] = clean });

        Assert.True(await CoverArtService.WarmWideArtAsync(http, game, requested: true, TestContext.Current.CancellationToken));

        Assert.Equal(clean, await File.ReadAllBytesAsync(hero, TestContext.Current.CancellationToken));
        Assert.True(File.Exists(CoverArtService.HeroTextDone(game)));
    }

    [Fact]
    public async Task WhenEverySourceHasWordsTheSharpestStillShows()
    {
        var (game, appId, hero) = SteamGame();
        var worded = await Worded(3, 3840, 1240);
        using var http = Steam(appId, new() { ["library_hero_2x.jpg"] = worded });

        Assert.True(await CoverArtService.WarmWideArtAsync(http, game, requested: true, TestContext.Current.CancellationToken));

        Assert.Equal(worded, await File.ReadAllBytesAsync(hero, TestContext.Current.CancellationToken));
        Assert.False(CoverArtService.NeedsHeroTextCheck(game));
    }

    [Fact]
    public async Task ACachedBannerWithWordsIsSwappedForCleanArtOnce()
    {
        var (game, appId, hero) = SteamGame();
        var worded = await Worded(4, 3840, 1240);
        var clean = await HeroQualityUpgradeTests.Banner(5, 1438, 810);
        await File.WriteAllBytesAsync(hero, worded, TestContext.Current.CancellationToken);
        using var http = Steam(appId, new() { ["library_hero_2x.jpg"] = worded, ["page_bg_raw.jpg"] = clean });

        Assert.True(CoverArtService.NeedsHeroTextCheck(game));
        Assert.True(await CoverArtService.CleanCachedHeroAsync(http, game, TestContext.Current.CancellationToken));

        Assert.Equal(clean, await File.ReadAllBytesAsync(hero, TestContext.Current.CancellationToken));
        Assert.False(CoverArtService.NeedsHeroTextCheck(game));
        var asked = _asked.Count;
        Assert.False(await CoverArtService.CleanCachedHeroAsync(http, game, TestContext.Current.CancellationToken));
        Assert.Equal(asked, _asked.Count);
    }

    [Fact]
    public async Task ACachedBannerWithWordsStaysWhenNothingCleanerExists()
    {
        var (game, appId, hero) = SteamGame();
        var worded = await Worded(6, 3840, 1240);
        await File.WriteAllBytesAsync(hero, worded, TestContext.Current.CancellationToken);
        using var http = Steam(appId, new() { ["library_hero_2x.jpg"] = await Worded(7, 3840, 1240) });

        Assert.False(await CoverArtService.CleanCachedHeroAsync(http, game, TestContext.Current.CancellationToken));

        Assert.Equal(worded, await File.ReadAllBytesAsync(hero, TestContext.Current.CancellationToken));
        Assert.False(CoverArtService.NeedsHeroTextCheck(game));
        Assert.Empty(Directory.EnumerateFiles(CoverArtService.CacheRoot, "~hero-*"));
    }

    [Fact]
    public async Task ACleanCachedBannerIsReadOnceAndLeftAlone()
    {
        var (game, appId, hero) = SteamGame();
        var clean = await HeroQualityUpgradeTests.Banner(8, 3840, 1240);
        await File.WriteAllBytesAsync(hero, clean, TestContext.Current.CancellationToken);
        using var http = Steam(appId, []);

        Assert.False(await CoverArtService.CleanCachedHeroAsync(http, game, TestContext.Current.CancellationToken));

        Assert.Empty(_asked);
        Assert.Equal(clean, await File.ReadAllBytesAsync(hero, TestContext.Current.CancellationToken));
        Assert.False(CoverArtService.NeedsHeroTextCheck(game));
    }

    [Fact]
    public async Task ASmallCleanLocalHeroDoesNotEndTheSearchForCleanFullSizeArt()
    {
        var (game, appId, hero) = SteamGame();
        var worded = await Worded(12, 3840, 1240);
        var clean = await HeroQualityUpgradeTests.Banner(14, 1438, 810);
        await File.WriteAllBytesAsync(hero, worded, TestContext.Current.CancellationToken);
        var steam = Path.Combine(Path.GetTempPath(), "exo-steam-" + Guid.NewGuid().ToString("N"));
        var library = Directory.CreateDirectory(Path.Combine(steam, "appcache", "librarycache", appId)).FullName;
        await File.WriteAllBytesAsync(Path.Combine(library, "library_hero.jpg"), await HeroQualityUpgradeTests.Banner(13, 920, 430), TestContext.Current.CancellationToken);
        using var http = Steam(appId, new() { ["library_hero_2x.jpg"] = worded, ["page_bg_raw.jpg"] = clean });

        CoverArtService.SteamRootOverride.Value = steam;
        try
        {
            Assert.True(await CoverArtService.CleanCachedHeroAsync(http, game, TestContext.Current.CancellationToken));
        }
        finally
        {
            CoverArtService.SteamRootOverride.Value = null;
            DeletionGate.DeleteDirectory(steam, recursive: true);
        }

        Assert.Equal(clean, await File.ReadAllBytesAsync(hero, TestContext.Current.CancellationToken));
    }

    [Fact]
    public async Task ASharperSteamHeroWithWordsIsRefused()
    {
        var (game, appId, hero) = SteamGame();
        var clean = await HeroQualityUpgradeTests.Banner(9, 1920, 620);
        await File.WriteAllBytesAsync(hero, clean, TestContext.Current.CancellationToken);
        using var http = Steam(appId, new() { ["library_hero_2x.jpg"] = await Worded(10, 3840, 1240) });

        Assert.True(CoverArtService.NeedsHeroQualityUpgrade(game));
        Assert.False(await CoverArtService.UpgradeCachedHeroAsync(http, game, TestContext.Current.CancellationToken));

        Assert.Equal(clean, await File.ReadAllBytesAsync(hero, TestContext.Current.CancellationToken));
        Assert.False(CoverArtService.NeedsHeroQualityUpgrade(game));
    }

    [Fact]
    public async Task WindowsOwnReaderSeesWordsButNotArt()
    {
        var words = Path.Combine(Path.GetTempPath(), "exo-art-words-" + Guid.NewGuid().ToString("N") + ".jpg");
        var art = Path.Combine(Path.GetTempPath(), "exo-art-plain-" + Guid.NewGuid().ToString("N") + ".jpg");
        _files.AddRange([words, art]);
        await File.WriteAllBytesAsync(words, await Lettered("NEW DLC OUT NOW", 1920, 620), TestContext.Current.CancellationToken);
        await File.WriteAllBytesAsync(art, await HeroQualityUpgradeTests.Banner(11, 1920, 620), TestContext.Current.CancellationToken);

        var sawWords = await CoverArtService.ReadArtHasTextAsync(words, TestContext.Current.CancellationToken);
        Assert.SkipWhen(sawWords is null, "Windows has no text recognizer for this profile's languages.");

        Assert.True(sawWords, string.Join(" / ", (await CoverArtService.ReadArtWordsAsync(words, TestContext.Current.CancellationToken))!.Select(line => string.Join(' ', line))));
        var noise = await CoverArtService.ReadArtWordsAsync(art, TestContext.Current.CancellationToken);
        Assert.False(await CoverArtService.ReadArtHasTextAsync(art, TestContext.Current.CancellationToken), string.Join(" / ", noise!.Select(line => string.Join(' ', line))));
    }

    private static async Task<byte[]> Lettered(string text, int width, int height)
    {
        var header = new BitmapInfoHeader { Size = 40, Width = width, Height = -height, Planes = 1, BitCount = 32 };
        var dc = CreateCompatibleDC(0);
        var dib = CreateDIBSection(dc, ref header, 0, out var bits, 0, 0);
        var oldBitmap = SelectObject(dc, dib);
        var font = CreateFontW(-height / 4, 0, 0, 0, 800, 0, 0, 0, 0, 0, 0, 4, 0, "Segoe UI");
        var oldFont = SelectObject(dc, font);
        SetBkMode(dc, 1);
        SetTextColor(dc, 0x00FFFFFF);
        TextOutW(dc, width / 12, height / 3, text, text.Length);
        GdiFlush();
        var pixels = new byte[width * height * 4];
        Marshal.Copy(bits, pixels, 0, pixels.Length);
        SelectObject(dc, oldFont);
        DeleteObject(font);
        SelectObject(dc, oldBitmap);
        DeleteObject(dib);
        DeleteDC(dc);
        for (var i = 3; i < pixels.Length; i += 4) pixels[i] = 255;

        using var bitmap = SoftwareBitmap.CreateCopyFromBuffer(pixels.AsBuffer(), BitmapPixelFormat.Bgra8, width, height, BitmapAlphaMode.Ignore);
        using var output = new InMemoryRandomAccessStream();
        var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.JpegEncoderId, output);
        encoder.SetSoftwareBitmap(bitmap);
        await encoder.FlushAsync();
        var bytes = new byte[output.Size];
        await output.GetInputStreamAt(0).ReadAsync(bytes.AsBuffer(), (uint)bytes.Length, InputStreamOptions.None);
        return bytes;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct BitmapInfoHeader
    {
        public int Size;
        public int Width;
        public int Height;
        public short Planes;
        public short BitCount;
        public int Compression;
        public int SizeImage;
        public int XPelsPerMeter;
        public int YPelsPerMeter;
        public int ClrUsed;
        public int ClrImportant;
    }

    [DllImport("gdi32.dll")]
    private static extern nint CreateCompatibleDC(nint dc);

    [DllImport("gdi32.dll")]
    private static extern nint CreateDIBSection(nint dc, ref BitmapInfoHeader header, uint usage, out nint bits, nint section, uint offset);

    [DllImport("gdi32.dll")]
    private static extern nint SelectObject(nint dc, nint obj);

    [DllImport("gdi32.dll", CharSet = CharSet.Unicode)]
    private static extern nint CreateFontW(int height, int width, int escapement, int orientation, int weight, uint italic, uint underline,
        uint strikeOut, uint charSet, uint outPrecision, uint clipPrecision, uint quality, uint pitchAndFamily, string face);

    [DllImport("gdi32.dll")]
    private static extern int SetBkMode(nint dc, int mode);

    [DllImport("gdi32.dll")]
    private static extern uint SetTextColor(nint dc, uint color);

    [DllImport("gdi32.dll", CharSet = CharSet.Unicode)]
    private static extern bool TextOutW(nint dc, int x, int y, string text, int length);

    [DllImport("gdi32.dll")]
    private static extern bool GdiFlush();

    [DllImport("gdi32.dll")]
    private static extern bool DeleteObject(nint obj);

    [DllImport("gdi32.dll")]
    private static extern bool DeleteDC(nint dc);

    private sealed class StubHandler(Func<HttpRequestMessage, HttpResponseMessage> respond) : HttpMessageHandler
    {
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken) =>
            Task.FromResult(respond(request));
    }
}