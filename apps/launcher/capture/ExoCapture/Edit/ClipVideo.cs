using ExoCapture.Encode;
using ExoCapture.Gpu;
using ExoCapture.Media;

namespace ExoCapture.Edit;

internal interface IClipVideo
{
    TrackInfo Export(string path, long start, long stop, Clips.ExportPlan plan, Action<byte[], long, bool> write, CancellationToken ct);
    bool CanShrink(Codec codec);
    TrackInfo Shrink(string path, TrackInfo source, Codec codec, int bitrate, Action<byte[], long, bool> write, CancellationToken ct);
    Clips.Check Verify(string original, string candidate, CancellationToken ct);
}

internal sealed class GpuClipVideo(GpuDevice gpu) : IClipVideo
{
    public TrackInfo Export(string path, long start, long stop, Clips.ExportPlan plan, Action<byte[], long, bool> write, CancellationToken ct) =>
        Transcode.Video(gpu, path, start, stop, plan.Width, plan.Height, plan.Crop, plan.Codec, plan.Bitrate, RateMode.Clip, plan.Fps, false,
            write, null, ct).Track;

    public bool CanShrink(Codec codec) => VideoEncoder.Playable(codec) && VideoEncoder.Find(codec, gpu.Luid, true).Count > 0;

    public TrackInfo Shrink(string path, TrackInfo source, Codec codec, int bitrate, Action<byte[], long, bool> write, CancellationToken ct) =>
        Transcode.Video(gpu, path, 0, long.MaxValue, source.Width, source.Height, null, codec, bitrate, RateMode.Careful, 0, source.Hdr,
            write, null, ct, frameTimes: true).Track;

    public Clips.Check Verify(string original, string candidate, CancellationToken ct) => Clips.Verify(gpu, original, candidate, ct);
}
