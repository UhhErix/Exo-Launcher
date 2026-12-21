using System.Runtime.InteropServices.WindowsRuntime;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace ExoLauncher.Services;

public static partial class CoverArtService
{
    private static readonly SemaphoreSlim ThumbnailSlots = new(Math.Clamp(Environment.ProcessorCount / 2, 1, 4));

    /// <summary>
    /// A small 2:3 JPEG of a cached cover (centre-cropped to fill the box, Fant,
    /// sRGB), for pages that can only take art inline. Null when it cannot be decoded.
    /// </summary>
    internal static async Task<byte[]?> EncodePosterAsync(string source, int width, int height, float quality)
    {
        try
        {
            var size = ReadImageSize(source);
            if (size is null || !DimensionsAreSafe(size.Value.Width, size.Value.Height, MaximumDecodedImageSide)) return null;
            await ThumbnailSlots.WaitAsync().ConfigureAwait(false);
            try
            {
                using var input = File.OpenRead(source);
                using var stream = input.AsRandomAccessStream();
                var decoder = await BitmapDecoder.CreateAsync(stream);
                var sourceWidth = (int)decoder.PixelWidth;
                var sourceHeight = (int)decoder.PixelHeight;
                if (sourceWidth < 1 || sourceHeight < 1) return null;
                var scale = Math.Max(width / (double)sourceWidth, height / (double)sourceHeight);
                var scaledWidth = Math.Max(width, (int)Math.Round(sourceWidth * scale));
                var scaledHeight = Math.Max(height, (int)Math.Round(sourceHeight * scale));
                var transform = new BitmapTransform
                {
                    ScaledWidth = (uint)scaledWidth,
                    ScaledHeight = (uint)scaledHeight,
                    InterpolationMode = BitmapInterpolationMode.Fant,
                    Bounds = new BitmapBounds
                    {
                        X = (uint)((scaledWidth - width) / 2), Y = (uint)((scaledHeight - height) / 2),
                        Width = (uint)width, Height = (uint)height,
                    },
                };
                using var bitmap = await decoder.GetSoftwareBitmapAsync(
                    BitmapPixelFormat.Bgra8, BitmapAlphaMode.Ignore, transform,
                    ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.ColorManageToSRgb);
                using var output = new InMemoryRandomAccessStream();
                var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.JpegEncoderId, output, new BitmapPropertySet
                {
                    { "ImageQuality", new BitmapTypedValue(quality, Windows.Foundation.PropertyType.Single) },
                });
                encoder.SetSoftwareBitmap(bitmap);
                await encoder.FlushAsync();
                var encoded = new byte[output.Size];
                await output.GetInputStreamAt(0).ReadAsync(encoded.AsBuffer(), (uint)encoded.Length, InputStreamOptions.None);
                return encoded;
            }
            finally { ThumbnailSlots.Release(); }
        }
        catch (Exception ex)
        {
            AppLog.Debug("Cover poster failed for " + Path.GetFileName(source) + ": " + ex.Message);
            return null;
        }
    }

    internal static async Task OptimizeDownloadedArtworkAsync(
        string path,
        (int Width, int Height) size,
        bool portraitOnly,
        CancellationToken cancellationToken)
    {
        if (!IsJpegName(path)) return;
        var maxSide = portraitOnly ? 960 : 1920;
        var currentSide = Math.Max(size.Width, size.Height);
        var info = new FileInfo(path);
        if (!info.Exists || (currentSide <= maxSide && info.Length <= 360 * 1024)) return;
        if (!DimensionsAreSafe(size.Width, size.Height, MaximumDecodedImageSide)) return;

        await ThumbnailSlots.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            var scale = currentSide > maxSide ? maxSide / (double)currentSide : 1.0;
            var targetW = Math.Max(1, (int)Math.Round(size.Width * scale));
            var targetH = Math.Max(1, (int)Math.Round(size.Height * scale));
            byte[] encoded;
            using (var input = File.OpenRead(path))
            using (var stream = input.AsRandomAccessStream())
            {
                var decoder = await BitmapDecoder.CreateAsync(stream);
                var transform = new BitmapTransform
                {
                    ScaledWidth = (uint)targetW,
                    ScaledHeight = (uint)targetH,
                    InterpolationMode = BitmapInterpolationMode.Fant,
                };
                using var bitmap = await decoder.GetSoftwareBitmapAsync(
                    BitmapPixelFormat.Bgra8, BitmapAlphaMode.Ignore, transform,
                    ExifOrientationMode.RespectExifOrientation, ColorManagementMode.ColorManageToSRgb);
                using var output = new InMemoryRandomAccessStream();
                var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.JpegEncoderId, output, new BitmapPropertySet
                {
                    { "ImageQuality", new BitmapTypedValue(0.88f, Windows.Foundation.PropertyType.Single) },
                });
                encoder.SetSoftwareBitmap(bitmap);
                await encoder.FlushAsync();
                encoded = new byte[output.Size];
                await output.GetInputStreamAt(0).ReadAsync(encoded.AsBuffer(), (uint)encoded.Length, InputStreamOptions.None);
            }
            if (encoded.Length >= 1024 && encoded.Length < info.Length)
                await File.WriteAllBytesAsync(path, encoded, cancellationToken).ConfigureAwait(false);
        }
        catch (OperationCanceledException) { throw; }
        catch (Exception ex)
        {
            AppLog.Debug("Cover optimize skipped for " + Path.GetFileName(path) + ": " + ex.Message);
        }
        finally
        {
            ThumbnailSlots.Release();
        }
    }
}
