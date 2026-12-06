namespace ExoLauncher.Services;

public sealed partial class WebHostBridge
{
    private static ExoLinks.Place? _pendingOpen;

    internal void OpenLink(ExoLinks.Place place) => PostEvent("app.open", new { room = place.Room, part = place.Part });

    internal static void QueueOpen(ExoLinks.Place place) => Volatile.Write(ref _pendingOpen, place);

    private static object AppPendingOpen() => Interlocked.Exchange(ref _pendingOpen, null) is { } place
        ? new { room = (string?)place.Room, part = place.Part } : new { room = (string?)null, part = (string?)null };
}
