using System.Net.Sockets;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using ExoCapture.Edit;
using ExoCapture.Encode;
using ExoCapture.Media;

namespace ExoCapture.Tests;

public sealed class ClipJobsBridge
{
    [Fact]
    public async Task Serve()
    {
        if (!int.TryParse(Environment.GetEnvironmentVariable("EXO_TEAR_PORT"), out var port)) return;
        var ct = TestContext.Current.CancellationToken;
        using var tcp = new TcpClient { NoDelay = true };
        await tcp.ConnectAsync("127.0.0.1", port, ct);
        using var input = new StreamReader(tcp.GetStream());
        using var output = new StreamWriter(tcp.GetStream(), new UTF8Encoding(false)) { AutoFlush = true };
        Trial? trial = null;
        try
        {
            while (await input.ReadLineAsync(ct) is { } line)
            {
                var command = JsonNode.Parse(line)!;
                object result;
                switch (command.Str("cmd"))
                {
                    case "open":
                        trial = new Trial();
                        result = trial.Snapshot();
                        break;
                    case "act":
                        result = await trial!.Act(command, ct);
                        break;
                    case "observe":
                        result = trial!.Snapshot();
                        break;
                    case "close":
                        await trial!.DisposeAsync();
                        trial = null;
                        result = true;
                        break;
                    default: throw new InvalidDataException(line);
                }
                await output.WriteLineAsync(JsonSerializer.Serialize(result).AsMemory(), ct);
            }
        }
        catch (Exception error) when (!ct.IsCancellationRequested)
        {
            await output.WriteLineAsync(JsonSerializer.Serialize(new { bridgeError = error.ToString() }).AsMemory(), ct);
            throw;
        }
        finally
        {
            if (trial is not null) await trial.DisposeAsync();
        }
    }

    private sealed class Job(string kind)
    {
        internal string Kind => kind;
        internal readonly TaskCompletionSource Staged = new(TaskCreationOptions.RunContinuationsAsynchronously);
        internal readonly ManualResetEventSlim Release = new();
        internal Task<string> Result = null!;
        internal CancellationToken Cancellation;
    }

    private sealed class Trial : IClipVideo, IAsyncDisposable
    {
        private readonly string _root = Directory.CreateTempSubdirectory("exo-clip-jobs-").FullName;
        private readonly Dictionary<string, byte[]> _originals = [];
        private readonly List<Job> _running = [];
        private readonly SortedDictionary<int, int> _attempts = [];
        private readonly Controller _controller;
        private Job? _starting;

        internal Trial()
        {
            _controller = new Controller(new Config { Folder = _root, ReplayMode = "off" }, this, Pause);
            Original("cut.mp4", 1);
        }

        private string Original(string name, byte marker)
        {
            var path = Path.Combine(_root, name);
            if (_originals.ContainsKey(path)) return path;
            using (var writer = new Mp4Writer(path, [Track], fragmented: false, 60))
            {
                for (var frame = 0; frame < 6; frame++)
                    writer.Write(0, Enumerable.Repeat(marker, 4096).ToArray(), frame * 10_000_000L / 60, frame == 0);
                writer.Finish();
            }
            _originals.Add(path, File.ReadAllBytes(path));
            return path;
        }

        private void Pause(CancellationToken cancellation)
        {
            var job = _starting!;
            job.Cancellation = cancellation;
            job.Staged.SetResult();
            if (!job.Release.Wait(TimeSpan.FromSeconds(30))) throw new TimeoutException("Tear did not release the clip");
        }

        private string Run(string kind, JsonObject args)
        {
            try
            {
                var result = _controller.Handle(kind, args, 0);
                if (result.Str("skipped") is { } skipped) return skipped;
                return Path.GetFileName(result.Str("path") ?? result.Str("output")) ?? "no output";
            }
            catch (CaptureException ex) when (ex.Message is "Another clip is being prepared." or "Finish your game or recording before exporting.")
            {
                return "busy";
            }
            catch (CaptureException ex) when (ex.Message.StartsWith("Export stopped", StringComparison.Ordinal))
            {
                return "cancelled";
            }
        }

        private async Task<string> Start(string kind, int id, bool convert, CancellationToken ct)
        {
            _attempts[id] = _attempts.GetValueOrDefault(id) + 1;
            var input = Original($"{id}.mp4", (byte)(id + 1));
            var args = new JsonObject
            {
                ["input"] = input, ["path"] = input, ["preset"] = "youtube",
                ["job"] = id.ToString(), ["mode"] = convert ? "reencode" : "copy",
                ["paths"] = new JsonArray(input, Path.Combine(_root, "cut.mp4")),
                ["output"] = Path.Combine(_root, $"{id} joined.mp4"),
            };
            var job = new Job(kind);
            _starting = job;
            job.Result = Task.Run(() => Run(kind, args), ct);
            _running.Add(job);
            await Task.WhenAny(job.Staged.Task, job.Result).WaitAsync(ct);
            _starting = null;
            if (job.Staged.Task.IsCompleted) return "accepted";
            return await Finish(job);
        }

