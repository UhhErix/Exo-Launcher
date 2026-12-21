using System.Security.Cryptography;
using System.Text.Json.Nodes;
using ExoCapture.Encode;
using ExoCapture.Gpu;
using ExoCapture.Media;
using Vortice.DXGI;

namespace ExoCapture.Edit;

/// <summary>A clip refused for a reason Exo names to the person (CaptureShrink.Say, CaptureReel): the reason word and the detail for the log.</summary>
internal sealed class Skip(string reason, string detail) : Exception(detail)
{
    internal string Reason { get; } = reason;
}

/// <summary>
/// What is done to a saved clip: a key-frame trim (no re-encode), the export presets (For Discord under 10 MB, Full
/// quality, Vertical, and a GIF or WebM short clip), a join of several clips, and shrinking a recording. Each reads the
/// clip with Exo Capture's own MP4 reader or Windows' decoder and writes a new file beside it; the original is only read.
/// </summary>
internal static class Clips
{
    internal const long DiscordBytes = 10L * 1024 * 1024;

    // ---------------------------------------------------------------- trim

    internal static JsonObject TrimInfo(string path)
    {
        var file = Mp4File.Read(path);
        var video = file.Video;
        if (file.Fragmented || video is null || video.Samples.Count == 0 || !video.Samples[0].Key || video.StartUnits != 0
            || !double.IsFinite(video.DurationMs) || video.DurationMs <= 0)
            throw new CaptureException("This clip can't be trimmed without re-encoding.");

        var keys = new JsonArray();
        foreach (var sample in video.Samples)
        {
            if (!sample.Key) continue;
            if (keys.Count >= 65_536) throw new CaptureException("This clip has too many cut points.");
            keys.Add((JsonNode)JsonValue.Create((long)Math.Round(video.Ticks(sample) / 10_000.0)));
        }
        return new JsonObject { ["durationMs"] = (long)Math.Ceiling(video.DurationMs), ["keyframesMs"] = keys, ["canExport"] = true };
    }

    /// <summary>The samples of [start, end) ms: video from the key frame at or before the start, sound from that key frame's time.</summary>
    internal static string Trim(string path, double startMs, double endMs, string output, bool aligned = false, Action<CancellationToken>? staged = null)
    {
        var mp4 = Mp4File.Read(path);
        var video = mp4.Video ?? throw new CaptureException("the file has no video");
        var (from, to) = Range(video, startMs, endMs, aligned);
        if (to <= from) throw new CaptureException("Nothing to save.");
        var startTicks = video.Ticks(video.Samples[from]);
        var endTicks = to < video.Samples.Count ? video.Ticks(video.Samples[to]) : long.MaxValue;
        var tracks = mp4.Tracks.Select(t => t.Info).ToList();
        using var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
        using var clip = new ClipOutput(output);
        using (var writer = new Mp4Writer(clip.Stream, tracks, fragmented: false))
        {
            for (var t = 0; t < mp4.Tracks.Count; t++)
            {
                var track = mp4.Tracks[t];
                for (var i = 0; i < track.Samples.Count; i++)
                {
                    var s = track.Samples[i];
                    var time = track.Ticks(s);
                    if (track.Info.IsVideo ? i < from || i >= to : time < startTicks || time >= endTicks) continue;
                    writer.Write(t, Mp4File.ReadSample(file, s), time - startTicks, s.Key, s.Duration);
                }
            }
            writer.Finish();
        }
        staged?.Invoke(CancellationToken.None);
        clip.Publish();
        return output;
    }

    /// <summary>The video samples a trim keeps: from the last key frame at or before the start to the first sample at or after the end (end 0: to the end).</summary>
    internal static (int From, int To) Range(Mp4Track video, double startMs, double endMs, bool aligned = false)
    {
        var samples = video.Samples;
        var from = 0;
        for (var i = 0; i < samples.Count; i++)
        {
            var ms = video.Ticks(samples[i]) / 10_000.0;
            if (ms > startMs + 0.5) break;
            if (samples[i].Key) from = i;
        }
        var to = samples.Count;
        if (endMs > 0)
            for (var i = from; i < samples.Count; i++)
                if (video.Ticks(samples[i]) / 10_000.0 >= endMs) { to = i; break; }
        if (aligned && (to <= from || !double.IsFinite(startMs) || !double.IsFinite(endMs)
            || startMs < 0 || endMs <= startMs || endMs > Math.Ceiling(video.DurationMs)
            || !samples[from].Key || Math.Round(video.Ticks(samples[from]) / 10_000.0) != startMs))
            throw new CaptureException("The cut points changed. Open Trim again.");
        return (from, to);
    }

