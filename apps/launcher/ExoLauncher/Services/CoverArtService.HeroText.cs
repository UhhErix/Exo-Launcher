using ExoLauncher.Models;
using Windows.Graphics.Imaging;
using Windows.Media.Ocr;

namespace ExoLauncher.Services;

public static partial class CoverArtService
{
    private const int ArtTextLongSide = 1920;
    private const double ArtTextMinHeight = 0.03;
    private const int ArtWordMinLetters = 3;
    private const int ArtLogoMinLetters = 5;
    private static readonly SemaphoreSlim ArtTextGate = new(1, 1);
    private static readonly Lazy<OcrEngine?> ArtTextEngine = new(CreateArtTextEngine);

    internal static Func<string, CancellationToken, Task<bool?>>? ArtTextOverride { get; set; }

    private static bool ArtTextReadable => ArtTextOverride is not null || ArtTextEngine.Value is not null;

    private static Task<bool?> ArtHasTextAsync(string path, CancellationToken cancellationToken) =>
        ArtTextOverride is { } read ? read(path, cancellationToken) : ReadArtHasTextAsync(path, cancellationToken);

    private static OcrEngine? CreateArtTextEngine()
    {
        try
        {
            return OcrEngine.TryCreateFromUserProfileLanguages() ??
                OcrEngine.TryCreateFromLanguage(new Windows.Globalization.Language("en-US"));
        }
        catch (Exception ex)
        {
            AppLog.Debug("Banner text check unavailable: " + ex.GetType().Name);
            return null;
        }
    }

    internal static async Task<bool?> ReadArtHasTextAsync(string path, CancellationToken cancellationToken) =>
        await ReadArtWordsAsync(path, cancellationToken).ConfigureAwait(false) is { } lines
            ? lines.Any(words => words.Count >= 2 || words.Any(word => word.Count(char.IsLetterOrDigit) >= ArtLogoMinLetters))
            : null;

