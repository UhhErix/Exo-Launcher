global using System;
global using System.Collections.Generic;
global using System.Linq;
global using ExoLauncher.Helpers;
using ExoLauncher.Services.DiscordHost;

public static class ExoRestartAudio
{
    public static string Capture(int[] pids)
    {
        bool incomplete = false;
        var sample = DiscordAudioBusy.Probe(pids, _ => incomplete = true);
        return sample.Capture ? "active" : incomplete || sample.Busy == AudioBusyState.Unknown ? "unknown" : "idle";
    }
}