        private async Task<string> Finish(Job job)
        {
            job.Release.Set();
            try { return await job.Result; }
            finally
            {
                _running.Remove(job);
                job.Release.Dispose();
            }
        }

        internal async Task<string> Act(JsonNode command, CancellationToken ct)
        {
            var op = command.Str("op");
            var job = _running.FirstOrDefault();
            switch (op)
            {
                case "request" or "retry":
                    return await Start(command.Str("kind")!, command.Int("id", 0), command.Bool("convert", false), ct);
                case "gameStart" or "gameStop":
                    _controller.Handle("game", op == "gameStart" ? new JsonObject { ["id"] = "fixture", ["folder"] = _root } : null, 0);
                    break;
                case "recordStart" or "recordStop":
                    _controller.Handle("record.toggle", null, 0);
                    break;
                case "close":
                    _controller.Dispose();
                    break;
                case "cancel":
                    var kind = command.Str("kind");
                    _controller.Handle(kind + ".cancel", null, 0);
                    if (job?.Kind != kind) return "idle";
                    break;
                case "complete": break;
                default: throw new InvalidDataException(op);
            }
            if (job is null || op is "gameStop" or "recordStop") return "idle";
            if (job.Kind == "trim" && op is ("gameStart" or "recordStart")) return "idle";
            return await Finish(job);
        }

        internal object Snapshot()
        {
            var files = Directory.GetFiles(_root, "*", SearchOption.AllDirectories).Except(_originals.Keys).ToArray();
            var outputs = files.Where(p => !p.EndsWith(".tmp", StringComparison.Ordinal)).ToArray();
            return new
            {
                attempts = _attempts.Values.ToArray(),
                intact = _originals.All(p => File.Exists(p.Key) && File.ReadAllBytes(p.Key).SequenceEqual(p.Value)),
                recording = _controller.State().Bool("recording", false),
                running = _running.Select(j => j.Kind).ToArray(),
                cancelled = _running.Any(j => j.Cancellation.IsCancellationRequested),
                staging = files.Count(p => p.EndsWith(".tmp", StringComparison.Ordinal)),
                hasSamples = outputs.All(p => p.EndsWith(".mp4", StringComparison.Ordinal) && Mp4File.Read(p).Video?.Samples.Count > 0),
                outputs = outputs
                    .Select(p => Path.GetRelativePath(_root, p)).Order(StringComparer.Ordinal).ToArray(),
            };
        }

        public async ValueTask DisposeAsync()
        {
            _controller.Dispose();
            foreach (var job in _running) job.Release.Set();
            try { await Task.WhenAll(_running.Select(j => j.Result)); }
            finally
            {
                foreach (var job in _running) job.Release.Dispose();
                Directory.Delete(_root, recursive: true);
            }
        }

        private static readonly TrackInfo Track = new("vide", "avc1",
            Bitstream.AvcC([0x67, 0x64, 0, 0x28, 0xAC, 0xD9, 0x40, 0x78, 2, 0x27, 0xE5, 0x84],
                [0x68, 0xEB, 0xE3, 0xCB, 0x22, 0xC0]), 1920, 1080, 90000, "Video");

        public bool CanShrink(Codec codec) => codec == Codec.H264;

        public TrackInfo Export(string path, long start, long stop, Clips.ExportPlan plan, Action<byte[], long, bool> write, CancellationToken ct)
            => Encode(path, write, ct);

        public TrackInfo Shrink(string path, TrackInfo source, Codec codec, int bitrate, Action<byte[], long, bool> write, CancellationToken ct)
            => Encode(path, write, ct);

        private TrackInfo Encode(string path, Action<byte[], long, bool> write, CancellationToken ct)
        {
            var video = Mp4File.Read(path).Video!;
            if (_starting?.Kind != "concat") Pause(ct);
            foreach (var sample in video.Samples)
            {
                ct.ThrowIfCancellationRequested();
                write([1, 2, 3], video.Ticks(sample), sample.Key);
            }
            return Track;
        }

        public Clips.Check Verify(string original, string candidate, CancellationToken ct)
        {
            var video = Clips.VerifyShrinkTracks(Mp4File.Read(original), Mp4File.Read(candidate), ct);
            return new Clips.Check(1, 1, video.Samples.Count);
        }
    }
}
