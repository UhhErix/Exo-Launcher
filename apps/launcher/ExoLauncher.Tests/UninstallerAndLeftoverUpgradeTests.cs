using System.Diagnostics;
using System.Text;
using ExoLauncher.Helpers;
using ExoLauncher.Services;
using Microsoft.Win32;

namespace ExoLauncher.Tests;

public sealed class UninstallerAndLeftoverUpgradeTests : IDisposable
{
    private readonly string _root = Path.Combine(Path.GetTempPath(), "exo-uninst-upg-" + Guid.NewGuid().ToString("N"));
    private readonly string _testKey = @"Software\ExoLauncherTests\" + Guid.NewGuid().ToString("N");
    private readonly List<string> _junctions = [];
    private string Hkcu => _testKey + @"\HKCU";
    private string Hklm => _testKey + @"\HKLM";

    private Dictionary<string, string> Places => new(StringComparer.OrdinalIgnoreCase)
    {
        ["LocalAppData"] = Path.Combine(_root, "Local"),
        ["LocalLow"] = Path.Combine(_root, "LocalLow"),
        ["AppData"] = Path.Combine(_root, "Roaming"),
        ["Desktop"] = Path.Combine(_root, "Desktop"),
        ["CommonDesktop"] = Path.Combine(_root, "PublicDesktop"),
        ["CommonPrograms"] = Path.Combine(_root, "CommonPrograms"),
        ["ProgramFiles"] = Path.Combine(_root, "Program Files"),
        ["ProgramFilesX86"] = Path.Combine(_root, "Program Files (x86)"),
        ["ProgramData"] = Path.Combine(_root, "ProgramData"),
        ["Temp"] = Path.Combine(_root, "Temp"),
    };

    public UninstallerAndLeftoverUpgradeTests()
    {
        Directory.CreateDirectory(_root);
        foreach (var place in Places.Values) Directory.CreateDirectory(place);
        Directory.CreateDirectory(Path.Combine(_root, "Outside"));
    }

    private string Place(string place, string rest) => Path.Combine(Places[place], rest);

    private string WriteFile(string place, string rest, string content = "data")
    {
        var path = Place(place, rest);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllText(path, content);
        return path;
    }

    private RegistryKey Key(string hive, string path) =>
        Registry.CurrentUser.CreateSubKey((hive == "HKLM" ? Hklm : Hkcu) + '\\' + path);

    private LeftoverScan Scan() => new(Places, Hkcu, Hklm) { Running = () => [], DriveThere = _ => true };

    private string WriteLink(string place, string relativeName, string target)
    {
        var path = Place(place, relativeName);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        var local = Encoding.ASCII.GetBytes(target + '\0');
        const int Header = 0x1C;
        var size = Header + local.Length + 1;
        var bytes = new byte[0x4C + size];
        BitConverter.TryWriteBytes(bytes.AsSpan(0), 0x4Cu);
        BitConverter.TryWriteBytes(bytes.AsSpan(0x14), 0x2u);
        var at = bytes.AsSpan(0x4C);
        BitConverter.TryWriteBytes(at, (uint)size);
        BitConverter.TryWriteBytes(at[4..], (uint)Header);
        BitConverter.TryWriteBytes(at[8..], 1u);
        BitConverter.TryWriteBytes(at[0x10..], (uint)Header);
        BitConverter.TryWriteBytes(at[0x18..], (uint)(Header + local.Length));
        local.CopyTo(at[Header..]);
        File.WriteAllBytes(path, bytes);
        return path;
    }

    private string WriteWorkingDirLink(string place, string relativeName, string workingDir)
    {
        var path = Place(place, relativeName);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        var chars = Encoding.Unicode.GetBytes(workingDir);
        var bytes = new byte[0x4C + 2 + chars.Length];
        BitConverter.TryWriteBytes(bytes.AsSpan(0), 0x4Cu);
        BitConverter.TryWriteBytes(bytes.AsSpan(0x14), 0x90u);
        BitConverter.TryWriteBytes(bytes.AsSpan(0x4C), (ushort)workingDir.Length);
        chars.CopyTo(bytes, 0x4E);
        File.WriteAllBytes(path, bytes);
        return path;
    }