    // ---------------------------------------------------------------- export

    internal sealed record ExportPlan(int Width, int Height, int Fps, int Bitrate, RawRect? Crop, string Suffix, Codec Codec);

    /// <summary>
    /// What a preset makes of a clip (its size, rate and bit rate): For Discord fits 10 MB (720p, or 1080p when the rate
    /// allows, 30 fps below 2.5 Mbit/s), Full quality keeps the size at a generous rate, Vertical is the 9:16 middle at 1080×1920.
    /// </summary>
    internal static ExportPlan Plan(string preset, int width, int height, double fps, double seconds)
    {
        var sourceFps = (int)Math.Round(Math.Clamp(fps, 15, 120));
        switch (preset)
        {
            case "discord":
                var bits = DiscordBytes * 8 * 0.92 / Math.Max(0.5, seconds) - 160_000;
                if (bits < 500_000)
                    throw new CaptureException($"Too long for Discord's 10 MB. Trim it to {MaxDiscordSeconds} seconds or less.");
                var tall = bits >= 4_000_000 ? 1080 : 720;
                var (w, h) = FitHeight(width, height, Math.Min(tall, height));
                return new ExportPlan(w, h, bits < 2_500_000 ? Math.Min(30, sourceFps) : Math.Min(60, sourceFps), (int)Math.Min(bits, 12_000_000), null, " for Discord", Codec.H264);
            case "vertical":
                var cropW = Math.Min(width, (int)(height * 9.0 / 16) & ~1);
                var x = ((width - cropW) / 2) & ~1;
                return new ExportPlan(1080, 1920, Math.Min(60, sourceFps), 16_000_000, new RawRect(x, 0, x + cropW, height), " vertical", Codec.H264);
            default:
                return new ExportPlan(width & ~1, height & ~1, sourceFps, Capture.CaptureSession.ClipBitrate(width, height, sourceFps, 85, Codec.H264), null, " full", Codec.H264);
        }
    }

    internal static int MaxDiscordSeconds => (int)(DiscordBytes * 8 * 0.92 / 660_000);

    private static (int W, int H) FitHeight(int width, int height, int tall)
    {
        var h = Math.Max(64, tall & ~1);
        var w = Math.Max(64, (int)Math.Round(width * (double)h / height) & ~1);
        return (w, h);
    }

    /// <summary>Re-encodes [start, end) to H.264 with the preset's plan; the mix track's sound is copied as it is.</summary>
    internal static string Export(IClipVideo encoder, string path, string preset, double startMs, double endMs, string output, CancellationToken ct, bool aligned = false)
    {
        var mp4 = Mp4File.Read(path);
        var video = mp4.Video ?? throw new CaptureException("the file has no video");
        if (aligned) Range(video, startMs, endMs, aligned: true);
        if (video.Info.Width <= 0 || video.Info.Height <= 0) throw new CaptureException("The video has no picture size.");
        var end = endMs > 0 ? Math.Min(endMs, mp4.DurationMs) : mp4.DurationMs;
        var seconds = (end - startMs) / 1000.0;
        if (seconds <= 0.05) throw new CaptureException("Nothing to export.");
        var fps = video.Samples.Count / Math.Max(0.001, video.DurationMs / 1000.0);
        var plan = Plan(preset, video.Info.Width, video.Info.Height, fps, seconds);
        var mix = MixTrack(mp4);
        var tracks = new List<TrackInfo> { new("vide", "avc1", [], plan.Width, plan.Height, 90000, "Video") };
        if (mix is not null) tracks.Add(mix.Info);
        using var clip = new ClipOutput(output);
        using (var writer = new Mp4Writer(clip.Stream, tracks, fragmented: false, plan.Fps))
        {
            var start = (long)(startMs * 10_000);
            var stop = (long)(end * 10_000);
            var track = encoder.Export(path, start, stop, plan, (sample, time, key) => writer.Write(0, sample, time, key), ct);
            writer.Describe(0, track);
            if (mix is not null) CopyTrack(path, mix, start, stop, (data, time, duration) => writer.Write(1, data, time, true, duration), ct);
            writer.Finish(videoEndTicks: stop - start);
        }
        clip.Publish(ct, limitForSharing: preset == "discord");
        return output;
    }

    private static Mp4Track? MixTrack(Mp4File file) =>
        file.Audio.FirstOrDefault(t => t.Info.Name.Equals("Mix", StringComparison.OrdinalIgnoreCase)) ?? file.Audio.FirstOrDefault();

