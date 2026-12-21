using ExoCapture.Edit;
using ExoCapture.Encode;
using ExoCapture.Gpu;
using ExoCapture.Media;
using Vortice.DXGI;

namespace ExoCapture.Tests;

/// <summary>
/// Exo Capture's MP4 muxer. Ways it could fail: a sample's offset, size, time or sync flag is written wrong, so a clip
/// stutters, seeks to grey or won't open; a fragmented recording cut short by a crash doesn't make whole, or loses
/// what was written before the cut; making a recording plain in place moves a byte of its media; the parameter sets
/// don't reach avcC/hvcC, so Windows can't decode it; a trim starts off a key frame; two clips that can join sample
/// for sample get different signatures, or two that can't get the same.
/// </summary>
public sealed class MuxerTests : IDisposable
{
    private readonly string _folder = Directory.CreateTempSubdirectory("exo-capture-mp4").FullName;
    public void Dispose() { try { Directory.Delete(_folder, true); } catch (IOException) { } }

    [Fact]
    public void ClosingOneDecoderLeavesAnotherTransformUsable()
    {
        using var encoder = new AacCodec(encoder: true);
        var packets = new List<byte[]>();
        var pcm = new byte[AacCodec.FrameSamples * 4];
        for (var i = 0; i < 12; i++) packets.AddRange(encoder.Process(pcm));
        packets.AddRange(encoder.Flush());
        Assert.True(packets.Count > 3);
        using var active = new AacCodec(encoder: false);
        var result = new List<byte[]>();
        result.AddRange(active.Process(packets[0]));
        using (var other = new AacCodec(encoder: false))
            other.Process(packets[0]);
        foreach (var packet in packets.Skip(1)) result.AddRange(active.Process(packet));
        result.AddRange(active.Flush());
        Assert.True(result.Sum(frame => frame.Length) >= pcm.Length * 2, $"{packets.Count} packets, {result.Count} output samples");
    }

    private static readonly byte[] Sps = [0x67, 0x64, 0x00, 0x28, 0xAC, 0xD9, 0x40, 0x78, 0x02, 0x27, 0xE5, 0x84];
    private static readonly byte[] Pps = [0x68, 0xEB, 0xE3, 0xCB, 0x22, 0xC0];

    private static IReadOnlyList<TrackInfo> Tracks() =>
    [
        new("vide", "avc1", Bitstream.AvcC(Sps, Pps), 1920, 1080, 90000, "Video"),
        new("soun", "mp4a", Bitstream.AacConfig, 0, 0, 48000, "Mix"),
        new("soun", "mp4a", Bitstream.AacConfig, 0, 0, 48000, "Microphone"),
    ];

    /// <summary>Three seconds: 60 fps video (a key frame each second) with sizes that tell samples apart, and 1024-sample sound.</summary>
    private static void Fill(Mp4Writer writer, int seconds = 3)
    {
        var audioAt = 0L;
        for (var f = 0; f < seconds * 60; f++)
        {
            var time = f * 10_000_000L / 60;
            writer.Write(0, Sample(1000 + f, (byte)f), time, f % 60 == 0);
            while (audioAt <= time)
            {
                writer.Write(1, Sample(300, 0xA1), audioAt, true);
                writer.Write(2, Sample(200, 0xB2), audioAt, true);
                audioAt += 1024 * 10_000_000L / 48000;
            }
        }
    }

    private static byte[] Sample(int size, byte fill) => Enumerable.Repeat(fill, size).ToArray();

