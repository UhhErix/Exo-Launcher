using System.Text;
using System.Text.RegularExpressions;
using ExoLauncher.Adapters;
using ExoLauncher.Helpers;
using ExoLauncher.Models;
using ExoLauncher.Services;
using ExoLauncher.Services.DiscordClient.Voice;

namespace ExoLauncher.Tests;

/// <summary>
/// A disposable host (EXO_LAUNCHER_DATA_DIR set, see <see cref="HostMode"/>) writes nothing outside its own data folder.
/// Each writer listed here checks <see cref="HostMode.IsDisposable"/> inside its own body, so the check runs before the
/// write and cannot be bypassed by a caller. The source test fails when a guard is removed; the behavioural tests call
/// the writers that are reachable without a window and show they return before writing.
/// </summary>
public sealed class DisposableHostGuardTests
{
    /// <summary>Each writer's file (under the repo) and a signature unique to its declaration.</summary>
    private static readonly (string File, string Signature)[] GuardedWriters =
    [
        ("ExoLauncher/Services/WebHostBridge.SteamOverlay.cs", "void SteamOverlaySoon()"),
        ("ExoLauncher/Services/WebHostBridge.SteamOverlay.cs", "Task<string?> OverlayPassAsync("),
        ("ExoLauncher/Services/WebHostBridge.SteamOverlay.cs", "Task ApplyPendingSteamSettingsAsync("),
        ("ExoLauncher/Services/WebHostBridge.SteamClient.cs", "void KeepSteamClientCurrent()"),
        ("ExoLauncher/Services/WebHostBridge.SteamClient.cs", "void JoinSteamBetaOnce("),
        ("ExoLauncher/Services/WebHostBridge.SteamClient.cs", "Task RestartSteamForClientAsync("),
        ("ExoLauncher/Services/WebHostBridge.SteamOffline.cs", "RestartSteamAsync(bool offline"),
        ("ExoLauncher/Services/WebHostBridge.SteamMode.cs", "void SteamOnlineAfterFamily("),
        ("ExoLauncher/Services/WebHostBridge.SteamMode.cs", "Task SteamBackOnlineAsync("),
        ("ExoLauncher/Services/WebHostBridge.Updates.cs", "Task<object> InstallUpdateAsync("),
        ("ExoLauncher/Services/AppUpdateService.cs", "Task<CheckResult> InstallAsync("),
        ("ExoLauncher/Adapters/EpicQuietSettings.cs", "void HandToExo(bool wanted)"),
        ("ExoLauncher/Adapters/EpicQuietSettings.cs", "void Off()"),
        ("ExoLauncher/Adapters/StoreQuietPass.cs", "(int Written, IReadOnlyList<string> NotTaken) Run(string root, bool wanted)"),
        ("ExoLauncher/Adapters/EpicQuietSettings.cs", "void ApplyIfHanded()"),
        ("ExoLauncher/Adapters/SteamLoginUsers.cs", "void ClearAutoLogin()"),
        ("ExoLauncher/Adapters/SteamLoginUsers.cs", "void RestoreAutoLogin("),
        ("ExoLauncher/Adapters/SteamLoginUsers.cs", "bool WriteRemove("),
        ("ExoLauncher/Adapters/SteamLoginUsers.cs", "bool WriteSwitch("),
        ("ExoLauncher/Adapters/SteamOverlayConfig.cs", "void WriteFile(string path, string text)"),
        ("ExoLauncher/Adapters/SteamClientUpdate.cs", "void JoinBeta(string root)"),
        ("ExoLauncher/Adapters/SteamAdapter.cs", "public async Task<InstallResult> InstallAsync("),
        ("ExoLauncher/Adapters/SteamAdapter.cs", "public async Task<InstallResult> UpdateAsync("),
        ("ExoLauncher/Adapters/SteamLoginUsers.Offline.cs", "string? WriteOffline("),
        ("ExoLauncher/Adapters/SteamLoginUsers.Offline.cs", "bool WriteOnline("),
        ("ExoLauncher/Adapters/SteamOfflineOwed.cs", "static bool ResolvedAtStart("),
        ("ExoLauncher/Adapters/SteamOfflineOwed.cs", "static bool PutBackWhenSteamClosed("),
        ("ExoLauncher/Services/AppUpdateService.cs", "void CleanupUpdateArtifacts()"),
        ("ExoLauncher/Adapters/AmazonAdapter.cs", "Task<AuthResult> AuthenticateAsync("),
        ("ExoLauncher/Services/ExoLinks.cs", "internal static void Register()"),
        ("ExoLauncher/Services/WindowsRegistry.cs", "public void Set(string key, string name, RegValue value)"),
        ("ExoLauncher/Services/WindowsRegistry.cs", "public void Delete(string key, string name)"),
        ("ExoLauncher/Services/WindowsRegistry.cs", "public void WriteTree(string key, RegTree tree)"),
        ("ExoLauncher/Services/WindowsRegistry.cs", "public void DeleteTree(string key)"),
        ("ExoLauncher/Services/InstalledAppsEntry.cs", "internal static void Refresh(string version)"),
        ("ExoLauncher/Helpers/StartupApps.cs", "internal static bool Set("),
        ("ExoLauncher/Helpers/StartupApps.cs", "internal static IReadOnlyList<string> HandOff(RegistryKey? run,"),
        ("ExoLauncher/Helpers/StartupApps.cs", "internal static IReadOnlyList<string> GiveBack(IReadOnlySet<string> handed)"),
        ("ExoLauncher/Helpers/StartupApps.cs", "internal static IReadOnlyList<string> HandOff(IReadOnlySet<string> handed)"),
        ("ExoLauncher/Services/HeadlessCaptureService.cs", "internal async Task<object> SaveImageAsync(string? id, string? base64)"),
        ("ExoLauncher/Services/HeadlessCaptureService.cs", "private async Task ConfigureAsync(bool retry = false)"),
        ("ExoLauncher/Adapters/RiotAccounts.cs", "internal static bool Restore(string dataDir, string storeDir, string key)"),
        ("ExoLauncher/Adapters/RiotAccounts.cs", "internal static void ClearLive(string dataDir)"),
        ("ExoLauncher/Services/LaunchOrchestrator.cs", "public void FollowSteamTransfers(IEnumerable<GameEntry> games)"),
    ];

