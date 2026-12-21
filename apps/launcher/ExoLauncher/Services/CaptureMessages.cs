namespace ExoLauncher.Services;

internal static class CaptureMessages
{
    internal const string Missing = "Exo Capture is missing from this install. Reinstall Exo to repair it.";
    internal const string Stopped = "Exo Capture stopped. Exo is starting it again; try in a moment.";
    internal const string StoppedWhileRecording = "Exo Capture stopped, so the recording ended. What it had written is recovered when Exo Capture starts again.";
    internal const string StoppedWhileBuffering = "Exo Capture stopped, so instant replay lost what it held. Exo is starting it again.";
    internal const string FolderProblem = "The captures folder can't be written. It may be full or missing; pick another in Capture settings.";

    internal static string Sentence(string? message, string? detail = null)
    {
        var raw = (message ?? "").Trim();
        var more = (detail ?? "").Trim();
        if (raw.StartsWith("Capture could not start: ", StringComparison.Ordinal))
        {
            var why = raw["Capture could not start: ".Length..];
            return why.Contains("no hardware video encoder", StringComparison.OrdinalIgnoreCase)
                ? "Exo Capture couldn't start: this PC's graphics card has no video encoder it can use."
                : "Exo Capture couldn't start: " + End(why);
        }
        return raw switch
        {
            "" => "Exo Capture couldn't do that. Try again.",
            "Instant replay is off" => "Instant replay is off. Turn it on in Capture settings.",
            "It runs while a game is open" => "Instant replay runs while a game is open. Start a game, or set it to Always in Capture settings.",
            "Nothing to save yet" => "Nothing to save yet. Instant replay has only just started.",
            "Recording could not start" => "Recording couldn't start: Exo Capture can't see the game's window yet. Try again in a moment.",
            "The captures folder can't be written." => FolderProblem,
            "Exo Capture is not running." or "Exo Capture stopped." => Stopped,
            "Snip copied, not saved" => "The snip was copied, but it wasn't saved: the captures folder can't be written.",
            "Snip not saved" => "The snip wasn't saved: the captures folder can't be written.",
            "Exo Capture can't record this game in exclusive full screen" => "Exo Capture can't record this game in exclusive full screen. Set the game to borderless.",
            "Recording failed" => DiskFull(more) ? "Recording stopped: the disk is full." : more.Length > 0 ? "Recording failed: " + End(more) : "The recording couldn't be saved.",
            "Recording stopped early" => DiskFull(more)
                ? "Recording stopped: the disk is full. What was recorded is saved."
                : "Recording stopped early. What was recorded is saved.",
            _ => End(more.Length > 0 ? raw + ": " + more : raw),
        };
    }

    internal static bool DiskFull(string text) =>
        text.Contains("not enough space", StringComparison.OrdinalIgnoreCase)
        || text.Contains("disk is full", StringComparison.OrdinalIgnoreCase)
        || text.Contains("disk full", StringComparison.OrdinalIgnoreCase);

    internal static string? ForExit(bool wasRecording, bool wasBuffering) =>
        wasRecording ? StoppedWhileRecording : wasBuffering ? StoppedWhileBuffering : null;

    private static string End(string text) =>
        text.Length == 0 || text[^1] is '.' or '?' or '!' ? text : text + ".";
}