    [Fact]
    public void APlainClipReadsBackSampleForSample()
    {
        var path = Path.Combine(_folder, "plain.mp4");
        using (var writer = new Mp4Writer(path, Tracks(), fragmented: false)) { Fill(writer); writer.Finish(); }
        var mp4 = Mp4File.Read(path);
        Assert.False(mp4.Fragmented);
        Assert.Equal(3, mp4.Tracks.Count);
        var video = mp4.Video!;
        Assert.Equal(180, video.Samples.Count);
        Assert.Equal("avc1", video.Info.Format);
        Assert.Equal((1920, 1080), (video.Info.Width, video.Info.Height));
        Assert.Equal(3, video.Samples.Count(s => s.Key));
        Assert.InRange(video.DurationMs, 2990, 3010);
        Assert.Equal(["Video", "Mix", "Microphone"], mp4.Tracks.Select(t => t.Info.Name));
        using var file = File.OpenRead(path);
        for (var f = 0; f < 180; f++)
        {
            var data = Mp4File.ReadSample(file, video.Samples[f]);
            Assert.Equal(1000 + f, data.Length);
            Assert.All(data, b => Assert.Equal((byte)f, b));
            Assert.InRange(video.Ticks(video.Samples[f]) - f * 10_000_000L / 60, -150, 150); // within one 90 kHz tick
        }
        Assert.All(mp4.Tracks[2].Samples, s => Assert.Equal(200, s.Size));
        // The avcC that went in comes out.
        Assert.Equal(Bitstream.AvcC(Sps, Pps), video.Info.Config);
    }

    [Fact]
    public void AFragmentedRecordingIsMadePlainInPlace()
    {
        var path = Path.Combine(_folder, "rec.mp4");
        using (var writer = new Mp4Writer(path, Tracks(), fragmented: true)) { Fill(writer, 4); writer.Finish(); }
        var mp4 = Mp4File.Read(path);
        Assert.False(mp4.Fragmented);
        Assert.Equal(240, mp4.Video!.Samples.Count);
        Assert.Equal(4, mp4.Video.Samples.Count(s => s.Key));
        Assert.Contains(mp4.TopBoxes, b => b.Type == "free");
        Assert.DoesNotContain(mp4.TopBoxes, b => b.Type == "moof");
        using var file = File.OpenRead(path);
        Assert.All(Enumerable.Range(0, 240), f => Assert.Equal((byte)f, Mp4File.ReadSample(file, mp4.Video.Samples[f])[0]));
    }

    [Fact]
    public void ARecordingCutShortKeepsEverySecondBeforeTheCut()
    {
        var path = Path.Combine(_folder, "crash.mp4");
        var writer = new Mp4Writer(path, Tracks(), fragmented: true);
        Fill(writer, 5);
        writer.Flush();
        var whole = new FileInfo(path).Length;
        // The power goes in the middle of the last fragment.
        writer.Dispose();
        using (var f = new FileStream(path, FileMode.Open)) f.SetLength(whole - 5000);
        var cut = Mp4File.Read(path);
        Assert.True(cut.Fragmented);
        Mp4File.MakePlain(path);
        var made = Mp4File.Read(path);
        Assert.False(made.Fragmented);
        var frames = made.Video!.Samples.Count;
        // The fragments before the cut stay (seconds of 60 frames), the cut one goes.
        Assert.InRange(frames, 180, 299);
        Assert.Equal(0, frames % 60);
        using var file = File.OpenRead(path);
        Assert.Equal((byte)(frames - 1), Mp4File.ReadSample(file, made.Video.Samples[frames - 1])[0]);
    }

    private string SourceClip()
    {
        var path = Path.Combine(_folder, "source.mp4");
        WriteSource(path);
        return path;
    }

    internal static void WriteSource(string path)
    {
        using var writer = new Mp4Writer(path, Tracks(), fragmented: false);
        Fill(writer, 2);
        writer.Finish();
    }