    internal static async Task<IReadOnlyList<IReadOnlyList<string>>?> ReadArtWordsAsync(string path, CancellationToken cancellationToken)
    {
        if (ArtTextEngine.Value is not { } engine) return null;
        await ArtTextGate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            using var input = File.OpenRead(path);
            using var stream = input.AsRandomAccessStream();
            var decoder = await BitmapDecoder.CreateAsync(stream);
            var longSide = Math.Min(ArtTextLongSide, (double)OcrEngine.MaxImageDimension);
            var scale = Math.Min(1.0, longSide / Math.Max(decoder.PixelWidth, decoder.PixelHeight));
            var transform = new BitmapTransform
            {
                ScaledWidth = Math.Max(1u, (uint)(decoder.PixelWidth * scale)),
                ScaledHeight = Math.Max(1u, (uint)(decoder.PixelHeight * scale)),
                InterpolationMode = BitmapInterpolationMode.Fant,
            };
            using var bitmap = await decoder.GetSoftwareBitmapAsync(
                BitmapPixelFormat.Bgra8,
                BitmapAlphaMode.Premultiplied,
                transform,
                ExifOrientationMode.IgnoreExifOrientation,
                ColorManagementMode.DoNotColorManage);
            cancellationToken.ThrowIfCancellationRequested();
            var result = await engine.RecognizeAsync(bitmap);
            var tall = transform.ScaledHeight * ArtTextMinHeight;
            return result.Lines
                .Select(line => (IReadOnlyList<string>)line.Words
                    .Where(word => word.BoundingRect.Height >= tall && IsReadableWord(word.Text))
                    .Select(word => word.Text)
                    .ToList())
                .Where(words => words.Count > 0)
                .ToList();
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug("Banner text check failed: " + ex.GetType().Name);
            return null;
        }
        finally
        {
            ArtTextGate.Release();
        }
    }

    private static bool IsReadableWord(string text)
    {
        var letters = text.Count(char.IsLetterOrDigit);
        return letters >= ArtWordMinLetters && text.Length - letters <= Math.Min(1, letters / 5);
    }

    internal static string HeroTextStamp(GameEntry game) =>
        Path.Combine(CacheRoot, "hero-text-v1-" + SanitizeId(WideArtFileName(game)) + ".stamp");

    internal static string HeroTextDone(GameEntry game) =>
        Path.Combine(CacheRoot, "hero-text-v1-" + SanitizeId(WideArtFileName(game)) + ".done");

    private static void MarkHeroTextDone(GameEntry game)
    {
        try { File.WriteAllText(HeroTextDone(game), "1"); }
        catch (IOException) { }
        catch (UnauthorizedAccessException) { }
    }

    internal static bool NeedsHeroTextCheck(GameEntry game)
    {
        if (!ShouldWarmWideArt(game) || File.Exists(HeroTextDone(game)) || Recent(HeroTextStamp(game), HeroQualityRetry))
            return false;
        var path = Path.Combine(CacheRoot, WideArtFileName(game));
        return IsValidImageFile(path) && IsWideArt(path) && ArtTextReadable;
    }

    internal static async Task<bool> CleanCachedHeroAsync(HttpClient http, GameEntry game, CancellationToken cancellationToken)
    {
        if (!NeedsHeroTextCheck(game)) return false;
        lock (QualityUpgradeGate)
        {
            if (!NeedsHeroTextCheck(game)) return false;
            try { File.WriteAllText(HeroTextStamp(game), "1"); }
            catch { return false; }
        }

        var dest = Path.Combine(CacheRoot, WideArtFileName(game));
        var verdict = await ArtHasTextAsync(dest, cancellationToken).ConfigureAwait(false);
        if (verdict != true)
        {
            if (verdict == false) MarkHeroTextDone(game);
            return false;
        }

        var candidate = Path.Combine(CacheRoot, "~hero-clean-" + Guid.NewGuid().ToString("N") + ".jpg");
        var pass = new WideArtPass(candidate) { FullResOnly = true };
        try
        {
            if (await FindWideArtAsync(http, game, candidate, pass, cancellationToken).ConfigureAwait(false) &&
                IsFullResHeroArt(candidate))
            {
                MoveImage(candidate, dest);
                MarkHeroTextDone(game);
                AppLog.Info($"Banner: '{game.Title}' had words painted into its art; clean art replaces it.");
                return true;
            }
            if (CoverNetworkWatch.Current.Value is not { Failed: true }) MarkHeroTextDone(game);
            return false;
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug($"Clean banner search failed for '{game.Title}': {ex.Message}");
            return false;
        }
        finally
        {
            pass.Discard();
            TryDelete(candidate);
        }
    }

    private sealed class WideArtPass(string dest)
    {
        private string? _held;

        public bool FullResOnly { get; init; }
        public bool Verified { get; private set; }
        public bool Restored { get; private set; }
        public bool TakesFallbacks => !FullResOnly && _held is null;

        public async Task<bool> AcceptAsync(string candidate, CancellationToken cancellationToken)
        {
            if (FullResOnly && !IsFullResHeroArt(candidate)) return false;
            var verdict = await ArtHasTextAsync(candidate, cancellationToken).ConfigureAwait(false);
            if (verdict != true)
            {
                Verified = verdict == false;
                return true;
            }
            if (_held is null)
            {
                _held = Path.Combine(CacheRoot, "~hero-text-" + Guid.NewGuid().ToString("N") + ".jpg");
                MoveImage(candidate, _held);
            }
            else
            {
                TryDelete(candidate);
            }
            return false;
        }

        public bool Settle()
        {
            if (_held is not { } held) return false;
            _held = null;
            if (!File.Exists(held)) return false;
            if (IsValidImageFile(dest) && IsWideArt(dest))
            {
                TryDelete(held);
                return false;
            }
            try
            {
                MoveImage(held, dest);
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
                TryDelete(held);
                return false;
            }
            Restored = true;
            return true;
        }

        public void Discard()
        {
            if (_held is { } held) TryDelete(held);
            _held = null;
        }
    }
}