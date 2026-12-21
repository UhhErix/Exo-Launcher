using System.Text.Json;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

public sealed partial class WebHostBridge
{
    internal static bool IsValidUpscalerGameId(string? id)
    {
        if (string.IsNullOrWhiteSpace(id) || id.Length > 256) return false;
        if (id.Contains("..", StringComparison.Ordinal) || id.Contains('\\') || id.Contains('/') || id.Contains('\0'))
            return false;
        return !id.Any(char.IsControl);
    }

    private Task<object> GameUpscalersStatusAsync(JsonElement p, bool hasParams, CancellationToken ct) =>
        HandleUpscalersStatusAsync(_dlss, id => PropertiesGameAsync(id, ct), p, hasParams, ct);

    private Task<object> GameUpscalersUpdateAsync(JsonElement p, bool hasParams, CancellationToken ct) =>
        HandleUpscalersUpdateAsync(_dlss, id => PropertiesGameAsync(id, ct), p, hasParams, ct);

    private Task<object> GameUpscalersRestoreAsync(JsonElement p, bool hasParams, CancellationToken ct) =>
        HandleUpscalersRestoreAsync(_dlss, id => PropertiesGameAsync(id, ct), p, hasParams, ct);

    internal static async Task<object> HandleUpscalersStatusAsync(
        DlssSwapService dlss,
        Func<string?, Task<GameEntry?>> resolveGame,
        JsonElement p,
        bool hasParams,
        CancellationToken ct)
    {
        var id = ReadString(p, hasParams, "id");
        if (!IsValidUpscalerGameId(id)) return new { ok = false, message = "Game not found. Refresh the library." };
        var game = await resolveGame(id).ConfigureAwait(false);
        if (game is null) return new { ok = false, message = "Game not found. Refresh the library." };
        var refresh = ReadBool(p, hasParams, "refresh") == true;
        try
        {
            var status = await Task.Run(() => dlss.GetStatus(game, refresh, ct), ct).ConfigureAwait(false);
            return ProjectUpscalerStatus(dlss, game, status);
        }
        catch (OperationCanceledException) { throw; }
        catch (Exception ex)
        {
            AppLog.Warn($"game.upscalers.status failed: {ex.GetType().Name}: {ex.Message}");
            return new { ok = false, gameId = game.Id, message = "Exo could not check this game's upscalers." };
        }
    }

    internal static async Task<object> HandleUpscalersUpdateAsync(
        DlssSwapService dlss,
        Func<string?, Task<GameEntry?>> resolveGame,
        JsonElement p,
        bool hasParams,
        CancellationToken ct)
    {
        var id = ReadString(p, hasParams, "id");
        if (!IsValidUpscalerGameId(id)) return new { ok = false, updated = 0, skipped = 0, failed = 0, message = "Game not found. Refresh the library." };
        var game = await resolveGame(id).ConfigureAwait(false);
        if (game is null) return new { ok = false, updated = 0, skipped = 0, failed = 0, message = "Game not found. Refresh the library." };
        var confirmBanRisk = ReadBool(p, hasParams, "confirmBanRisk") == true;
        try
        {
            var outcome = await dlss.ApplyAllAsync(game, confirmBanRisk, ct).ConfigureAwait(false);
            var status = await Task.Run(() => dlss.GetStatus(game, refresh: false, ct), ct).ConfigureAwait(false);
            return ProjectUpscalerAction(dlss, game, outcome, status);
        }
        catch (OperationCanceledException) { throw; }
        catch (Exception ex)
        {
            AppLog.Warn($"game.upscalers.update failed: {ex.GetType().Name}: {ex.Message}");
            return new { ok = false, updated = 0, skipped = 0, failed = 1, message = "Could not update upscalers." };
        }
    }

    internal static async Task<object> HandleUpscalersRestoreAsync(
        DlssSwapService dlss,
        Func<string?, Task<GameEntry?>> resolveGame,
        JsonElement p,
        bool hasParams,
        CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        var id = ReadString(p, hasParams, "id");
        if (!IsValidUpscalerGameId(id)) return new { ok = false, updated = 0, skipped = 0, failed = 0, message = "Game not found. Refresh the library." };
        var game = await resolveGame(id).ConfigureAwait(false);
        if (game is null) return new { ok = false, updated = 0, skipped = 0, failed = 0, message = "Game not found. Refresh the library." };
        try
        {
            var outcome = await Task.Run(() => dlss.RestoreGame(game, ct), ct).ConfigureAwait(false);
            var status = await Task.Run(() => dlss.GetStatus(game, refresh: false, ct), ct).ConfigureAwait(false);
            return ProjectUpscalerAction(dlss, game, outcome, status);
        }
        catch (OperationCanceledException) { throw; }
        catch (Exception ex)
        {
            AppLog.Warn($"game.upscalers.restore failed: {ex.GetType().Name}: {ex.Message}");
            return new { ok = false, updated = 0, skipped = 0, failed = 1, message = "Could not restore upscalers." };
        }
    }

    internal object ProjectUpscalerStatus(GameEntry game, DlssSwapService.StatusResult status) =>
        ProjectUpscalerStatus(_dlss, game, status);

    private static object ProjectUpscalerStatus(DlssSwapService dlss, GameEntry game, DlssSwapService.StatusResult status) => new
    {
        ok = status.Ok,
        gameId = game.Id,
        hasUpscalers = status.HasUpscalers,
        upToDate = status.UpToDate,
        hasUpdates = status.HasUpdates,
        canRestore = status.CanRestore,
        running = status.Running,
        antiCheat = status.AntiCheat.AntiCheat,
        antiCheatClass = status.AntiCheat.AntiCheatClassWire,
        policy = status.AntiCheat.Policy,
        blocked = status.AntiCheat.Blocked,
        requiresConfirm = status.AntiCheat.RequiresConfirm,
        blockedReason = status.AntiCheat.BlockedReason,
        confirmMessage = status.AntiCheat.ConfirmMessage,
        message = status.Message,
        files = status.Rows.Select(row => new
        {
            fileName = row.Dll.FileName,
            relativePath = row.Dll.RelativePath,
            displayName = DlssSwapService.DisplayName(row.Dll.FileName),
            family = DlssSwapService.FamilyName(row.Dll.FileName),
            api = DlssSwapService.ApiName(row.Dll.FileName),
            currentVersion = dlss.DisplayVersion(row.Dll),
            latestVersion = row.Latest?.Display,
            latestRelease = row.Latest?.Release,
            signedBy = row.Dll.SignedBy,
            vendorSigned = row.Dll.VendorSigned,
            state = row.State,
            origin = row.Dll.Origin,
            canUpdate = row.CanUpdate,
            canRestore = row.CanRestore,
            skipReason = row.Dll.SkipReason,
        }).ToArray(),
    };

    private static object ProjectUpscalerAction(DlssSwapService dlss, GameEntry game, DlssSwapService.UpdateResult outcome, DlssSwapService.StatusResult status) => new
    {
        ok = outcome.Ok,
        updated = outcome.Updated,
        skipped = outcome.Skipped,
        failed = outcome.Failed,
        message = outcome.Message,
        files = (outcome.Files ?? []).Select(file => new
        {
            fileName = file.FileName,
            folder = file.Folder,
            state = file.State,
            before = file.Before,
            after = file.After,
            message = file.Message,
        }).ToArray(),
        status = ProjectUpscalerStatus(dlss, game, status),
    };
}