    [Fact]
    public void ShareLimitIncludesTheFinalBytesOfAClosedMuxer()
    {
        var path = Path.Combine(_folder, "share.mp4");
        using (var tooLarge = new ClipOutput(path))
        {
            tooLarge.Stream.SetLength(Clips.DiscordBytes + 1);
            tooLarge.Stream.Dispose();
            var error = Assert.Throws<CaptureException>(() => tooLarge.Publish(TestContext.Current.CancellationToken, limitForSharing: true));
            Assert.Contains("10 MB", error.Message);
        }
        Assert.Empty(Directory.GetFiles(_folder));
        using var fits = new ClipOutput(path);
        fits.Stream.SetLength(Clips.DiscordBytes);
        fits.Publish(TestContext.Current.CancellationToken, limitForSharing: true);
        Assert.Equal(Clips.DiscordBytes, new FileInfo(path).Length);
        var full = Path.Combine(_folder, "full.mp4");
        using var unrestricted = new ClipOutput(full);
        unrestricted.Stream.SetLength(Clips.DiscordBytes + 1);
        unrestricted.Publish(TestContext.Current.CancellationToken);
        Assert.Equal(Clips.DiscordBytes + 1, new FileInfo(full).Length);
    }

    [Fact]
    public void ATrimCannotReplaceAnExistingClipOrARecoverableRecording()
    {
        var source = SourceClip();
        var original = File.ReadAllBytes(source);
        foreach (var suffix in new[] { "", ".part" })
        {
            var output = Path.Combine(_folder, suffix == "" ? "saved.mp4" : "recover.mp4");
            File.WriteAllBytes(output + suffix, original);
            var error = Assert.Throws<Skip>(() => Clips.Trim(source, 1000, 1800, output));
            Assert.Equal("output-exists", error.Reason);
            Assert.Equal(original, File.ReadAllBytes(output + suffix));
            if (suffix != "") Assert.False(File.Exists(output));
        }
        Assert.Equal(original, File.ReadAllBytes(source));
    }

    [Theory]
    [InlineData("copy")]
    [InlineData("reencode")]
    public void EvenMatchingHdrIsRefusedBeforeCreatingAReel(string mode)
    {
        var tracks = Tracks();
        var source = Path.Combine(_folder, "hdr.mp4");
        using (var writer = new Mp4Writer(source, [tracks[0] with { Hdr = true }, tracks[1], tracks[2]], fragmented: false))
        {
            Fill(writer);
            writer.Finish();
        }
        var output = Path.Combine(_folder, "joined.mp4");
        var error = Assert.Throws<Skip>(() => Clips.Concat([source, source], output, mode, 1920, 1080, _ => { }, TestContext.Current.CancellationToken));
        Assert.Equal("hdr-unsupported", error.Reason);
        Assert.Single(Directory.GetFiles(_folder));
    }

    [Fact]
    public void AStoppedTrimDoesNotPublishOrLeaveAWorkFile()
    {
        var source = SourceClip();
        var output = Path.Combine(_folder, "trim.mp4");
        Assert.Throws<OperationCanceledException>(() => Clips.Trim(source, 0, 1000, output, staged: _ => throw new OperationCanceledException()));
        Assert.Equal(source, Assert.Single(Directory.GetFiles(_folder)));
    }

    [Fact]
    public void ACopyJoinCanBeStoppedInsideTheFirstClip()
    {
        var source = SourceClip();
        var output = Path.Combine(_folder, "stopped.mp4");
        using var stop = CancellationTokenSource.CreateLinkedTokenSource(TestContext.Current.CancellationToken);
        var reports = new List<double>();
        Assert.Throws<OperationCanceledException>(() => Clips.Concat([source, source], output, "copy", 0, 0, percent =>
        {
            reports.Add(percent);
            if (percent >= 10) stop.Cancel();
        }, stop.Token));
        Assert.InRange(reports[^1], 10, 11);
        Assert.Single(Directory.GetFiles(_folder));
        Assert.Equal(120, Mp4File.Read(source).Video!.Samples.Count);
    }