    public static IEnumerable<object[]> GuardedWriterCases() =>
        GuardedWriters.Select(writer => new object[] { writer.File, writer.Signature });

    [Theory]
    [MemberData(nameof(GuardedWriterCases))]
    public void Each_guarded_writer_checks_the_disposable_host_in_its_own_body(string file, string signature)
    {
        var text = File.ReadAllText(Repo.PathOf(file.Split('/')));
        var start = text.IndexOf(signature, StringComparison.Ordinal);
        Assert.True(start >= 0, $"{signature} is not in {file}");
        Assert.Contains("HostMode.IsDisposable", CodeOf(BodyOf(text, start)));
    }

    /// <summary>
    /// The member's own body: from the declaration to the brace that closes its first `{` (or, for `=>`, to its
    /// semicolon), so a guard in the next member or later in the file does not count.
    /// </summary>
    private static string BodyOf(string text, int start)
    {
        var code = CodeOf(text);
        var open = code.IndexOfAny(['{', '='], start);
        while (open >= 0 && code[open] == '=' && (open + 1 >= code.Length || code[open + 1] != '>')) open = code.IndexOfAny(['{', '='], open + 1);
        Assert.True(open >= 0, "no body after the signature");
        var depth = 0;
        for (var i = open; i < code.Length; i++)
        {
            var c = code[i];
            if (c is '{' or '(' or '[') depth++;
            else if (c is '}' or ')' or ']')
            {
                if (--depth == 0 && code[open] == '{') return code[start..(i + 1)];
            }
            else if (c == ';' && depth == 0 && code[open] == '=') return code[start..(i + 1)];
        }
        return code[start..];
    }

    /// <summary>The text with comments and string literals blanked (same length), so a guard named only in a
    /// comment or a log line does not count.</summary>
    private static string CodeOf(string text) =>
        Regex.Replace(text, @"//[^\n]*|/\*[\s\S]*?\*/|'(?:[^'\\\n]|\\.)'|""""""[\s\S]*?""""""|@""(?:[^""]|"""")*""|""(?:[^""\\\n]|\\.)*""",
            m => new string(m.Value.Select(c => c == '\n' ? '\n' : ' ').ToArray()));