    /// <summary>A sound track's samples in [start, stop) as they are, at their time from start.</summary>
    private static void CopyTrack(string path, Mp4Track track, long start, long stop, Action<byte[], long, int> write, CancellationToken ct)
    {
        using var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
        foreach (var s in track.Samples)
        {
            ct.ThrowIfCancellationRequested();
            var time = track.Ticks(s);
            if (time < start || time >= stop) continue;
            write(Mp4File.ReadSample(file, s), time - start, s.Duration);
        }
    }

    // ---------------------------------------------------------------- GIF and WebM

    internal sealed record ShortPlan(int Width, int Fps);
    private static readonly (int W, int Fps)[] GifLadder = [(480, 15), (480, 12), (400, 12), (360, 10), (320, 10), (240, 10), (200, 8), (160, 8)];

    /// <summary>
    /// Start at 480 pixels wide and 15 fps, estimating 0.11 bytes per pixel per frame after quantizing.
    /// A smaller source may collapse several steps into the same plan; only encode each distinct plan once.
    /// </summary>
    internal static ShortPlan GifPlan(int width, int height, double seconds, long limit = DiscordBytes, int step = 0, int sourceFps = 15)
    {
        for (var i = step; i < GifLadder.Length; i++)
        {
            var w = Math.Min(width, GifLadder[i].W) & ~1;
            var fps = Math.Min(sourceFps, GifLadder[i].Fps);
            var h = Math.Max(2, (int)(w * (double)height / width));
            var estimate = w * (double)h * fps * seconds * 0.11;
            if (estimate <= limit * 0.9) return new ShortPlan(w, fps);
        }
        throw new CaptureException($"Too long for a GIF under 10 MB. Trim it to {MaxGifSeconds(width, height)} seconds or less.");
    }

    internal static int MaxGifSeconds(int width, int height)
    {
        var w = Math.Min(width, 160);
        var h = Math.Max(2, (int)(w * (double)height / width));
        return Math.Max(1, (int)(DiscordBytes * 0.9 / (w * (double)h * 8 * 0.11)));
    }

    /// <summary>The bit rate a WebM of these seconds fits 10 MB at (VP9, video only), at most 6 Mbit/s.</summary>
    internal static int WebMBitrate(double seconds, long limit = DiscordBytes)
    {
        var bits = limit * 8 * 0.9 / Math.Max(0.5, seconds);
        if (bits < 300_000) throw new CaptureException($"Too long for a WebM under 10 MB. Trim it to {(int)(limit * 8 * 0.9 / 300_000)} seconds or less.");
        return (int)Math.Min(bits, 6_000_000);
    }

    internal static string Gif(GpuDevice gpu, string path, double startMs, double endMs, string output, CancellationToken ct)
    {
        var mp4 = Mp4File.Read(path);
        var video = mp4.Video ?? throw new CaptureException("the file has no video");
        var end = endMs > 0 ? Math.Min(endMs, mp4.DurationMs) : mp4.DurationMs;
        var seconds = (end - startMs) / 1000.0;
        if (seconds <= 0.05) throw new CaptureException("Nothing to export.");
        var start = (long)(startMs * 10_000);
        var stop = (long)(end * 10_000);
        var sourceFps = Math.Max(1, (int)Math.Ceiling(video.Samples.Count * 1000.0 / video.DurationMs));
        ShortPlan? previous = null;
        for (var step = 0; step < GifLadder.Length; step++)
        {
            ct.ThrowIfCancellationRequested();
            var plan = GifPlan(video.Info.Width, video.Info.Height, seconds, step: step, sourceFps: sourceFps);
            if (plan == previous) continue;
            previous = plan;
            var h = Math.Max(2, (int)(plan.Width * (double)video.Info.Height / video.Info.Width)) & ~1;
            using var clip = new ClipOutput(output);
            var frames = Transcode.Pictures(gpu, path, start, stop, plan.Width, h, plan.Fps, ct);
            if (GifWriter.TryWrite(clip.Stream, plan.Width, h, frames, stop - start, DiscordBytes))
            {
                clip.Publish(ct, limitForSharing: true);
                return output;
            }
            Host.Log("GIF: over 10 MB at " + plan.Width + " wide and " + plan.Fps + " fps.");
        }
        throw new CaptureException("The GIF is over 10 MB at the smallest size. Trim the clip and try again.");
    }