    [Fact]
    public void ACopyJoinHoldsEverySourceUntilTheCopyIsComplete()
    {
        var first = SourceClip();
        var second = Path.Combine(_folder, "second.mp4");
        File.Copy(first, second);
        var output = Path.Combine(_folder, "joined.mp4");
        var progress = new List<double>();
        Clips.Concat([first, second], output, "copy", 0, 0, percent =>
        {
            if (progress.Count == 0)
            {
                foreach (var path in new[] { first, second })
                    Assert.Throws<IOException>(() => File.Open(path, FileMode.Open, FileAccess.Write, FileShare.ReadWrite).Dispose());
            }
            progress.Add(percent);
        }, TestContext.Current.CancellationToken);
        Assert.InRange(progress.Count, 3, 101);
        Assert.Equal(100, progress[^1]);
        Assert.True(progress.Zip(progress.Skip(1)).All(pair => pair.First < pair.Second));
        using var writable = File.OpenWrite(second);
        Assert.Equal(new[] { "Mix", "Microphone" }, Mp4File.Read(output).Audio.Select(t => t.Info.Name));
    }

    [Fact]
    public void ACopyJoinCannotSwapMicrophoneAndMixHalfwayThrough()
    {
        var first = SourceClip();
        var second = Path.Combine(_folder, "reversed.mp4");
        var tracks = Tracks();
        using (var writer = new Mp4Writer(second, [tracks[0], tracks[2], tracks[1]], fragmented: false))
        {
            Fill(writer, 2);
            writer.Finish();
        }
        var output = Path.Combine(_folder, "joined.mp4");
        var error = Assert.Throws<Skip>(() => Clips.Concat([first, second], output, "copy", 0, 0, _ => { }, TestContext.Current.CancellationToken));
        Assert.Equal("incompatible", error.Reason);
        Assert.NotEqual(Clips.Signature(Mp4File.Read(first)), Clips.Signature(Mp4File.Read(second)));
        Assert.False(File.Exists(output));
        Assert.Equal(2, Directory.GetFiles(_folder).Length);
    }

    [Fact]
    public void AJoinRejectsAnEmptyVideoBeforeWritingSamples()
    {
        var source = SourceClip();
        var empty = Path.Combine(_folder, "empty.mp4");
        using (var writer = new Mp4Writer(empty, Tracks(), fragmented: false)) writer.Finish();
        var output = Path.Combine(_folder, "joined.mp4");
        var error = Assert.Throws<Skip>(() => Clips.Concat([source, empty], output, "copy", 0, 0, _ => { }, TestContext.Current.CancellationToken));
        Assert.Equal("unreadable", error.Reason);
        Assert.Equal(2, Directory.GetFiles(_folder).Length);
    }

    [Fact]
    public void AJoinCannotPublishOverAnInput()
    {
        var source = SourceClip();
        var before = File.ReadAllBytes(source);
        var error = Assert.Throws<Skip>(() => Clips.Concat([source, source], source, "copy", 0, 0, _ => { }, TestContext.Current.CancellationToken));
        Assert.Equal("output-exists", error.Reason);
        Assert.Equal(before, File.ReadAllBytes(source));
        Assert.Single(Directory.GetFiles(_folder));
    }

    [Theory]
    [InlineData("")]
    [InlineData(".part")]
    public void AJoinYieldsToARecordingThatArrivesWhileWriting(string suffix)
    {
        var source = SourceClip();
        var output = Path.Combine(_folder, "joined.mp4");
        var other = output + suffix;
        var marker = "keep this recording"u8.ToArray();
        var error = Assert.Throws<Skip>(() => Clips.Concat([source, source], output, "copy", 0, 0, percent =>
        {
            if (percent == 100) File.WriteAllBytes(other, marker);
        }, TestContext.Current.CancellationToken));
        Assert.Equal("output-exists", error.Reason);
        Assert.Equal(marker, File.ReadAllBytes(other));
        Assert.Equal(2, Directory.GetFiles(_folder).Length);
    }

