using System.Text;

namespace ExoLauncher.Adapters;

internal readonly record struct SteamManifestText(string? Text, DateTimeOffset? WrittenAt, long? Length)
{
    internal bool Readable => Text is not null && WrittenAt is not null;
}

internal static class SteamManifestFile
{
    private static readonly DateTime MinimumStamp = new(2000, 1, 1, 0, 0, 0, DateTimeKind.Utc);

    internal static Action<string>? AfterTextRead { get; set; }

    internal static SteamManifestText Read(string path)
    {
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read,
                FileShare.ReadWrite | FileShare.Delete, bufferSize: 1);
            if (!TryStamp(stream, out var before)) return default;
            string text;
            using (var reader = new StreamReader(stream, Encoding.UTF8, detectEncodingFromByteOrderMarks: true,
                       bufferSize: (int)Math.Clamp(before.Length, 128, 4096), leaveOpen: true))
                text = reader.ReadToEnd();
            AfterTextRead?.Invoke(path);
            if (!TryStamp(stream, out var after) || before != after) return default;
            return new SteamManifestText(text, before.WrittenAt, before.Length);
        }
        catch
        {
            return default;
        }
    }

    private static bool TryStamp(FileStream stream, out (DateTimeOffset WrittenAt, long Length) stamp)
    {
        stamp = default;
        try
        {
            var utc = File.GetLastWriteTimeUtc(stream.SafeFileHandle);
            if (utc < MinimumStamp) return false;
            stamp = (new DateTimeOffset(utc, TimeSpan.Zero), stream.Length);
            return true;
        }
        catch
        {
            return false;
        }
    }
}