    internal static string WebM(GpuDevice gpu, string path, double startMs, double endMs, string output, CancellationToken ct)
    {
        var mp4 = Mp4File.Read(path);
        var video = mp4.Video ?? throw new CaptureException("the file has no video");
        var end = endMs > 0 ? Math.Min(endMs, mp4.DurationMs) : mp4.DurationMs;
        var seconds = (end - startMs) / 1000.0;
        if (seconds <= 0.05) throw new CaptureException("Nothing to export.");
        var bitrate = WebMBitrate(seconds);
        var (w, h) = FitHeight(video.Info.Width, video.Info.Height, Math.Min(bitrate >= 2_500_000 ? 1080 : 720, video.Info.Height));
        var fps = Math.Min(60, (int)Math.Round(video.Samples.Count / Math.Max(0.001, video.DurationMs / 1000.0)));
        if (bitrate < 2_000_000) fps = Math.Min(fps, 30);
        using var clip = new ClipOutput(output);
        try
        {
            using (var webm = new WebMWriter(clip.Stream, w, h, end - startMs))
                Transcode.Video(gpu, path, (long)(startMs * 10_000), (long)(end * 10_000), w, h, null, Codec.Vp9, bitrate, RateMode.Clip, fps, false,
                    (frame, time, key) => webm.Add(frame, time / 10_000, key), null, ct, raw: true);
            clip.Publish(ct, limitForSharing: true);
            return output;
        }
        catch (CaptureException ex) when (ex.Message is "no-encoder")
        {
            throw new CaptureException("This PC has no WebM encoder. Get VP9 Video Extensions from the Microsoft Store, then try again.");
        }
    }

    // ---------------------------------------------------------------- joins

    /// <summary>concat.facts for one clip: whether it reads, and what must match for a join without re-encoding.</summary>
    internal static JsonObject Facts(string path)
    {
        try
        {
            var mp4 = Mp4File.Read(path);
            if (!CompleteClip(mp4)) return new JsonObject { ["ok"] = false, ["detail"] = "a clip is incomplete or has no picture" };
            var video = mp4.Video!;
            var fps = video.Samples.Count / Math.Max(0.001, video.DurationMs / 1000.0);
            return new JsonObject
            {
                ["ok"] = true,
                ["signature"] = Signature(mp4),
                ["width"] = video.Info.Width,
                ["height"] = video.Info.Height,
                ["fps"] = Math.Round(fps, 2),
                ["soundTracks"] = mp4.Audio.Count(),
                ["hdr"] = video.Info.Hdr,
                ["durationMs"] = Math.Round(mp4.DurationMs),
            };
        }
        catch (Exception ex) when (ex is IOException or CaptureException or ArgumentException or UnauthorizedAccessException)
        {
            return new JsonObject { ["ok"] = false, ["detail"] = "unreadable" };
        }
    }

    /// <summary>Two clips with one signature join sample for sample: the same codec and parameter sets, size, and sound tracks.</summary>
    internal static string Signature(Mp4File mp4)
    {
        var parts = new List<string>();
        foreach (var t in mp4.Tracks)
        {
            var hash = Convert.ToHexString(SHA256.HashData(t.Info.Config))[..16].ToLowerInvariant();
            parts.Add(t.Info.IsVideo
                ? $"v:{t.Info.Format}:{t.Info.Width}x{t.Info.Height}:{t.Info.Timescale}:{(t.Info.Hdr ? "hdr" : "sdr")}:{hash}"
                : $"a:{t.Info.Format}:{t.Info.Timescale}:{hash}:{Convert.ToBase64String(System.Text.Encoding.UTF8.GetBytes(t.Info.Name))}");
        }
        return string.Join("|", parts);
    }

