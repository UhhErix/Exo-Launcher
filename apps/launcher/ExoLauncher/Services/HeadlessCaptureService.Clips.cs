using System.Text.Json;
using System.Text.Json.Nodes;

namespace ExoLauncher.Services;

internal sealed record CaptureClipReply(bool Ok, string? Message = null, CaptureItem? Item = null,
    string? Token = null, long DurationMs = 0, bool Convert = false, long BeforeBytes = 0);

internal sealed partial class HeadlessCaptureService
{
    private const string ClipBusy = "Another clip is being prepared.";
    private const string Changed = "A clip changed. Select the clips again.";
    private sealed record ReelPlan(string Token, HashSet<string> Ids, string[] Stamps, bool Convert, int Width, int Height);
    private sealed record SmallerCopy(string Token, string Id, string CopyId, string OriginalStamp, string CopyStamp);
    private sealed record RunningClip(string Job, string Method, CaptureAddon Engine);
    private RunningClip? _runningClip;
    private ReelPlan? _reel;
    private SmallerCopy? _smallerCopy;

    private static string Stamp(FileStream stream) =>
        $"{CaptureLibrary.IdOf(stream.Name)}:{stream.Length}:{File.GetCreationTimeUtc(stream.SafeFileHandle).Ticks}:{File.GetLastWriteTimeUtc(stream.SafeFileHandle).Ticks}";

    private async Task<CaptureClipReply> ClipJobAsync(Func<Task<CaptureClipReply>> work)
    {
        if (HostMode.IsDisposable) return new(false, HostMode.Refusal);
        if (Interlocked.Exchange(ref _clipBusy, 1) != 0) return new(false, ClipBusy);
        try
        {
            if (Recording || GameRunning()) return new(false, "Finish your game or recording first.");
            return await work().ConfigureAwait(false);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return new(false, "A clip is busy or unavailable. Try again when it's finished recording.");
        }
        catch (Exception ex) when (ex is InvalidOperationException or System.ComponentModel.Win32Exception or JsonException or FormatException)
        {
            return new(false, _lifetimeCts.IsCancellationRequested ? "Cancelled because Exo is closing." : CaptureMessages.Sentence(ex.Message));
        }
        finally
        {
            Volatile.Write(ref _runningClip, null);
            Volatile.Write(ref _clipBusy, 0);
        }
    }

    internal Task<CaptureClipReply> ReelInfoAsync(JsonElement parameters, CancellationToken ct) =>
        ClipJobAsync(async () =>
        {
            if (parameters.ValueKind != JsonValueKind.Object || !parameters.TryGetProperty("ids", out var items)
                || items.ValueKind != JsonValueKind.Array || items.GetArrayLength() is < 2 or > 50)
                return new(false, "Select 2–50 video clips.");
            var ids = new HashSet<string>(StringComparer.Ordinal);
            foreach (var entry in items.EnumerateArray())
                if (entry.ValueKind != JsonValueKind.String || entry.GetString() is not { Length: 16 } id || !ids.Add(id))
                    return new(false, "Select different video clips.");
            return await ReelAsync(ids, null, null, ct).ConfigureAwait(false);
        });

    internal Task<CaptureClipReply> MakeReelAsync(string? token, string? job, CancellationToken ct) =>
        ClipJobAsync(() => _reel is { } plan && token == plan.Token && job is { Length: > 0 and <= 64 }
            ? ReelAsync(plan.Ids, plan, job, ct)
            : Task.FromResult(new CaptureClipReply(false, Changed)));