    [Fact]
    public void ACancelledJoinLeavesOnlyItsSourceAndCanBeRetried()
    {
        var source = SourceClip();
        var output = Path.Combine(_folder, "joined.mp4");
        using var stop = CancellationTokenSource.CreateLinkedTokenSource(TestContext.Current.CancellationToken);
        Assert.Throws<OperationCanceledException>(() => Clips.Concat([source, source], output, "copy", 0, 0, p =>
        {
            Assert.False(File.Exists(output));
            Assert.False(File.Exists(output + ".part"));
            if (p == 100) stop.Cancel();
        }, stop.Token));
        Assert.Single(Directory.GetFiles(_folder));
        var saved = Clips.Concat([source, source], output, "copy", 0, 0, _ => { }, TestContext.Current.CancellationToken);
        Assert.Equal(output, saved);
        var joined = Mp4File.Read(saved);
        Assert.Equal(240, joined.Video!.Samples.Count);
        Assert.All(joined.Audio, track => Assert.NotEmpty(track.Samples));
        Assert.Equal(2, Directory.GetFiles(_folder).Length);
    }

    [Fact]
    public void ARecordingCannotTruncateAPreviousPartFile()
    {
        var part = Path.Combine(_folder, "game.mp4.part");
        using (var writer = new Mp4Writer(part, Tracks(), fragmented: true)) { Fill(writer, 2); }
        var before = File.ReadAllBytes(part);
        Assert.Throws<IOException>(() =>
        {
            using var writer = new Mp4Writer(part, Tracks(), fragmented: true);
        });
        Assert.Equal(before, File.ReadAllBytes(part));
    }

    [Fact]
    public void RecoveryKeepsBothTheFinishedClipAndOtherPendingRecordings()
    {
        var source = SourceClip();
        var original = File.ReadAllBytes(source);
        var part = source + ".part";
        var pending = Path.Combine(_folder, "source 2.mp4.part");
        File.WriteAllText(pending, "not ours");
        using (var writer = new Mp4Writer(part, Tracks(), fragmented: true)) { Fill(writer, 4); }
        Mp4File.MakePlain(part);
        var recovered = ClipOutput.PublishRecording(part);
        Assert.Equal(Path.Combine(_folder, "source 3.mp4"), recovered);
        Assert.Equal(original, File.ReadAllBytes(source));
        Assert.Equal("not ours", File.ReadAllText(pending));
        Assert.False(File.Exists(part));
        var read = Mp4File.Read(recovered);
        Assert.False(read.Fragmented);
        Assert.NotEmpty(read.Video!.Samples);
    }

    [Fact]
    public void TwoPendingExportsCanFinishInReverseOrderWithoutLosingTheWinner()
    {
        var path = Path.Combine(_folder, "two.mp4");
        using (var first = new ClipOutput(path))
        using (var second = new ClipOutput(path))
        {
            first.Stream.Write("first"u8);
            second.Stream.Write("second"u8);
            Assert.False(File.Exists(path));
            second.Publish(TestContext.Current.CancellationToken);
            Assert.Equal("output-exists", Assert.Throws<Skip>(() => first.Publish(TestContext.Current.CancellationToken)).Reason);
        }
        Assert.Equal("second", File.ReadAllText(path));
        Assert.Single(Directory.GetFiles(_folder));
    }