    /// <summary>
    /// Clips into one, in the order given: "copy" joins the samples (one signature), "reencode" decodes each and encodes
    /// them at one size (the mix track's sound copied). Progress 0 to 100 as it goes; a cancel stops within a frame.
    /// </summary>
    internal static string Concat(IReadOnlyList<string> paths, string output, string mode, int width, int height, Action<double> progress, CancellationToken ct,
        Action<CancellationToken>? staged = null, IClipVideo? encoder = null)
    {
        if (paths.Count is < 2 or > 50) throw new Skip("failed", "Pick between 2 and 50 clips.");
        if (mode is not ("copy" or "reencode")) throw new Skip("failed", "Unknown join mode.");
        if (!string.Equals(Path.GetExtension(output), ".mp4", StringComparison.OrdinalIgnoreCase))
            throw new Skip("failed", "Choose an MP4 filename for the joined clip.");

        var inputs = new List<FileStream>(paths.Count);
        try
        {
            var files = new List<Mp4File>(paths.Count);
            foreach (var path in paths)
            {
                ct.ThrowIfCancellationRequested();
                // Keep each sample table tied to its original bytes through publication.
                var input = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read, 1 << 16);
                inputs.Add(input);
                var file = Mp4File.Read(input);
                if (!CompleteClip(file)) throw new Skip("unreadable", "A clip is incomplete or has no picture.");
                if (file.Video!.Info.Hdr) throw new Skip("hdr-unsupported", "HDR clips can't be used in a reel.");
                files.Add(file);
            }

            using var clip = new ClipOutput(output);
            if (mode == "copy") CopyJoin(files, inputs, clip.Stream, progress, ct);
            else EncodeJoin(encoder ?? new GpuClipVideo(GpuDevice.Shared()), files, clip.Stream, width, height, progress, ct);
            staged?.Invoke(ct);
            clip.Publish(ct);
            return output;
        }
        finally
        {
            foreach (var input in inputs) input.Dispose();
        }
    }

    private static bool CompleteClip(Mp4File file) =>
        !file.Fragmented && file.Video is { Samples.Count: > 0 } video && video.Samples[0].Key
        && file.Tracks.All(track => track.Info.Timescale > 0) && video.DurationUnits > 0;

    private static void CopyJoin(List<Mp4File> files, List<FileStream> inputs, FileStream output, Action<double> progress, CancellationToken ct)
    {
        if (files.Select(Signature).Distinct().Count() != 1) throw new Skip("incompatible", "The clips have different video or sound tracks.");
        using var writer = new Mp4Writer(output, [.. files[0].Tracks.Select(t => t.Info)], fragmented: false);
        var total = files.Sum(f => f.Tracks.Sum(t => (long)t.Samples.Count));
        long offset = 0, copied = 0, reported = 0;
        foreach (var (file, input) in files.Zip(inputs))
        {
            var video = file.Video!;
            var start = video.Ticks(video.Samples[0]);
            for (var t = 0; t < file.Tracks.Count; t++)
            {
                var track = file.Tracks[t];
                foreach (var sample in track.Samples)
                {
                    ct.ThrowIfCancellationRequested();
                    writer.Write(t, Mp4File.ReadSample(input, sample), offset + track.Ticks(sample) - start, sample.Key, sample.Duration);
                    var percent = ++copied * 100 / total;
                    if (percent == reported) continue;
                    progress(percent);
                    reported = percent;
                }
            }
            offset += (long)(file.DurationMs * 10_000);
        }
        ct.ThrowIfCancellationRequested();
        writer.Finish();
    }

    private static void EncodeJoin(IClipVideo encoder, List<Mp4File> files, FileStream output, int width, int height, Action<double> progress, CancellationToken ct)
    {
        var totalTicks = files.Sum(f => f.DurationMs) * TimeSpan.TicksPerMillisecond;
        var fps = (int)Math.Round(files.Max(f => f.Video!.Samples.Count / Math.Max(0.001, f.Video.DurationMs / 1000.0)));
        var mix = files.All(f => f.Audio.Any());
        var tracks = new List<TrackInfo> { new("vide", "avc1", [], width & ~1, height & ~1, 90000, "Video") };
        if (mix) tracks.Add(MixTrack(files[0])!.Info);
        using var writer = new Mp4Writer(output, tracks, fragmented: false, fps);
        long offset = 0;
        TrackInfo? described = null;
        var bitrate = Capture.CaptureSession.ClipBitrate(width, height, fps, 70, Codec.H264);
        var plan = new ExportPlan(width & ~1, height & ~1, fps, bitrate, null, "", Codec.H264);
        foreach (var f in files)
        {
            ct.ThrowIfCancellationRequested();
            var length = (long)(f.DurationMs * 10_000);
            var at = offset;
            var track = encoder.Export(f.Path, 0, length, plan, (sample, time, key) =>
            {
                writer.Write(0, sample, at + time, key);
                progress(100.0 * (at + time) / totalTicks);
            }, ct);
            described ??= track;
            if (mix) CopyTrack(f.Path, MixTrack(f)!, 0, length, (data, time, duration) => writer.Write(1, data, at + time, true, duration), ct);
            offset += length;
            progress(100.0 * offset / totalTicks);
        }
        if (described is not null) writer.Describe(0, described);
        writer.Finish(videoEndTicks: offset);
    }

    // ---------------------------------------------------------------- shrink

    internal const double NeedMean = 0.985, NeedLowest = 0.95;

    /// <summary>
    /// A recording re-encoded smaller by the card's careful encoder (AV1, else HEVC, else H.264), its sound tracks copied
    /// byte for byte, then checked before it is offered: every track there, the same length and frame count, the same
    /// HDR, the sound identical, and SSIM on 24 frames against the original. The original is never touched here.
    /// </summary>
    internal static JsonObject Shrink(IClipVideo encoder, string input, int targetQuality, string? recordingPath, CancellationToken ct, Action<double>? progress = null)
    {
        var output = Path.ChangeExtension(input, null) + ".shrink.mp4";
        if (!File.Exists(input) || new FileInfo(input).Length == 0) throw new Skip("not-found", "the file is missing or empty");
        if (input.EndsWith(".shrink.mp4", StringComparison.OrdinalIgnoreCase)) throw new Skip("already-shrunk", "this is a shrunk file");
        if (recordingPath is not null && string.Equals(Path.GetFullPath(recordingPath), Path.GetFullPath(input), StringComparison.OrdinalIgnoreCase))
            throw new Skip("recording-in-progress", "the recording is still open or waits to be recovered");
        if (File.Exists(output)) throw new Skip("output-exists", "the output file exists");
        ct.ThrowIfCancellationRequested();
        FileStream source;
        try { source = File.Open(input, FileMode.Open, FileAccess.Read, FileShare.Read); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { throw new Skip("source-unreadable", ex.Message); }
        using var lease = source;
        Mp4File mp4;
        try { mp4 = Mp4File.Read(lease); } catch (Exception ex) { throw new Skip("source-unreadable", ex.Message); }
        if (mp4.Fragmented) throw new Skip("recording-in-progress", "the recording is still open or waits to be recovered");
        var video = mp4.Video ?? throw new Skip("unsupported-video", "the file has no video");
        if (!CompleteClip(mp4) || mp4.Tracks.Count(t => t.Info.IsVideo) != 1)
            throw new Skip("unsupported-video", "the clip needs one complete video track");
        if (mp4.UnsupportedEdits || video.Edit is { MediaStart: not 0 })
            throw new Skip("unsupported-tracks", "the clip has a playback timeline that cannot be preserved");
        var videoIndex = mp4.Tracks.IndexOf(video);
        if (Bitstream.CodecOf(video.Info.Format) is not { } sourceCodec) throw new Skip("unsupported-video", "the video is not H.264, HEVC or AV1");
        if (video.Info.Width % 2 != 0 || video.Info.Height % 2 != 0 || video.Info.Width <= 0 || video.Info.Height <= 0) throw new Skip("unsupported-video", "the picture size is odd or missing");
        if (mp4.Audio.Any(a => a.Info.Format != "mp4a")) throw new Skip("unsupported-tracks", "a sound track cannot be copied as it is");
        var seconds = video.DurationMs / 1000.0;
        if (seconds <= 0) throw new Skip("source-unreadable", "the file has no duration");
        var codec = new[] { Codec.Av1, Codec.Hevc, Codec.H264 }.FirstOrDefault(encoder.CanShrink, (Codec)(-1));
        if ((int)codec < 0) throw new Skip("no-encoder", "no hardware video encoder");
        if (Rank(codec) < Rank(sourceCodec)) throw new Skip("no-better-encoder", "no encoder here beats the recording's own");
        if (video.Info.Hdr && codec == Codec.H264) throw new Skip("hdr-unsupported", "10-bit H.264 has no hardware encoder to go back to");
        var videoBits = video.Samples.Sum(s => (long)s.Size) * 8 / seconds;
        var ratio = targetQuality >= 90 ? 0.5 : 0.33;
        var bitrate = (int)Math.Clamp(videoBits * ratio * (codec == sourceCodec ? 1.0 : 0.9), 400_000, 80_000_000);
        if (videoBits < 1_500_000) throw new Skip("not-smaller", "the recording is already small");
        var fps = (int)Math.Round(video.Samples.Count / seconds);
        using var clip = new ClipOutput(output);
        var writer = new Mp4Writer(clip.Stream, [.. mp4.Tracks.Select(t => t.Info)], fragmented: false, fps);
        using (writer)
        {
            var track = encoder.Shrink(input, video.Info, codec, bitrate, (sample, time, key) =>
            {
                writer.Write(videoIndex, sample, time, key);
                progress?.Invoke(Math.Min(90, 90 * time / (seconds * TimeSpan.TicksPerSecond)));
            }, ct);
            writer.Describe(videoIndex, track with { Timescale = video.Info.Timescale, Name = video.Info.Name.Length > 0 ? video.Info.Name : "Video" });
            var start = video.Ticks(video.Samples[0]);
            for (var t = 0; t < mp4.Tracks.Count; t++)
                if (!mp4.Tracks[t].Info.IsVideo)
                {
                    var index = t;
                    CopyTrack(input, mp4.Tracks[t], start, long.MaxValue, (data, time, duration) => writer.Write(index, data, time, true, duration), ct);
                }
            for (var t = 0; t < mp4.Tracks.Count; t++) writer.SetEdit(t, mp4.Tracks[t].Edit);
            writer.Finish(videoEndTicks: (long)Math.Round(video.DurationMs * 10_000));
        }
        progress?.Invoke(90);
        var check = encoder.Verify(input, clip.Stream.Name, ct);
        var before = lease.Length;
        var after = new FileInfo(clip.Stream.Name).Length;
        if (after >= before) throw new Skip("not-smaller", $"the new file is {after} bytes, not under {before}");
        if (check.Mean < NeedMean || check.Lowest < NeedLowest)
            throw new Skip("quality-loss", $"SSIM {check.Mean:0.0000} mean and {check.Lowest:0.0000} lowest of {check.Frames} frames; {NeedMean:0.000} and {NeedLowest:0.00} are needed");
        clip.Publish(ct);
        Host.Log($"Shrink: {before} to {after} bytes ({after * 100.0 / before:0}%), SSIM {check.Mean:0.0000} mean, {check.Lowest:0.0000} lowest.");
        return new JsonObject
        {
            ["ok"] = true,
            ["output"] = output,
            ["inputBytes"] = before,
            ["outputBytes"] = after,
            ["ratio"] = Math.Round(after / (double)before, 4),
            ["ssim"] = new JsonObject { ["mean"] = Math.Round(check.Mean, 4), ["lowest"] = Math.Round(check.Lowest, 4), ["frames"] = check.Frames },
        };
    }

    private static int Rank(Codec c) => c switch { Codec.Av1 => 3, Codec.Hevc => 2, _ => 1 };

    internal readonly record struct Check(double Mean, double Lowest, int Frames);

    /// <summary>Check every sample time and audio packet before comparing decoded pictures.</summary>
    internal static Mp4Track VerifyShrinkTracks(Mp4File a, Mp4File b, CancellationToken ct)
    {
        if (a.Tracks.Count != b.Tracks.Count) throw new Skip("audio-tracks", $"{a.Tracks.Count} tracks became {b.Tracks.Count}");
        var va = a.Video ?? throw new Skip("source-unreadable", "the original has no video");
        var vb = b.Video ?? throw new Skip("output-unreadable", "the new file has no video");
        if (va.Samples.Count != vb.Samples.Count) throw new Skip("frame-time", $"{va.Samples.Count} frames became {vb.Samples.Count}");
        if (Math.Abs(va.DurationMs - vb.DurationMs) > 1000.0 / 24) throw new Skip("duration", $"{va.DurationMs:0} ms became {vb.DurationMs:0} ms");
        if (va.Info.Hdr != vb.Info.Hdr) throw new Skip("color-mismatch", "the HDR settings changed");
        if (va.Info.Width != vb.Info.Width || va.Info.Height != vb.Info.Height) throw new Skip("picture-size", "the picture size changed");
        if (a.Tracks.IndexOf(va) != b.Tracks.IndexOf(vb) || b.Tracks.Count(t => t.Info.IsVideo) != 1)
            throw new Skip("unsupported-tracks", "the video track moved or another picture was added");
        if (a.UnsupportedEdits || b.UnsupportedEdits || va.Edit != vb.Edit || va.Info.Timescale != vb.Info.Timescale)
            throw new Skip("frame-time", "the video clock changed");
        for (var i = 0; i < va.Samples.Count; i++)
        {
            ct.ThrowIfCancellationRequested();
            if (va.Samples[i].Time != vb.Samples[i].Time || va.Samples[i].Duration != vb.Samples[i].Duration)
                throw new Skip("frame-time", $"the timing of frame {i + 1} changed");
        }
        using var fa = File.OpenRead(a.Path);
        using var fb = File.OpenRead(b.Path);
        foreach (var (ta, tb) in a.Audio.Zip(b.Audio))
        {
            if (ta.Edit != tb.Edit || ta.Info.Name != tb.Info.Name || ta.Info.Format != tb.Info.Format || ta.Info.Timescale != tb.Info.Timescale
                || !ta.Info.Config.AsSpan().SequenceEqual(tb.Info.Config) || ta.Samples.Count != tb.Samples.Count)
                throw new Skip("audio-changed", "a sound track's description or length changed");
            for (var i = 0; i < ta.Samples.Count; i++)
            {
                ct.ThrowIfCancellationRequested();
                var before = ta.Samples[i];
                var after = tb.Samples[i];
                if (before.Time != after.Time || before.Duration != after.Duration
                    || !Mp4File.ReadSample(fa, before).AsSpan().SequenceEqual(Mp4File.ReadSample(fb, after)))
                    throw new Skip("audio-changed", "a sound track's packets or timing differ");
            }
        }
        return va;
    }

    internal static Check Verify(GpuDevice gpu, string original, string candidate, CancellationToken ct)
    {
        var va = VerifyShrinkTracks(Mp4File.Read(original), Mp4File.Read(candidate), ct);
        // 24 frames across the clip, compared at 640 wide on luma.
        var count = va.Samples.Count;
        var picks = new HashSet<int>(Enumerable.Range(0, 24).Select(i => (int)((i + 0.5) * count / 24)));
        var w = Math.Min(640, va.Info.Width) & ~1;
        var h = Math.Max(2, (int)(w * (double)va.Info.Height / va.Info.Width)) & ~1;
        var left = Transcode.Frames(gpu, original, w, h, picks, ct);
        var right = Transcode.Frames(gpu, candidate, w, h, picks, ct);
        var scores = new List<double>();
        foreach (var (index, pixels) in left)
            if (right.TryGetValue(index, out var other)) scores.Add(Ssim.Compare(pixels, other, w, h));
        if (scores.Count < 12) throw new Skip("decode-error", $"only {scores.Count} frames could be compared");
        return new Check(scores.Average(), scores.Min(), scores.Count);
    }

    // ---------------------------------------------------------------- thumbnails

    /// <summary>A video's first picture as the JPEG the Captures sheet shows (480 wide).</summary>
    internal static void Thumbnail(GpuDevice gpu, string path, string thumbPath, int maxWidth = 480)
    {
        var mp4 = Mp4File.Read(path);
        var video = mp4.Video;
        if (video is null || video.Info.Width == 0) return;
        var w = Math.Min(maxWidth, video.Info.Width) & ~1;
        var h = Math.Max(2, (int)(w * (double)video.Info.Height / video.Info.Width)) & ~1;
        var frames = Transcode.Frames(gpu, path, w, h, new HashSet<int> { 0 }, CancellationToken.None);
        byte[]? pixels = frames.TryGetValue(0, out var first) ? first : null;
        if ((pixels is null || Live.CapturePicture.IsAllBlack(pixels)) && video.Samples.Count > 1)
        {
            var fallbackIndex = Math.Min(Math.Max(1, video.Samples.Count / 4), 30);
            var retry = Transcode.Frames(gpu, path, w, h, new HashSet<int> { fallbackIndex }, CancellationToken.None);
            if (retry.TryGetValue(fallbackIndex, out var later) && !Live.CapturePicture.IsAllBlack(later))
                pixels = later;
        }
        if (pixels is not null)
        {
            Directory.CreateDirectory(Path.GetDirectoryName(thumbPath)!);
            Imaging.SaveJpeg(thumbPath, pixels, w, h);
        }
    }

    internal static void TryDelete(string path)
    {
        try { if (File.Exists(path)) File.Delete(path); } catch (IOException) { } catch (UnauthorizedAccessException) { }
    }
}