    private async Task<CaptureClipReply> ReelAsync(HashSet<string> ids, ReelPlan? confirmed, string? job, CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        var sources = _library.ReelSources(ids);
        if (sources.Count != ids.Count) return new(false, "Select only videos still in Captures.");
        if (Addon is not { } engine) return new(false, CaptureMessages.Missing);
        var inputs = new List<FileStream>();
        try
        {
            foreach (var file in sources)
            {
                if (_library.Describe(file.FullName) is not { Kind: "clip" }) return new(false, Changed);
                inputs.Add(file.Open(FileMode.Open, FileAccess.Read, FileShare.Read));
            }
            var stamps = inputs.Select(Stamp).ToArray();
            var bytes = inputs.Sum(f => f.Length);
            if (new DriveInfo(sources[0].FullName).AvailableFreeSpace < bytes + bytes / 10)
                return new(false, "There isn't enough space for this reel.");
            var args = new JsonObject { ["paths"] = new JsonArray([.. sources.Select(f => (JsonNode?)f.FullName)]) };
            if (confirmed is null)
            {
                const string unreadable = "Exo couldn't read one of the clips.";
                if (await engine.CallAsync("concat.facts", args, ct).ConfigureAwait(false) is not JsonArray facts
                    || facts.Count != sources.Count) return new(false, unreadable);
                long total = 0;
                int width = 0, height = 0;
                var signatures = new HashSet<string>(StringComparer.Ordinal);
                foreach (var fact in facts)
                {
                    if (fact?["ok"]?.GetValue<bool>() != true || fact["signature"]?.GetValue<string>() is not { Length: > 0 } signature
                        || fact["durationMs"]?.GetValue<long>() is not > 0
                        || fact["width"]?.GetValue<int>() is not int w || w < 2 || fact["height"]?.GetValue<int>() is not int h || h < 2
                        || fact["hdr"]?.GetValue<bool>() is not bool hdr) return new(false, unreadable);
                    if (hdr) return new(false, "HDR clips can't be used in a reel.");
                    total += fact["durationMs"]!.GetValue<long>();
                    signatures.Add(signature);
                    if ((long)w * h > (long)width * height) (width, height) = (w, h);
                }
                _reel = new ReelPlan(Guid.NewGuid().ToString("N"), ids, stamps, signatures.Count > 1, width & ~1, height & ~1);
                return new(true, Token: _reel.Token, DurationMs: total, Convert: _reel.Convert);
            }

            if (!stamps.SequenceEqual(confirmed.Stamps)) return new(false, Changed);
            _reel = null;
            var first = sources[0];
            var stem = Path.Combine(first.DirectoryName!, $"Reel {first.CreationTime:yyyy-MM-dd}");
            var output = stem + ".mp4";
            for (var n = 2; Path.Exists(output) || Path.Exists(output + ".part"); n++) output = $"{stem} {n}.mp4";
            args["output"] = output;
            args["mode"] = confirmed.Convert ? "reencode" : "copy";
            args["width"] = confirmed.Width;
            args["height"] = confirmed.Height;
            args["job"] = job;
            Volatile.Write(ref _runningClip, new RunningClip(job!, "concat", engine));
            var reply = await engine.CallAsync("concat", args, ct).ConfigureAwait(false);
            if (reply?["ok"]?.GetValue<bool>() != true) return Refused(reply, "Reel");
            if (reply["path"]?.ToString() != output || _library.Describe(output) is not { Kind: "clip", DurationMs: > 0 } item
                || ids.Contains(item.Id)) return new(false, "Couldn't verify the reel. Check Captures before trying again.");
            return new(true, Item: item);
        }
        finally
        {
            foreach (var input in inputs) input.Dispose();
        }
    }

    internal Task<CaptureClipReply> ShrinkAsync(string? id, string? job, CancellationToken ct) =>
        ClipJobAsync(async () =>
        {
            ct.ThrowIfCancellationRequested();
            if (job is not { Length: > 0 and <= 64 } || _library.Find(id) is not { } path
                || _library.Describe(path) is not { Kind: "clip" } source) return new(false, "Choose a video in Captures.");
            if (Addon is not { } engine) return new(false, CaptureMessages.Missing);
            using var input = File.Open(path, FileMode.Open, FileAccess.Read, FileShare.Read);
            var output = Path.ChangeExtension(path, "shrink.mp4");
            if (Path.Exists(output)) return new(false, "A smaller copy already exists.");
            Volatile.Write(ref _runningClip, new RunningClip(job, "shrink", engine));
            var reply = await engine.CallAsync("shrink", new JsonObject { ["input"] = path, ["job"] = job }, ct).ConfigureAwait(false);
            if (reply?["ok"]?.GetValue<bool>() != true) return Refused(reply, "Shrink");
            if (reply["output"]?.ToString() != output || reply["ssim"] is not JsonObject
                || _library.Describe(output) is not { Kind: "clip", DurationMs: > 0 } item
                || item.Id == id || item.SizeBytes >= input.Length || reply["outputBytes"]?.GetValue<long>() != item.SizeBytes)
                return new(false, "Couldn't verify the smaller copy. Your original is safe.");
            using var copy = File.Open(output, FileMode.Open, FileAccess.Read, FileShare.Read);
            _smallerCopy = new SmallerCopy(Guid.NewGuid().ToString("N"), source.Id, item.Id, Stamp(input), Stamp(copy));
            PublishLibraryChanged("shrink");
            return new(true, Item: item, Token: _smallerCopy.Token, BeforeBytes: input.Length);
        });