    [Fact]
    public void ViewerCutsAtTheAdvertisedFrameOrRefusesWithoutWritingAnything()
    {
        var path = Path.Combine(_folder, "source.mp4");
        using (var writer = new Mp4Writer(path, Tracks(), fragmented: false)) { Fill(writer); writer.Finish(); }
        var info = Clips.TrimInfo(path);
        Assert.Equal(new long[] { 0, 1000, 2000 }, info["keyframesMs"]!.AsArray().Select(n => n!.GetValue<long>()));
        var duration = info["durationMs"]!.GetValue<long>();
        var output = Path.Combine(_folder, "trim.mp4");
        foreach (var (start, end) in new[] { (1200L, 2000L), (2000, 2000), (1000, duration + 1), (2000, 1500) })
        {
            Assert.Throws<CaptureException>(() => Clips.Trim(path, start, end, output, aligned: true));
            Assert.Single(Directory.GetFiles(_folder));
        }

        Clips.Trim(path, 1000, 2250, output, aligned: true);
        var clip = Mp4File.Read(output);
        Assert.Equal(75, clip.Video!.Samples.Count);
        using var file = File.OpenRead(output);
        Assert.Equal((byte)60, Mp4File.ReadSample(file, clip.Video.Samples[0])[0]);
        Assert.Equal((byte)134, Mp4File.ReadSample(file, clip.Video.Samples[^1])[0]);
        Assert.Equal(2, clip.Audio.Count());
        Assert.Equal(180, Mp4File.Read(path).Video!.Samples.Count);
    }

    [Fact]
    public void TrimmingVariableRateVideoKeepsTheLastSelectedFrameForItsFullDuration()
    {
        var path = Path.Combine(_folder, "variable.mp4");
        using (var writer = new Mp4Writer(path, [Tracks()[0]], fragmented: false, fps: 30))
        {
            foreach (var ms in new[] { 0, 40, 100, 155, 180, 300, 333 })
                writer.Write(0, Sample(64, (byte)ms), ms * 10_000L, ms is 0 or 100);
            writer.Finish();
        }
        var output = Clips.Trim(path, 100, 300, Path.Combine(_folder, "selection.mp4"), aligned: true);
        var video = Mp4File.Read(output).Video!;
        Assert.Equal(200, video.DurationMs);
        Assert.Equal(new[] { 4950, 2250, 10800 }, video.Samples.Select(s => s.Duration));
    }

    [Fact]
    public void AnEightFpsExportReachesItsCutEvenWhenThePresetRequestedFifteen()
    {
        var path = Path.Combine(_folder, "slow.mp4");
        using (var writer = new Mp4Writer(path, [Tracks()[0], Tracks()[1]], fragmented: false, fps: 15))
        {
            for (var i = 0; i < 40; i++) writer.Write(0, Sample(40, (byte)i), i * 1_250_000L, i == 0);
            writer.Write(1, Sample(16, 1), 0, true, 960);
            writer.Finish(videoEndTicks: 50_000_000);
        }
        var file = Mp4File.Read(path);
        Assert.Equal(5000, file.DurationMs);
        Assert.All(file.Video!.Samples, sample => Assert.Equal(11250, sample.Duration));
        Assert.Equal(960, Assert.Single(Assert.Single(file.Audio).Samples).Duration);
    }

    [Fact]
    public void JoinedThirtyFpsClipsKeepEveryFrameIncludingTheLastOne()
    {
        string Second(string name)
        {
            var path = Path.Combine(_folder, name);
            using var writer = new Mp4Writer(path, [Tracks()[0]], fragmented: false, fps: 30);
            for (var frame = 0; frame < 30; frame++)
                writer.Write(0, Sample(64, (byte)frame), frame * 10_000_000L / 30, frame == 0);
            writer.Finish();
            return path;
        }
        var output = Clips.Concat([Second("first.mp4"), Second("second.mp4")], Path.Combine(_folder, "both.mp4"),
            "copy", 0, 0, _ => { }, TestContext.Current.CancellationToken);
        var video = Mp4File.Read(output).Video!;
        Assert.Equal(60, video.Samples.Count);
        Assert.Equal(2000, video.DurationMs);
        Assert.All(video.Samples, sample => Assert.Equal(3000, sample.Duration));
    }

