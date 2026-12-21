using Windows.Media.Core;
using Windows.Media.Playback;

namespace ExoLauncher.Helpers;

internal static class SoundPlayer
{
    internal static readonly AsyncLocal<Action<string, double>?> TestOutput = new();
    private static readonly Lock Gate = new();
    private static readonly HashSet<MediaPlayer> Playing = [];

    internal static void Play(string path, string? device, double volume)
    {
        if (TestOutput.Value is { } output)
        {
            output(path, volume);
            return;
        }
        var player = new MediaPlayer { Volume = Math.Clamp(volume, 0, 1), AudioCategory = MediaPlayerAudioCategory.SoundEffects };
        if (!string.IsNullOrEmpty(device))
        {
            try { player.AudioDevice = Windows.Devices.Enumeration.DeviceInformation.CreateFromIdAsync($@"\\?\SWD#MMDEVAPI#{device}#{{e6327cad-dcec-4949-ae8a-991e976a79d2}}").AsTask().GetAwaiter().GetResult(); }
            catch (Exception ex) when (ex is not OutOfMemoryException) { }
        }
        lock (Gate) Playing.Add(player);
        void Done()
        {
            lock (Gate) Playing.Remove(player);
            player.Dispose();
        }
        player.MediaEnded += (_, _) => BackgroundGuard.Run(Done);
        player.MediaFailed += (_, _) => BackgroundGuard.Run(Done);
        player.Source = MediaSource.CreateFromUri(new Uri(path));
        player.Play();
    }
}