    internal Task<CaptureClipReply> ReplaceShrinkAsync(string? token) =>
        ClipJobAsync(() => Task.FromResult(ReplaceShrink(token)));

    private CaptureClipReply ReplaceShrink(string? token)
    {
        if (_smallerCopy is not { } pair || token != pair.Token || _library.Find(pair.Id) is not { } path
            || _library.Find(pair.CopyId) is not { } output) return new(false, Changed);
        var aside = path + ".exo-orig";
        if (Path.Exists(aside)) return new(false, "A previous original is still in this folder.");
        using (var input = File.Open(path, FileMode.Open, FileAccess.Read, FileShare.Read | FileShare.Delete))
        using (var copy = File.Open(output, FileMode.Open, FileAccess.Read, FileShare.Read | FileShare.Delete))
        {
            if (Stamp(input) != pair.OriginalStamp || Stamp(copy) != pair.CopyStamp) return new(false, Changed);
            File.SetCreationTimeUtc(output, File.GetCreationTimeUtc(input.SafeFileHandle));
            File.SetLastWriteTimeUtc(output, File.GetLastWriteTimeUtc(input.SafeFileHandle));
            File.Move(path, aside);
            try { File.Move(output, path); }
            catch
            {
                File.Move(aside, path);
                throw;
            }
        }
        _smallerCopy = null;
        _library.Forget(path);
        _library.Forget(output);
        var recycled = (_recycleOverride ?? MainWindow.RecycleFile)(aside);
        PublishLibraryChanged("shrink");
        return new(true, recycled ? "Original moved to the Recycle Bin." : "Original kept beside the clip as .exo-orig.", _library.Describe(path));
    }

    internal async Task<CaptureClipReply> CancelClipAsync(string? job, CancellationToken ct)
    {
        if (Volatile.Read(ref _runningClip) is not { } active || active.Job != job) return new(false, "That job has finished.");
        await active.Engine.CallAsync(active.Method + ".cancel", new JsonObject { ["job"] = job }, ct).ConfigureAwait(false);
        return new(true);
    }

    private static CaptureClipReply Refused(JsonNode? reply, string action) => new(false, reply?["skipped"]?.ToString() switch
    {
        "cancelled" => reply?["reason"]?.ToString() switch
        {
            "game" => $"{action} cancelled because a game started.",
            "recording" => $"{action} cancelled because recording started.",
            "closing" => $"{action} cancelled because Exo is closing.",
            _ => $"{action} cancelled.",
        },
        "busy" => reply["detail"]?.ToString() ?? ClipBusy,
        "not-smaller" => "No space saved. Your original is unchanged.",
        "quality-loss" or "decode-error" or "frame-time" or "duration" or "color-mismatch" or "picture-size" or "output-unreadable"
            => "The copy failed the quality check. Your original is unchanged.",
        "audio-changed" or "audio-tracks" or "unsupported-tracks" => "Exo couldn't preserve every track. Your original is unchanged.",
        "no-encoder" or "no-better-encoder" => "This PC has no suitable encoder for a smaller copy.",
        "output-exists" when action == "Reel" => "That reel name is taken. Try again.",
        "already-shrunk" or "output-exists" => "A smaller copy already exists.",
        "hdr-unsupported" when action == "Reel" => "HDR clips can't be used in a reel.",
        "hdr-unsupported" => "Exo can't shrink this HDR clip without changing its colors.",
        "not-found" or "unsupported-video" or "source-unreadable" or "unreadable" => "Exo couldn't read one of the clips.",
        "recording-in-progress" => "This clip is still being recorded.",
        _ => action == "Reel" ? "Exo couldn't join these clips." : "Exo couldn't shrink this clip. Your original is unchanged.",
    });
}
