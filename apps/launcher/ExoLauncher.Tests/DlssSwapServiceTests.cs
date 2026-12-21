using System.Diagnostics;
using System.Security.AccessControl;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Security.Principal;
using System.Text;
using System.Text.Json;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class DlssSwapServiceTests : IDisposable
{
    private readonly string _root = Path.Combine(Path.GetTempPath(), "exo-dlss-tests-" + Guid.NewGuid().ToString("N"));
    private readonly string _cacheDir;

    public DlssSwapServiceTests()
    {
        Directory.CreateDirectory(_root);
        _cacheDir = Path.Combine(_root, "cache");
        Directory.CreateDirectory(_cacheDir);
    }

    public void Dispose()
    {
        try { DeletionGate.DeleteDirectory(_root, recursive: true); }
        catch { }
    }

    private static byte[] MakeMinimalPe(ushort machine, string tag)
    {
        var bytes = new byte[512];
        bytes[0] = (byte)'M';
        bytes[1] = (byte)'Z';
        BitConverter.GetBytes(0x80).CopyTo(bytes, 0x3C);
        bytes[0x80] = (byte)'P';
        bytes[0x81] = (byte)'E';
        bytes[0x82] = 0;
        bytes[0x83] = 0;
        BitConverter.GetBytes(machine).CopyTo(bytes, 0x84);
        var tagBytes = Encoding.UTF8.GetBytes(tag);
        Array.Copy(tagBytes, 0, bytes, 0x100, Math.Min(tagBytes.Length, 200));
        return bytes;
    }

    private string WritePe(string path, ushort machine, string tag)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllBytes(path, MakeMinimalPe(machine, tag));
        return path;
    }

    private static string ShaOf(string path) =>
        Convert.ToHexStringLower(SHA256.HashData(File.ReadAllBytes(path)));

    private (DlssSwapService Service, DlssSwapService.PinnedFile Pin, string NewDllPath) CreateFixtureService(
        string fileName,
        string release,
        string sdk,
        string newVersion,
        string newDisplay,
        Dictionary<string, string> versionMap,
        Dictionary<string, string?>? publisherMap = null,
        bool trustReplacement = true,
        bool isRunning = false,
        Func<GameEntry, string?, AntiCheatCheck.Answer>? antiCheatResolver = null,
        LocalGameMetadata? metadata = null)
    {
        var sourceDir = Path.Combine(_root, "sources-" + Guid.NewGuid().ToString("N"));
        var newDllPath = WritePe(Path.Combine(sourceDir, fileName), 0x8664, "new-" + release + "-" + fileName);
        versionMap[newDllPath] = newVersion;
        if (publisherMap is not null)
        {
            publisherMap[newDllPath] = fileName.StartsWith("nvngx_", StringComparison.OrdinalIgnoreCase)
                ? "NVIDIA Corporation"
                : fileName.StartsWith("amd_fidelityfx_", StringComparison.OrdinalIgnoreCase)
                    ? "Advanced Micro Devices"
                    : "Intel Corporation";
        }

        var pin = new DlssSwapService.PinnedFile(
            fileName,
            release,
            sdk,
            newVersion,
            newDisplay,
            fileName.StartsWith("nvngx_", StringComparison.OrdinalIgnoreCase)
                ? "NVIDIA/DLSS"
                : fileName.StartsWith("amd_fidelityfx_", StringComparison.OrdinalIgnoreCase)
                    ? "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK"
                    : "intel/xess",
            "0123456789abcdef0123456789abcdef01234567",
            "bin/" + fileName,
            new FileInfo(newDllPath).Length,
            ShaOf(newDllPath));

        var svc = new DlssSwapService
        {
            CacheRootPath = _cacheDir,
            FileVersion = path => versionMap.TryGetValue(Path.GetFullPath(path), out var v) ? v : null,
            FileSignaturePublisher = path =>
                publisherMap is not null && publisherMap.TryGetValue(Path.GetFullPath(path), out var p) ? p : null,
            ReplacementVerifier = (path, name, _) => trustReplacement && string.Equals(Path.GetFileName(path), name, StringComparison.OrdinalIgnoreCase),
            RunningCheck = (_, _) => isRunning,
            AntiCheatResolver = antiCheatResolver ?? ((game, walked) => AntiCheatCheck.FromScan(game, walked, [], _ => AntiCheatCheck.SteamWord.None)),
            MetadataReader = _ => metadata ?? new LocalGameMetadata([], []),
            ReleaseCatalogOverride = [pin],
            SourceResolver = (wanted, _) =>
            {
                var dict = new Dictionary<DlssSwapService.PinnedFile, string>();
                foreach (var w in wanted)
                    if (w.FileName.Equals(fileName, StringComparison.OrdinalIgnoreCase))
                        dict[w] = newDllPath;
                return Task.FromResult<IReadOnlyDictionary<DlssSwapService.PinnedFile, string>>(dict);
            },
        };

        return (svc, pin, newDllPath);
    }

    private GameEntry MakeGame(string id, string title, string installDir, StoreKind store = StoreKind.Local) =>
        new() { Id = id, Title = title, Store = store, Installed = true, Path = installDir };

    [Fact]
    public void DiscoveryFindsVendorDllsSkipsIgnoredFoldersAndReadsVersionAndSignature()
    {
        var gameDir = Path.Combine(_root, "game-discovery");
        var dlss = WritePe(Path.Combine(gameDir, "bin", "x64", "nvngx_dlss.dll"), 0x8664, "old-dlss");
        var fsr = WritePe(Path.Combine(gameDir, "bin", "x64", "amd_fidelityfx_dx12.dll"), 0x8664, "old-fsr");
        var xess = WritePe(Path.Combine(gameDir, "Engine", "Plugins", "libxess.dll"), 0x8664, "old-xess");
        var x86 = WritePe(Path.Combine(gameDir, "bin", "x86", "nvngx_dlssg.dll"), 0x014c, "x86-dlssg");
        WritePe(Path.Combine(gameDir, "_commonredist", "nvngx_dlss.dll"), 0x8664, "skipped-redist");
        WritePe(Path.Combine(gameDir, "shadercache", "libxess.dll"), 0x8664, "skipped-cache");
        WritePe(Path.Combine(gameDir, "bin", "x64", "unrelated.dll"), 0x8664, "unrelated");

        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(dlss)] = "3.7.0.0",
            [Path.GetFullPath(fsr)] = "1.0.2.38022",
            [Path.GetFullPath(xess)] = "1.3.1.32",
            [Path.GetFullPath(x86)] = "3.7.0.0",
        };
        var publishers = new Dictionary<string, string?>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(dlss)] = "NVIDIA Corporation",
            [Path.GetFullPath(fsr)] = "Advanced Micro Devices",
            [Path.GetFullPath(xess)] = "Intel Corporation",
            [Path.GetFullPath(x86)] = "NVIDIA Corporation",
        };

        var svc = new DlssSwapService
        {
            CacheRootPath = _cacheDir,
            FileVersion = p => versions.TryGetValue(Path.GetFullPath(p), out var v) ? v : null,
            FileSignaturePublisher = p => publishers.TryGetValue(Path.GetFullPath(p), out var s) ? s : null,
            RunningCheck = (_, _) => false,
            AntiCheatResolver = (g, w) => AntiCheatCheck.FromScan(g, w, [], _ => AntiCheatCheck.SteamWord.None),
            MetadataReader = _ => new LocalGameMetadata([], []),
        };

        var status = svc.GetStatus(MakeGame("local:disc", "Cyberpunk 2077", gameDir), refresh: true, TestContext.Current.CancellationToken);

        Assert.True(status.Ok);
        Assert.True(status.HasUpscalers);
        Assert.Equal(4, status.Rows.Count);
        Assert.DoesNotContain(status.Rows, r => r.Dll.RelativePath.Contains("_commonredist", StringComparison.OrdinalIgnoreCase));
        Assert.DoesNotContain(status.Rows, r => r.Dll.RelativePath.Contains("shadercache", StringComparison.OrdinalIgnoreCase));

        var dlssRow = status.Rows.Single(r => r.Dll.FileName == "nvngx_dlss.dll");
        Assert.Equal("3.7.0.0", dlssRow.Dll.CurrentVersion);
        Assert.Equal("NVIDIA Corporation", dlssRow.Dll.SignedBy);
        Assert.True(dlssRow.Dll.VendorSigned);
        Assert.True(dlssRow.CanUpdate);

        var x86Row = status.Rows.Single(r => r.Dll.FileName == "nvngx_dlssg.dll");
        Assert.False(x86Row.CanUpdate);
        Assert.Contains("32-bit", x86Row.Dll.SkipReason);
    }

    [Fact]
    public void VersionComparisonHandlesStandardAndFsr31ReleaseOrdering()
    {
        Assert.True(DlssSwapService.CompareVersions("3.7.0.0", "310.9.16.0") < 0);
        Assert.Equal(0, DlssSwapService.CompareVersions("310.9.16.0", "310.9.16"));
        Assert.True(DlssSwapService.CompareVersions("310.9.16.0", "310.9.1.0") > 0);
        Assert.Null(DlssSwapService.TryParseVersion("not-a-version"));
        Assert.Equal("3.7.0", DlssSwapService.TrimVersion("3.7.0.0"));

        Assert.NotNull(DlssSwapService.SkipApplyReason("nvngx_dlss.dll", "310.9.16.0", "310.9.1.0"));
        Assert.Null(DlssSwapService.SkipApplyReason("nvngx_dlss.dll", "3.7.0.0", "310.9.16.0"));

        var fsrReleases = new List<DlssSwapService.PinnedFile>
        {
            new("amd_fidelityfx_dx12.dll", "fsr-1.1.4", "FidelityFX SDK 1.1.4", "1.0.1.41314", "3.1.4", "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "", "", 100, new string('a', 64)),
            new("amd_fidelityfx_dx12.dll", "fsr-1.1.2", "FidelityFX SDK 1.1.2", "1.0.2.38022", "3.1.2", "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "", "", 100, new string('b', 64)),
        };
        Assert.Null(DlssSwapService.SkipApplyReason("amd_fidelityfx_dx12.dll", "1.0.2.38022", "1.0.1.41314", fsrReleases));
        Assert.NotNull(DlssSwapService.SkipApplyReason("amd_fidelityfx_dx12.dll", "1.0.1.41314", "1.0.2.38022", fsrReleases));
        Assert.Null(DlssSwapService.SkipApplyReason("amd_fidelityfx_dx12.dll", "2.0.0.0", "1.0.1.41314", fsrReleases));

        Assert.DoesNotContain(DlssSwapService.PinnedFiles, p => p.Release == "dlss-310.9.16");
        Assert.Equal("dlss-310.9.1", DlssSwapService.LatestFor("nvngx_dlss.dll")?.Release);
        Assert.All(DlssSwapService.PinnedFiles, p => Assert.False(p.Url.Contains("beeradmoore", StringComparison.OrdinalIgnoreCase)));
    }

    [Fact]
    public async Task UnsignedOrWrongVendorReplacementIsRefusedWithoutModifyingGameFiles()
    {
        var unsignedDll = WritePe(Path.Combine(_root, "unsigned", "nvngx_dlss.dll"), 0x8664, "unsigned-mod");
        Assert.False(DlssSwapService.HasTrustedVendorSignature(unsignedDll, "nvngx_dlss.dll"));
        Assert.False(DlssSwapService.IsTrustedReplacementDll(unsignedDll, "nvngx_dlss.dll"));

        Assert.True(DlssSwapService.PublisherAccepted("nvngx_dlss.dll", "NVIDIA Corporation"));
        Assert.False(DlssSwapService.PublisherAccepted("nvngx_dlss.dll", "Advanced Micro Devices"));
        Assert.False(DlssSwapService.PublisherAccepted("nvngx_dlss.dll", "NVIDIA Corporation Lookalike"));
        Assert.True(DlssSwapService.PublisherAccepted("amd_fidelityfx_dx12.dll", "Advanced Micro Devices"));
        Assert.True(DlssSwapService.PublisherAccepted("libxess.dll", "Intel Corporation"));
        Assert.False(DlssSwapService.PublisherAccepted("libxess.dll", "NVIDIA Corporation"));

        Assert.True(DlssSwapService.VendorMetadataMatches("nvngx_dlss.dll", "nvngx_dlss.dll", "NVIDIA Corporation"));
        Assert.False(DlssSwapService.VendorMetadataMatches("nvngx_dlss.dll", "OptiScaler.dll", "OptiScaler"));
        Assert.False(DlssSwapService.ExportsMatchFileName("nvngx_dlss.dll", ["SomeModExport"]));
        Assert.True(DlssSwapService.ExportsMatchFileName("nvngx_dlss.dll", ["NVSDK_NGX_D3D12_Init", "NVSDK_NGX_D3D12_CreateFeature"]));

        var gameDir = Path.Combine(_root, "game-sig-refusal");
        var liveDll = WritePe(Path.Combine(gameDir, "bin", "nvngx_dlss.dll"), 0x8664, "shipped-original-bytes");
        var originalBytes = File.ReadAllBytes(liveDll);
        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(liveDll)] = "3.7.0.0",
        };
        var (svc, _, _) = CreateFixtureService(
            "nvngx_dlss.dll",
            "dlss-310.9.16",
            "DLSS 310.9.16",
            "310.9.16.0",
            "310.9.16",
            versions,
            trustReplacement: false);

        var res = await svc.ApplyAllAsync(MakeGame("local:sig", "Test Game", gameDir), confirmBanRisk: false, TestContext.Current.CancellationToken);

        Assert.False(res.Ok);
        Assert.Equal(0, res.Updated);
        Assert.Equal(1, res.Failed);
        Assert.Contains("signature", res.Message, StringComparison.OrdinalIgnoreCase);
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll));
        Assert.False(File.Exists(liveDll + DlssSwapService.SwapperBackupSuffix));
    }

    [Fact]
    public async Task BackupUpdateRestoreAndVerifyRevertLifecycleWorksAtomically()
    {
        var gameDir = Path.Combine(_root, "game-lifecycle");
        var liveDll = WritePe(Path.Combine(gameDir, "bin", "nvngx_dlss.dll"), 0x8664, "shipped-v37");
        var originalBytes = File.ReadAllBytes(liveDll);
        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(liveDll)] = "3.7.0.0",
        };
        var (svc, _, newDllPath) = CreateFixtureService(
            "nvngx_dlss.dll",
            "dlss-310.9.16",
            "DLSS 310.9.16",
            "310.9.16.0",
            "310.9.16",
            versions,
            trustReplacement: true);
        var newBytes = File.ReadAllBytes(newDllPath);
        var game = MakeGame("local:life", "Cyberpunk 2077", gameDir);
        var ct = TestContext.Current.CancellationToken;

        var beforeStatus = svc.GetStatus(game, refresh: true, ct);
        Assert.True(beforeStatus.HasUpscalers);
        Assert.True(beforeStatus.HasUpdates);
        Assert.False(beforeStatus.CanRestore);
        Assert.False(beforeStatus.UpToDate);

        var apply = await svc.ApplyAllAsync(game, confirmBanRisk: false, ct);
        Assert.True(apply.Ok);
        Assert.Equal(1, apply.Updated);
        Assert.Equal(0, apply.Failed);
        Assert.Equal(newBytes, File.ReadAllBytes(liveDll));
        Assert.True(File.Exists(liveDll + DlssSwapService.SwapperBackupSuffix));
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll + DlssSwapService.SwapperBackupSuffix));
        Assert.True(File.Exists(liveDll + DlssSwapService.WrittenSuffix));
        Assert.False(File.Exists(liveDll + DlssSwapService.NewSuffix));
        Assert.Single(apply.Files!);
        Assert.Equal("updated", apply.Files![0].State);
        Assert.Equal("3.7.0", apply.Files[0].Before);
        Assert.Equal("310.9.16", apply.Files[0].After);

        versions[Path.GetFullPath(liveDll)] = "310.9.16.0";
        var updatedStatus = svc.GetStatus(game, refresh: true, ct);
        Assert.True(updatedStatus.UpToDate);
        Assert.False(updatedStatus.HasUpdates);
        Assert.True(updatedStatus.CanRestore);

        var restore = svc.RestoreGame(game, ct);
        Assert.True(restore.Ok);
        Assert.Equal(1, restore.Updated);
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll));
        Assert.False(File.Exists(liveDll + DlssSwapService.SwapperBackupSuffix));
        Assert.False(File.Exists(liveDll + DlssSwapService.BackupSuffix));
        Assert.False(File.Exists(liveDll + DlssSwapService.WrittenSuffix));

        versions[Path.GetFullPath(liveDll)] = "3.7.0.0";
        var afterRestore = svc.GetStatus(game, refresh: true, ct);
        Assert.True(afterRestore.HasUpdates);
        Assert.False(afterRestore.CanRestore);

        var applyAgain = await svc.ApplyAllAsync(game, confirmBanRisk: false, ct);
        Assert.True(applyAgain.Ok);
        Assert.Equal(newBytes, File.ReadAllBytes(liveDll));

        File.WriteAllBytes(liveDll, originalBytes);
        versions[Path.GetFullPath(liveDll)] = "3.7.0.0";
        var afterVerify = svc.GetStatus(game, refresh: true, ct);
        Assert.True(afterVerify.HasUpdates);
        Assert.False(afterVerify.CanRestore);
        Assert.Equal("reverted", afterVerify.Rows[0].Dll.Origin);

        var applyAfterVerify = await svc.ApplyAllAsync(game, confirmBanRisk: false, ct);
        Assert.True(applyAfterVerify.Ok);
        Assert.Equal(newBytes, File.ReadAllBytes(liveDll));

        var patchBytes = MakeMinimalPe(0x8664, "game-patch-v38");
        File.WriteAllBytes(liveDll, patchBytes);
        versions[Path.GetFullPath(liveDll)] = "3.8.0.0";
        var afterPatch = svc.GetStatus(game, refresh: true, ct);
        Assert.True(afterPatch.HasUpdates);
        Assert.False(afterPatch.CanRestore);
        Assert.Equal("changed", afterPatch.Rows[0].Dll.Origin);

        var restoreOverPatch = svc.RestoreGame(game, ct);
        Assert.False(restoreOverPatch.Ok);
        Assert.Equal(patchBytes, File.ReadAllBytes(liveDll));

        var applyAfterPatch = await svc.ApplyAllAsync(game, confirmBanRisk: false, ct);
        Assert.True(applyAfterPatch.Ok);
        Assert.Equal(patchBytes, File.ReadAllBytes(liveDll + DlssSwapService.SwapperBackupSuffix));
    }

    [Fact]
    public async Task RunningGameRefusesBothUpdateAndRestore()
    {
        var gameDir = Path.Combine(_root, "game-running");
        var liveDll = WritePe(Path.Combine(gameDir, "nvngx_dlss.dll"), 0x8664, "shipped-running");
        var originalBytes = File.ReadAllBytes(liveDll);
        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(liveDll)] = "3.7.0.0",
        };
        var (svc, _, _) = CreateFixtureService(
            "nvngx_dlss.dll",
            "dlss-310.9.16",
            "DLSS 310.9.16",
            "310.9.16.0",
            "310.9.16",
            versions,
            isRunning: true);
        var game = MakeGame("local:run", "Running Game", gameDir);
        var ct = TestContext.Current.CancellationToken;

        var status = svc.GetStatus(game, refresh: true, ct);
        Assert.True(status.Running);

        var update = await svc.ApplyAllAsync(game, confirmBanRisk: false, ct);
        Assert.False(update.Ok);
        Assert.Equal(DlssSwapService.GameRunningMessage, update.Message);
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll));

        var restore = svc.RestoreGame(game, ct);
        Assert.False(restore.Ok);
        Assert.Equal(DlssSwapService.GameRunningMessage, restore.Message);
    }

    [Fact]
    public async Task AntiCheatOutcomesCoverAllowedConfirmOnlyBlockedAndUnknown()
    {
        var ct = TestContext.Current.CancellationToken;

        var cleanDir = Path.Combine(_root, "ac-clean");
        var cleanDll = WritePe(Path.Combine(cleanDir, "nvngx_dlss.dll"), 0x8664, "clean-old");
        var cleanVersions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [Path.GetFullPath(cleanDll)] = "3.7.0.0" };
        var (cleanSvc, _, _) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.16", "DLSS 310.9.16", "310.9.16.0", "310.9.16", cleanVersions);
        var cleanGame = MakeGame("local:clean", "Single Player RPG", cleanDir);
        var cleanStatus = cleanSvc.GetStatus(cleanGame, refresh: true, ct);
        Assert.Equal("allowed", cleanStatus.AntiCheat.Policy);
        Assert.False(cleanStatus.AntiCheat.Blocked);
        Assert.False(cleanStatus.AntiCheat.RequiresConfirm);
        Assert.True((await cleanSvc.ApplyAllAsync(cleanGame, confirmBanRisk: false, ct)).Ok);

        var offlineDir = Path.Combine(_root, "ac-offline");
        var offlineDll = WritePe(Path.Combine(offlineDir, "nvngx_dlss.dll"), 0x8664, "offline-old");
        Directory.CreateDirectory(Path.Combine(offlineDir, "EasyAntiCheat"));
        var offlineVersions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [Path.GetFullPath(offlineDll)] = "3.7.0.0" };
        var (offlineSvc, _, _) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.16", "DLSS 310.9.16", "310.9.16.0", "310.9.16", offlineVersions);
        var eldenRing = MakeGame("steam:1245620", "ELDEN RING", offlineDir, StoreKind.Steam);
        var offlineStatus = offlineSvc.GetStatus(eldenRing, refresh: true, ct);
        Assert.Equal("allowed", offlineStatus.AntiCheat.Policy);
        Assert.Equal("offlineAntiCheat", offlineStatus.AntiCheat.AntiCheatClassWire);
        Assert.True((await offlineSvc.ApplyAllAsync(eldenRing, confirmBanRisk: false, ct)).Ok);

        var pveDir = Path.Combine(_root, "ac-pve");
        var pveDll = WritePe(Path.Combine(pveDir, "nvngx_dlss.dll"), 0x8664, "pve-old");
        var pveOriginal = File.ReadAllBytes(pveDll);
        Directory.CreateDirectory(Path.Combine(pveDir, "AntiCheatExpert"));
        var pveVersions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [Path.GetFullPath(pveDll)] = "3.7.0.0" };
        var (pveSvc, _, _) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.16", "DLSS 310.9.16", "310.9.16.0", "310.9.16", pveVersions);
        var wuwa = MakeGame("steam:3513350", "Wuthering Waves", pveDir, StoreKind.Steam);
        var pveStatus = pveSvc.GetStatus(wuwa, refresh: true, ct);
        Assert.Equal("confirm", pveStatus.AntiCheat.Policy);
        Assert.False(pveStatus.AntiCheat.Blocked);
        Assert.True(pveStatus.AntiCheat.RequiresConfirm);
        Assert.Contains("Anti-Cheat Expert", pveStatus.AntiCheat.ConfirmMessage);

        var pveDenied = await pveSvc.ApplyAllAsync(wuwa, confirmBanRisk: false, ct);
        Assert.False(pveDenied.Ok);
        Assert.Equal(pveOriginal, File.ReadAllBytes(pveDll));

        var pveAllowed = await pveSvc.ApplyAllAsync(wuwa, confirmBanRisk: true, ct);
        Assert.True(pveAllowed.Ok);
        Assert.Equal(1, pveAllowed.Updated);

        var riotDir = Path.Combine(_root, "ac-riot");
        var riotDll = WritePe(Path.Combine(riotDir, "nvngx_dlss.dll"), 0x8664, "riot-old");
        var riotOriginal = File.ReadAllBytes(riotDll);
        var riotVersions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [Path.GetFullPath(riotDll)] = "3.7.0.0" };
        var (riotSvc, _, _) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", riotVersions);
        var valorant = MakeGame("riot:valorant", "VALORANT", riotDir, StoreKind.Riot);
        var riotStatus = riotSvc.GetStatus(valorant, refresh: true, ct);
        Assert.Equal("confirm", riotStatus.AntiCheat.Policy);
        Assert.False(riotStatus.AntiCheat.Blocked);
        Assert.True(riotStatus.AntiCheat.RequiresConfirm);
        Assert.True(riotStatus.HasUpdates);
        Assert.Contains("Riot Vanguard", riotStatus.AntiCheat.ConfirmMessage);
        Assert.Contains("Restore puts the original back", riotStatus.AntiCheat.ConfirmMessage);
        Assert.False((await riotSvc.ApplyAllAsync(valorant, confirmBanRisk: false, ct)).Ok);
        Assert.Equal(riotOriginal, File.ReadAllBytes(riotDll));
        Assert.True((await riotSvc.ApplyAllAsync(valorant, confirmBanRisk: true, ct)).Ok);
        Assert.True(riotSvc.RestoreGame(valorant, ct).Ok);
        Assert.Equal(riotOriginal, File.ReadAllBytes(riotDll));

        var pvpDir = Path.Combine(_root, "ac-pvp");
        var pvpDll = WritePe(Path.Combine(pvpDir, "nvngx_dlss.dll"), 0x8664, "pvp-old");
        var pvpOriginal = File.ReadAllBytes(pvpDll);
        Directory.CreateDirectory(Path.Combine(pvpDir, "EasyAntiCheat"));
        var pvpVersions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [Path.GetFullPath(pvpDll)] = "3.7.0.0" };
        var (pvpSvc, _, _) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", pvpVersions);
        var apex = MakeGame("steam:1172470", "Apex Legends", pvpDir, StoreKind.Steam);
        var pvpStatus = pvpSvc.GetStatus(apex, refresh: true, ct);
        Assert.Equal("confirm", pvpStatus.AntiCheat.Policy);
        Assert.False(pvpStatus.AntiCheat.Blocked);
        Assert.True(pvpStatus.AntiCheat.RequiresConfirm);
        Assert.Contains("Easy Anti-Cheat", pvpStatus.AntiCheat.ConfirmMessage);
        Assert.False((await pvpSvc.ApplyAllAsync(apex, confirmBanRisk: false, ct)).Ok);
        Assert.Equal(pvpOriginal, File.ReadAllBytes(pvpDll));
        Assert.True((await pvpSvc.ApplyAllAsync(apex, confirmBanRisk: true, ct)).Ok);

        var strictDir = Path.Combine(_root, "ac-strict");
        var strictDll = WritePe(Path.Combine(strictDir, "nvngx_dlss.dll"), 0x8664, "strict-old");
        var strictOriginal = File.ReadAllBytes(strictDll);
        File.WriteAllText(Path.Combine(strictDir, "EAAntiCheat.Installer.exe"), "x");
        var strictVersions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [Path.GetFullPath(strictDll)] = "3.7.0.0" };
        var (strictSvc, _, _) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", strictVersions);
        var unlistedJavelin = MakeGame("local:unlisted-ea", "Unlisted EA Title", strictDir);
        var strictStatus = strictSvc.GetStatus(unlistedJavelin, refresh: true, ct);
        Assert.Equal("confirm", strictStatus.AntiCheat.Policy);
        Assert.False(strictStatus.AntiCheat.Blocked);
        Assert.True(strictStatus.AntiCheat.RequiresConfirm);
        Assert.Contains("EA Javelin", strictStatus.AntiCheat.ConfirmMessage);
        Assert.False((await strictSvc.ApplyAllAsync(unlistedJavelin, confirmBanRisk: false, ct)).Ok);
        Assert.Equal(strictOriginal, File.ReadAllBytes(strictDll));
        Assert.True((await strictSvc.ApplyAllAsync(unlistedJavelin, confirmBanRisk: true, ct)).Ok);

        var unknownDir = Path.Combine(_root, "ac-unknown");
        var unknownDll = WritePe(Path.Combine(unknownDir, "nvngx_dlss.dll"), 0x8664, "unk-old");
        var unkOriginal = File.ReadAllBytes(unknownDll);
        var unknownVersions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [Path.GetFullPath(unknownDll)] = "3.7.0.0" };
        var (unkSvc, _, _) = CreateFixtureService(
            "nvngx_dlss.dll",
            "dlss-310.9.1",
            "DLSS 310.9.1",
            "310.9.1.0",
            "310.9.1",
            unknownVersions,
            antiCheatResolver: (_, _) => new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Unknown, [], AntiCheatCheck.Unreadable));
        var mystery = MakeGame("local:unk", "Mystery", unknownDir);
        var unkStatus = unkSvc.GetStatus(mystery, refresh: true, ct);
        Assert.Equal("confirm", unkStatus.AntiCheat.Policy);
        Assert.Equal("unknown", unkStatus.AntiCheat.AntiCheatClassWire);
        Assert.False(unkStatus.AntiCheat.Blocked);
        Assert.True(unkStatus.AntiCheat.RequiresConfirm);
        Assert.Contains("could not determine", unkStatus.AntiCheat.ConfirmMessage);
        Assert.Contains("Restore puts the original back", unkStatus.AntiCheat.ConfirmMessage);
        Assert.False((await unkSvc.ApplyAllAsync(mystery, confirmBanRisk: false, ct)).Ok);
        Assert.Equal(unkOriginal, File.ReadAllBytes(unknownDll));
        Assert.True((await unkSvc.ApplyAllAsync(mystery, confirmBanRisk: true, ct)).Ok);
    }

    [Fact]
    public async Task DownloadAllowedAndStageVerificationRefuseUnpinnedAndLeaveNoUnverifiedCacheFile()
    {
        var pinned = DlssSwapService.LatestFor("nvngx_dlss.dll")!;
        Assert.True(DlssSwapService.DownloadAllowed(pinned.Url));
        Assert.False(DlssSwapService.DownloadAllowed("https://updates.getexo.app/v1/cache/dlss-swapper-downloads.beeradmoore.com/dlss/test.zip"));
        Assert.False(DlssSwapService.DownloadAllowed("https://updates.getexo.app/v1/cache/exo/dlss-swapper/catalog.json"));
        Assert.False(DlssSwapService.DownloadAllowed("https://updates.getexo.app/v1/cache/NVIDIA/DLSS/0123456789abcdef0123456789abcdef01234567/lib/Windows_x86_64/rel/nvngx_dlss.dll"));

        var dest = Path.Combine(_root, "cache-m5", "nvngx_dlss.dll");
        Directory.CreateDirectory(Path.GetDirectoryName(dest)!);
        var payload = new byte[128];
        using var handler = new StaticBytesHandler(payload);
        using var client = ExoHttp.Create(TimeSpan.FromSeconds(10), handler);
        var checkSawTempBeforeDest = false;
        await Assert.ThrowsAsync<InvalidDataException>(() =>
            DlssSwapService.DownloadToFileAsync(
                pinned.Url,
                dest,
                payload.Length,
                TestContext.Current.CancellationToken,
                tempPath =>
                {
                    checkSawTempBeforeDest = !File.Exists(dest) && File.Exists(tempPath) && !string.Equals(tempPath, dest, StringComparison.OrdinalIgnoreCase);
                    return false;
                },
                client));
        Assert.True(checkSawTempBeforeDest);
        Assert.False(File.Exists(dest));
    }

    private sealed class StaticBytesHandler(byte[] body) : HttpMessageHandler
    {
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            var res = new HttpResponseMessage(System.Net.HttpStatusCode.OK) { Content = new ByteArrayContent(body) };
            return Task.FromResult(res);
        }
    }

    [Fact]
    public void GamesWhoseUpscalerFilesCannotBeChangedAreNotReportedUpToDate()
    {
        var ct = TestContext.Current.CancellationToken;

        var lockedDir = Path.Combine(_root, "game-x86-only");
        var x86 = WritePe(Path.Combine(lockedDir, "nvngx_dlss.dll"), 0x014c, "x86-only");
        var x86Versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [Path.GetFullPath(x86)] = "3.7.0.0" };
        var (x86Svc, _, _) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", x86Versions);
        var x86Status = x86Svc.GetStatus(MakeGame("local:x86", "32-bit Game", lockedDir), refresh: true, ct);
        Assert.True(x86Status.HasUpscalers);
        Assert.False(x86Status.HasUpdates);
        Assert.False(x86Status.UpToDate);
        Assert.Contains("32-bit", x86Status.Rows[0].Dll.SkipReason);

        var opaqueDir = Path.Combine(_root, "game-unknown-version");
        var opaque = WritePe(Path.Combine(opaqueDir, "nvngx_dlss.dll"), 0x8664, "opaque-version");
        var opaqueVersions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        var (opaqueSvc, _, _) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", opaqueVersions);
        var opaqueStatus = opaqueSvc.GetStatus(MakeGame("local:opaque", "Opaque Game", opaqueDir), refresh: true, ct);
        Assert.True(opaqueStatus.HasUpscalers);
        Assert.False(opaqueStatus.HasUpdates);
        Assert.False(opaqueStatus.UpToDate);
        Assert.Equal("unknown", opaqueStatus.Rows[0].State);
    }

    [Fact]
    public async Task LegacyBackupWithoutTheFirstShippedCopyIsMigratedSoUpdateNoLongerSkips()
    {
        var gameDir = Path.Combine(_root, "game-legacy-backup");
        var liveDll = WritePe(Path.Combine(gameDir, "nvngx_dlss.dll"), 0x8664, "legacy-orig");
        var originalBytes = File.ReadAllBytes(liveDll);
        File.WriteAllBytes(liveDll + DlssSwapService.BackupSuffix, originalBytes);
        Assert.False(File.Exists(liveDll + DlssSwapService.SwapperBackupSuffix));
        var ct = TestContext.Current.CancellationToken;
        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [Path.GetFullPath(liveDll)] = "3.7.0.0" };
        var (svc, _, newDllPath) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", versions);

        var result = await svc.ApplyAllAsync(MakeGame("local:legacy", "Legacy Game", gameDir), confirmBanRisk: false, ct);
        Assert.True(result.Ok, result.Message);
        Assert.Equal(1, result.Updated);
        Assert.True(File.Exists(liveDll + DlssSwapService.SwapperBackupSuffix));
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll + DlssSwapService.SwapperBackupSuffix));
        Assert.Equal(File.ReadAllBytes(newDllPath), File.ReadAllBytes(liveDll));
    }

    [Fact]
    public void OrganizationCheckSkipsMultiValuedRdnsInsteadOfThrowing()
    {
        using var rsa = RSA.Create(2048);
        var request = new CertificateRequest("CN=NVIDIA Corporation + O=NVIDIA Corporation", rsa, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1);
        using var certificate = request.CreateSelfSigned(DateTimeOffset.UtcNow.AddDays(-1), DateTimeOffset.UtcNow.AddDays(30));
        Assert.Contains(certificate.SubjectName.EnumerateRelativeDistinguishedNames(), name => name.HasMultipleElements);
        Assert.False(AuthenticodeVerifier.HasOrganization(certificate, "NVIDIA Corporation"));
        Assert.False(AuthenticodeVerifier.HasOrganization(certificate, "Evil Corp"));
    }

    [Fact]
    public void OrganizationAcceptedValidatesOid25410Directly()
    {
        static X509Certificate2 MakeCert(string subject)
        {
            using var rsa = RSA.Create(2048);
            var req = new CertificateRequest(subject, rsa, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1);
            return req.CreateSelfSigned(DateTimeOffset.UtcNow.AddDays(-1), DateTimeOffset.UtcNow.AddDays(30));
        }

        using var nvCert = MakeCert("CN=NVIDIA Corporation, O=NVIDIA Corporation");
        using var amdCert = MakeCert("CN=Advanced Micro Devices, O=Advanced Micro Devices");
        using var intelCert = MakeCert("CN=Intel Corporation, O=Intel Corporation");
        using var spoofCnOnly = MakeCert("CN=NVIDIA Corporation, O=Evil Corp");
        using var noOrg = MakeCert("CN=NVIDIA Corporation");

        Assert.True(DlssSwapService.OrganizationAccepted("nvngx_dlss.dll", nvCert));
        Assert.False(DlssSwapService.OrganizationAccepted("nvngx_dlss.dll", amdCert));
        Assert.False(DlssSwapService.OrganizationAccepted("nvngx_dlss.dll", spoofCnOnly));
        Assert.False(DlssSwapService.OrganizationAccepted("nvngx_dlss.dll", noOrg));
        Assert.True(DlssSwapService.OrganizationAccepted("amd_fidelityfx_dx12.dll", amdCert));
        Assert.False(DlssSwapService.OrganizationAccepted("amd_fidelityfx_dx12.dll", nvCert));
        Assert.True(DlssSwapService.OrganizationAccepted("libxess.dll", intelCert));
        Assert.False(DlssSwapService.OrganizationAccepted("libxess.dll", nvCert));
    }

    [Fact]
    public void ReadPeExportNamesParsesConstructedPe64ExportTableAndRejectsMalformed()
    {
        var validPath = Path.Combine(_root, "pe-exports-valid.dll");
        File.WriteAllBytes(validPath, BuildPe64WithExports(["NVSDK_NGX_D3D12_Init", "NVSDK_NGX_D3D12_CreateFeature"]));
        var exports = DlssSwapService.ReadPeExportNames(validPath);
        Assert.NotNull(exports);
        Assert.Contains("NVSDK_NGX_D3D12_Init", exports!);
        Assert.Contains("NVSDK_NGX_D3D12_CreateFeature", exports!);
        Assert.True(DlssSwapService.ExportsMatchFileName("nvngx_dlss.dll", exports!));

        var noExportsPath = WritePe(Path.Combine(_root, "pe-no-exports.dll"), 0x8664, "plain");
        Assert.Null(DlssSwapService.ReadPeExportNames(noExportsPath));

        var truncatedPath = Path.Combine(_root, "pe-truncated.dll");
        File.WriteAllBytes(truncatedPath, [0x4D, 0x5A, 0x90, 0x00]);
        Assert.Null(DlssSwapService.ReadPeExportNames(truncatedPath));
    }

    [Fact]
    public void VendorMetadataAndExportsMatchRealVendorDllsAndRejectCrossProductSwaps()
    {
        Assert.True(DlssSwapService.VendorMetadataMatches("nvngx_dlss.dll", "CL 38868064", "NVIDIA", "NVIDIA DLSS - DVS PRODUCTION", "DLSS"));
        Assert.True(DlssSwapService.VendorMetadataMatches("nvngx_dlssd.dll", "CL 38868064", "NVIDIA", "NVIDIA DLSS - DVS PRODUCTION", "DLSS"));
        Assert.True(DlssSwapService.VendorMetadataMatches("nvngx_dlssg.dll", "CL 38868064", "NVIDIA", "NVIDIA DLSS-G MFGLW - DVS PRODUCTION", "DLSS-G"));
        Assert.False(DlssSwapService.VendorMetadataMatches("nvngx_dlss.dll", "CL 38868064", null, "NVIDIA DLSS - DVS PRODUCTION", "DLSS"));
        Assert.False(DlssSwapService.VendorMetadataMatches("nvngx_dlss.dll", "CL 38868064", "NVIDIA", null, null));
        Assert.False(DlssSwapService.VendorMetadataMatches("nvngx_dlss.dll", "CL 38868064", "NVIDIA", "NVIDIA DLSS - DVS PRODUCTION", "DLSS", isDebug: true));
        Assert.False(DlssSwapService.VendorMetadataMatches("nvngx_dlss.dll", "CL 38868064", "NVIDIA", "NVIDIA DLSS - DVS PRODUCTION", "DLSS", isPreRelease: true));
        Assert.False(DlssSwapService.VendorMetadataMatches("nvngx_dlss.dll", "CL 38868064", "NVIDIA", "NVIDIA DLSS Development Watermark", "DLSS"));
        Assert.False(DlssSwapService.VendorMetadataMatches("nvngx_dlss.dll", "CL 38868064", "NVIDIA", "NVIDIA DLSS-G MFGLW - DVS PRODUCTION", "DLSS-G"));
        Assert.False(DlssSwapService.VendorMetadataMatches("nvngx_dlssd.dll", "CL 38868064", "NVIDIA", "NVIDIA DLSS-G MFGLW - DVS PRODUCTION", "DLSS-G"));
        Assert.False(DlssSwapService.VendorMetadataMatches("nvngx_dlssg.dll", "CL 38868064", "NVIDIA", "NVIDIA DLSS - DVS PRODUCTION", "DLSS"));

        Assert.True(DlssSwapService.VendorMetadataMatches("amd_fidelityfx_dx12.dll", "", "Advanced Micro Devices, Inc.", "DX12 AMD FidelityFX Library", ""));
        Assert.True(DlssSwapService.VendorMetadataMatches("amd_fidelityfx_vk.dll", "", "Advanced Micro Devices, Inc.", "VK AMD FidelityFX Library", ""));
        Assert.True(DlssSwapService.VendorMetadataMatches("amd_fidelityfx_loader_dx12.dll", "", "Advanced Micro Devices, Inc.", "AMD FidelityFX (DirectX) Loader Library", ""));
        Assert.True(DlssSwapService.VendorMetadataMatches("amd_fidelityfx_upscaler_dx12.dll", "", "Advanced Micro Devices, Inc.", "AMD FidelityFX (DirectX) Upscaler Library", ""));
        Assert.True(DlssSwapService.VendorMetadataMatches("amd_fidelityfx_framegeneration_dx12.dll", "", "Advanced Micro Devices, Inc.", "AMD FidelityFX (DirectX) Frame Generation Library", ""));
        Assert.True(DlssSwapService.VendorMetadataMatches("amd_fidelityfx_denoiser_dx12.dll", "", "Advanced Micro Devices, Inc.", "AMD FidelityFX (DirectX) Denoiser Library", ""));
        Assert.True(DlssSwapService.VendorMetadataMatches("amd_fidelityfx_radiancecache_dx12.dll", "", "Advanced Micro Devices, Inc.", "AMD FidelityFX (DirectX) Radiance Cache Library", ""));
        Assert.False(DlssSwapService.VendorMetadataMatches("amd_fidelityfx_dx12.dll", "", "Advanced Micro Devices, Inc.", "VK AMD FidelityFX Library", ""));
        Assert.False(DlssSwapService.VendorMetadataMatches("amd_fidelityfx_vk.dll", "", "Advanced Micro Devices, Inc.", "DX12 AMD FidelityFX Library", ""));
        Assert.False(DlssSwapService.VendorMetadataMatches("amd_fidelityfx_dx12.dll", "", "Advanced Micro Devices, Inc.", "AMD FidelityFX (DirectX) Upscaler Library", ""));
        Assert.False(DlssSwapService.VendorMetadataMatches("amd_fidelityfx_upscaler_dx12.dll", "", "Advanced Micro Devices, Inc.", "AMD FidelityFX (DirectX) Frame Generation Library", ""));
        Assert.False(DlssSwapService.VendorMetadataMatches("amd_fidelityfx_denoiser_dx12.dll", "", "Advanced Micro Devices, Inc.", "AMD FidelityFX (DirectX) Radiance Cache Library", ""));

        Assert.True(DlssSwapService.VendorMetadataMatches("libxess.dll", "libxess.dll", "Intel Corporation", "XeSS SDK", "libxess.dll"));
        Assert.True(DlssSwapService.VendorMetadataMatches("libxess_dx11.dll", "libxess_dx11.dll", "Intel Corporation", "XeSS SDK", "libxess_dx11.dll"));
        Assert.True(DlssSwapService.VendorMetadataMatches("libxess_fg.dll", "libxess_fg.dll", "Intel Corporation", "XeSS Frame Generation SDK", "libxess_fg.dll"));
        Assert.True(DlssSwapService.VendorMetadataMatches("libxell.dll", "libxell.dll", "Intel Corporation", "XeLL SDK", "libxell.dll"));
        Assert.False(DlssSwapService.VendorMetadataMatches("libxess.dll", "libxess_dx11.dll", "Intel Corporation", "XeSS SDK", "libxess_dx11.dll"));
        Assert.False(DlssSwapService.VendorMetadataMatches("libxess_fg.dll", "libxell.dll", "Intel Corporation", "XeLL SDK", "libxell.dll"));

        string[] dlssExports = ["NVSDK_NGX_D3D11_Init", "NVSDK_NGX_D3D12_Init", "NVSDK_NGX_D3D12_CreateFeature", "NVSDK_NGX_DirectSR_Init"];
        string[] dlssdExports = ["NVSDK_NGX_D3D11_Init", "NVSDK_NGX_D3D12_Init", "NVSDK_NGX_D3D12_CreateFeature"];
        string[] dlssgExports = ["NVSDK_NGX_D3D11_Init", "NVSDK_NGX_D3D12_Init", "NVSDK_NGX_D3D12_CreateFeature", "NVSDK_NGX_D3D12_PopulateDeviceParameters_Impl"];
        string[] ffxExports = ["ffxConfigure", "ffxCreateContext", "ffxDestroyContext", "ffxDispatch", "ffxQuery"];
        string[] xessExports = ["INTC_D3D11_XessCreateContext", "xessGetVersion", "xessD3D12CreateContext", "xessVKCreateContext"];
        string[] xessDx11Exports = ["INTC_D3D11_XessCreateContext", "xessGetVersion", "xessD3D11CreateContext"];
        string[] xessFg211Exports = ["INTC_D3D11_XessCreateContext", "INTC_D3D11_XessGetVersion", "xefgSwapChainGetVersion", "xefgSwapChainD3D12CreateContext"];
        string[] xellExports = ["INTC_D3D11_XessCreateContext", "INTC_D3D11_XessGetVersion", "xellGetVersion", "xellD3D12CreateContext"];

        Assert.True(DlssSwapService.ExportsMatchFileName("nvngx_dlss.dll", dlssExports));
        Assert.False(DlssSwapService.ExportsMatchFileName("nvngx_dlss.dll", dlssgExports));
        Assert.True(DlssSwapService.ExportsMatchFileName("nvngx_dlssd.dll", dlssdExports));
        Assert.False(DlssSwapService.ExportsMatchFileName("nvngx_dlssd.dll", dlssExports));
        Assert.False(DlssSwapService.ExportsMatchFileName("nvngx_dlssd.dll", dlssgExports));
        Assert.True(DlssSwapService.ExportsMatchFileName("nvngx_dlssg.dll", dlssgExports));
        Assert.False(DlssSwapService.ExportsMatchFileName("nvngx_dlssg.dll", dlssExports));
        Assert.False(DlssSwapService.ExportsMatchFileName("nvngx_dlssg.dll", dlssdExports));

        Assert.True(DlssSwapService.ExportsMatchFileName("amd_fidelityfx_dx12.dll", ffxExports));
        Assert.True(DlssSwapService.ExportsMatchFileName("amd_fidelityfx_vk.dll", ffxExports));
        Assert.False(DlssSwapService.ExportsMatchFileName("amd_fidelityfx_dx12.dll", [.. ffxExports, "ffxGetDeviceVK"]));
        Assert.False(DlssSwapService.ExportsMatchFileName("amd_fidelityfx_vk.dll", [.. ffxExports, "ffxGetDeviceDX12"]));

        Assert.True(DlssSwapService.ExportsMatchFileName("libxess.dll", xessExports));
        Assert.False(DlssSwapService.ExportsMatchFileName("libxess.dll", xessDx11Exports));
        Assert.False(DlssSwapService.ExportsMatchFileName("libxess.dll", xessFg211Exports));
        Assert.False(DlssSwapService.ExportsMatchFileName("libxess.dll", xellExports));
        Assert.True(DlssSwapService.ExportsMatchFileName("libxess_dx11.dll", xessDx11Exports));
        Assert.False(DlssSwapService.ExportsMatchFileName("libxess_dx11.dll", xessExports));
        Assert.True(DlssSwapService.ExportsMatchFileName("libxess_fg.dll", xessFg211Exports));
        Assert.False(DlssSwapService.ExportsMatchFileName("libxess_fg.dll", xellExports));
        Assert.True(DlssSwapService.ExportsMatchFileName("libxell.dll", xellExports));
        Assert.False(DlssSwapService.ExportsMatchFileName("libxell.dll", xessFg211Exports));
    }

    [Fact]
    public void All24PinnedOfficialVendorDllsPassFullVerificationWhenAvailableLocally()
    {
        var dir = Environment.GetEnvironmentVariable("EXO_PINNED_UPSCALERS_DIR");
        if (string.IsNullOrWhiteSpace(dir) || !Directory.Exists(dir))
            Assert.Skip("Set EXO_PINNED_UPSCALERS_DIR to a local directory containing the 24 official pinned vendor DLLs (<sha16>/<fileName>) to run real-binary verification.");

        Assert.Equal(24, DlssSwapService.PinnedFiles.Length);
        var byKey = new Dictionary<string, (DlssSwapService.PinnedFile Pin, string Path)>(StringComparer.OrdinalIgnoreCase);
        foreach (var pin in DlssSwapService.PinnedFiles)
        {
            var path = Path.Combine(dir, pin.Sha256[..16], pin.FileName);
            Assert.True(File.Exists(path), $"Missing pinned binary for {pin.Release}/{pin.FileName} at {path}");
            Assert.True(DlssSwapService.IsVerifiedPinned(path, pin, requireOnlineRevocation: false),
                $"Full pinned verification failed for {pin.Release}/{pin.FileName} ({path})");
            Assert.True(DlssSwapService.IsTrustedReplacementDll(path, pin.FileName, revocationChecked: false, allowOfflineFallback: true),
                $"Trusted replacement check failed for {pin.Release}/{pin.FileName} ({path})");
            byKey[$"{pin.Release}/{pin.FileName}"] = (pin, path);
        }

        Assert.False(DlssSwapService.IsTrustedReplacementDll(byKey["fsr-1.1.4/amd_fidelityfx_vk.dll"].Path, "amd_fidelityfx_dx12.dll", revocationChecked: false, allowOfflineFallback: true));
        Assert.False(DlssSwapService.IsTrustedReplacementDll(byKey["fsr-2.4.0/amd_fidelityfx_upscaler_dx12.dll"].Path, "amd_fidelityfx_framegeneration_dx12.dll", revocationChecked: false, allowOfflineFallback: true));
        Assert.False(DlssSwapService.IsTrustedReplacementDll(byKey["fsr-2.4.0/amd_fidelityfx_upscaler_dx12.dll"].Path, "amd_fidelityfx_dx12.dll", revocationChecked: false, allowOfflineFallback: true));
        Assert.False(DlssSwapService.IsTrustedReplacementDll(byKey["dlss-310.9.1/nvngx_dlssg.dll"].Path, "nvngx_dlss.dll", revocationChecked: false, allowOfflineFallback: true));
        Assert.False(DlssSwapService.IsTrustedReplacementDll(byKey["dlss-310.9.1/nvngx_dlssg.dll"].Path, "nvngx_dlssd.dll", revocationChecked: false, allowOfflineFallback: true));
        Assert.False(DlssSwapService.IsTrustedReplacementDll(byKey["dlss-310.9.1/nvngx_dlss.dll"].Path, "nvngx_dlssg.dll", revocationChecked: false, allowOfflineFallback: true));
        Assert.False(DlssSwapService.IsTrustedReplacementDll(byKey["dlss-310.9.1/nvngx_dlss.dll"].Path, "nvngx_dlssd.dll", revocationChecked: false, allowOfflineFallback: true));
        Assert.False(DlssSwapService.IsTrustedReplacementDll(byKey["xess-3.0.2/libxess_dx11.dll"].Path, "libxess.dll", revocationChecked: false, allowOfflineFallback: true));
        Assert.False(DlssSwapService.IsTrustedReplacementDll(byKey["xess-2.1.1/libxess_fg.dll"].Path, "libxell.dll", revocationChecked: false, allowOfflineFallback: true));
    }

    [Fact]
    public async Task UnreadableInstalledVersionIsNeverUpdatedOrOverwritten()
    {
        var gameDir = Path.Combine(_root, "game-unreadable-ver");
        var liveDll = WritePe(Path.Combine(gameDir, "bin", "nvngx_dlss.dll"), 0x8664, "unreadable-ver");
        var originalBytes = File.ReadAllBytes(liveDll);
        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        var (svc, _, _) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", versions);
        var game = MakeGame("local:unver", "Unreadable Ver Game", gameDir);
        var ct = TestContext.Current.CancellationToken;

        Assert.NotNull(DlssSwapService.SkipApplyReason("nvngx_dlss.dll", null, "310.9.1.0"));
        Assert.NotNull(DlssSwapService.SkipApplyReason("nvngx_dlss.dll", "not-a-version", "310.9.1.0"));

        var status = svc.GetStatus(game, refresh: true, ct);
        Assert.True(status.HasUpscalers);
        Assert.False(status.HasUpdates);
        Assert.False(status.Rows[0].CanUpdate);
        Assert.Equal("unknown", status.Rows[0].State);

        var apply = await svc.ApplyAllAsync(game, confirmBanRisk: false, ct);
        Assert.Equal(0, apply.Updated);
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll));
    }

    [Fact]
    public async Task IsSafeGamePathRejectsJunctionsReparsePointsAdsAndSidecarTraversal()
    {
        var outsideDir = Path.Combine(_root, "outside-target");
        Directory.CreateDirectory(outsideDir);
        var outsideFile = WritePe(Path.Combine(outsideDir, "nvngx_dlss.dll"), 0x8664, "outside-secret");
        var outsideOriginal = File.ReadAllBytes(outsideFile);

        var gameDir = Path.Combine(_root, "game-junction");
        var realBin = Path.Combine(gameDir, "bin");
        Directory.CreateDirectory(realBin);
        var legitimateDll = WritePe(Path.Combine(realBin, "nvngx_dlss.dll"), 0x8664, "real-dll");

        var junctionInside = Path.Combine(gameDir, "escape-link");
        CreateJunction(junctionInside, outsideDir);
        try
        {
            Assert.True(DlssSwapService.IsSafeGamePath(gameDir, legitimateDll));
            Assert.False(DlssSwapService.IsSafeGamePath(gameDir, Path.Combine(junctionInside, "nvngx_dlss.dll")));
            Assert.False(DlssSwapService.IsSafeGamePath(gameDir, legitimateDll + ":hidden"));
            Assert.False(DlssSwapService.IsSafeGamePath(gameDir, outsideFile));

            var junctionRoot = Path.Combine(_root, "junction-root");
            CreateJunction(junctionRoot, gameDir);
            try
            {
                Assert.False(DlssSwapService.IsSafeGamePath(junctionRoot, Path.Combine(junctionRoot, "bin", "nvngx_dlss.dll")));
            }
            finally
            {
                RemoveJunction(junctionRoot);
            }

            var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                [Path.GetFullPath(legitimateDll)] = "3.7.0.0",
            };
            var (svc, _, _) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", versions);
            var game = MakeGame("local:sidecar-trav", "Sidecar Traversal", gameDir);
            var ct = TestContext.Current.CancellationToken;
            Assert.True((await svc.ApplyAllAsync(game, confirmBanRisk: false, ct)).Ok);

            var sidecarPath = Path.Combine(realBin, DlssSwapService.SidecarName);
            File.WriteAllText(sidecarPath, """{"version":1,"injected":["../../outside-target/nvngx_dlss.dll"]}""");
            File.WriteAllText(outsideFile + DlssSwapService.WrittenSuffix, ShaOf(outsideFile));

            var restore = svc.RestoreGame(game, ct);
            Assert.True(restore.Ok);
            Assert.True(File.Exists(outsideFile));
            Assert.Equal(outsideOriginal, File.ReadAllBytes(outsideFile));
        }
        finally
        {
            RemoveJunction(junctionInside);
        }
    }

    [Fact]
    public async Task ElevatedProcessRefusesUserWritableGameFolderForUpdateAndRestore()
    {
        var gameDir = Path.Combine(_root, "game-elevated");
        var liveDll = WritePe(Path.Combine(gameDir, "nvngx_dlss.dll"), 0x8664, "elev-orig");
        var originalBytes = File.ReadAllBytes(liveDll);
        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(liveDll)] = "3.7.0.0",
        };
        var (_, pin, newDllPath) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", versions);
        var svc = new DlssSwapService
        {
            CacheRootPath = _cacheDir,
            FileVersion = path => versions.TryGetValue(Path.GetFullPath(path), out var v) ? v : null,
            FileSignaturePublisher = _ => "NVIDIA Corporation",
            ReplacementVerifier = (path, name, _) => string.Equals(Path.GetFileName(path), name, StringComparison.OrdinalIgnoreCase),
            RunningCheck = (_, _) => false,
            IsElevatedCheck = () => true,
            NonAdminWritableCheck = _ => true,
            AntiCheatResolver = (g, w) => AntiCheatCheck.FromScan(g, w, [], _ => AntiCheatCheck.SteamWord.None),
            MetadataReader = _ => new LocalGameMetadata([], []),
            ReleaseCatalogOverride = [pin],
            SourceResolver = (wanted, _) => Task.FromResult<IReadOnlyDictionary<DlssSwapService.PinnedFile, string>>(
                wanted.ToDictionary(w => w, _ => newDllPath)),
        };
        var game = MakeGame("local:elev", "Elevated Game", gameDir);
        var ct = TestContext.Current.CancellationToken;

        var apply = await svc.ApplyAllAsync(game, confirmBanRisk: false, ct);
        Assert.False(apply.Ok);
        Assert.Equal(DlssSwapService.ElevatedWritableMessage, apply.Message);
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll));

        var restore = svc.RestoreGame(game, ct);
        Assert.False(restore.Ok);
        Assert.Equal(DlssSwapService.ElevatedWritableMessage, restore.Message);

        var aclDir = Path.Combine(_root, "acl-users-writable");
        Directory.CreateDirectory(aclDir);
        var dirInfo = new DirectoryInfo(aclDir);
        var security = dirInfo.GetAccessControl();
        security.AddAccessRule(new FileSystemAccessRule(
            new SecurityIdentifier(WellKnownSidType.BuiltinUsersSid, null),
            FileSystemRights.Modify,
            InheritanceFlags.ContainerInherit | InheritanceFlags.ObjectInherit,
            PropagationFlags.None,
            AccessControlType.Allow));
        dirInfo.SetAccessControl(security);
        Assert.True(DlssSwapService.IsDirectoryWritableByNonAdmins(aclDir));
    }

    [Fact]
    public async Task ElevationGuardRejectsNullDaclEmptyDaclNonAdminOwnerWriteDacDeleteAndIntermediateDirs()
    {
        var safeAdminSd = new RawSecurityDescriptor("O:BAG:BAD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x001200A9;;;BU)(A;OICIIO;GA;;;CO)");
        Assert.False(DlssSwapService.IsSecurityDescriptorWritableByNonAdmins(safeAdminSd));

        var nullDaclSd = new RawSecurityDescriptor("O:BAG:BAD:NO_ACCESS_CONTROL");
        Assert.True(DlssSwapService.IsSecurityDescriptorWritableByNonAdmins(nullDaclSd));

        var emptyDaclSd = new RawSecurityDescriptor("O:BAG:BAD:P");
        Assert.True(DlssSwapService.IsSecurityDescriptorWritableByNonAdmins(emptyDaclSd));

        var nonAdminOwnerSd = new RawSecurityDescriptor("O:S-1-5-32-545G:BAD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)");
        Assert.True(DlssSwapService.IsSecurityDescriptorWritableByNonAdmins(nonAdminOwnerSd));

        foreach (var right in new[] { "SD", "WD", "WO", "GW", "GA" })
        {
            var sd = new RawSecurityDescriptor($"O:BAG:BAD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;{right};;;BU)");
            Assert.True(DlssSwapService.IsSecurityDescriptorWritableByNonAdmins(sd), $"Expected right '{right}' for Users to be treated as non-admin writable.");
        }

        Assert.True(DlssSwapService.VolumeSupportsPersistentAcls(_root));
        var nullDaclDir = Path.Combine(_root, "acl-null-dacl");
        Directory.CreateDirectory(nullDaclDir);
        var nullDaclSec = new DirectorySecurity();
        var nullDaclBytes = new byte[nullDaclSd.BinaryLength];
        nullDaclSd.GetBinaryForm(nullDaclBytes, 0);
        nullDaclSec.SetSecurityDescriptorBinaryForm(nullDaclBytes, AccessControlSections.Access);
        new DirectoryInfo(nullDaclDir).SetAccessControl(nullDaclSec);
        Assert.True(DlssSwapService.IsDirectoryWritableByNonAdmins(nullDaclDir));
        if (Directory.Exists(@"C:\Program Files"))
            Assert.False(DlssSwapService.IsDirectoryWritableByNonAdmins(@"C:\Program Files"));

        var gameDir = Path.Combine(_root, "game-elev-intermediate");
        var midDir = Path.Combine(gameDir, "Engine");
        var leafDir = Path.Combine(midDir, "Plugins", "DLSS");
        var liveDll = WritePe(Path.Combine(leafDir, "nvngx_dlss.dll"), 0x8664, "elev-mid-orig");
        var originalBytes = File.ReadAllBytes(liveDll);
        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(liveDll)] = "3.7.0.0",
        };
        var (_, pin, newDllPath) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", versions);
        var checkedDirs = new List<string>();
        var svc = new DlssSwapService
        {
            CacheRootPath = _cacheDir,
            FileVersion = path => versions.TryGetValue(Path.GetFullPath(path), out var v) ? v : null,
            FileSignaturePublisher = _ => "NVIDIA Corporation",
            ReplacementVerifier = (path, name, _) => string.Equals(Path.GetFileName(path), name, StringComparison.OrdinalIgnoreCase),
            RunningCheck = (_, _) => false,
            IsElevatedCheck = () => true,
            NonAdminWritableCheck = dir =>
            {
                checkedDirs.Add(Path.TrimEndingDirectorySeparator(Path.GetFullPath(dir)));
                return Path.TrimEndingDirectorySeparator(Path.GetFullPath(dir))
                    .Equals(Path.TrimEndingDirectorySeparator(Path.GetFullPath(midDir)), StringComparison.OrdinalIgnoreCase);
            },
            AntiCheatResolver = (g, w) => AntiCheatCheck.FromScan(g, w, [], _ => AntiCheatCheck.SteamWord.None),
            MetadataReader = _ => new LocalGameMetadata([], []),
            ReleaseCatalogOverride = [pin],
            SourceResolver = (wanted, _) => Task.FromResult<IReadOnlyDictionary<DlssSwapService.PinnedFile, string>>(
                wanted.ToDictionary(w => w, _ => newDllPath)),
        };
        var game = MakeGame("local:elev-mid", "Elevated Intermediate Game", gameDir);
        var ct = TestContext.Current.CancellationToken;

        var apply = await svc.ApplyAllAsync(game, confirmBanRisk: false, ct);
        Assert.False(apply.Ok);
        Assert.Equal(DlssSwapService.ElevatedWritableMessage, apply.Message);
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll));
        Assert.Contains(Path.TrimEndingDirectorySeparator(Path.GetFullPath(midDir)), checkedDirs, StringComparer.OrdinalIgnoreCase);

        File.Copy(liveDll, liveDll + DlssSwapService.SwapperBackupSuffix);
        File.WriteAllBytes(liveDll, File.ReadAllBytes(newDllPath));
        File.WriteAllText(liveDll + DlssSwapService.WrittenSuffix, ShaOf(liveDll));
        var restore = svc.RestoreGame(game, ct);
        Assert.False(restore.Ok);
        Assert.Equal(DlssSwapService.ElevatedWritableMessage, restore.Message);
    }

    [Fact]
    public async Task LongPathsOver260CharsAndExtendedPrefixAdsChecksWorkForUpdateAndRestore()
    {
        Assert.False(DlssSwapService.HasAlternateDataStream(@"C:\Games\Test\nvngx_dlss.dll"));
        Assert.True(DlssSwapService.HasAlternateDataStream(@"C:\Games\Test\nvngx_dlss.dll:hidden"));
        Assert.False(DlssSwapService.HasAlternateDataStream(@"\\?\C:\Games\Test\nvngx_dlss.dll"));
        Assert.True(DlssSwapService.HasAlternateDataStream(@"\\?\C:\Games\Test\nvngx_dlss.dll:hidden"));
        Assert.False(DlssSwapService.HasAlternateDataStream(@"\\?\UNC\server\share\nvngx_dlss.dll"));
        Assert.True(DlssSwapService.HasAlternateDataStream(@"\\?\UNC\server\share\nvngx_dlss.dll:hidden"));

        var gameDir = Path.Combine(_root, "long-path-game");
        var deepDir = Path.Combine(
            gameDir,
            "Engine",
            "Plugins",
            "Runtime",
            "Nvidia",
            "DLSSSuperResolution",
            "Binaries",
            "ThirdParty",
            "Win64",
            new string('a', 55),
            new string('b', 55),
            new string('c', 55));
        Directory.CreateDirectory(deepDir);
        var liveDll = WritePe(Path.Combine(deepDir, "nvngx_dlss.dll"), 0x8664, "long-path-orig");
        Assert.True(liveDll.Length > 265, $"Expected path > 265 chars, got {liveDll.Length}: {liveDll}");
        var originalBytes = File.ReadAllBytes(liveDll);
        File.SetAttributes(liveDll, FileAttributes.ReadOnly);

        try
        {
            var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                [Path.GetFullPath(liveDll)] = "3.7.0.0",
            };
            var (svc, _, newDllPath) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", versions);
            var game = MakeGame("local:longpath", "Long Path Game", gameDir);
            var ct = TestContext.Current.CancellationToken;

            var apply = await svc.ApplyAllAsync(game, confirmBanRisk: false, ct);
            Assert.True(apply.Ok, apply.Message);
            Assert.Equal(1, apply.Updated);
            Assert.Equal(File.ReadAllBytes(newDllPath), File.ReadAllBytes(liveDll));

            var restore = svc.RestoreGame(game, ct);
            Assert.True(restore.Ok, restore.Message);
            Assert.Equal(1, restore.Updated);
            Assert.Equal(originalBytes, File.ReadAllBytes(liveDll));
        }
        finally
        {
            try { if (File.Exists(liveDll)) File.SetAttributes(liveDll, FileAttributes.Normal); } catch { }
        }
    }

    [Fact]
    public async Task SecondUpdatePreservesFirstShippedOriginalBackupAndHostRecord()
    {
        var gameDir = Path.Combine(_root, "game-second-update");
        var liveDll = WritePe(Path.Combine(gameDir, "nvngx_dlss.dll"), 0x8664, "shipped-v37");
        var originalBytes = File.ReadAllBytes(liveDll);
        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(liveDll)] = "3.7.0.0",
        };
        var ct = TestContext.Current.CancellationToken;
        var game = MakeGame("local:second", "Second Update Game", gameDir);

        var (svc1, _, dll1) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.7.0", "DLSS 310.7.0", "310.7.0.0", "310.7.0", versions);
        Assert.True((await svc1.ApplyAllAsync(game, confirmBanRisk: false, ct)).Ok);
        Assert.Equal(File.ReadAllBytes(dll1), File.ReadAllBytes(liveDll));
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll + DlssSwapService.SwapperBackupSuffix));
        versions[Path.GetFullPath(liveDll)] = "310.7.0.0";

        var (svc2, _, dll2) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", versions);
        Assert.True((await svc2.ApplyAllAsync(game, confirmBanRisk: false, ct)).Ok);
        Assert.Equal(File.ReadAllBytes(dll2), File.ReadAllBytes(liveDll));
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll + DlssSwapService.SwapperBackupSuffix));

        versions[Path.GetFullPath(liveDll)] = "310.9.1.0";
        var restore = svc2.RestoreGame(game, ct);
        Assert.True(restore.Ok);
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll));
    }

    [Fact]
    public async Task CorruptedOrTamperedBackupAndUnverifiedLegacyBackupAreRefusedOnRestore()
    {
        var gameDir = Path.Combine(_root, "game-corrupt-bak");
        var liveDll = WritePe(Path.Combine(gameDir, "nvngx_dlss.dll"), 0x8664, "shipped-orig");
        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(liveDll)] = "3.7.0.0",
        };
        var (svc, _, newDllPath) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", versions);
        var updatedBytes = File.ReadAllBytes(newDllPath);
        var game = MakeGame("local:corrupt", "Corrupt Backup Game", gameDir);
        var ct = TestContext.Current.CancellationToken;

        Assert.True((await svc.ApplyAllAsync(game, confirmBanRisk: false, ct)).Ok);
        versions[Path.GetFullPath(liveDll)] = "310.9.1.0";

        File.WriteAllBytes(liveDll + DlssSwapService.SwapperBackupSuffix, MakeMinimalPe(0x8664, "tampered-backup-bytes"));
        var status = svc.GetStatus(game, refresh: true, ct);
        Assert.Equal("damaged", status.Rows[0].Dll.OriginalState);
        Assert.False(status.CanRestore);

        var restoreTampered = svc.RestoreGame(game, ct);
        Assert.False(restoreTampered.Ok);
        Assert.Contains("corrupted or modified", restoreTampered.Message, StringComparison.OrdinalIgnoreCase);
        Assert.Equal(updatedBytes, File.ReadAllBytes(liveDll));

        var legacyDir = Path.Combine(_root, "game-legacy-bak");
        var legacyLive = WritePe(Path.Combine(legacyDir, "nvngx_dlss.dll"), 0x8664, "legacy-live");
        var legacyLiveBytes = File.ReadAllBytes(legacyLive);
        WritePe(legacyLive + DlssSwapService.SwapperBackupSuffix, 0x8664, "unsigned-legacy-backup");
        var realSvc = new DlssSwapService
        {
            CacheRootPath = _cacheDir,
            RunningCheck = (_, _) => false,
            AntiCheatResolver = (g, w) => AntiCheatCheck.FromScan(g, w, [], _ => AntiCheatCheck.SteamWord.None),
            MetadataReader = _ => new LocalGameMetadata([], []),
        };
        var legacyRestore = realSvc.RestoreGame(MakeGame("local:legacy", "Legacy Game", legacyDir), ct);
        Assert.False(legacyRestore.Ok);
        Assert.Equal(legacyLiveBytes, File.ReadAllBytes(legacyLive));
    }

    [Fact]
    public async Task CoupledFilesRollbackToPreviousBytesAndMarkerWhenPeerFails()
    {
        var gameDir = Path.Combine(_root, "game-coupled");
        var loader = WritePe(Path.Combine(gameDir, "amd_fidelityfx_loader_dx12.dll"), 0x8664, "old-loader");
        var upscaler = WritePe(Path.Combine(gameDir, "amd_fidelityfx_upscaler_dx12.dll"), 0x8664, "old-upscaler");
        var origLoaderBytes = File.ReadAllBytes(loader);
        var origUpscalerBytes = File.ReadAllBytes(upscaler);

        var srcDir = Path.Combine(_root, "coupled-src");
        var newLoader = WritePe(Path.Combine(srcDir, "amd_fidelityfx_loader_dx12.dll"), 0x8664, "new-loader");
        var newUpscaler = WritePe(Path.Combine(srcDir, "amd_fidelityfx_upscaler_dx12.dll"), 0x8664, "new-upscaler");

        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(loader)] = "2.3.0.2740",
            [Path.GetFullPath(upscaler)] = "4.1.1.2740",
            [Path.GetFullPath(newLoader)] = "2.3.0.4555",
            [Path.GetFullPath(newUpscaler)] = "4.1.2.4555",
        };
        var pinLoader = new DlssSwapService.PinnedFile("amd_fidelityfx_loader_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "2.3.0.4555", "2.4.0",
            "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "7539ae8b6568ad29ed78a753404351daf3b5cca7", "Kits/FidelityFX/signedbin/amd_fidelityfx_loader_dx12.dll",
            new FileInfo(newLoader).Length, ShaOf(newLoader));
        var pinUpscaler = new DlssSwapService.PinnedFile("amd_fidelityfx_upscaler_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "4.1.2.4555", "4.1.2",
            "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "7539ae8b6568ad29ed78a753404351daf3b5cca7", "Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_dx12.dll",
            new FileInfo(newUpscaler).Length, ShaOf(newUpscaler));

        var svc = new DlssSwapService
        {
            CacheRootPath = _cacheDir,
            FileVersion = p => versions.TryGetValue(Path.GetFullPath(p), out var v) ? v : null,
            FileSignaturePublisher = _ => "Advanced Micro Devices",
            ReplacementVerifier = (_, name, _) => name.Equals("amd_fidelityfx_loader_dx12.dll", StringComparison.OrdinalIgnoreCase),
            RunningCheck = (_, _) => false,
            AntiCheatResolver = (g, w) => AntiCheatCheck.FromScan(g, w, [], _ => AntiCheatCheck.SteamWord.None),
            MetadataReader = _ => new LocalGameMetadata([], []),
            ReleaseCatalogOverride = [pinLoader, pinUpscaler],
            SourceResolver = (wanted, _) => Task.FromResult<IReadOnlyDictionary<DlssSwapService.PinnedFile, string>>(
                wanted.ToDictionary(w => w, w => w.FileName == pinLoader.FileName ? newLoader : newUpscaler)),
        };

        var res = await svc.ApplyAllAsync(MakeGame("local:coupled", "Coupled Game", gameDir), confirmBanRisk: false, TestContext.Current.CancellationToken);
        Assert.False(res.Ok);
        Assert.Equal(0, res.Updated);
        Assert.Equal(2, res.Failed);
        Assert.Equal(origLoaderBytes, File.ReadAllBytes(loader));
        Assert.Equal(origUpscalerBytes, File.ReadAllBytes(upscaler));
        Assert.False(File.Exists(loader + DlssSwapService.WrittenSuffix));
    }

    [Fact]
    public async Task CoupledRollbackLeavesTheUpdatedFileAloneWhenTheGameStartsDuringThePair()
    {
        var gameDir = Path.Combine(_root, "game-coupled-running");
        var loader = WritePe(Path.Combine(gameDir, "amd_fidelityfx_loader_dx12.dll"), 0x8664, "old-loader-run");
        var upscaler = WritePe(Path.Combine(gameDir, "amd_fidelityfx_upscaler_dx12.dll"), 0x8664, "old-upscaler-run");
        var origUpscalerBytes = File.ReadAllBytes(upscaler);

        var srcDir = Path.Combine(_root, "coupled-running-src");
        var newLoader = WritePe(Path.Combine(srcDir, "amd_fidelityfx_loader_dx12.dll"), 0x8664, "new-loader-run");
        var newUpscaler = WritePe(Path.Combine(srcDir, "amd_fidelityfx_upscaler_dx12.dll"), 0x8664, "new-upscaler-run");

        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(loader)] = "2.3.0.2740",
            [Path.GetFullPath(upscaler)] = "4.1.1.2740",
            [Path.GetFullPath(newLoader)] = "2.3.0.4555",
            [Path.GetFullPath(newUpscaler)] = "4.1.2.4555",
        };
        var pinLoader = new DlssSwapService.PinnedFile("amd_fidelityfx_loader_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "2.3.0.4555", "2.4.0",
            "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "7539ae8b6568ad29ed78a753404351daf3b5cca7", "Kits/FidelityFX/signedbin/amd_fidelityfx_loader_dx12.dll",
            new FileInfo(newLoader).Length, ShaOf(newLoader));
        var pinUpscaler = new DlssSwapService.PinnedFile("amd_fidelityfx_upscaler_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "4.1.2.4555", "4.1.2",
            "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "7539ae8b6568ad29ed78a753404351daf3b5cca7", "Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_dx12.dll",
            new FileInfo(newUpscaler).Length, ShaOf(newUpscaler));

        var svc = new DlssSwapService
        {
            CacheRootPath = _cacheDir,
            FileVersion = p => versions.TryGetValue(Path.GetFullPath(p), out var v) ? v : null,
            FileSignaturePublisher = _ => "Advanced Micro Devices",
            ReplacementVerifier = (_, _, _) => true,
            RunningCheck = (_, _) => File.Exists(loader + DlssSwapService.WrittenSuffix) || File.Exists(upscaler + DlssSwapService.WrittenSuffix),
            AntiCheatResolver = (g, w) => AntiCheatCheck.FromScan(g, w, [], _ => AntiCheatCheck.SteamWord.None),
            MetadataReader = _ => new LocalGameMetadata([], []),
            ReleaseCatalogOverride = [pinLoader, pinUpscaler],
            SourceResolver = (wanted, _) => Task.FromResult<IReadOnlyDictionary<DlssSwapService.PinnedFile, string>>(
                wanted.ToDictionary(w => w, w => w.FileName == pinLoader.FileName ? newLoader : newUpscaler)),
        };

        var res = await svc.ApplyAllAsync(MakeGame("local:coupled-running", "Coupled Game", gameDir), confirmBanRisk: false, TestContext.Current.CancellationToken);
        Assert.False(res.Ok);
        Assert.Equal(DlssSwapService.GameRunningMessage, res.Message);
        Assert.Equal(1, res.Updated);
        Assert.Equal(1, res.Failed);
        Assert.Equal(File.ReadAllBytes(newLoader), File.ReadAllBytes(loader));
        Assert.True(File.Exists(loader + DlssSwapService.WrittenSuffix));
        Assert.Equal(origUpscalerBytes, File.ReadAllBytes(upscaler));
        Assert.False(File.Exists(upscaler + DlssSwapService.WrittenSuffix));
    }

    [Fact]
    public async Task ACoupledRollbackRestoresTheFirstFileWhenOnlyTheSecondSourceIsLocked()
    {
        var gameDir = Path.Combine(_root, "game-coupled-locked");
        var loader = WritePe(Path.Combine(gameDir, "amd_fidelityfx_loader_dx12.dll"), 0x8664, "old-loader-locked");
        var upscaler = WritePe(Path.Combine(gameDir, "amd_fidelityfx_upscaler_dx12.dll"), 0x8664, "old-upscaler-locked");
        var origLoaderBytes = File.ReadAllBytes(loader);
        var origUpscalerBytes = File.ReadAllBytes(upscaler);

        var srcDir = Path.Combine(_root, "coupled-locked-src");
        var newLoader = WritePe(Path.Combine(srcDir, "amd_fidelityfx_loader_dx12.dll"), 0x8664, "new-loader-locked");
        var newUpscaler = WritePe(Path.Combine(_root, "Close the game cache", "amd_fidelityfx_upscaler_dx12.dll"), 0x8664, "new-upscaler-locked");

        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(loader)] = "2.3.0.2740",
            [Path.GetFullPath(upscaler)] = "4.1.1.2740",
            [Path.GetFullPath(newLoader)] = "2.3.0.4555",
            [Path.GetFullPath(newUpscaler)] = "4.1.2.4555",
        };
        var pinLoader = new DlssSwapService.PinnedFile("amd_fidelityfx_loader_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "2.3.0.4555", "2.4.0",
            "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "7539ae8b6568ad29ed78a753404351daf3b5cca7", "Kits/FidelityFX/signedbin/amd_fidelityfx_loader_dx12.dll",
            new FileInfo(newLoader).Length, ShaOf(newLoader));
        var pinUpscaler = new DlssSwapService.PinnedFile("amd_fidelityfx_upscaler_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "4.1.2.4555", "4.1.2",
            "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "7539ae8b6568ad29ed78a753404351daf3b5cca7", "Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_dx12.dll",
            new FileInfo(newUpscaler).Length, ShaOf(newUpscaler));

        var svc = new DlssSwapService
        {
            CacheRootPath = _cacheDir,
            FileVersion = p => versions.TryGetValue(Path.GetFullPath(p), out var v) ? v : null,
            FileSignaturePublisher = _ => "Advanced Micro Devices",
            ReplacementVerifier = (_, _, _) => true,
            RunningCheck = (_, _) => false,
            AntiCheatResolver = (g, w) => AntiCheatCheck.FromScan(g, w, [], _ => AntiCheatCheck.SteamWord.None),
            MetadataReader = _ => new LocalGameMetadata([], []),
            ReleaseCatalogOverride = [pinLoader, pinUpscaler],
            SourceResolver = (wanted, _) => Task.FromResult<IReadOnlyDictionary<DlssSwapService.PinnedFile, string>>(
                wanted.ToDictionary(w => w, w => w.FileName == pinLoader.FileName ? newLoader : newUpscaler)),
        };

        using var locked = new FileStream(newUpscaler, FileMode.Open, FileAccess.ReadWrite, FileShare.None);
        var res = await svc.ApplyAllAsync(MakeGame("local:coupled-locked", "Coupled Game", gameDir), confirmBanRisk: false, TestContext.Current.CancellationToken);

        Assert.False(res.Ok);
        Assert.NotEqual(DlssSwapService.GameRunningMessage, res.Message);
        Assert.Equal(origLoaderBytes, File.ReadAllBytes(loader));
        Assert.False(File.Exists(loader + DlssSwapService.WrittenSuffix));
        Assert.Equal(origUpscalerBytes, File.ReadAllBytes(upscaler));
        var lockedOutcome = Assert.Single(res.Files!, outcome => outcome.FileName == "amd_fidelityfx_upscaler_dx12.dll");
        Assert.Equal("failed", lockedOutcome.State);
        Assert.NotEqual(DlssSwapService.GameRunningMessage, lockedOutcome.Message);
    }

    [Fact]
    public async Task ACoupledRollbackRestoresTheFirstFileWhenTheSecondRenameIsSharingLocked()
    {
        var gameDir = Path.Combine(_root, "game-coupled-rename-locked");
        var loader = WritePe(Path.Combine(gameDir, "amd_fidelityfx_loader_dx12.dll"), 0x8664, "old-loader-rename-locked");
        var upscaler = WritePe(Path.Combine(gameDir, "amd_fidelityfx_upscaler_dx12.dll"), 0x8664, "old-upscaler-rename-locked");
        var origLoaderBytes = File.ReadAllBytes(loader);
        var origUpscalerBytes = File.ReadAllBytes(upscaler);

        var srcDir = Path.Combine(_root, "coupled-rename-locked-src");
        var newLoader = WritePe(Path.Combine(srcDir, "amd_fidelityfx_loader_dx12.dll"), 0x8664, "new-loader-rename-locked");
        var newUpscaler = WritePe(Path.Combine(srcDir, "amd_fidelityfx_upscaler_dx12.dll"), 0x8664, "new-upscaler-rename-locked");

        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(loader)] = "2.3.0.2740",
            [Path.GetFullPath(upscaler)] = "4.1.1.2740",
            [Path.GetFullPath(newLoader)] = "2.3.0.4555",
            [Path.GetFullPath(newUpscaler)] = "4.1.2.4555",
        };
        var pinLoader = new DlssSwapService.PinnedFile("amd_fidelityfx_loader_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "2.3.0.4555", "2.4.0",
            "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "7539ae8b6568ad29ed78a753404351daf3b5cca7", "Kits/FidelityFX/signedbin/amd_fidelityfx_loader_dx12.dll",
            new FileInfo(newLoader).Length, ShaOf(newLoader));
        var pinUpscaler = new DlssSwapService.PinnedFile("amd_fidelityfx_upscaler_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "4.1.2.4555", "4.1.2",
            "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "7539ae8b6568ad29ed78a753404351daf3b5cca7", "Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_dx12.dll",
            new FileInfo(newUpscaler).Length, ShaOf(newUpscaler));

        var svc = new DlssSwapService
        {
            CacheRootPath = _cacheDir,
            FileVersion = p => versions.TryGetValue(Path.GetFullPath(p), out var v) ? v : null,
            FileSignaturePublisher = _ => "Advanced Micro Devices",
            ReplacementVerifier = (_, _, _) => true,
            RunningCheck = (_, _) => false,
            AntiCheatResolver = (g, w) => AntiCheatCheck.FromScan(g, w, [], _ => AntiCheatCheck.SteamWord.None),
            MetadataReader = _ => new LocalGameMetadata([], []),
            ReleaseCatalogOverride = [pinLoader, pinUpscaler],
            SourceResolver = (wanted, _) => Task.FromResult<IReadOnlyDictionary<DlssSwapService.PinnedFile, string>>(
                wanted.ToDictionary(w => w, w => w.FileName == pinLoader.FileName ? newLoader : newUpscaler)),
        };

        using var held = new FileStream(upscaler, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
        var res = await svc.ApplyAllAsync(MakeGame("local:coupled-rename-locked", "Coupled Game", gameDir), confirmBanRisk: false, TestContext.Current.CancellationToken);

        Assert.False(res.Ok);
        Assert.NotEqual(DlssSwapService.GameRunningMessage, res.Message);
        Assert.Equal(origLoaderBytes, File.ReadAllBytes(loader));
        Assert.False(File.Exists(loader + DlssSwapService.WrittenSuffix));
        Assert.Equal(origUpscalerBytes, File.ReadAllBytes(upscaler));
        var renameOutcome = Assert.Single(res.Files!, outcome => outcome.FileName == "amd_fidelityfx_upscaler_dx12.dll");
        Assert.Equal("failed", renameOutcome.State);
        Assert.NotEqual(DlssSwapService.GameRunningMessage, renameOutcome.Message);
    }

    [Fact]
    public async Task ACoupledVerificationFailureKeepsTheUpdatedFileWhenTheGameStartsDuringItsRollback()
    {
        var gameDir = Path.Combine(_root, "game-coupled-rollback-race");
        var loader = WritePe(Path.Combine(gameDir, "amd_fidelityfx_loader_dx12.dll"), 0x8664, "old-loader-rollback-race");
        var upscaler = WritePe(Path.Combine(gameDir, "amd_fidelityfx_upscaler_dx12.dll"), 0x8664, "old-upscaler-rollback-race");
        var origUpscalerBytes = File.ReadAllBytes(upscaler);

        var srcDir = Path.Combine(_root, "coupled-rollback-race-src");
        var newLoader = WritePe(Path.Combine(srcDir, "amd_fidelityfx_loader_dx12.dll"), 0x8664, "new-loader-rollback-race");
        var newUpscaler = WritePe(Path.Combine(srcDir, "amd_fidelityfx_upscaler_dx12.dll"), 0x8664, "new-upscaler-rollback-race");

        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(loader)] = "2.3.0.2740",
            [Path.GetFullPath(upscaler)] = "4.1.1.2740",
            [Path.GetFullPath(newLoader)] = "2.3.0.4555",
            [Path.GetFullPath(newUpscaler)] = "4.1.2.4555",
        };
        var pinLoader = new DlssSwapService.PinnedFile("amd_fidelityfx_loader_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "2.3.0.4555", "2.4.0",
            "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "7539ae8b6568ad29ed78a753404351daf3b5cca7", "Kits/FidelityFX/signedbin/amd_fidelityfx_loader_dx12.dll",
            new FileInfo(newLoader).Length, ShaOf(newLoader));
        var pinUpscaler = new DlssSwapService.PinnedFile("amd_fidelityfx_upscaler_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "4.1.2.4555", "4.1.2",
            "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "7539ae8b6568ad29ed78a753404351daf3b5cca7", "Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_dx12.dll",
            new FileInfo(newUpscaler).Length, ShaOf(newUpscaler));

        var svc = new DlssSwapService
        {
            CacheRootPath = _cacheDir,
            FileVersion = p => versions.TryGetValue(Path.GetFullPath(p), out var v) ? v : null,
            FileSignaturePublisher = _ => "Advanced Micro Devices",
            ReplacementVerifier = (_, name, _) => !name.Equals(pinUpscaler.FileName, StringComparison.OrdinalIgnoreCase),
            RunningCheck = (_, _) => Directory.GetFiles(gameDir, "amd_fidelityfx_loader_dx12.dll.exo-tmp-*").Length > 0,
            AntiCheatResolver = (g, w) => AntiCheatCheck.FromScan(g, w, [], _ => AntiCheatCheck.SteamWord.None),
            MetadataReader = _ => new LocalGameMetadata([], []),
            ReleaseCatalogOverride = [pinLoader, pinUpscaler],
            SourceResolver = (wanted, _) => Task.FromResult<IReadOnlyDictionary<DlssSwapService.PinnedFile, string>>(
                wanted.ToDictionary(w => w, w => w.FileName == pinLoader.FileName ? newLoader : newUpscaler)),
        };

        var res = await svc.ApplyAllAsync(MakeGame("local:coupled-rollback-race", "Coupled Game", gameDir), confirmBanRisk: false, TestContext.Current.CancellationToken);

        Assert.False(res.Ok);
        Assert.Equal(1, res.Updated);
        Assert.Equal(File.ReadAllBytes(newLoader), File.ReadAllBytes(loader));
        Assert.Equal(ShaOf(newLoader), File.ReadAllText(loader + DlssSwapService.WrittenSuffix));
        Assert.Empty(Directory.GetFiles(gameDir, "*.exo-tmp-*"));
        Assert.Equal(origUpscalerBytes, File.ReadAllBytes(upscaler));
    }

    [Fact]
    public async Task ACoupledVerificationFailureLeavesTheFirstFileAloneWhenTheGameStartsDuringIt()
    {
        var gameDir = Path.Combine(_root, "game-coupled-racing");
        var loader = WritePe(Path.Combine(gameDir, "amd_fidelityfx_loader_dx12.dll"), 0x8664, "old-loader-racing");
        var upscaler = WritePe(Path.Combine(gameDir, "amd_fidelityfx_upscaler_dx12.dll"), 0x8664, "old-upscaler-racing");
        var origUpscalerBytes = File.ReadAllBytes(upscaler);

        var srcDir = Path.Combine(_root, "coupled-racing-src");
        var newLoader = WritePe(Path.Combine(srcDir, "amd_fidelityfx_loader_dx12.dll"), 0x8664, "new-loader-racing");
        var newUpscaler = WritePe(Path.Combine(srcDir, "amd_fidelityfx_upscaler_dx12.dll"), 0x8664, "new-upscaler-racing");

        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            [Path.GetFullPath(loader)] = "2.3.0.2740",
            [Path.GetFullPath(upscaler)] = "4.1.1.2740",
            [Path.GetFullPath(newLoader)] = "2.3.0.4555",
            [Path.GetFullPath(newUpscaler)] = "4.1.2.4555",
        };
        var pinLoader = new DlssSwapService.PinnedFile("amd_fidelityfx_loader_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "2.3.0.4555", "2.4.0",
            "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "7539ae8b6568ad29ed78a753404351daf3b5cca7", "Kits/FidelityFX/signedbin/amd_fidelityfx_loader_dx12.dll",
            new FileInfo(newLoader).Length, ShaOf(newLoader));
        var pinUpscaler = new DlssSwapService.PinnedFile("amd_fidelityfx_upscaler_dx12.dll", "fsr-2.4.0", "FidelityFX SDK 2.4.0", "4.1.2.4555", "4.1.2",
            "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "7539ae8b6568ad29ed78a753404351daf3b5cca7", "Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_dx12.dll",
            new FileInfo(newUpscaler).Length, ShaOf(newUpscaler));

        var running = false;
        var svc = new DlssSwapService
        {
            CacheRootPath = _cacheDir,
            FileVersion = p => versions.TryGetValue(Path.GetFullPath(p), out var v) ? v : null,
            FileSignaturePublisher = _ => "Advanced Micro Devices",
            ReplacementVerifier = (_, name, _) =>
            {
                if (!name.Equals(pinUpscaler.FileName, StringComparison.OrdinalIgnoreCase)) return true;
                running = true;
                return false;
            },
            RunningCheck = (_, _) => running,
            AntiCheatResolver = (g, w) => AntiCheatCheck.FromScan(g, w, [], _ => AntiCheatCheck.SteamWord.None),
            MetadataReader = _ => new LocalGameMetadata([], []),
            ReleaseCatalogOverride = [pinLoader, pinUpscaler],
            SourceResolver = (wanted, _) => Task.FromResult<IReadOnlyDictionary<DlssSwapService.PinnedFile, string>>(
                wanted.ToDictionary(w => w, w => w.FileName == pinLoader.FileName ? newLoader : newUpscaler)),
        };

        var res = await svc.ApplyAllAsync(MakeGame("local:coupled-racing", "Coupled Game", gameDir), confirmBanRisk: false, TestContext.Current.CancellationToken);

        Assert.False(res.Ok);
        Assert.Equal(File.ReadAllBytes(newLoader), File.ReadAllBytes(loader));
        Assert.True(File.Exists(loader + DlssSwapService.WrittenSuffix));
        Assert.Equal(origUpscalerBytes, File.ReadAllBytes(upscaler));
        Assert.False(File.Exists(upscaler + DlssSwapService.WrittenSuffix));
    }

    [Fact]
    public async Task RunningGameDetectionFailsClosedMatchesProtectedExeAntiCheatAndMidApplyRace()
    {
        var gameDir = Path.Combine(_root, "game-running-b7");
        var liveDll = WritePe(Path.Combine(gameDir, "nvngx_dlss.dll"), 0x8664, "b7-orig");
        var game = new GameEntry
        {
            Id = "local:b7",
            Title = "Protected Game",
            Store = StoreKind.Local,
            Installed = true,
            Path = gameDir,
            LaunchTarget = Path.Combine(gameDir, "ProtectedGame.exe"),
        };

        Assert.True(DlssSwapService.IsGameRunning(game, gameDir, [], readProcesses: () => (false, [])));

        var protectedRows = new List<ProcessRow>
        {
            new(1234, 4, "ProtectedGame.exe", 1, 1, 1, 0, 0, 0, 0, 0, 0, 8, 0),
        };
        Assert.True(DlssSwapService.IsGameRunning(game, gameDir, [], readProcesses: () => (true, protectedRows), queryImage: _ => null));

        var eacRows = new List<ProcessRow>
        {
            new(5678, 4, "EasyAntiCheat_EOS.exe", 1, 1, 1, 0, 0, 0, 0, 0, 0, 8, 0),
        };
        Assert.True(DlssSwapService.IsGameRunning(game, gameDir, ["Easy Anti-Cheat"], readProcesses: () => (true, eacRows), queryImage: _ => null));
        Assert.False(DlssSwapService.IsGameRunning(game, gameDir, [], readProcesses: () => (true, eacRows), queryImage: _ => null));

        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [Path.GetFullPath(liveDll)] = "3.7.0.0" };
        var (_, pin, newDllPath) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", versions);
        var originalBytes = File.ReadAllBytes(liveDll);
        var checks = 0;
        var raceSvc = new DlssSwapService
        {
            CacheRootPath = _cacheDir,
            FileVersion = p => versions.TryGetValue(Path.GetFullPath(p), out var v) ? v : null,
            FileSignaturePublisher = _ => "NVIDIA Corporation",
            ReplacementVerifier = (path, name, _) => string.Equals(Path.GetFileName(path), name, StringComparison.OrdinalIgnoreCase),
            RunningCheck = (_, _) => ++checks >= 3,
            AntiCheatResolver = (g, w) => AntiCheatCheck.FromScan(g, w, [], _ => AntiCheatCheck.SteamWord.None),
            MetadataReader = _ => new LocalGameMetadata([], []),
            ReleaseCatalogOverride = [pin],
            SourceResolver = (wanted, _) => Task.FromResult<IReadOnlyDictionary<DlssSwapService.PinnedFile, string>>(
                wanted.ToDictionary(w => w, _ => newDllPath)),
        };
        var raceResult = await raceSvc.ApplyAllAsync(game, confirmBanRisk: false, TestContext.Current.CancellationToken);
        Assert.False(raceResult.Ok);
        Assert.Equal(DlssSwapService.GameRunningMessage, raceResult.Message);
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll));
    }

    [Fact]
    public async Task GameStartingBeforeTheRenameLeavesTheLiveDllAndItsMarkerUntouched()
    {
        var gameDir = Path.Combine(_root, "game-running-b7-rename");
        var liveDll = WritePe(Path.Combine(gameDir, "nvngx_dlss.dll"), 0x8664, "b7-rename-orig");
        var originalBytes = File.ReadAllBytes(liveDll);
        var written = new DateTime(2001, 2, 3, 4, 5, 6, DateTimeKind.Utc);
        File.SetLastWriteTimeUtc(liveDll, written);
        var game = new GameEntry
        {
            Id = "local:b7-rename",
            Title = "Protected Game",
            Store = StoreKind.Local,
            Installed = true,
            Path = gameDir,
            LaunchTarget = Path.Combine(gameDir, "ProtectedGame.exe"),
        };

        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [Path.GetFullPath(liveDll)] = "3.7.0.0" };
        var (_, pin, newDllPath) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", versions);
        var checks = 0;
        var svc = new DlssSwapService
        {
            CacheRootPath = _cacheDir,
            FileVersion = p => versions.TryGetValue(Path.GetFullPath(p), out var v) ? v : null,
            FileSignaturePublisher = _ => "NVIDIA Corporation",
            ReplacementVerifier = (path, name, _) => string.Equals(Path.GetFileName(path), name, StringComparison.OrdinalIgnoreCase),
            RunningCheck = (_, _) => ++checks >= 4,
            AntiCheatResolver = (g, w) => AntiCheatCheck.FromScan(g, w, [], _ => AntiCheatCheck.SteamWord.None),
            MetadataReader = _ => new LocalGameMetadata([], []),
            ReleaseCatalogOverride = [pin],
            SourceResolver = (wanted, _) => Task.FromResult<IReadOnlyDictionary<DlssSwapService.PinnedFile, string>>(
                wanted.ToDictionary(w => w, _ => newDllPath)),
        };

        var result = await svc.ApplyAllAsync(game, confirmBanRisk: false, TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal(DlssSwapService.GameRunningMessage, result.Message);
        Assert.Equal(4, checks);
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll));
        Assert.Equal(written, File.GetLastWriteTimeUtc(liveDll));
        Assert.False(File.Exists(liveDll + DlssSwapService.WrittenSuffix));
        Assert.Empty(Directory.GetFiles(gameDir, ".exo-tmp-*"));
        Assert.Empty(Directory.GetFiles(gameDir, ".exo-new-*"));
    }

    [Fact]
    public async Task UnreadableInstallStillOffersUpdateWithConfirmAndRestore()
    {
        var gameDir = Path.Combine(_root, "game-unreadable-walk");
        var liveDll = WritePe(Path.Combine(gameDir, "nvngx_dlss.dll"), 0x8664, "unreadable-orig");
        var originalBytes = File.ReadAllBytes(liveDll);
        var deep = gameDir;
        for (var level = 0; level <= AntiCheatCheck.MaxDepth + 2; level++) deep = Path.Combine(deep, "deep" + level);
        Directory.CreateDirectory(deep);
        var ct = TestContext.Current.CancellationToken;
        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [Path.GetFullPath(liveDll)] = "3.7.0.0" };
        var (svc, _, _) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", versions);
        var game = MakeGame("local:deep", "Deep Game", gameDir);

        var status = svc.GetStatus(game, refresh: true, ct);
        Assert.True(status.HasUpscalers);
        Assert.Equal("unknown", status.AntiCheat.AntiCheatClassWire);
        Assert.Equal("confirm", status.AntiCheat.Policy);
        Assert.True(status.AntiCheat.RequiresConfirm);
        Assert.Contains("could not determine", status.AntiCheat.ConfirmMessage);

        var refused = await svc.ApplyAllAsync(game, confirmBanRisk: false, ct);
        Assert.False(refused.Ok);
        Assert.Contains("could not determine", refused.Message);
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll));

        var applied = await svc.ApplyAllAsync(game, confirmBanRisk: true, ct);
        Assert.True(applied.Ok);
        Assert.Equal(1, applied.Updated);

        var updated = svc.GetStatus(game, refresh: true, ct);
        Assert.True(updated.HasUpscalers);
        Assert.True(updated.CanRestore);

        Assert.True(svc.RestoreGame(game, ct).Ok);
        Assert.Equal(originalBytes, File.ReadAllBytes(liveDll));
    }

    [Fact]
    public void AlwaysRunningAntiCheatServicesAndOutOfRootStoreLaunchersDoNotLockOutGames()
    {
        static List<ProcessRow> Rows(params string[] names) =>
            names.Select((n, i) => new ProcessRow(1000 + i, 4, n, 1, 1, 1, 0, 0, 0, 0, 0, 0, 8, 0)).ToList();

        var riotDir = Path.Combine(_root, "game-riot");
        Directory.CreateDirectory(riotDir);
        var riotGame = new GameEntry
        {
            Id = "riot:valorant",
            Title = "VALORANT",
            Store = StoreKind.Riot,
            Installed = true,
            Path = riotDir,
            LaunchTarget = @"C:\Riot Games\Riot Client\RiotClientServices.exe",
        };

        Assert.False(DlssSwapService.IsGameRunning(riotGame, riotDir, ["Riot Vanguard"],
            readProcesses: () => (true, Rows("vgc.exe", "vgtray.exe", "RiotClientServices.exe", "RiotClientUx.exe")),
            queryImage: _ => null));
        Assert.False(DlssSwapService.IsGameRunning(MakeGame("local:hoyo", "Genshin Impact", riotDir), riotDir, ["HoYoverse anti-cheat"],
            readProcesses: () => (true, Rows("HYP.exe", "HYPHelper.exe", "HYPWorker.exe")),
            queryImage: _ => null));
        Assert.False(DlssSwapService.IsGameRunning(MakeGame("local:pb", "PB Game", riotDir), riotDir, ["PunkBuster"],
            readProcesses: () => (true, Rows("PnkBstrA.exe")),
            queryImage: _ => null));
        Assert.False(DlssSwapService.IsGameRunning(MakeGame("local:faceit", "FACEIT Game", riotDir), riotDir, ["FACEIT"],
            readProcesses: () => (true, Rows("FACEITService.exe")),
            queryImage: _ => null));
        Assert.False(DlssSwapService.IsGameRunning(MakeGame("local:ace", "Wuthering Waves", riotDir), riotDir, ["Anti-Cheat Expert"],
            readProcesses: () => (true, Rows("SGuardSvc64.exe")),
            queryImage: _ => null));
        Assert.False(DlssSwapService.IsGameRunning(MakeGame("local:denuvo", "Denuvo Game", riotDir), riotDir, ["Denuvo Anti-Cheat"],
            readProcesses: () => (true, Rows("denuvo-anti-cheat-update-service.exe")),
            queryImage: _ => null));

        Assert.True(DlssSwapService.IsGameRunning(riotGame, riotDir, ["Riot Vanguard"],
            readProcesses: () => (true, Rows("vgc.exe", "VALORANT-Win64-Shipping.exe")),
            queryImage: _ => null));
        Assert.True(DlssSwapService.IsGameRunning(riotGame, riotDir, ["Riot Vanguard"],
            readProcesses: () => (true, Rows("League of Legends.exe")),
            queryImage: _ => null));
        Assert.True(DlssSwapService.IsGameRunning(MakeGame("local:be", "BE Game", riotDir), riotDir, ["BattlEye"],
            readProcesses: () => (true, Rows("BEService_x64.exe")),
            queryImage: _ => null));
        Assert.True(DlssSwapService.IsGameRunning(MakeGame("local:eac", "EAC Game", riotDir), riotDir, ["Easy Anti-Cheat"],
            readProcesses: () => (true, Rows("EasyAntiCheat_EOS.exe")),
            queryImage: _ => null));

        var steamGame = new GameEntry
        {
            Id = "steam:1091500",
            Title = "Cyberpunk 2077",
            Store = StoreKind.Steam,
            Installed = true,
            Path = riotDir,
            LaunchTarget = @"C:\Program Files (x86)\Steam\steam.exe",
        };
        Assert.False(DlssSwapService.IsGameRunning(steamGame, riotDir, [],
            readProcesses: () => (true, Rows("steam.exe", "EpicGamesLauncher.exe")),
            queryImage: _ => null));
    }

    [Fact]
    public void AntiCheatManualFolderVacCrossStoreAndWithoutAntiCheatLaunchRequireConfirm()
    {
        var cs2Dir = Path.Combine(_root, "manual-cs2");
        Directory.CreateDirectory(cs2Dir);
        File.WriteAllText(Path.Combine(cs2Dir, "cs2.exe"), "x");
        WritePe(Path.Combine(cs2Dir, "nvngx_dlss.dll"), 0x8664, "cs2-dlss");
        var cs2 = MakeGame("local:cs2-manual", "CS2", cs2Dir, StoreKind.Local);
        var svc = new DlssSwapService
        {
            CacheRootPath = _cacheDir,
            RunningCheck = (_, _) => false,
            AntiCheatResolver = (g, w) => AntiCheatCheck.FromScan(g, w, [], _ => AntiCheatCheck.SteamWord.None),
            MetadataReader = _ => new LocalGameMetadata([], []),
        };
        var cs2Status = svc.GetStatus(cs2, refresh: true, TestContext.Current.CancellationToken);
        Assert.Equal("confirm", cs2Status.AntiCheat.Policy);
        Assert.True(cs2Status.AntiCheat.RequiresConfirm);
        Assert.Contains("Valve Anti-Cheat", cs2Status.AntiCheat.ConfirmMessage);

        var r6Decision = DlssSwapService.EvaluateAntiCheat(
            MakeGame("ubisoft:r6", "Rainbow Six Siege", cs2Dir, StoreKind.Local),
            AntiCheatCheck.Answer.Clean,
            new LocalGameMetadata([], []),
            useDefaultMetadata: false);
        Assert.Equal("confirm", r6Decision.Policy);
        Assert.True(r6Decision.RequiresConfirm);

        var rocketLeagueSteam = DlssSwapService.EvaluateAntiCheat(
            MakeGame("steam:252950", "Rocket League", cs2Dir, StoreKind.Steam),
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.None, [], AntiCheatCheck.WithoutAntiCheatEvidence),
            new LocalGameMetadata([], []),
            useDefaultMetadata: false);
        Assert.Equal("confirm", rocketLeagueSteam.Policy);
        Assert.True(rocketLeagueSteam.RequiresConfirm);

        var marvelEpic = DlssSwapService.EvaluateAntiCheat(
            MakeGame("epic:575efd0b5dd54429b035ffc8fe2d36d0", "Marvel Rivals", cs2Dir, StoreKind.Epic),
            AntiCheatCheck.Answer.Clean,
            new LocalGameMetadata([], []),
            useDefaultMetadata: false);
        Assert.Equal("confirm", marvelEpic.Policy);
        Assert.True(marvelEpic.RequiresConfirm);

        var possiblyVac = DlssSwapService.EvaluateAntiCheat(
            MakeGame("steam:999999", "Unknown Steam Game", cs2Dir, StoreKind.Steam),
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.PossiblyVac, [AntiCheatCheck.PossiblyVacName], "steam"),
            new LocalGameMetadata([], []),
            useDefaultMetadata: false);
        Assert.Equal("confirm", possiblyVac.Policy);
        Assert.True(possiblyVac.RequiresConfirm);
        Assert.Contains("Valve Anti-Cheat", possiblyVac.ConfirmMessage);
    }

    [Fact]
    public void PermissionDeniedDistinguishedFromStoreLockedAndRawExceptionsSanitized()
    {
        var unauth = new UnauthorizedAccessException("C:\\Program Files\\Secret\\path denied");
        Assert.Equal(DlssSwapService.PermissionDeniedMessage, DlssSwapService.FailMessage(unauth, @"C:\Program Files\SomeGame\nvngx_dlss.dll"));
        Assert.Equal(DlssSwapService.StoreLockedMessage, DlssSwapService.FailMessage(unauth, @"C:\Program Files\WindowsApps\SomeGame\nvngx_dlss.dll"));
        Assert.Equal("Could not change this file.", DlssSwapService.FailMessage(new InvalidOperationException("internal secret stack detail")));

        var sharing = new IOException("The process cannot access the file because it is being used by another process.", unchecked((int)0x80070020));
        Assert.Equal("Could not change this file.", DlssSwapService.FailMessage(sharing, @"C:\Games\SomeGame\nvngx_dlss.dll"));
        Assert.Equal(DlssSwapService.GameRunningMessage, DlssSwapService.FailMessage(sharing, @"C:\Games\SomeGame\nvngx_dlss.dll", gameRunning: true));
    }

    [Fact]
    public async Task WebHostBridgeUpscalersValidatesGameIdAndEnforcesConfirmAndCancellation()
    {
        var gameDir = Path.Combine(_root, "bridge-rpc-test");
        var liveDll = WritePe(Path.Combine(gameDir, "nvngx_dlss.dll"), 0x8664, "rpc-orig");
        var origBytes = File.ReadAllBytes(liveDll);
        var versions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [Path.GetFullPath(liveDll)] = "3.7.0.0" };
        var (svc, _, _) = CreateFixtureService("nvngx_dlss.dll", "dlss-310.9.1", "DLSS 310.9.1", "310.9.1.0", "310.9.1", versions);
        var game = MakeGame("riot:valorant", "VALORANT", gameDir, StoreKind.Riot);
        var ct = TestContext.Current.CancellationToken;

        Assert.False(WebHostBridge.IsValidUpscalerGameId(@"..\..\Windows\System32\nvngx_dlss.dll"));
        Assert.False(WebHostBridge.IsValidUpscalerGameId("a/b"));
        Assert.False(WebHostBridge.IsValidUpscalerGameId(""));
        Assert.True(WebHostBridge.IsValidUpscalerGameId("riot:valorant"));

        Task<GameEntry?> Resolve(string? id) => Task.FromResult(id == game.Id ? game : null);

        using var badIdDoc = JsonDocument.Parse("""{"id":"../../etc/passwd"}""");
        var badIdJson = JsonSerializer.Serialize(await WebHostBridge.HandleUpscalersUpdateAsync(svc, Resolve, badIdDoc.RootElement, true, ct));
        Assert.Contains("Game not found", badIdJson);

        using var unconfirmedDoc = JsonDocument.Parse("""{"id":"riot:valorant","confirmBanRisk":false}""");
        var unconfirmedJson = JsonSerializer.Serialize(await WebHostBridge.HandleUpscalersUpdateAsync(svc, Resolve, unconfirmedDoc.RootElement, true, ct));
        Assert.Contains("\"ok\":false", unconfirmedJson);
        Assert.Equal(origBytes, File.ReadAllBytes(liveDll));

        using var confirmedDoc = JsonDocument.Parse("""{"id":"riot:valorant","confirmBanRisk":true}""");
        var confirmedJson = JsonSerializer.Serialize(await WebHostBridge.HandleUpscalersUpdateAsync(svc, Resolve, confirmedDoc.RootElement, true, ct));
        Assert.Contains("\"ok\":true", confirmedJson);

        using var cts = new CancellationTokenSource();
        cts.Cancel();
        using var restoreDoc = JsonDocument.Parse("""{"id":"riot:valorant"}""");
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() =>
            WebHostBridge.HandleUpscalersRestoreAsync(svc, Resolve, restoreDoc.RootElement, true, cts.Token));
    }

    private static byte[] BuildPe64WithExports(string[] exportNames)
    {
        var bytes = new byte[0x800];
        bytes[0] = (byte)'M';
        bytes[1] = (byte)'Z';
        BitConverter.GetBytes(0x80).CopyTo(bytes, 0x3C);

        const int pe = 0x80;
        bytes[pe] = (byte)'P';
        bytes[pe + 1] = (byte)'E';
        BitConverter.GetBytes((ushort)0x8664).CopyTo(bytes, pe + 4);
        BitConverter.GetBytes((ushort)1).CopyTo(bytes, pe + 6);
        BitConverter.GetBytes((ushort)240).CopyTo(bytes, pe + 20);

        const int opt = pe + 24;
        BitConverter.GetBytes((ushort)0x20b).CopyTo(bytes, opt);
        BitConverter.GetBytes((uint)0x1000).CopyTo(bytes, opt + 112);
        BitConverter.GetBytes((uint)0x200).CopyTo(bytes, opt + 116);

        const int sec = opt + 240;
        Encoding.ASCII.GetBytes(".edata").CopyTo(bytes, sec);
        BitConverter.GetBytes((uint)0x400).CopyTo(bytes, sec + 8);
        BitConverter.GetBytes((uint)0x1000).CopyTo(bytes, sec + 12);
        BitConverter.GetBytes((uint)0x400).CopyTo(bytes, sec + 16);
        BitConverter.GetBytes((uint)0x400).CopyTo(bytes, sec + 20);

        const int expOff = 0x400;
        BitConverter.GetBytes((uint)exportNames.Length).CopyTo(bytes, expOff + 24);
        BitConverter.GetBytes((uint)0x1040).CopyTo(bytes, expOff + 32);

        var strRva = 0x1040 + exportNames.Length * 4;
        for (var i = 0; i < exportNames.Length; i++)
        {
            BitConverter.GetBytes((uint)strRva).CopyTo(bytes, expOff + 0x40 + i * 4);
            var raw = Encoding.ASCII.GetBytes(exportNames[i]);
            var strOff = expOff + (strRva - 0x1000);
            raw.CopyTo(bytes, strOff);
            bytes[strOff + raw.Length] = 0;
            strRva += raw.Length + 1;
        }
        return bytes;
    }

    private static void CreateJunction(string link, string target)
    {
        using var p = Process.Start(new ProcessStartInfo("cmd.exe")
        {
            ArgumentList = { "/c", "mklink", "/J", link, target },
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        })!;
        p.WaitForExit();
        Assert.Equal(0, p.ExitCode);
    }

    private static void RemoveJunction(string link)
    {
        if (!Directory.Exists(link)) return;
        try { DeletionGate.DeleteDirectory(link, recursive: false); } catch { }
    }
}
