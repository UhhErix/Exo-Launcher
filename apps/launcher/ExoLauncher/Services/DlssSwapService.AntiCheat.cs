using ExoLauncher.Models;

namespace ExoLauncher.Services;

public sealed partial class DlssSwapService
{
    internal const string RiotVanguard = AntiCheatTree.RiotVanguard;
    internal const string UnreadableInstall = AntiCheatTree.UnreadableInstall;

    internal static readonly HashSet<string> AlwaysBlockedFamilies = new(StringComparer.OrdinalIgnoreCase)
    {
        AntiCheatTree.RiotVanguard,
        "Ricochet",
        "EA Javelin",
        "FACEIT",
        "Hyperion",
        "Warden",
        AntiCheatCheck.ValveAntiCheat,
        AntiCheatCheck.PossiblyVacName,
        "PunkBuster",
        "EQU8",
    };

    public sealed record AntiCheatDecision(
        string? AntiCheat,
        string AntiCheatClassWire,
        string Policy,
        bool Blocked,
        bool RequiresConfirm,
        string? BlockedReason,
        string? ConfirmMessage);

    internal static bool NeverAllowed(GameEntry game, string antiCheat) =>
        AntiCheatTree.NeverAllowed(game, antiCheat) ||
        AntiCheatCheck.Split(antiCheat).Any(AlwaysBlockedFamilies.Contains);

    internal static string UpscalerConfirmMessage(string? gameTitle, string? antiCheatLabel, bool unknownOrFailed = false, bool possiblyVac = false)
    {
        var title = string.IsNullOrWhiteSpace(gameTitle) ? "This game" : gameTitle.Trim();
        if (unknownOrFailed)
            return $"Exo could not determine {title}'s anti-cheat. Some online games check their files and may refuse to start or flag the change. Restore puts the original back.";
        if (possiblyVac)
            return $"{title} may use Valve Anti-Cheat. Some online games check their files and may refuse to start or flag the change. Restore puts the original back.";
        if (!string.IsNullOrWhiteSpace(antiCheatLabel) && !AntiCheatClass.IsUnknownAntiCheatLabel(antiCheatLabel))
            return $"{title} uses {antiCheatLabel.Trim()}. Some online games check their files and may refuse to start or flag the change. Restore puts the original back.";
        return $"{title} uses anti-cheat. Some online games check their files and may refuse to start or flag the change. Restore puts the original back.";
    }

    internal static AntiCheatDecision EvaluateAntiCheat(
        GameEntry game,
        AntiCheatCheck.Answer answer,
        LocalGameMetadata? localMetadata = null,
        bool useDefaultMetadata = true)
    {
        var label = answer.Label;
        if (AntiCheatCheck.IsRiot(game) || answer.Names.Contains(AntiCheatTree.RiotVanguard))
        {
            return new AntiCheatDecision(
                AntiCheatTree.RiotVanguard,
                "competitivePvpOnline",
                "confirm",
                Blocked: false,
                RequiresConfirm: true,
                BlockedReason: null,
                ConfirmMessage: UpscalerConfirmMessage(game.Title, AntiCheatTree.RiotVanguard));
        }

        if (answer.Kind == AntiCheatCheck.Kind.Unknown || AntiCheatCheck.IsUnknownLabel(label))
        {
            return new AntiCheatDecision(
                null,
                "unknown",
                "confirm",
                Blocked: false,
                RequiresConfirm: true,
                BlockedReason: null,
                ConfirmMessage: UpscalerConfirmMessage(game.Title, null, unknownOrFailed: true));
        }

        if (answer.Kind == AntiCheatCheck.Kind.PossiblyVac)
        {
            return new AntiCheatDecision(
                AntiCheatCheck.ValveAntiCheat,
                "competitivePvpOnline",
                "confirm",
                Blocked: false,
                RequiresConfirm: true,
                BlockedReason: null,
                ConfirmMessage: UpscalerConfirmMessage(game.Title, null, possiblyVac: true));
        }

        var strictFamily = answer.Names.Any(AlwaysBlockedFamilies.Contains);
        if (strictFamily)
        {
            return new AntiCheatDecision(
                label,
                "competitivePvpOnline",
                "confirm",
                Blocked: false,
                RequiresConfirm: true,
                BlockedReason: null,
                ConfirmMessage: UpscalerConfirmMessage(game.Title, label));
        }

        var listed = AntiCheatClass.ListedClassFor(game);
        if (answer.Kind == AntiCheatCheck.Kind.None)
        {
            if (listed == GameAntiCheatClass.CompetitivePvpOnline)
            {
                return new AntiCheatDecision(
                    label,
                    "competitivePvpOnline",
                    "confirm",
                    Blocked: false,
                    RequiresConfirm: true,
                    BlockedReason: null,
                    ConfirmMessage: UpscalerConfirmMessage(game.Title, label));
            }
            if (listed == GameAntiCheatClass.OnlineNonCompetitivePve)
            {
                return new AntiCheatDecision(
                    label,
                    "onlineNonCompetitivePve",
                    "confirm",
                    Blocked: false,
                    RequiresConfirm: true,
                    BlockedReason: null,
                    ConfirmMessage: UpscalerConfirmMessage(game.Title, label));
            }
            return new AntiCheatDecision(
                null,
                "offlineAntiCheat",
                "allowed",
                Blocked: false,
                RequiresConfirm: false,
                BlockedReason: null,
                ConfirmMessage: null);
        }

        var acClass = useDefaultMetadata && localMetadata is null
            ? AntiCheatClass.Classify(game, answer)
            : AntiCheatClass.Classify(game, answer, localMetadata);

        if (acClass == GameAntiCheatClass.OfflineAntiCheat)
        {
            return new AntiCheatDecision(
                label,
                "offlineAntiCheat",
                "allowed",
                Blocked: false,
                RequiresConfirm: false,
                BlockedReason: null,
                ConfirmMessage: null);
        }

        var wire = acClass == GameAntiCheatClass.OnlineNonCompetitivePve
            ? "onlineNonCompetitivePve"
            : "competitivePvpOnline";

        return new AntiCheatDecision(
            label,
            wire,
            "confirm",
            Blocked: false,
            RequiresConfirm: true,
            BlockedReason: null,
            ConfirmMessage: UpscalerConfirmMessage(game.Title, label));
    }
}