    private bool MakeJunction(string linkPath, string targetPath)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(linkPath)!);
        _junctions.Add(linkPath);
        using var proc = Process.Start(new ProcessStartInfo("cmd", $"/c mklink /J \"{linkPath}\" \"{targetPath}\"")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
        });
        proc?.WaitForExit();
        return Directory.Exists(linkPath) && new DirectoryInfo(linkPath).LinkTarget is not null;
    }

    [Fact]
    public void DeduplicateMergesRichestMetadataAcrossViewsAndSameInstallLocation()
    {
        var loc = Place("ProgramFiles", "Acme Paint");
        var sparse = new InstalledProgram("HKLM:AcmePaint", "Acme Paint", null, null, null, null, loc, null, false, true, null, null, null, true, null, null, @"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\AcmePaint");
        var rich = new InstalledProgram("HKCU32:AcmePaint", "Acme Paint 2.0", "Acme Software", "2.0.0", "2026-10-01", 20480, loc, @"C:\icon.ico", false, false, "\"C:\\Program Files\\Acme Paint\\unins000.exe\"", "{11111111-2222-3333-4444-555555555555}", null, true, null, null, @"HKCU\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\AcmePaint", "\"C:\\Program Files\\Acme Paint\\unins000.exe\" /VERYSILENT", true);
        var exactDup = sparse with { Id = "HKLM32:AcmePaint", Name = "Acme Paint 2.0", Version = "2.0.0", Bytes = 40960 };

        var list = InstalledPrograms.Deduplicate([sparse, exactDup, rich]);
        var merged = Assert.Single(list);
        Assert.Equal("Acme Software", merged.Publisher);
        Assert.Equal("2.0.0", merged.Version);
        Assert.Equal(40960, merged.Bytes);
        Assert.Equal(loc, merged.Location);
        Assert.Equal(rich.Quiet, merged.Quiet);
        Assert.Equal(rich.ProductCode, merged.ProductCode);
        Assert.True(merged.Bundle);
    }

    [Fact]
    public void EstimatedSizeAndFolderSizingHandleLargeValuesAndSkipJunctionsAndSteamApps()
    {
        Assert.Equal(1024L * 500, InstalledPrograms.ParseEstimatedSize(500));
        Assert.Equal(1024L * 1024, InstalledPrograms.ParseEstimatedSize("1024"));
        Assert.Null(InstalledPrograms.ParseEstimatedSize(0));
        Assert.Null(InstalledPrograms.ParseEstimatedSize("invalid"));

        var appDir = Place("ProgramFiles", "SizedApp");
        WriteFile("ProgramFiles", @"SizedApp\app.exe", new string('a', 100));
        WriteFile("ProgramFiles", @"SizedApp\steamapps\biggame.pak", new string('b', 5000));
        var outsideDir = Path.Combine(_root, "Outside", "LinkedOutside");
        Directory.CreateDirectory(outsideDir);
        File.WriteAllText(Path.Combine(outsideDir, "huge.bin"), new string('c', 9000));
        Assert.SkipUnless(MakeJunction(Path.Combine(appDir, "linked"), outsideDir), "Windows did not create a junction");

        Assert.Equal(100, InstalledPrograms.MeasureFolderSize(appDir, TestContext.Current.CancellationToken));
    }

    [Fact]
    public void QuietUninstallExtractsMsiGuidFromCommandAndDetectsUtf16Markers()
    {
        const string guid = "{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}";
        var entry = new QuietUninstall.Entry("CustomKeyName", $"MsiExec.exe /I {guid}", null, null, false);
        Assert.Equal(guid, QuietUninstall.ExtractMsiProductCode(entry.Uninstall));
        var quiet = QuietUninstall.Command(entry, _ => QuietUninstall.Kind.Unknown);
        Assert.Equal($"MsiExec.exe /X{guid} /passive /norestart", quiet);

        Assert.Equal(QuietUninstall.Kind.Inno, QuietUninstall.Marker(Encoding.Unicode.GetBytes("prefix Inno Setup suffix")));
        Assert.Equal(QuietUninstall.Kind.Nsis, QuietUninstall.Marker(Encoding.Unicode.GetBytes("prefix Nullsoft suffix")));
    }

    [Fact]
    public void PreUninstallSnapshotCatchesResidualsBrokenShortcutsOrphanRunAndLocalLowAfterKeyWiped()
    {
        var home = Place("ProgramFiles", "Acme Paint");
        var exe = WriteFile("ProgramFiles", @"Acme Paint\bin\acmepaint.exe", "exe");
        var residual = WriteFile("ProgramFiles", @"Acme Paint\residual.dat", "left");
        var desktopLink = WriteLink("Desktop", "Acme Paint.lnk", exe);
        var startMenuLink = WriteWorkingDirLink("AppData", @"Microsoft\Windows\Start Menu\Programs\Acme Paint\Acme.lnk", home);
        var localDirFile = WriteFile("LocalAppData", @"Acme Paint\cache.bin", "cache");
        var roamingPubFile = WriteFile("AppData", @"Acme Software\Acme Paint\prefs.dat", "prefs");
        var localLowPubFile = WriteFile("LocalLow", @"Acme Software\Acme Paint\shader.dat", "low");
        var progDataFile = WriteFile("ProgramData", @"Acme Paint\shared.dat", "pd");

        using (var uninstKey = Key("HKCU", @"Software\Microsoft\Windows\CurrentVersion\Uninstall\AcmePaint"))
            uninstKey.SetValue("DisplayName", "Acme Paint");
        using (var runKey = Key("HKCU", @"Software\Microsoft\Windows\CurrentVersion\Run"))
        {
            runKey.SetValue("AcmePaintTray", $"\"{exe}\" --tray");
            runKey.SetValue("WindowsScript", $"\"C:\\Windows\\System32\\cmd.exe\" /c echo \"{home}\"");
        }

        var program = new InstalledProgram(
            "HKCU:AcmePaint", "Acme Paint 2.1", "Acme Software", "2.1", null, null, home, null,
            Store: false, Machine: false, Uninstall: $"\"{home}\\unins000.exe\"", ProductCode: null,
            PackageFullName: null, Removable: true, Care: null, Replaces: null,
            Key: @"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\AcmePaint");

        var preScan = Scan();
        var snapshot = PreUninstallSnapshot.Capture(program, [program], [], preScan);
        Assert.Contains("acmepaint.exe", snapshot.Executables, StringComparer.OrdinalIgnoreCase);
        Assert.Contains(desktopLink, snapshot.SnapshotShortcuts, StringComparer.OrdinalIgnoreCase);
        Assert.Contains(startMenuLink, snapshot.SnapshotShortcuts, StringComparer.OrdinalIgnoreCase);
        Assert.Contains(snapshot.SnapshotRunEntries, r => r.ValueName == "AcmePaintTray");
        Assert.DoesNotContain(snapshot.SnapshotRunEntries, r => r.ValueName == "WindowsScript");
        Assert.Contains(Path.GetDirectoryName(localLowPubFile)!, snapshot.SnapshotDataDirs, StringComparer.OrdinalIgnoreCase);

        DeletionGate.DeleteFile(exe);
        Registry.CurrentUser.DeleteSubKeyTree(Hkcu + @"\Software\Microsoft\Windows\CurrentVersion\Uninstall\AcmePaint", false);

        var postScan = Scan();
        var found = postScan.Find(snapshot.ToTrail(), deep: true);

        Assert.Contains(found, item => item.Path.Equals(home, StringComparison.OrdinalIgnoreCase) && item.Sure == Certainty.Certain && item.Selected);
        Assert.Contains(found, item => item.Path.Equals(desktopLink, StringComparison.OrdinalIgnoreCase) && item.Sure == Certainty.Certain && item.Selected);
        Assert.Contains(found, item => item.Path.Equals(startMenuLink, StringComparison.OrdinalIgnoreCase) && item.Sure == Certainty.Certain && item.Selected);
        Assert.Contains(found, item => item.IsKey && item.Value == "AcmePaintTray" && item.Sure == Certainty.Certain && item.Selected);
        Assert.DoesNotContain(found, item => item.Value == "WindowsScript");
        Assert.Contains(found, item => item.Path.Equals(Path.GetDirectoryName(roamingPubFile), StringComparison.OrdinalIgnoreCase) && item.Sure == Certainty.Certain);
        Assert.Contains(found, item => item.Path.Equals(Path.GetDirectoryName(localLowPubFile), StringComparison.OrdinalIgnoreCase) && item.Sure == Certainty.Certain);
        Assert.Contains(found, item => item.Path.Equals(Path.GetDirectoryName(localDirFile), StringComparison.OrdinalIgnoreCase) && item.Sure == Certainty.Likely && !item.Selected);
        Assert.Contains(found, item => item.Path.Equals(Path.GetDirectoryName(progDataFile), StringComparison.OrdinalIgnoreCase) && item.Sure == Certainty.Likely && !item.Selected);

        Assert.True(postScan.Delete(found.Single(item => item.Path.Equals(home, StringComparison.OrdinalIgnoreCase))));
        Assert.False(File.Exists(residual));
        Assert.True(postScan.Delete(found.Single(item => item.Path.Equals(desktopLink, StringComparison.OrdinalIgnoreCase))));
        Assert.False(File.Exists(desktopLink));
        Assert.True(postScan.Delete(found.Single(item => item.Value == "AcmePaintTray" && item.Path.EndsWith(@"\Run", StringComparison.OrdinalIgnoreCase))));
        using var verifyRun = Registry.CurrentUser.OpenSubKey(Hkcu + @"\Software\Microsoft\Windows\CurrentVersion\Run");
        Assert.Null(verifyRun?.GetValue("AcmePaintTray"));
        Assert.NotNull(verifyRun?.GetValue("WindowsScript"));
    }

    [Fact]
    public void SafetyDenylistAndSiblingAppProtectionPreventFalsePositives()
    {
        foreach (var protectedToken in new[] { "Microsoft", "Windows", "NVIDIA", "AMD", "Intel", "Google", "Steam", "Epic", "Common", "Riot", "Ubisoft" })
        {
            Assert.True(LeftoverScan.IsGenericOrProtectedName(protectedToken), protectedToken);
            WriteFile("LocalAppData", $@"{protectedToken}\important.dat", "keep");
        }

        var denylistFound = Scan().Find(new Trail("Epic")
        {
            Names = ["Microsoft", "Windows", "NVIDIA", "AMD", "Intel", "Google", "Steam", "Epic", "Common"],
        }, deep: false);
        Assert.Empty(denylistFound);

        var paintV2Home = Place("ProgramFiles", @"Acme Software\Acme Paint 2");
        var paintV3Home = Place("ProgramFiles", @"Acme Software\Acme Paint 3");
        var studioHome = Place("ProgramFiles", @"Acme Software\Acme Studio");
        WriteFile("ProgramFiles", @"Acme Software\Acme Paint 2\paint2.exe", "v2");
        WriteFile("ProgramFiles", @"Acme Software\Acme Paint 3\paint3.exe", "v3");
        WriteFile("ProgramFiles", @"Acme Software\Acme Studio\studio.exe", "studio");
        WriteFile("AppData", @"Acme Software\Acme Studio\studio.dat", "keep-sibling");
        WriteFile("AppData", @"Acme Software\Acme Paint\shared-v2-v3.dat", "keep-shared-bare");
        WriteFile("LocalAppData", @"Acme Paint\shared-local.dat", "keep-shared-local");

        using (var runKey = Key("HKCU", @"Software\Microsoft\Windows\CurrentVersion\Run"))
            runKey.SetValue("AcmeStudioTray", $"\"{studioHome}\\studio.exe\"");

        var paintV2 = new InstalledProgram("HKLM:Paint2", "Acme Paint 2.0", "Acme Software", "2.0", null, null, paintV2Home, null, false, true, null, null, null, true, null, null, null);
        var paintV3 = new InstalledProgram("HKLM:Paint3", "Acme Paint 3.0", "Acme Software", "3.0", null, null, paintV3Home, null, false, true, null, null, null, true, null, null, null);
        var studio = new InstalledProgram("HKLM:Studio", "Acme Studio 1.0", "Acme Software", "1.0", null, null, studioHome, null, false, true, null, null, null, true, null, null, null);

        var snapshot = PreUninstallSnapshot.Capture(paintV2, [paintV2, paintV3, studio], [], Scan());
        var found = Scan().Find(snapshot.ToTrail(), deep: true);

        Assert.Contains(found, item => item.Path.Equals(paintV2Home, StringComparison.OrdinalIgnoreCase) && item.Selected);
        Assert.DoesNotContain(found, item => item.Path.Equals(Place("AppData", "Acme Software"), StringComparison.OrdinalIgnoreCase));
        Assert.DoesNotContain(found, item => item.Path.Equals(Place("AppData", @"Acme Software\Acme Studio"), StringComparison.OrdinalIgnoreCase));
        Assert.DoesNotContain(found, item => item.Path.Equals(Place("AppData", @"Acme Software\Acme Paint"), StringComparison.OrdinalIgnoreCase));
        Assert.DoesNotContain(found, item => item.Path.Equals(Place("LocalAppData", "Acme Paint"), StringComparison.OrdinalIgnoreCase));
        Assert.DoesNotContain(found, item => item.Value == "AcmeStudioTray");
    }

    [Fact]
    public void FindDeadDetectsOrphanedRunEntriesAndKeepsLiveOrProtectedOnes()
    {
        var missingExe = Place("ProgramFiles", @"RemovedApp\removed.exe");
        var liveExe = WriteFile("ProgramFiles", @"AliveApp\alive.exe", "alive");
        var keptMissing = Place("ProgramFiles", @"KeptApp\missing.exe");

        using (var runKey = Key("HKCU", @"Software\Microsoft\Windows\CurrentVersion\Run"))
        {
            runKey.SetValue("DeadRun", $"\"{missingExe}\" --bg");
            runKey.SetValue("LiveRun", $"\"{liveExe}\" --bg");
            runKey.SetValue("KeptRun", $"\"{keptMissing}\"");
        }

        var dead = Scan().FindDead([Place("ProgramFiles", "KeptApp")]);
        Assert.Contains(dead, item => item.IsKey && item.Value == "DeadRun" && item.Selected);
        Assert.DoesNotContain(dead, item => item.Value == "LiveRun");
        Assert.DoesNotContain(dead, item => item.Value == "KeptRun");
    }

    [Fact]
    public void DeduplicateMergesSameMsiProductCodeAcrossHivesAndRejectsCorruptSizeAndSharedLocations()
    {
        const string productCode = "{22222222-3333-4444-5555-666666666666}";
        var hklm = new InstalledProgram("HKLM:MsiApp", "Acme MSI", "Acme", "1.4.0", "2026-11-01", 8192, null, null, false, true, $"MsiExec.exe /X{productCode}", productCode, null, true, null, null, $@"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\{productCode}");
        var hkcu = new InstalledProgram("HKCU:MsiApp", "Acme MSI (User)", null, null, null, 16384, Place("ProgramFiles", "Acme MSI"), null, false, false, null, productCode.ToLowerInvariant(), null, true, null, null, $@"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{productCode}");

        var list = InstalledPrograms.Deduplicate([hklm, hkcu]);
        var merged = Assert.Single(list);
        Assert.Equal("Acme", merged.Publisher);
        Assert.Equal("1.4.0", merged.Version);
        Assert.Equal(16384, merged.Bytes);
        Assert.Equal(Place("ProgramFiles", "Acme MSI"), merged.Location);

        Assert.Null(InstalledPrograms.ParseEstimatedSize(-1));
        Assert.Null(InstalledPrograms.ParseEstimatedSize(uint.MaxValue.ToString(System.Globalization.CultureInfo.InvariantCulture)));
        Assert.False(InstalledPrograms.Own(Path.GetTempPath()));
        Assert.False(InstalledPrograms.Own(Path.Combine(Path.GetTempPath(), "TempInstallDir")));
        Assert.False(InstalledPrograms.Own(Environment.GetFolderPath(Environment.SpecialFolder.Windows)));
        Assert.False(InstalledPrograms.Own(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles)));
    }

    [Fact]
    public void LeftoverScanHandlesWow6432RunStartupApprovedStoreSnapshotAndMalformedShortcuts()
    {
        var home = Place("ProgramFilesX86", "Acme Legacy");
        var exe = WriteFile("ProgramFilesX86", @"Acme Legacy\legacy32.exe", "bin");
        using (var run32 = Key("HKLM", @"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"))
            run32.SetValue("AcmeLegacy32", $"\"{exe}\" --silent");
        using (var approved32 = Key("HKLM", @"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32"))
            approved32.SetValue("AcmeLegacy32", new byte[] { 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 });

        var program = new InstalledProgram(
            "HKLM32:AcmeLegacy", "Acme Legacy", "Acme Software", "1.0", null, null, home, null,
            Store: false, Machine: true, Uninstall: $"\"{home}\\unins000.exe\"", ProductCode: null,
            PackageFullName: null, Removable: true, Care: null, Replaces: null,
            Key: @"HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\AcmeLegacy");

        var snapshot = PreUninstallSnapshot.Capture(program, [program], [], Scan());
        var found = Scan().Find(snapshot.ToTrail(), deep: true);
        Assert.Contains(found, item => item.IsKey && item.Path.Equals(@"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", StringComparison.OrdinalIgnoreCase) && item.Value == "AcmeLegacy32" && item.Selected);
        Assert.Contains(found, item => item.IsKey && item.Path.Equals(@"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32", StringComparison.OrdinalIgnoreCase) && item.Value == "AcmeLegacy32" && item.Selected);

        var family = "AcmeCorp.PaintApp_1234567890abc";
        var storePkgFile = WriteFile("LocalAppData", $@"Packages\{family}\LocalState\data.bin", "store-data");
        var storeApp = new InstalledProgram(
            "store:" + family, "Acme Store Paint", "AcmeCorp", "2.0.0.0", null, null, null, null,
            Store: true, Machine: false, Uninstall: null, ProductCode: null, PackageFullName: family + "_2.0_x64",
            Removable: true, Care: null, Replaces: null, Key: null);
        var storeSnapshot = PreUninstallSnapshot.Capture(storeApp, [storeApp], [], Scan());
        Assert.Equal(family + "_", storeSnapshot.StoreFamilyPrefix);
        var storeFound = Scan().Find(storeSnapshot.ToTrail(), deep: false);
        Assert.Contains(storeFound, item => item.Path.Equals(Path.Combine(Places["LocalAppData"], "Packages", family), StringComparison.OrdinalIgnoreCase) && item.Selected);
        Assert.True(File.Exists(storePkgFile));

        var corruptLnk = Place("Desktop", "Corrupt.lnk");
        var badBytes = new byte[0x60];
        BitConverter.TryWriteBytes(badBytes.AsSpan(0), 0x4Cu);
        BitConverter.TryWriteBytes(badBytes.AsSpan(0x14), 0x9Fu);
        BitConverter.TryWriteBytes(badBytes.AsSpan(0x4C), (ushort)5000);
        File.WriteAllBytes(corruptLnk, badBytes);
        Assert.Null(LeftoverScan.ShortcutTarget(corruptLnk));
        Assert.Null(LeftoverScan.ShortcutWorkingDir(corruptLnk));
    }

    [Fact]
    public void LeftoverScanRefusesNtfsJunctionEscapeAndDoesNotTraverseIntoOutsideTarget()
    {
        var outsideDir = Path.Combine(_root, "Outside", "Important");
        Directory.CreateDirectory(outsideDir);
        var outsideFile = Path.Combine(outsideDir, "keep.txt");
        File.WriteAllText(outsideFile, "untouched");

        var linkedLeftover = Place("LocalAppData", "Acme Linked");
        Assert.SkipUnless(MakeJunction(linkedLeftover, outsideDir), "Windows did not create a junction");

        var scan = Scan();
        var item = new Leftover(linkedLeftover, false, null, false, As: LeftoverKind.Folder);
        Assert.Equal(LeftoverScan.Linked, scan.Recheck(item));
        Assert.False(scan.Delete(item));
        Assert.False(scan.GoneOrEmpty(linkedLeftover));
        Assert.True(File.Exists(outsideFile));
    }

    public void Dispose()
    {
        foreach (var link in _junctions)
        {
            if (!Directory.Exists(link)) continue;
            using var rmdir = Process.Start(new ProcessStartInfo("cmd", $"/c rmdir \"{link}\"")
            {
                UseShellExecute = false,
                CreateNoWindow = true,
            });
            rmdir?.WaitForExit();
        }
        if (Directory.Exists(_root))
            DeletionGate.DeleteDirectory(_root, recursive: true);
        Registry.CurrentUser.DeleteSubKeyTree(_testKey, false);
    }
}
