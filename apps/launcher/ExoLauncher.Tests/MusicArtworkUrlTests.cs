using System.Diagnostics;
using System.Text.Json;

namespace ExoLauncher.Tests;

public sealed class MusicArtworkUrlTests
{
    private static JsonElement Art(string url) =>
        JsonDocument.Parse(JsonSerializer.Serialize(new { url })).RootElement.Clone();

    [Fact]
    public void MosaicStationArtKeepsItsWholeUrl()
    {
        var left = "AMCArtistImages221%2Fv4%2Fe1%2F9c%2F64%2F" + new string('a', 240) + "_cropped.png";
        var right = "AMCArtistImages211%2Fv4%2Fe1%2Ff3%2F6a%2F" + new string('b', 240) + "_cropped.png";
        var template = "https://is1-ssl.mzstatic.com/image/thumb/AMCArtistImages211/v4/ae/82/1b/c/ami.png/{w}x{h}AM.RSMA04.{f}?imgLeft="
            + left + "&imgRight=" + right;
        Assert.True(template.Length > 600, "the shape that used to be cut at 600 characters");

        var url = AppleMusicDtos.Artwork(Art(template));

        Assert.Equal(template.Replace("{w}", "240").Replace("{h}", "240").Replace("{f}", "jpg"), url);
    }

    [Fact]
    public void AnUnreasonablyLongOrPlainHttpArtworkUrlIsDroppedNotCut()
    {
        var huge = "https://is1-ssl.mzstatic.com/image/thumb/" + new string('x', AppleMusicDtos.MaxArtworkUrl) + "/{w}x{h}bb.{f}";
        Assert.Equal("", AppleMusicDtos.Artwork(Art(huge)));
        Assert.Equal("", AppleMusicDtos.Artwork(Art("http://is1-ssl.mzstatic.com/image/thumb/a/{w}x{h}bb.{f}")));
        Assert.Equal(
            "https://is1-ssl.mzstatic.com/image/thumb/a/240x240bb.jpg",
            AppleMusicDtos.Artwork(Art("https://is1-ssl.mzstatic.com/image/thumb/a/{w}x{h}{c}.{f}")));
    }

    [Fact]
    public async Task MusicPageAdapterScriptsParse()
    {
        var node = Environment.GetEnvironmentVariable("PATH")?
            .Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries)
            .Select(dir => Path.Combine(dir, "node.exe"))
            .FirstOrDefault(File.Exists);
        Assert.NotNull(node);
        var ct = TestContext.Current.CancellationToken;
        string[] scripts =
        [
            AppleMusicNative.View("home", null, null, 0, installed: false),
            AppleMusicNative.Act("play", "am:albums:1440935467", null, null, null, null, null, null, installed: false),
            YouTubeMusicNative.View("home", null, null, 0),
            YouTubeMusicNative.Act("shuffle", null, null, null, true, null, null),
        ];
        foreach (var script in scripts)
        {
            var file = Path.Combine(Path.GetTempPath(), "exo-music-adapter-" + Guid.NewGuid().ToString("N") + ".js");
            await File.WriteAllTextAsync(file, script, ct);
            try
            {
                var start = new ProcessStartInfo(node!, ["--check", file])
                {
                    RedirectStandardError = true,
                    RedirectStandardOutput = true,
                    UseShellExecute = false,
                    CreateNoWindow = true,
                };
                using var check = Process.Start(start)!;
                var errors = await check.StandardError.ReadToEndAsync(ct);
                await check.WaitForExitAsync(ct);
                Assert.True(check.ExitCode == 0, errors);
            }
            finally
            {
                try { DeletionGate.DeleteFile(file); } catch { }
            }
        }
    }
}