    [Fact]
    public void The_body_reader_does_not_count_a_comment_or_the_next_member()
    {
        const string text = "    void A()\n    {\n        // HostMode.IsDisposable\n        Write();\n    }\n\n    void B()\n    {\n        if (HostMode.IsDisposable) return;\n    }\n";
        Assert.DoesNotContain("HostMode.IsDisposable", CodeOf(BodyOf(text, text.IndexOf("void A()", StringComparison.Ordinal))));
        Assert.Contains("HostMode.IsDisposable", CodeOf(BodyOf(text, text.IndexOf("void B()", StringComparison.Ordinal))));
        const string arrow = "    int C() => Log(\"HostMode.IsDisposable\");\n    int D() => HostMode.IsDisposable ? 0 : 1;\n";
        Assert.DoesNotContain("HostMode.IsDisposable", CodeOf(BodyOf(arrow, 0)));
    }

    [Fact]
    public async Task A_disposable_host_installs_no_update()
    {
        // The test run is not a disposable host; ForceForTest makes this one.
        using var forced = HostMode.ForceForTest(true);
        Assert.True(HostMode.IsDisposable);
        var result = await new AppUpdateService().InstallAsync("0.0.1", null, TestContext.Current.CancellationToken);
        Assert.False(result.Installed);
        Assert.Equal(HostMode.Refusal, result.Message);
    }

    [Fact]
    public async Task A_disposable_host_starts_no_Steam_install_or_update()
    {
        // Both jobs start a Steam helper that writes to the installed app's log, so a disposable host refuses them first.
        using var forced = HostMode.ForceForTest(true);
        Assert.True(HostMode.IsDisposable);
        var game = new GameEntry { Id = "steam:730", Title = "Counter-Strike 2", Store = StoreKind.Steam, Installed = false, LaunchTarget = "730" };
        var adapter = new SteamAdapter();

        var install = await adapter.InstallAsync(game, null, null, TestContext.Current.CancellationToken);
        var update = await adapter.UpdateAsync(game, null, TestContext.Current.CancellationToken);

        Assert.False(install.Ok);
        Assert.Equal(HostMode.Refusal, install.Message);
        Assert.False(update.Ok);
        Assert.Equal(HostMode.Refusal, update.Message);
    }

    [Fact]
    public void A_disposable_host_leaves_a_localconfig_file_byte_identical()
    {
        // The one writer of localconfig.vdf (the overlay, Steam Input and the quiet settings all come through it).
        using var forced = HostMode.ForceForTest(true);
        Assert.True(HostMode.IsDisposable);
        var folder = Path.Combine(TestDataDirectory.Root, "localconfig-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(folder);
        try
        {
            var path = Path.Combine(folder, "localconfig.vdf");
            var before = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false).GetBytes(
                "\"UserLocalConfigStore\"\n{\n\t\"apps\"\n\t{\n\t\t\"730\"\n\t\t{\n\t\t\t\"OverlayAppEnable\"\t\t\"1\"\n\t\t}\n\t}\n}\n");
            File.WriteAllBytes(path, before);

            SteamOverlayConfig.WriteFile(path, "\"UserLocalConfigStore\"\n{\n}\n");

            Assert.Equal(before, File.ReadAllBytes(path));
            Assert.False(File.Exists(path + ".exo-tmp"));
        }
        finally { DeletionGate.DeleteDirectory(folder, recursive: true); }
    }


    [Fact]
    public void A_disposable_host_changes_no_startup_entry()
    {
        using var forced = HostMode.ForceForTest(true);
        Assert.True(HostMode.IsDisposable);
        Assert.Empty(StartupApps.GiveBack(new HashSet<string> { "x" }));
    }


    [Fact]
    public void A_disposable_host_writes_no_game_folder_file()
    {
        using var forced = HostMode.ForceForTest(true);
        Assert.True(HostMode.IsDisposable);
        Assert.False(RiotAccounts.Restore("C:\\Exo\\no-riot-live", "C:\\Exo\\no-riot-store", "key"));
    }

}
