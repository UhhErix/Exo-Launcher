using ExoLauncher.Models;
using ExoLauncher.Services;
using Microsoft.Win32;
using Microsoft.Win32.SafeHandles;
using System.ComponentModel;
using System.Runtime.InteropServices;

namespace ExoLauncher.Tests;

/// <summary>
/// Open Exo when Windows starts. Ways it could fail: it is on before the player turns it on, the Run value names a path
/// Windows splits at its spaces, a startup turned off in Task Manager stays off after the switch is turned on, or a moved
/// install leaves a stale path. Runs against a private file-backed hive.
/// </summary>
public sealed class StartWithWindowsTests : IDisposable
{
    private const string Exe = @"C:\Users\A B\AppData\Local\ExoLauncher\app\ExoLauncher.exe";
    private readonly string _fixture = Path.Combine(Path.GetTempPath(), "exo-startup-registry-" + Guid.NewGuid().ToString("N"));
    private readonly RegistryKey _run;
    private readonly RegistryKey _approved;

    [DllImport("advapi32.dll", CharSet = CharSet.Unicode)]
    private static extern int RegLoadAppKey(string file, out SafeRegistryHandle key, int access, int options, int reserved);

    public StartWithWindowsTests()
    {
        Directory.CreateDirectory(_fixture);
        var error = RegLoadAppKey(Path.Combine(_fixture, "test.hiv"), out var handle, 0xf003f, 0, 0);
        if (error != 0) throw new Win32Exception(error);
        using var hive = RegistryKey.FromHandle(handle);
        _run = hive.CreateSubKey("Run");
        _approved = hive.CreateSubKey("Approved");
    }

    public void Dispose()
    {
        _run.Dispose();
        _approved.Dispose();
        DeletionGate.DeleteDirectory(_fixture, recursive: true);
    }

    [Fact]
    public void ItIsOffUntilThePlayerTurnsItOn() => Assert.False(new AppSettings().StartWithWindows);

    [Fact]
    public void TheRunValueQuotesExosPath() =>
        Assert.Equal(@"""C:\Users\A B\AppData\Local\ExoLauncher\app\ExoLauncher.exe"" --startup", StartWithWindows.CommandFor(Exe));

    [Fact]
    public void OnWritesTheRunValueAndOffTakesItOut()
    {
        StartWithWindows.ApplyTo(_run, _approved, on: true, Exe);
        Assert.Equal(StartWithWindows.CommandFor(Exe), _run.GetValue(StartWithWindows.ValueName));
        StartWithWindows.ApplyTo(_run, _approved, on: false, Exe);
        Assert.Null(_run.GetValue(StartWithWindows.ValueName));
    }

    [Fact]
    public void OnUndoesTaskManagersOff()
    {
        _approved.SetValue(StartWithWindows.ValueName, StartupApps.Approved(enabled: false, DateTime.UtcNow), RegistryValueKind.Binary);
        StartWithWindows.ApplyTo(_run, _approved, on: true, Exe);
        Assert.True(StartupApps.IsEnabled(_approved.GetValue(StartWithWindows.ValueName) as byte[]));
    }

    [Fact]
    public void OffClearsWindowsApprovalRecord()
    {
        _approved.SetValue(StartWithWindows.ValueName, StartupApps.Approved(enabled: false, DateTime.UtcNow), RegistryValueKind.Binary);
        StartWithWindows.ApplyTo(_run, _approved, on: false, Exe);
        Assert.Null(_approved.GetValue(StartWithWindows.ValueName));
    }

    [Fact]
    public void AMovedInstallIsRewritten()
    {
        _run.SetValue(StartWithWindows.ValueName, StartWithWindows.CommandFor(@"D:\Old\ExoLauncher.exe"));
        StartWithWindows.ApplyTo(_run, _approved, on: true, Exe);
        Assert.Equal(StartWithWindows.CommandFor(Exe), _run.GetValue(StartWithWindows.ValueName));
    }
}