    [Fact]
    public void ATrimStartsOnTheKeyFrameBeforeIt()
    {
        var path = Path.Combine(_folder, "clip.mp4");
        using (var writer = new Mp4Writer(path, Tracks(), fragmented: false)) { Fill(writer, 4); writer.Finish(); }
        var output = Clips.Trim(path, 1500, 3200, Path.Combine(_folder, "trim.mp4"));
        var trim = Mp4File.Read(output);
        var video = trim.Video!;
        Assert.True(video.Samples[0].Key);
        Assert.Equal(0, video.Ticks(video.Samples[0]));
        using var file = File.OpenRead(output);
        Assert.Equal((byte)60, Mp4File.ReadSample(file, video.Samples[0])[0]); // the key frame at 1 s
        // To the first frame at or after 3.2 s (frame 192), not past it.
        Assert.Equal(192 - 60, video.Samples.Count);
        Assert.All(trim.Audio, a => Assert.True(a.Samples.Count > 0));
    }

    [Fact]
    public void SignaturesSayWhatJoinsWithoutReencoding()
    {
        string Write(string name, IReadOnlyList<TrackInfo> tracks)
        {
            var p = Path.Combine(_folder, name);
            using var w = new Mp4Writer(p, tracks, fragmented: false);
            Fill(w, 1);
            w.Finish();
            return p;
        }
        var a = Clips.Signature(Mp4File.Read(Write("a.mp4", Tracks())));
        var b = Clips.Signature(Mp4File.Read(Write("b.mp4", Tracks())));
        var other = Tracks().ToList();
        other[0] = other[0] with { Width = 1280, Height = 720 };
        var c = Clips.Signature(Mp4File.Read(Write("c.mp4", other)));
        Assert.Equal(a, b);
        Assert.NotEqual(a, c);
    }

    [Theory]
    [InlineData("picture", "frame-time")]
    [InlineData("clock", "frame-time")]
    [InlineData("sound", "audio-changed")]
    [InlineData("role", "audio-changed")]
    [InlineData("priming", "audio-changed")]
    public void ShrinkRejectsRetimedSamplesOrRenamedTracksEvenAtEqualDuration(string change, string reason)
    {
        Mp4File Clip(string name, string edit)
        {
            var path = Path.Combine(_folder, name);
            var tracks = Tracks();
            var audio = tracks[1] with { Name = edit == "role" ? "Microphone" : "Mix" };
            var video = tracks[0] with { Timescale = edit == "clock" ? 90000 : 15360 };
            using (var writer = new Mp4Writer(path, [audio, video], fragmented: false))
            {
                if (edit != "priming") writer.SetEdit(0, new TrackEdit(80, 960));
                writer.Write(1, Sample(150, 0x10), 0, true);
                writer.Write(0, Sample(60, 0x20), 0, true);
                writer.Write(1, Sample(120, 0x30), edit == "picture" ? 250_000 : 500_000, false);
                writer.Write(0, Sample(80, 0x40), edit == "sound" ? 250_000 : 500_000, true,
                    edit == "sound" ? 3600 : 2400);
                writer.Finish(videoEndTicks: 1_000_000);
            }
            return Mp4File.Read(path);
        }

        var source = Clip("original.mp4", "");
        var candidate = Clip("candidate.mp4", change);
        var ct = TestContext.Current.CancellationToken;
        Assert.Equal(new TrackEdit(80, 960), source.Audio.Single().Edit);
        Assert.Equal(source.DurationMs, candidate.DurationMs);
        Assert.Equal(source.Audio.Single().DurationMs, candidate.Audio.Single().DurationMs);
        Assert.Equal(2, Clips.VerifyShrinkTracks(source, Clip("same.mp4", ""), ct).Samples.Count);
        Assert.Equal(reason, Assert.Throws<Skip>(() => Clips.VerifyShrinkTracks(source, candidate, ct)).Reason);
    }