/// <summary>SSIM on luma, over 8×8 blocks: how alike two pictures look (1 is the same).</summary>
internal static class Ssim
{
    internal static double Compare(byte[] a, byte[] b, int width, int height)
    {
        const double c1 = 6.5025, c2 = 58.5225; // (0.01·255)², (0.03·255)²
        double total = 0;
        var blocks = 0;
        for (var by = 0; by + 8 <= height; by += 8)
            for (var bx = 0; bx + 8 <= width; bx += 8)
            {
                double sa = 0, sb = 0, saa = 0, sbb = 0, sab = 0;
                for (var y = 0; y < 8; y++)
                    for (var x = 0; x < 8; x++)
                    {
                        var i = ((by + y) * width + bx + x) * 4;
                        var la = Luma(a, i);
                        var lb = Luma(b, i);
                        sa += la; sb += lb; saa += la * la; sbb += lb * lb; sab += la * lb;
                    }
                const int n = 64;
                var ma = sa / n;
                var mb = sb / n;
                var va = saa / n - ma * ma;
                var vb = sbb / n - mb * mb;
                var cov = sab / n - ma * mb;
                total += (2 * ma * mb + c1) * (2 * cov + c2) / ((ma * ma + mb * mb + c1) * (va + vb + c2));
                blocks++;
            }
        return blocks == 0 ? 1 : total / blocks;
    }

    private static double Luma(byte[] bgra, int i) => 0.114 * bgra[i] + 0.587 * bgra[i + 1] + 0.299 * bgra[i + 2];
}
