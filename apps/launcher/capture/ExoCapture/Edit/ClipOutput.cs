namespace ExoCapture.Edit;

internal sealed class ClipOutput : IDisposable
{
    private readonly string _output;
    private bool _published;

    internal FileStream Stream { get; }

    internal ClipOutput(string output)
    {
        _output = Path.GetFullPath(output);
        CheckAvailable();
        var temp = Path.Combine(Path.GetDirectoryName(_output)!, $".exo-{Guid.NewGuid():N}.tmp");
        Stream = new FileStream(temp, FileMode.CreateNew, FileAccess.ReadWrite, FileShare.Read, 1 << 20);
    }

    private static bool Taken(string path) => Path.Exists(path) || Path.Exists(path + ".part");

    internal static string Available(string folder, string stem, string extension)
    {
        var path = Path.Combine(folder, stem + extension);
        for (var n = 2; Taken(path); n++) path = Path.Combine(folder, $"{stem} {n}{extension}");
        return path;
    }

    internal static string PublishRecording(string part)
    {
        var final = part[..^".part".Length];
        try { File.Move(part, final); }
        catch (IOException) when (Path.Exists(final))
        {
            final = Available(Path.GetDirectoryName(final)!, Path.GetFileNameWithoutExtension(final), ".mp4");
            File.Move(part, final);
        }
        return final;
    }

    private static Skip Collision() => new("output-exists", "Another capture is using that name.");

    private void CheckAvailable()
    {
        if (Taken(_output)) throw Collision();
    }

    internal void Publish(CancellationToken ct = default, bool limitForSharing = false)
    {
        Stream.Dispose();
        ct.ThrowIfCancellationRequested();
        if (limitForSharing && new FileInfo(Stream.Name).Length > Clips.DiscordBytes)
            throw new CaptureException("The copy is over 10 MB. Trim the clip and try again.");
        CheckAvailable();
        try { File.Move(Stream.Name, _output); }
        catch (IOException) when (Path.Exists(_output)) { throw Collision(); }
        _published = true;
    }

    public void Dispose()
    {
        try { Stream.Dispose(); }
        finally { if (!_published) Clips.TryDelete(Stream.Name); }
    }
}