    [Fact]
    public void WindowsVp9DrainsEveryFrameWhenTheExtensionIsAvailable()
    {
        GpuDevice gpu;
        try { gpu = GpuDevice.Shared(); }
        catch (CaptureException) { Assert.Skip("No graphics card here."); return; }
        var choice = VideoEncoder.Find(Codec.Vp9, gpu.Luid, false).FirstOrDefault();
        if (choice is null) { Assert.Skip("No Windows VP9 encoder here."); return; }
        const int width = 640, height = 360, frames = 12;
        var pictures = new List<byte[]>();
        var nv12 = new byte[width * height * 3 / 2];
        Array.Fill(nv12, (byte)128);
        using (var encoder = new VideoEncoder(gpu, choice, width, height, 30, 2_000_000, RateMode.Clip, false,
            (bytes, _, _) => pictures.Add(bytes)))
        {
            for (var i = 0; i < frames; i++)
            {
                Array.Fill(nv12, (byte)(i * 16 + 16), 0, width * height);
                gpu.Context.UpdateSubresource(nv12, encoder.NextInput(), 0, width);
                Assert.True(encoder.Encode(i * 10_000_000L / 30, 10_000_000L / 30, i == 0), encoder.Failed);
            }
        }
        Assert.Equal(frames, pictures.Count);
        Assert.All(pictures, bytes => Assert.NotEmpty(bytes));
    }

    /// <summary>A short clip from the card's H.264 encoder (or Windows' own), muxed here, and decoded by Windows frame for frame.</summary>
    [Fact]
    public void WindowsDecodesWhatTheMuxerWrites()
    {
        GpuDevice gpu;
        try { gpu = GpuDevice.Shared(); }
        catch (CaptureException) { Assert.Skip("No graphics card here."); return; }
        var choice = VideoEncoder.Find(Codec.H264, gpu.Luid, true).Concat(VideoEncoder.Find(Codec.H264, gpu.Luid, false)).FirstOrDefault();
        if (choice is null) { Assert.Skip("No H.264 encoder here."); return; }
        const int w = 640, h = 360, frames = 30;
        var packets = new List<(byte[] Data, long Time, bool Key)>();
        var encoder = new VideoEncoder(gpu, choice, w, h, 30, 2_000_000, RateMode.Clip, false, (d, t, k) => { lock (packets) packets.Add((d, t, k)); });
        using (var source = gpu.Texture(w, h, Format.B8G8R8A8_UNorm))
        using (var convert = new VideoConverter(gpu, w, h, Format.B8G8R8A8_UNorm, w, h, Format.NV12, false))
        {
            for (var f = 0; f < frames; f++)
            {
                var pixels = new byte[w * h * 4];
                for (var i = 0; i < pixels.Length; i += 4) { pixels[i] = (byte)(i / 4 % w + f * 8); pixels[i + 1] = (byte)(i / 4 / w); pixels[i + 2] = (byte)(f * 8); pixels[i + 3] = 255; }
                gpu.Context.UpdateSubresource(pixels, source, 0, (uint)(w * 4));
                convert.Convert(source, encoder.NextInput());
                var until = Environment.TickCount64 + 3000;
                while (!encoder.Encode(f * 10_000_000L / 30, 10_000_000L / 30, f == 0) && Environment.TickCount64 < until) { }
            }
            encoder.Dispose();
        }
        Assert.Equal(frames, packets.Count);
        var track = Bitstream.Track(Codec.H264, encoder.SequenceHeader, packets.First(p => p.Key).Data, w, h, false);
        Assert.NotNull(track);
        var path = Path.Combine(_folder, "decode.mp4");
        using (var writer = new Mp4Writer(path, [track], fragmented: false, 30))
        {
            foreach (var p in packets) writer.Write(0, Bitstream.ToSample(Codec.H264, p.Data), p.Time, p.Key);
            writer.Finish();
        }
        using var decoder = new VideoDecoder(gpu, path);
        var decoded = 0;
        while (decoder.Next() is not null) decoded++;
        Assert.Equal(frames, decoded);
    }
}
