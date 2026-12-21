using System.Text.Json.Nodes;

namespace ExoLauncher.Services;

internal sealed record CaptureSaved(
    string Name,
    string? Id,
    string Kind,
    string Game,
    string? RelPath = null,
    bool InGame = false,
    string? SavedAt = null,
    long SizeBytes = 0);

internal sealed record CaptureFailed(string Message);

internal sealed class CaptureAnnouncer(Func<string, CaptureItem?> describe)
{
    private readonly HashSet<string> _early = new(StringComparer.OrdinalIgnoreCase);

    internal CaptureSaved? Saved(JsonNode? data)
    {
        if (Text(data, "path") is not { Length: > 0 } path) return null;
        lock (_early)
        {
            if (_early.Remove(path)) return null;
            if (Text(data, "raw") is not null)
            {
                if (_early.Count > 64) _early.Clear();
                _early.Add(path);
            }
        }
        var item = describe(path);
        var name = Path.GetFileNameWithoutExtension(path);
        var kind = Text(data, "kind");
        return new CaptureSaved(
            string.IsNullOrWhiteSpace(name) ? "capture" : name,
            item?.Id,
            kind is "clip" or "recording" or "snip" or "screenshot" ? kind : item?.Kind ?? "clip",
            item?.Game ?? "",
            item?.RelPath,
            Flag(data, "inGame"),
            item?.SavedAt,
            item?.SizeBytes ?? 0);
    }

    internal static CaptureFailed Problem(JsonNode? data) =>
        new(CaptureMessages.Sentence(Text(data, "message"), Text(data, "detail")));

    internal static CaptureFailed? Exited(JsonNode? lastState) =>
        CaptureMessages.ForExit(Flag(lastState, "recording"), Flag(lastState, "buffering")) is { } message ? new(message) : null;

    private static bool Flag(JsonNode? node, string name) =>
        node?[name] is JsonValue value && value.TryGetValue<bool>(out var on) && on;

    private static string? Text(JsonNode? node, string name) =>
        node?[name] is JsonValue value && value.TryGetValue<string>(out var text) ? text : null;
}
