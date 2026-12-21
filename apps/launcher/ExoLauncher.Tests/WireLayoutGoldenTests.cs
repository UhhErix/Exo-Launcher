using System.Buffers.Binary;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class WireLayoutGoldenTests
{
    private const string UpdateEnvVar = "EXO_UPDATE_GOLDEN";

    private static readonly JsonSerializerOptions PrettyJson = new()
    {
        WriteIndented = true,
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        DefaultIgnoreCondition = JsonIgnoreCondition.Never,
    };

    private sealed class WireLayout
    {
        public int SchemaVersion { get; set; }
        public string SchemaHash { get; set; } = "";
        public string CodecLayout { get; set; } = "";
        public string Progress { get; set; } = "";
        public string Library { get; set; } = "";
        public string Bootstrap { get; set; } = "";
        public string LibraryUpdated { get; set; } = "";
        public string GameGet { get; set; } = "";
        public string GameExtras { get; set; } = "";
    }

    internal static string PinnedGuidance =>
        "The coded bytes of the exo-wire records moved. Raise wireVersion in contracts/host-v1.json so the handshake " +
        $"advertises a new schema hash and a peer on the old layout is refused at the handshake, run node tools/check-contracts.mjs --write, " +
        $"then regenerate Golden/wire.layout.json with {UpdateEnvVar}=1.";

    internal static InstallProgressDto ActiveTransfer() => new()
    {
        GameId = "steam:620",
        Phase = "download",
        Percent = 42.5,
        BytesDownloaded = 1_073_741_824,
        BytesToDownload = 2_576_980_377,
        BytesPerSecond = 7_340_032,
        Status = "Downloading",
        Control = "pause",
        StoreUrl = "steam://install/620",
        CanCancel = true,
        CanPause = true,
        IsActive = true,
    };

    private const long Account = 4_294_967_301;
    private const long Sequence = 8_589_934_599;
    private const long Coverage = 12_884_901_899;

    private static GamePageDto GroupedGame() => new()
    {
        Id = "steam:620",
        Title = "Portal 2",
        Store = "steam",
        Stores = ["steam", "epic"],
        CanonicalTitleKey = "portal 2",
        SelectedVariantId = "steam:620",
        Installed = true,
        Owned = true,
        EntitlementState = EntitlementState.Owned,
        PlaytimeMinutes = 245,
        Status = "Ready",
        LaunchTarget = "620",
        Deps = ["Steam client"],
        SizeBytes = 9_345_678_901,
        ArtRevision = 44,
        Variants =
        [
            new()
            {
                Id = "steam:620", Store = "steam", Installed = true, Owned = true,
                EntitlementState = EntitlementState.Owned, PrimaryAction = "play", LaunchTarget = "620",
                PlaytimeMinutes = 215, PlaytimeKind = "estimated", PlaytimeSeedMinutes = 60,
                LastPlayedUtc = "2026-10-20T00:00:00Z", Status = "Ready", IsRunning = true, CanStop = true,
                SizeBytes = 9_345_678_901, SizeApproximate = true, Deps = ["Steam client", "DirectX"],
                FamilyShared = true, SharedBy = "Jó", LaunchNote = "Shared copy",
                Includes = [new() { AppId = "621", Title = "Bonus chapter" }],
                Tags = ["Puzzle", "Co-op"], AntiCheatClass = "offlineAntiCheat",
            },
            new()
            {
                Id = "epic:other", Store = "epic", EntitlementState = EntitlementState.NotOwned,
                PlaytimeMinutes = 30, PlaytimeKind = "tracked", Status = "Buy again",
                PrimaryAction = "none", BuyUrl = "https://store.epicgames.com/en-US/p/example",
                AntiCheatClass = "competitivePvpOnline",
            },
        ],
    };

    internal static LibraryResponseDto LibraryWithIdleProgress() => new()
    {
        AccountRevision = Account,
        Sequence = Sequence,
        Games = [GroupedGame()],
        Stores = [new { store = "steam", checkCode = "checked", checkSequence = 4_294_967_319L }],
        Count = 1,
        Progress = new InstallProgressDto { GameId = "", Phase = "idle", Status = "", Control = "none" },
        SortMode = "recent",
        Recent = ["steam:620"],
    };

    internal static ShellBootstrapDto BootstrapWith(LibraryResponseDto library) => new()
    {
        Ok = true,
        Library = library,
        ArtBase = new Dictionary<string, object?> { ["covers"] = "https://covers.exo-launcher.local/00000000000000000000000000000000/" },
        Settings = new Dictionary<string, object?> { ["textSize"] = "default" },
        MusicPlayback = new Dictionary<string, object?> { ["status"] = "idle" },
    };

    private static byte[] FrameOf(ExoWireOutboundFrame frame)
    {
        try { return frame.Buffer.AsSpan(0, frame.Length).ToArray(); }
        finally { frame.Release(); }
    }

    private static byte[] GameGetFrame() =>
        FrameOf(ExoWireCodec.EncodeResponseFrame(2, ExoWireSchema.MethodGameGet, ok: true,
            new GameGetReplyDto { Ok = true, AccountRevision = Account, Game = GroupedGame() },
            error: null, useBinaryHotCodecs: true));

    private static byte[] ExtrasFrame() =>
        FrameOf(ExoWireCodec.EncodeResponseFrame(3, ExoWireSchema.MethodGameExtras, ok: true,
            new GameExtrasDto
            {
                Ok = true, AccountRevision = Account, CoverageRevision = Coverage,
                AchievementsUnlocked = 3, AchievementsTotal = 9, DownloadBytes = 12_345_678_901,
                Achievements =
                [
                    new() { Id = "a3", Name = "New unlock", Unlocked = true, GlobalUnlockPercent = 3.5 },
                ],
            }, error: null, useBinaryHotCodecs: true));

    private static byte[] LibraryEventFrame() =>
        FrameOf(ExoWireCodec.EncodeEventFrame("library.updated", LibraryWithIdleProgress() with { Sequence = Sequence + 1 },
            useSchemaIds: true, useBinaryHotCodecs: true));

    [Fact]
    public void BinaryRecordsCarryTheirAccountVersionsAndExactCopyDetails()
    {
        static ulong Number(byte[] frame, int offset) =>
            BinaryPrimitives.ReadUInt64LittleEndian(frame.AsSpan(ExoWireCodec.HeaderLen + 1 + offset));
        var library = LibraryFrame();
        var update = LibraryEventFrame();
        var get = GameGetFrame();
        var extras = ExtrasFrame();
        Assert.Equal((ulong)Account, Number(library, 0));
        Assert.Equal((ulong)Sequence, Number(library, 8));
        Assert.Equal((ulong)Account, Number(update, 0));
        Assert.Equal((ulong)Sequence + 1, Number(update, 8));
        Assert.Equal((ulong)Account, Number(BootstrapFrame(), 1));
        Assert.Equal((ulong)Account, Number(get, 1));
        Assert.Equal((ulong)Account, Number(extras, 1));
        Assert.Equal((ulong)Coverage, Number(extras, 9));
        var text = Encoding.UTF8.GetString(get);
        Assert.Contains("Bonus chapter", text);
        Assert.Contains("DirectX", text);
        Assert.Contains("Jó", text);
        Assert.Contains("competitivePvpOnline", text);
    }

    internal static byte[] ProgressFrame() =>
        FrameOf(ExoWireCodec.EncodeEventFrame("install.progress", ActiveTransfer(), useSchemaIds: true, useBinaryHotCodecs: true));

    internal static byte[] LibraryFrame() =>
        FrameOf(ExoWireCodec.EncodeResponseFrame(1, ExoWireSchema.MethodLibraryGet, ok: true, LibraryWithIdleProgress(), error: null, useBinaryHotCodecs: true));

    internal static byte[] BootstrapFrame() =>
        FrameOf(ExoWireCodec.EncodeResponseFrame(
            1,
            ExoWireSchema.MethodShellBootstrap,
            ok: true,
            BootstrapWith(LibraryWithIdleProgress()),
            error: null,
            useBinaryHotCodecs: true));

    private static string Hex(byte[] bytes) => Convert.ToHexString(bytes).ToLowerInvariant();

    [Fact]
    public void CodedRecordsMatchTheGoldenBytesAndAreStampedWithTheSchemaVersion()
    {
        var goldenPath = Path.Combine(HostV1GoldenTests.FindGoldenDirectory(), "wire.layout.json");
        var progress = Hex(ProgressFrame());
        var library = Hex(LibraryFrame());
        var bootstrap = Hex(BootstrapFrame());
        var update = Hex(LibraryEventFrame());
        var game = Hex(GameGetFrame());
        var extras = Hex(ExtrasFrame());
        var hash = $"0x{ExoWireSchema.SchemaHash:x16}";

        if (Environment.GetEnvironmentVariable(UpdateEnvVar) == "1")
        {
            var prior = File.Exists(goldenPath)
                ? JsonSerializer.Deserialize<WireLayout>(File.ReadAllText(goldenPath), PrettyJson)
                : null;
            var written = new WireLayout
            {
                SchemaVersion = ExoWireSchema.WireSchemaVersion,
                SchemaHash = hash,
                CodecLayout = prior?.CodecLayout ?? "",
                Progress = progress,
                Library = library,
                Bootstrap = bootstrap,
                LibraryUpdated = update,
                GameGet = game,
                GameExtras = extras,
            };
            File.WriteAllText(goldenPath, JsonSerializer.Serialize(written, PrettyJson) + "\n");
            return;
        }

        Assert.True(File.Exists(goldenPath), $"Golden wire.layout.json is missing: run the tests with {UpdateEnvVar}=1.");
        var golden = JsonSerializer.Deserialize<WireLayout>(File.ReadAllText(goldenPath), PrettyJson)!;

        var moved = new List<string>();
        if (golden.Progress != progress) moved.Add("install.progress");
        if (golden.Library != library) moved.Add("library.get with its progress record");
        if (golden.Bootstrap != bootstrap) moved.Add("shell.bootstrap with its library");
        if (golden.LibraryUpdated != update) moved.Add("library.updated");
        if (golden.GameGet != game) moved.Add("game.get");
        if (golden.GameExtras != extras) moved.Add("game.extras");
        if (moved.Count > 0)
            Assert.Fail($"The coded bytes of {string.Join(", ", moved)} changed (schema hash {hash}, golden {golden.SchemaHash}). " + PinnedGuidance);

        Assert.Equal(golden.SchemaHash, hash);
        Assert.Equal(ExoWireSchema.WireSchemaVersion, golden.SchemaVersion);
    }
}
