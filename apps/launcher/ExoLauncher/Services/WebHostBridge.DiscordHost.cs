using System.Text.Json;
using ExoLauncher.Services.DiscordHost;

namespace ExoLauncher.Services;

public sealed partial class WebHostBridge
{
    private void OnDiscordCallChanged(long callStartedMs, long callRevision) =>
        PostEvent("discord.host.call", new { callStartedMs, callRevision });

    private void OnDiscordVoiceChanged(DiscordVoiceState state) => PostEvent("discord.host.voice", state);

    private void OnDiscordNotification(DiscordNotification notification) => PostEvent("discord.host.notification", notification);

    private object DiscordVoiceGet() => new { ok = true, voice = _services.DiscordVoice.State };

    private async Task<object> DiscordVoiceSetAsync(JsonElement p, bool hasParams, CancellationToken ct)
    {
        try
        {
            var state = await _services.DiscordVoice.SetAsync(ReadBool(p, hasParams, "mute"), ReadBool(p, hasParams, "deaf"), ct).ConfigureAwait(false);
            return new { ok = true, voice = state };
        }
        catch (Exception ex) when (ex is IOException or TimeoutException or DiscordIpcException or InvalidOperationException)
        {
            return VoiceProblem(ex);
        }
    }

    private async Task<object> DiscordVoiceLeaveAsync(CancellationToken ct)
    {
        try
        {
            var state = await _services.DiscordVoice.LeaveAsync(ct).ConfigureAwait(false);
            return new { ok = true, voice = state };
        }
        catch (Exception ex) when (ex is IOException or TimeoutException or DiscordIpcException or InvalidOperationException)
        {
            return VoiceProblem(ex);
        }
    }

    private object DiscordVoiceLink()
    {
        var voice = _services.DiscordVoice;
        BackgroundGuard.QueueAsync(async () =>
        {
            try { await voice.LinkAsync(CancellationToken.None).ConfigureAwait(false); }
            catch (Exception ex) when (ex is IOException or TimeoutException or HttpRequestException or DiscordIpcException or JsonException)
            {
                AppLog.Info("Discord voice link: " + ex.GetType().Name);
            }
            OnDiscordVoiceChanged(voice.State);
        });
        return new { ok = true, voice = voice.State };
    }

    private object VoiceProblem(Exception ex)
    {
        AppLog.Info("Discord voice: " + ex.GetType().Name);
        var message = ex switch
        {
            InvalidOperationException => "Discord isn't linked",
            DiscordIpcException => "Discord said no",
            _ => "Couldn't reach Discord",
        };
        return new { ok = false, message, voice = _services.DiscordVoice.State };
    }

    private object DiscordHostStatus(JsonElement p, bool hasParams)
    {
        if (ReadBool(p, hasParams, "rediscover") == true)
            _services.DiscordHost.DiscoverOnEntry();
        var status = _services.DiscordHost.Status;
        return new
        {
            ok = true,
            enabled = status.Enabled,
            mode = status.Mode,
            phase = status.Phase,
            appPath = status.AppPath,
            appFound = status.AppFound,
            running = status.Running,
            origin = status.Origin,
            shown = status.Shown,
            captionRows = status.CaptionRows,
            pid = status.Pid,
            hwnd = status.Hwnd,
            pids = status.Pids,
            callStartedMs = status.CallStartedMs,
            callRevision = status.CallRevision,
            message = status.Message,
        };
    }

    private object DiscordHostBounds(JsonElement p, bool hasParams)
    {
        var x = (int)(ReadDouble(p, hasParams, "x") ?? 0);
        var y = (int)(ReadDouble(p, hasParams, "y") ?? 0);
        var w = (int)(ReadDouble(p, hasParams, "w") ?? 0);
        var h = (int)(ReadDouble(p, hasParams, "h") ?? 0);
        var hwnd = (nint)(long)(ReadDouble(p, hasParams, "hwnd") ?? 0);
        if (w <= 0 || h <= 0)
            return new { ok = false };
        _services.DiscordHost.Present(x, y, w, h, hwnd);
        return new { ok = true };
    }

    private object DiscordHostHide()
    {
        _services.DiscordHost.Hide();
        return new { ok = true };
    }

    private object DiscordHostOpen()
    {
        _services.DiscordHost.Open();
        var status = _services.DiscordHost.Status;
        return new { ok = true, status = new { phase = status.Phase, running = status.Running } };
    }

    private async Task<object> DiscordHostChannelAsync(JsonElement p, bool hasParams, CancellationToken ct)
    {
        var channelId = ReadString(p, hasParams, "channelId");
        if (!DiscordNotifications.IsChannelId(channelId)) return new { ok = false, message = "That isn't a Discord conversation" };
        try
        {
            await _services.DiscordVoice.ShowChannelAsync(channelId!, ct).ConfigureAwait(false);
            return new { ok = true, message = (string?)null };
        }
        catch (Exception ex) when (ex is IOException or TimeoutException or DiscordIpcException or InvalidOperationException)
        {
            AppLog.Info("Discord show conversation: " + ex.GetType().Name);
            return new { ok = false, message = (string?)(ex is InvalidOperationException ? "Discord isn't linked" : "Couldn't reach Discord") };
        }
    }

    private object DiscordHostQuitting()
    {
        _services.DiscordHost.UiQuitting();
        return new { ok = true };
    }

    private object DiscordHostConfigure(JsonElement p, bool hasParams)
    {
        bool? enabled = ReadBool(p, hasParams, "enabled");
        var mode = ReadString(p, hasParams, "mode");
        var appPath = ReadString(p, hasParams, "appPath");
        _services.Settings.SetDiscordHost(enabled, mode, appPath);
        _services.DiscordHost.Refresh();
        var status = _services.DiscordHost.Status;
        return new { ok = true, status = new { phase = status.Phase, mode = status.Mode, appFound = status.AppFound } };
    }
}
