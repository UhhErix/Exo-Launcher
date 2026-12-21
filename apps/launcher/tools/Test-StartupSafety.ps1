param(
    [Parameter(Mandatory)][string]$NativeTarget,
    [Parameter(Mandatory)][string]$MakeNsis,
    [switch]$DisposableProfile,
    [switch]$DefaultOnly,
    [switch]$RedirectedLocalAppData
)
$ErrorActionPreference = 'Stop'
$launcher = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot 'installer\Install-Lock.ps1') -DefinitionsOnly
. (Join-Path $launcher 'Install-ExoLauncher.ps1') -DefinitionsOnly

function Assert-True([bool]$Pass, [string]$Reason) {
    if (-not $Pass) { throw $Reason }
}

$vectors = Get-Content (Join-Path $launcher 'contracts\install-lock-vectors.json') -Raw -Encoding UTF8 | ConvertFrom-Json
foreach ($vector in $vectors) {
    Assert-True ((Get-ExoInstallLockName $vector.root $vector.production) -ceq $vector.name) "Wrong lock identity: $($vector.root)"
}
Write-Output "PowerShell shared lock vectors: $($vectors.Count) passed."

$work = Join-Path $env:TEMP ('exo-startup-fixtures-' + [guid]::NewGuid().ToString('N'))
$profileLocal = [Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData)
$default = if ($DisposableProfile) { Join-Path $profileLocal 'ExoLauncher' } else { Join-Path $work 'LocalAppData\ExoLauncher' }
if ($DefaultOnly -and -not ($DisposableProfile -or $RedirectedLocalAppData)) { throw '-DefaultOnly requires an isolated default root.' }
if ($DisposableProfile -and $RedirectedLocalAppData) { throw 'Choose only one isolated default mode.' }
if ($DisposableProfile -and ($env:USERNAME -notmatch '^exo4a[a-f0-9]+$' -or (Test-Path -LiteralPath $default))) {
    throw 'Default-root tests require a new disposable exo4a profile with no existing installation.'
}
$fixture = Join-Path $work ('ExoFixture-' + [char]0x0130)
$sibling = Join-Path $work 'ExoLauncher'
$shell = Join-Path $work 'Shell'
$payload = Join-Path $work 'Payload'
$foreign = Join-Path $work 'Downloads'
$registry = 'Software\ExoLauncherTest'
$deniedRoot = Join-Path $work 'DeniedListing'
$blockedPublication = Join-Path $work 'BlockedPublication'
$directShortcut = Join-Path $work 'DirectShortcut'
$nativeShortcut = Join-Path $work 'NativeShortcut'
$interruptedPublication = Join-Path $work 'InterruptedPublication'
$blockedRestoration = Join-Path $work 'BlockedRestoration'
$orphanedStage = Join-Path $work 'OrphanedStage'
$bootstrapRoot = Join-Path $work 'ExoBootstrap'
$legacyRoot = Join-Path $work 'ExoLegacy'
$walkthroughRoot = Join-Path $work 'Walkthrough'
$walkthroughSibling = Join-Path $work 'WalkthroughSibling'
$allowedRoots = @($fixture, $sibling, $foreign, $bootstrapRoot, $legacyRoot, $walkthroughRoot, $deniedRoot, $blockedPublication, $directShortcut, $nativeShortcut, $interruptedPublication, $blockedRestoration, $orphanedStage, $walkthroughSibling)
if ($DisposableProfile -or $RedirectedLocalAppData) { $allowedRoots += $default }
New-Item -ItemType Directory -Path $work, $payload, $foreign, $shell | Out-Null
$originalLocalAppData = $env:LOCALAPPDATA
if ($RedirectedLocalAppData) { $env:LOCALAPPDATA = Split-Path -Parent $default }
$originalTemp = $env:TEMP
$originalTmp = $env:TMP
$env:TEMP = Join-Path $work 'Temp'
$env:TMP = $env:TEMP
New-Item -ItemType Directory -Path $env:TEMP | Out-Null
$env:EXO_LAUNCHER_NO_UI = '1'
$env:DOTNET_GENERATE_ASPNET_CERTIFICATE = 'false'
$env:DOTNET_ADD_GLOBAL_TOOLS_TO_PATH = 'false'
$env:DOTNET_CLI_HOME = Join-Path $work 'Dotnet'
foreach ($name in 'EXO_SETUP_TEST_ROOT','EXO_TEST_ROOT','EXO_SETUP_DEVTOOLS','EXO_SILENT_INSTALL','EXO_FROM_SETUP','EXO_UPDATE_HEALTH_NONCE') {
    [Environment]::SetEnvironmentVariable($name, $null, 'Process')
}

function Build-ReceiptGate {
    $gate = Join-Path $work 'ReceiptGate'
    New-Item -ItemType Directory -Path $gate | Out-Null
    Copy-Item (Join-Path $launcher 'ExoLauncher\Helpers\UpdateStartupHealth.cs') $gate
    @'
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>net11.0</TargetFramework>
    <ImplicitUsings>enable</ImplicitUsings>
    <Nullable>enable</Nullable>
  </PropertyGroup>
</Project>
'@ | Set-Content (Join-Path $gate 'ReceiptGate.csproj')
    @'
using System.Text.Json;
using ExoLauncher.Helpers;

var nonce = Environment.GetEnvironmentVariable(UpdateStartupHealth.NonceVariable);
return UpdateStartupHealth.Requested && UpdateStartupHealth.TryWrite(args[0], args[1], nonce!, args[2], int.Parse(args[3])) ? 0 : 1;

namespace ExoLauncher.Helpers
{
    static class AppLog { public static void Warn(string message) => Console.Error.WriteLine(message); }
    static class StartupGate { public static void SignalUiReady() { } }
    static class HostMode { public static bool IsDisposable => true; }
    static class UpdateHealthLedger { public static void RecordHealthyLaunch(string root, string version) { } }
    static class AtomicFile
    {
        public static void WriteJson<T>(string path, T value)
        {
            var temp = path + ".tmp";
            File.WriteAllText(temp, JsonSerializer.Serialize(value));
            File.Move(temp, path, overwrite: true);
        }
    }
}
namespace ExoLauncher.Services
{
    static class AppServices { public static string RunningVersion => throw new NotSupportedException(); }
    static class AppUpdateService { public static string Normalize(string version) => version; }
}
'@ | Set-Content (Join-Path $gate 'Program.cs')
    & dotnet build (Join-Path $gate 'ReceiptGate.csproj') --nologo --disable-build-servers "-p:RestoreSources=$gate" -p:NuGetAudit=false | Out-Host
    if ($LASTEXITCODE -ne 0) { throw 'Could not build the legacy startup receipt fixture.' }
    return (Join-Path $gate 'bin\Debug\net11.0\ReceiptGate.dll')
}
function Build-Engine([string]$Version, [bool]$WithShell, [string]$CompiledRoot) {
    $suffix = if ($CompiledRoot) { '-walkthrough' } else { '' }
    $out = Join-Path $work "Engine-$Version$suffix.exe"
    $setup = Join-Path $launcher 'setup\out\ExoSetup.exe'
    $options = @('/V2', "/DPAYLOAD_DIR=$payload", "/DOUTFILE=$out", "/DPRODUCT_VERSION=$Version", "/DEXO_TEST_SHELL_ROOT=$shell")
    if ($WithShell) {
        $options += "/DSETUP_SHELL=$setup"
        $options += "/DEXO_TEST_PROMOTION_PREPARED_AT=$([DateTimeOffset]::UtcNow.AddMinutes(-6).ToString('o'))"
    }
    if ($CompiledRoot) { $options += "/DEXO_TEST_ROOT=$CompiledRoot" }
    Push-Location $PSScriptRoot
    try {
        & $MakeNsis @options ExoLauncher.nsi | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "Fixture NSIS compile failed: $LASTEXITCODE" }
    } finally { Pop-Location }
    return $out
}

function Start-FixtureEngine([string]$Engine, [string]$Root, [string]$Status) {
    Assert-True ($Root -in $allowedRoots) 'Unsafe fixture root.'
    $arguments = '/S /DESKTOP=1 /NOLAUNCH /ROOT="{0}" /STATUSFILE="{1}"' -f $Root, $Status
    Start-Process -FilePath $Engine -ArgumentList $arguments -PassThru
}

function Invoke-Engine([string]$Engine, [string]$Root, [bool]$ShouldSucceed) {
    Assert-True ($Root -in $allowedRoots) 'Unsafe fixture root.'
    $status = Join-Path $work ([guid]::NewGuid().ToString('N') + '.txt')
    $process = Start-FixtureEngine $Engine $Root $status
    Wait-Until { $process.HasExited } "Fixture setup did not finish: $Engine" 50
    $steps = Get-Content -LiteralPath $status -Raw -ErrorAction SilentlyContinue
    if ($ShouldSucceed -and $process.ExitCode -ne 0) {
        Get-Content (Join-Path $Root 'update-result.json') -Raw -ErrorAction SilentlyContinue | Out-Host
    }
    Assert-True (($process.ExitCode -eq 0) -eq $ShouldSucceed) "Fixture setup returned $($process.ExitCode): $steps"
}

Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using Microsoft.Win32;
using Microsoft.Win32.SafeHandles;

public static class ExoFixtureRegistry {
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode)]
    private static extern int RegLoadAppKey(string path, out SafeRegistryHandle handle, int access, int options, int reserved);

    public static RegistryKey Open(string path) {
        SafeRegistryHandle handle;
        int error = RegLoadAppKey(path, out handle, 0xf003f, 0, 0);
        if (error != 0) throw new Win32Exception(error);
        return RegistryKey.FromHandle(handle, RegistryView.Registry64);
    }
}
'@
function Open-RegistryKey([string]$Path, [switch]$Create) {
    $hive = [ExoFixtureRegistry]::Open((Join-Path $shell 'registry.hiv'))
    try {
        if ($Create) { return $hive.CreateSubKey($Path) }
        return $hive.OpenSubKey($Path)
    } finally { $hive.Dispose() }
}
function Test-RegistryKey([string]$Path) {
    $key = Open-RegistryKey $Path
    if ($null -eq $key) { return $false }
    $key.Dispose()
    return $true
}

function Get-Registration([string]$Root) {
    $name = Get-ExoInstallLockName $Root
    $keyName = if ($name -eq 'Local\ExoLauncher.Installing') { 'ExoLauncher' } else { 'ExoLauncher.' + $name.Substring($name.Length - 16) }
    $key = "$registry\Uninstall\$keyName"
    $appKey = "$registry\App Paths\$keyName.exe"
    $entry = Open-RegistryKey $key
    Assert-True ($null -ne $entry) "Missing fixture registration for $Root."
    try {
        Assert-True ((Get-ExoInstallIdentity $entry.GetValue('InstallLocation')) -ceq (Get-ExoInstallIdentity (Join-Path $Root 'app'))) "Registration escaped $Root."
        $command = $entry.GetValue('UninstallString')
    } finally { $entry.Dispose() }
    $link = if ($keyName -eq 'ExoLauncher') { 'Exo Launcher.lnk' } else { 'Exo Launcher (' + $name.Substring($name.Length - 16) + ').lnk' }
    return @{ key=$key; appKey=$appKey; command=$command; link=$link }
}

function Wait-Until([scriptblock]$Check, [string]$Reason, [int]$Seconds = 25) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (& $Check) { return }
        Start-Sleep -Milliseconds 125
    }
    throw $Reason
}

function Get-Snapshot([string]$Root, [hashtable]$Entry, [int]$ExpectedShortcuts = 2) {
    $files = @(Get-ChildItem -LiteralPath $Root -File -Recurse) +
        @(Get-ChildItem -LiteralPath $shell -File -Recurse | Where-Object Name -eq $Entry.link)
    Assert-True (@($files | Where-Object Extension -eq '.lnk').Count -eq $ExpectedShortcuts) 'Unexpected fixture shortcut count.'
    $hashes = $files | Sort-Object FullName | ForEach-Object { "$($_.FullName):$((Get-FileHash -LiteralPath $_.FullName).Hash)" }
    $values = foreach ($path in $Entry.key, $Entry.appKey) {
        $key = Open-RegistryKey $path
        try {
            foreach ($name in ($key.GetValueNames() | Sort-Object)) { "$name=$($key.GetValue($name))" }
        } finally { $key.Dispose() }
    }
    return (($hashes + $values) -join "\n")
}

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -ReferencedAssemblies UIAutomationClient, UIAutomationTypes -TypeDefinition @'
using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Automation;

public static class FixtureUninstallWindow
{
    private delegate bool WindowCallback(IntPtr window, IntPtr unused);
    [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr parent, WindowCallback callback, IntPtr unused);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll")] private static extern IntPtr GetParent(IntPtr window);
    [DllImport("user32.dll")] private static extern uint GetDlgCtrlID(IntPtr window);
    [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] private static extern uint GetLongPathName(string path, StringBuilder full, uint size);

    private static string LongPath(string path)
    {
        var full = new StringBuilder(4096);
        return GetLongPathName(path, full, 4096) != 0 ? full.ToString() : path;
    }

    // Each top-level window of Setup (or of its temporary uninstall copy). Through UI Automation, not
    // Process.MainWindowHandle: that can be Rune's hidden event window instead of Setup's.
    private static bool Visit(string original, string temp, Func<AutomationElement, IntPtr, bool> action)
    {
        original = LongPath(original);
        temp = LongPath(temp).TrimEnd('\\') + "\\";
        foreach (var process in Process.GetProcesses())
        {
            using (process)
            {
                try
                {
                    var path = LongPath(process.MainModule.FileName);
                    if (!path.Equals(original, StringComparison.OrdinalIgnoreCase) &&
                        !path.StartsWith(temp, StringComparison.OrdinalIgnoreCase)) continue;
                    var windows = AutomationElement.RootElement.FindAll(TreeScope.Children,
                        new PropertyCondition(AutomationElement.ProcessIdProperty, process.Id));
                    foreach (AutomationElement window in windows)
                        if (action(window, new IntPtr(window.Current.NativeWindowHandle))) return true;
                }
                catch (Exception ex)
                {
                    if (!(ex is InvalidOperationException) && !(ex is System.ComponentModel.Win32Exception) &&
                        !(ex is ElementNotAvailableException)) throw;
                }
            }
        }
        return false;
    }

    public static bool Confirm(string original, string temp)
    {
        return Visit(original, temp, delegate(AutomationElement root, IntPtr window)
        {
            var button = root.FindFirst(TreeScope.Descendants,
                new PropertyCondition(AutomationElement.NameProperty, "Uninstall"));
            object pattern;
            if (button != null && button.TryGetCurrentPattern(InvokePattern.Pattern, out pattern))
            {
                ((InvokePattern)pattern).Invoke();
                return true;
            }
            bool clicked = false;
            EnumChildWindows(window, delegate(IntPtr child, IntPtr unused)
            {
                var label = new StringBuilder(80);
                GetWindowText(child, label, label.Capacity);
                if (label.ToString() != "Uninstall") return true;
                clicked = PostMessage(GetParent(child), 0x0111, (IntPtr)GetDlgCtrlID(child), child);
                return false;
            }, IntPtr.Zero);
            return clicked;
        });
    }

    // Setup's done screen keeps the app's name as its title and says "Removed. ..." under it.
    public static bool Removed(string original, string temp)
    {
        return Visit(original, temp, delegate(AutomationElement root, IntPtr window)
        {
            foreach (AutomationElement element in root.FindAll(TreeScope.Descendants, Condition.TrueCondition))
                if ((element.Current.Name ?? "").StartsWith("Removed.", StringComparison.Ordinal)) return true;
            return false;
        });
    }

    public static void Close(string original, string temp)
    {
        Visit(original, temp, (root, window) => PostMessage(window, 0x0010, IntPtr.Zero, IntPtr.Zero));
    }
}
'@

function Test-Uninstall([string]$Root, [hashtable]$Entry, [string]$Mode) {
    Assert-True ($Root -in $allowedRoots) 'Unsafe uninstall root.'
    $command = $Entry.command
    $exe = Join-Path $Root ("app\" + $Mode)
    Assert-True ($command -match '^"([^"]+)"(?: --uninstall)?$') "Unexpected uninstall command: $command"
    Assert-True ((Get-ExoInstallIdentity $Matches[1]) -ceq (Get-ExoInstallIdentity $exe)) "Uninstall would escape its fixture: $command"
    Start-Process -FilePath $env:ComSpec -ArgumentList ('/d /s /c "' + $command + '"') | Out-Null
    try {
        Wait-Until {
            [FixtureUninstallWindow]::Confirm($exe, $env:TEMP)
        } "The $Mode confirmation did not accept the Uninstall click."
        Wait-Until {
            -not (Test-Path -LiteralPath (Join-Path $Root 'app')) -and -not (Test-RegistryKey $Entry.key)
        } "$Mode did not remove the app and its registration."
        if ($Mode -eq 'ExoSetup.exe') {
            Wait-Until { [FixtureUninstallWindow]::Removed($exe, $env:TEMP) } 'Setup did not show the uninstall success screen.'
        }
        Assert-True (-not (Test-RegistryKey $Entry.key)) "$Mode left its registration."
        Assert-True (-not (Test-RegistryKey $Entry.appKey)) "$Mode left its App Paths entry."
        Assert-True (-not (Test-Path -LiteralPath (Join-Path $Root 'VERSION'))) "$Mode left VERSION."
        Assert-True (@(Get-ChildItem -LiteralPath $shell -Recurse -File -Filter $Entry.link).Count -eq 0) "$Mode left its shortcuts."
    } finally {
        [FixtureUninstallWindow]::Close($exe, $env:TEMP)
    }
}

function Initialize-LegacyInstall([string]$Root) {
    Assert-True ($Root -in $allowedRoots) 'Unsafe legacy fixture root.'
    $app = Join-Path $Root 'app'
    New-Item -ItemType Directory -Path $app | Out-Null
    Copy-Item -Path (Join-Path $payload '*') -Destination $app -Recurse
    [IO.File]::WriteAllText((Join-Path $app 'VERSION'), '4.2.0')
    & (Join-Path $PSScriptRoot 'installer\New-PayloadManifest.ps1') -PayloadRoot $app -Version '4.2.0'
    [IO.File]::WriteAllText((Join-Path $Root 'settings.json'), '{"legacy":true}')
    Assert-True (-not (Test-Path (Join-Path $Root 'VERSION'))) 'Legacy fixture incorrectly has a root VERSION.'
}

function Initialize-LedgerFixture([string]$Root) {
    Initialize-LegacyInstall $Root | Out-Host
    $retained = Join-Path $Root 'app.previous-419'
    New-Item -ItemType Directory -Path $retained | Out-Null
    [IO.File]::WriteAllText((Join-Path $retained 'ExoLauncher.exe'), '4.1.9 retained executable')
    $records = [ordered]@{
        'update-result.json' = '{"schema":1,"version":"4.2.0","status":"succeeded"}'
        'startup-health.json' = '{"schema":1,"version":"4.2.0","healthyLaunches":2}'
        'update-health.json' = '{"version":"4.2.0","previous_dir":"app.previous-419","attempts":0,"healthy":true,"rolled_back":false,"swapped_at_ms":42}'
        'update-pending.json' = '{"schema":1,"version":"4.2.0","nonce":"11111111111111111111111111111111"}'
    }
    foreach ($name in $records.Keys) { [IO.File]::WriteAllText((Join-Path $Root $name), $records[$name]) }
    @{ records=$records; executable=(Get-FileHash (Join-Path $Root 'app\ExoLauncher.exe')).Hash; retained=$retained }
}

function Assert-OriginalLedgers([string]$Root, [hashtable]$Original) {
    Assert-True ((Get-FileHash (Join-Path $Root 'app\ExoLauncher.exe')).Hash -ceq $Original.executable) 'The old executable was not restored.'
    Assert-True ((Get-Content (Join-Path $Root 'app\VERSION') -Raw).Trim() -ceq '4.2.0') 'Recovery exposed the rejected app.'
    Assert-True ([IO.File]::ReadAllText((Join-Path $Original.retained 'ExoLauncher.exe')) -ceq '4.1.9 retained executable') 'The earlier rollback mapping was broken.'
    foreach ($name in $Original.records.Keys) {
        Assert-True ([IO.File]::ReadAllText((Join-Path $Root $name)) -ceq $Original.records[$name]) "Recovery did not restore $name."
    }
    foreach ($name in 'update-ledger.journal', 'update-journal.json') {
        Assert-True (-not (Test-Path (Join-Path $Root $name))) "Recovery did not clear $name."
    }
}

function Test-LedgerRecovery([string]$Root, [switch]$DenyRestore) {
    $original = Initialize-LedgerFixture $Root
    $env:EXO_TEST_LEDGER_BARRIER_AFTER = if ($DenyRestore) { '3' } else { '1' }
    $env:EXO_PROBE_RECEIPT_ROOT = $Root
    $env:EXO_PROBE_VERSION = '4.2.1'
    $stageReady = Join-Path $Root 'ledger-stage.ready'
    $stageGo = Join-Path $Root 'ledger-stage.go'
    try {
        $failed = Start-FixtureEngine $wrapped $Root (Join-Path $work 'failed-publication.txt')
        Remove-Item Env:EXO_TEST_LEDGER_BARRIER_AFTER
        Wait-Until { Test-Path (Join-Path $Root 'ledger-test.ready') } 'NSIS did not reach the replacement barrier.'
        Assert-True ((Get-Content (Join-Path $Root 'update-result.json') -Raw) -match 'checking-startup') 'The barrier did not follow a live replacement.'
        if ($DenyRestore) {
            $heldHealth = [IO.File]::Open((Join-Path $Root 'update-health.json'), 'Open', 'Read', 'ReadWrite')
            $heldPending = [IO.File]::Open((Join-Path $Root 'update-pending.json'), 'Open', 'Read', 'ReadWrite')
            New-Item -ItemType File (Join-Path $Root 'ledger-test.go') | Out-Null
            Wait-Until { $failed.HasExited } 'NSIS did not stop after failed restoration.'
            Assert-True ($failed.ExitCode -ne 0) 'NSIS completed after failed restoration.'
            Invoke-Engine $wrapped $Root $false
        } else {
            Stop-Process -Id $failed.Id -Force
            $failed.WaitForExit()
        }
        foreach ($name in 'update-ledger.journal', 'update-journal.json') {
            Assert-True (Test-Path (Join-Path $Root $name)) "The failed owner discarded $name."
        }
        if ($heldPending) { $heldPending.Dispose(); $heldPending = $null }
        if ($heldHealth) { $heldHealth.Dispose(); $heldHealth = $null }
        $env:EXO_TEST_LEDGER_STAGE_PAUSE = '1'
        $retry = Start-FixtureEngine $wrapped $Root (Join-Path $work 'retry-publication.txt')
        Remove-Item Env:EXO_TEST_LEDGER_STAGE_PAUSE
        Wait-Until { Test-Path $stageReady } 'The next NSIS owner did not finish recovery.'
        Assert-OriginalLedgers $Root $original
        New-Item -ItemType File $stageGo | Out-Null
        Wait-Until { $retry.HasExited } 'NSIS did not finish its retry.' 50
        $outcome = Get-Content (Join-Path $Root 'update-result.json') -Raw | ConvertFrom-Json
        Assert-True ($retry.ExitCode -eq 0 -and $outcome.status -eq 'succeeded' -and $outcome.version -eq '4.2.1') 'NSIS update retry failed.'
    } finally {
        if ($heldPending) { $heldPending.Dispose() }
        if ($heldHealth) { $heldHealth.Dispose() }
        if ($failed -and -not $failed.HasExited) { Stop-Process -Id $failed.Id -Force }
        if ($retry -and -not $retry.HasExited) { Stop-Process -Id $retry.Id -Force }
        if ((Test-Path $stageReady) -and -not (Test-Path $stageGo)) { New-Item -ItemType File $stageGo | Out-Null }
        Remove-Item Env:EXO_TEST_LEDGER_BARRIER_AFTER, Env:EXO_TEST_LEDGER_STAGE_PAUSE, Env:EXO_PROBE_RECEIPT_ROOT, Env:EXO_PROBE_VERSION -ErrorAction SilentlyContinue
    }
    Write-Output "NSIS publisher recovery (blocked restoration: $($DenyRestore.IsPresent)): all original records, both trees and retry verified."
}

function Test-OrphanedLedgerStager([string]$Root) {
    $original = Initialize-LedgerFixture $Root
    $stageReady = Join-Path $Root 'ledger-stage.ready'
    $stageGo = Join-Path $Root 'ledger-stage.go'
    $env:EXO_TEST_LEDGER_STAGE_PAUSE = '1'
    $env:EXO_PROBE_RECEIPT_ROOT = $Root
    $env:EXO_PROBE_VERSION = '4.2.1'
    try {
        $parent = Start-FixtureEngine $plain $Root (Join-Path $work 'orphan-parent.txt')
        Remove-Item Env:EXO_TEST_LEDGER_STAGE_PAUSE
        Wait-Until { Test-Path $stageReady } 'The actual NSIS stager did not pause before writing.'
        $orphanId, $orphanNonce = (Get-Content $stageReady -Raw).Trim().Split(' ')
        $orphan = Get-Process -Id ([int]$orphanId)
        Stop-Process -Id $parent.Id -Force
        $parent.WaitForExit()
        Assert-True (-not $orphan.HasExited) 'The stager did not survive its NSIS parent.'
        $env:EXO_TEST_LEDGER_BARRIER_AFTER = '4'
        $winner = Start-FixtureEngine $wrapped $Root (Join-Path $work 'winner.txt')
        Remove-Item Env:EXO_TEST_LEDGER_BARRIER_AFTER
        Wait-Until { Test-Path (Join-Path $Root 'ledger-test.ready') } 'The successor could not publish while the orphan was paused.'
        $marker = (Get-Content (Join-Path $Root 'app\.exo-promotion') -Raw).Trim()
        $before = @{}
        foreach ($name in $original.records.Keys) {
            $before[$name] = [IO.File]::ReadAllText((Join-Path $Root $name))
            Assert-True (($before[$name] | ConvertFrom-Json).version -eq '4.2.1') "$name does not name the winning build."
        }
        Assert-True (($before['update-pending.json'] | ConvertFrom-Json).nonce -ceq $marker -and $marker -cne $orphanNonce) 'The successor did not publish its own nonce.'
        $mapping = ($before['update-health.json'] | ConvertFrom-Json).previous_dir
        Assert-True ((Get-FileHash (Join-Path $Root "$mapping\ExoLauncher.exe")).Hash -ceq $original.executable) 'The winning rollback mapping is invalid.'
        $appHash = (Get-FileHash (Join-Path $Root 'app\ExoLauncher.exe')).Hash
        New-Item -ItemType File $stageGo | Out-Null
        Wait-Until { $orphan.HasExited } 'The old stager did not finish.'
        Assert-True (Test-Path (Join-Path $Root "update-result.json.$orphanNonce.new")) 'The orphan did not exercise the staging write.'
        foreach ($name in $before.Keys) {
            Assert-True ([IO.File]::ReadAllText((Join-Path $Root $name)) -ceq $before[$name]) "The stale stager rewrote $name."
        }
        Assert-True ((Get-FileHash (Join-Path $Root 'app\ExoLauncher.exe')).Hash -ceq $appHash -and
            (Get-Content (Join-Path $Root 'app\.exo-promotion') -Raw).Trim() -ceq $marker) 'The orphan changed the winning app or marker.'
        New-Item -ItemType File (Join-Path $Root 'ledger-test.go') | Out-Null
        Wait-Until { $winner.HasExited } 'The winning setup did not finish.' 50
        Assert-True ($winner.ExitCode -eq 0) 'The winning setup failed after orphaned A resumed.'
    } finally {
        foreach ($process in $parent, $orphan, $winner) { if ($process -and -not $process.HasExited) { Stop-Process -Id $process.Id -Force } }
        Remove-Item Env:EXO_TEST_LEDGER_BARRIER_AFTER, Env:EXO_TEST_LEDGER_STAGE_PAUSE, Env:EXO_PROBE_RECEIPT_ROOT, Env:EXO_PROBE_VERSION -ErrorAction SilentlyContinue
    }
    Write-Output 'NSIS orphaned stager: a later owner published all four ledgers before the orphan resumed; its app and records stayed consistent.'
}

function Build-StartupRoutingHost {
    $project = Join-Path $work 'RoutingHost'
    $built = Join-Path $project 'bin\Debug\net11.0-windows'
    if (Test-Path (Join-Path $built 'ExoLauncher.exe')) { return $built }
    New-Item -ItemType Directory -Path $project | Out-Null
    $sources = 'Program.cs', 'Helpers\UpdateStartupHealth.cs', 'Services\UpdateHandOff.cs',
        'Services\Win32SingleInstance.cs', 'Services\ExoLinks.cs', 'Services\WebHostBridge.Notes.cs'
    foreach ($source in $sources) { Copy-Item (Join-Path $launcher "ExoLauncher\$source") $project }
    Copy-Item (Join-Path $PSScriptRoot 'installer\fixtures\StartupRoutingHost.cs') $project
    @'
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>net11.0-windows</TargetFramework>
    <ImplicitUsings>enable</ImplicitUsings>
    <Nullable>enable</Nullable>
  </PropertyGroup>
  <ItemGroup>
    <!-- ExoLauncher.csproj's own global using; its sources no longer name the namespace. -->
    <Using Include="ExoLauncher.Helpers" />
  </ItemGroup>
</Project>
'@ | Set-Content (Join-Path $project 'ExoLauncher.csproj')
    & dotnet build (Join-Path $project 'ExoLauncher.csproj') --nologo --disable-build-servers "-p:RestoreSources=$project" -p:NuGetAudit=false | Out-Host
    if ($LASTEXITCODE -ne 0) { throw 'Could not build the startup-routing fixture.' }
    return (Join-Path $project 'bin\Debug\net11.0-windows')
}

function Test-DirectShortcutPromotion([string]$Root, [switch]$Native) {
    Initialize-LegacyInstall $Root
    $app = Join-Path $Root 'app'
    $previous = Join-Path $Root 'app.previous-420'
    $prepared = Join-Path $Root 'Prepared'
    New-Item -ItemType Directory -Path $prepared | Out-Null
    $scripts = Join-Path $PSScriptRoot 'installer'
    $renderer = Join-Path $scripts 'New-PromotionState.ps1'
    $oldClock = [DateTimeOffset]::UtcNow.AddMinutes(-6).ToString('o')
    $nonce = & powershell.exe -NoProfile -File $renderer -OutputDirectory $prepared -RenderInstallRoot $Root -RenderPreviousDirectory $previous -RenderVersion '4.2.1' -PreparedAtUtc $oldClock
    Assert-True ($LASTEXITCODE -eq 0 -and $nonce -match '^[a-f0-9]{32}$') 'The renderer did not produce a promotion ID.'
    $engine = Enter-ExoInstallLock $Root
    Assert-True ($null -ne $engine) 'The fixture could not acquire the install mutex.'
    try {
        [IO.Directory]::Move($app, $previous)
        New-Item -ItemType Directory -Path $app | Out-Null
        $hostFiles = Build-StartupRoutingHost
        Copy-Item (Join-Path $hostFiles '*') $app
        Set-Content (Join-Path $app 'VERSION') '4.2.1'
        Set-Content (Join-Path $app 'exo-ui.exe') 'desktop boundary'
        & (Join-Path $scripts 'New-PayloadManifest.ps1') -PayloadRoot $app -Version '4.2.1'
        [IO.File]::WriteAllText((Join-Path $app '.exo-promotion'), $nonce)
        $exe = Join-Path $app 'ExoLauncher.exe'
        $pending = Join-Path $Root 'update-pending.json'
        Copy-Item (Join-Path $prepared "update-pending.json.$nonce.new") $pending
        $env:EXO_UPDATE_HEALTH_NONCE = $nonce
        try {
            & dotnet $env:EXO_PROBE_RECEIPT_GATE $Root $exe '4.2.1' $PID
            Assert-True ($LASTEXITCODE -eq 1) 'TryWrite accepted the six-minute-old receipt.'
        } finally { Remove-Item Env:EXO_UPDATE_HEALTH_NONCE }
        $restaged = & powershell.exe -NoProfile -File $renderer -OutputDirectory $prepared -RenderInstallRoot $Root -RenderPreviousDirectory $previous -RenderVersion '4.2.1' -StageNonce $nonce
        Assert-True ($LASTEXITCODE -eq 0 -and $restaged -ceq $nonce) 'The renderer did not refresh the promotion.'
        foreach ($name in 'update-result.json', 'startup-health.json', 'update-health.json', 'update-pending.json') {
            Copy-Item (Join-Path $prepared "$name.$nonce.new") (Join-Path $Root $name)
        }
        if ($Native) {
            $outcome = Join-Path $Root 'update-result.json'
            $value = Get-Content $outcome -Raw | ConvertFrom-Json
            $value | Add-Member -NotePropertyName source -NotePropertyValue 'native'
            $value | ConvertTo-Json | Set-Content $outcome
        }
        $freshBytes = [IO.File]::ReadAllBytes($pending)
        $fresh = Get-Content $pending -Raw | ConvertFrom-Json
        Assert-True ($fresh.nonce -ceq $nonce -and [DateTimeOffset]$fresh.createdUtc -gt [DateTimeOffset]$oldClock) 'The swap did not refresh the receipt window without changing the nonce.'
        $env:EXO_ROUTING_FIXTURE = Join-Path $work ('routing-' + [guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $env:EXO_ROUTING_FIXTURE | Out-Null
        foreach ($field in 'executable', 'version') {
            $invalid = Get-Content $pending -Raw | ConvertFrom-Json
            $invalid.$field = if ($field -eq 'version') { '4.2.9' } else { Join-Path $previous 'ExoLauncher.exe' }
            $invalid | ConvertTo-Json | Set-Content $pending
            $wrong = Start-Process -FilePath $exe -ArgumentList 'exolauncher://invalid-pending' -PassThru
            try {
                Wait-Until { $wrong.HasExited } "The invalid $field did not take the hold-back route." 5
                Assert-True ((Get-Content (Join-Path $env:EXO_ROUTING_FIXTURE 'launch-handoff.json') -Raw) -match 'exolauncher://invalid-pending') "An invalid $field bypassed hold-back."
                Assert-True (-not (Test-Path (Join-Path $env:EXO_ROUTING_FIXTURE 'running'))) "An invalid $field started the desktop."
                Remove-Item (Join-Path $env:EXO_ROUTING_FIXTURE 'launch-handoff.json')
            } finally { if (-not $wrong.HasExited) { Stop-Process -Id $wrong.Id -Force } }
            [IO.File]::WriteAllBytes($pending, $freshBytes)
        }
        $env:EXO_ROUTING_BARRIER = '1'
        if ($Native) { $env:EXO_ROUTING_RECEIPT_BARRIER = '1' }
        $directOut = Join-Path $env:EXO_ROUTING_FIXTURE 'primary.stdout'
        $directErr = Join-Path $env:EXO_ROUTING_FIXTURE 'primary.stderr'
        $direct = Start-Process -FilePath $exe -ArgumentList 'exolauncher://legacy-shortcut' -PassThru `
            -RedirectStandardOutput $directOut -RedirectStandardError $directErr
        Wait-Until { Test-Path (Join-Path $env:EXO_ROUTING_FIXTURE 'primary.pid') } 'The direct shortcut did not win primary election.'
        Remove-Item Env:EXO_ROUTING_BARRIER, Env:EXO_ROUTING_RECEIPT_BARRIER -ErrorAction SilentlyContinue
        $workerScript = Join-Path $scripts 'Complete-ExoUpdate.ps1'
        $args = '-NoProfile -File "{0}" -InstallRoot "{1}" -PreviousDirectory "{2}" -Version 4.2.1 -PromotionId {3}' -f $workerScript, $Root, $previous, $nonce
        $start = if ($Native) {
            [Diagnostics.ProcessStartInfo]::new((Join-Path $NativeTarget 'debug\exo-installer.exe'), "--watch-health --test-root `"$Root`" --wait-ms 12000")
        } else {
            [Diagnostics.ProcessStartInfo]::new('powershell.exe', $args)
        }
        $start.UseShellExecute = $false
        $start.RedirectStandardOutput = $true
        $start.RedirectStandardError = $true
        $worker = [Diagnostics.Process]::Start($start)
        $engine.ReleaseMutex()
        $engine.Dispose()
        $engine = $null
        $secondaryFile = Join-Path $env:EXO_ROUTING_FIXTURE 'worker-child.pid'
        Wait-Until { Test-Path $secondaryFile } 'The completion child did not reach secondary election.'
        New-Item -ItemType File -Path (Join-Path $env:EXO_ROUTING_FIXTURE 'primary.go') | Out-Null
        if ($direct.WaitForExit(500)) {
            Get-Content $directOut, $directErr -ErrorAction SilentlyContinue | Out-Host
            throw "The elected env-less primary exited ($($direct.ExitCode)) while the worker held the install lock."
        }
        Assert-True (-not (Test-Path (Join-Path $env:EXO_ROUTING_FIXTURE 'running'))) 'The primary started inside the worker transaction.'
        $forwarded = @('exolauncher://queued-first', 'exolauncher://queued-second')
        foreach ($uri in $forwarded) {
            $secondary = Start-Process -FilePath $exe -ArgumentList $uri -PassThru
            try {
                Wait-Until { $secondary.HasExited } "The secondary did not forward $uri while the primary waited." 5
                Assert-True ($secondary.ExitCode -eq 0) "The secondary could not forward $uri."
            } finally { if (-not $secondary.HasExited) { Stop-Process -Id $secondary.Id -Force } }
        }
        Assert-True (-not (Test-Path (Join-Path $env:EXO_ROUTING_FIXTURE 'running'))) 'The desktop started before the watcher released the lock.'
        New-Item -ItemType File -Path (Join-Path $env:EXO_ROUTING_FIXTURE 'worker-child.go') | Out-Null
        if ($Native) {
            Wait-Until { Test-Path (Join-Path $env:EXO_ROUTING_FIXTURE 'before-receipt.pid') } 'The direct primary did not pass the install mutex and reach certification.' 5
            $noRead = [IO.File]::Open($pending, 'Open', 'Read', 'None')
            try {
                Assert-True (-not $worker.WaitForExit(1000)) 'The native watcher treated an unreadable pending record as a superseded promotion.'
            } finally { $noRead.Dispose() }
            New-Item -ItemType File -Path (Join-Path $env:EXO_ROUTING_FIXTURE 'before-receipt.go') | Out-Null
        }
        $worker.WaitForExit(30000) | Out-Null
        Assert-True $worker.HasExited 'The real completion worker did not accept the primary receipt.'
        Write-Output ($worker.StandardOutput.ReadToEnd().Trim())
        $workerError = $worker.StandardError.ReadToEnd().Trim()
        if ($workerError) { Write-Output $workerError }
        $result = Get-Content (Join-Path $Root 'update-result.json') -Raw | ConvertFrom-Json
        $secondaryId = [int](Get-Content $secondaryFile -Raw)
        Assert-True ($worker.ExitCode -eq 0 -and $result.status -ceq 'succeeded') "The direct primary did not certify startup: worker=$($worker.ExitCode), status=$($result.status)."
        if ($Native) {
            $health = Get-Content (Join-Path $Root 'update-health.json') -Raw | ConvertFrom-Json
            Assert-True ($health.healthy -and $health.attempts -eq 0 -and -not $health.rolled_back) 'The native watcher counted the secondary as a failed start.'
            Assert-True (-not (Test-Path $pending) -and -not (Test-Path (Join-Path $Root "update-health-$nonce.json"))) 'The native watcher did not consume the pending record and the primary receipt.'
        } else {
            Assert-True ($result.processId -eq $direct.Id) 'The NSIS worker accepted a different process receipt.'
        }
        Assert-True (-not $direct.HasExited -and -not (Get-Process -Id $secondaryId -ErrorAction SilentlyContinue)) 'Exactly one promoted host must survive.'
        $places = @(Get-Content (Join-Path $env:EXO_ROUTING_FIXTURE 'places'))
        Assert-True ($places.Count -eq 1 -and $places[0] -ceq 'library') 'The held links did not reach the desktop as one open.'
        Assert-True ((Get-Content (Join-Path $env:EXO_ROUTING_FIXTURE 'primary-args') -Raw).Trim() -ceq 'exolauncher://legacy-shortcut') 'The original primary URI was replaced.'
        Assert-True (((Get-Content (Join-Path $env:EXO_ROUTING_FIXTURE 'forwarded')) -join ',') -ceq ($forwarded -join ',')) 'Forwarded URIs were dropped, duplicated or reordered.'
        Assert-True ((Test-Path $previous) -and (Get-Content (Join-Path $app 'VERSION') -Raw).Trim() -ceq '4.2.1') 'The successful promotion was rolled back.'
    } finally {
        if ($engine) { $engine.ReleaseMutex(); $engine.Dispose() }
        if ($direct -and -not $direct.HasExited) { Stop-Process -Id $direct.Id -Force }
        if ($worker -and -not $worker.HasExited) { Stop-Process -Id $worker.Id -Force }
        if ($secondaryFile -and (Test-Path $secondaryFile)) {
            $secondary = Get-Process -Id ([int](Get-Content $secondaryFile -Raw)) -ErrorAction SilentlyContinue
            if ($secondary.Path -eq $exe) { Stop-Process -InputObject $secondary -ErrorAction SilentlyContinue }
        }
        Remove-Item Env:EXO_ROUTING_FIXTURE, Env:EXO_ROUTING_BARRIER, Env:EXO_ROUTING_RECEIPT_BARRIER -ErrorAction SilentlyContinue
    }
    Write-Output "Direct 4.2.0 shortcut (native watcher: $($Native.IsPresent)): one certified primary received the original URI and both queued URIs once."
}

function Assert-LegacyUpdate([string]$Root) {
    Assert-True ((Get-Content (Join-Path $Root 'VERSION') -Raw).Trim() -ceq '4.2.1') 'Update did not write the new root VERSION.'
    Assert-True (Test-Path (Join-Path $Root 'Exo.exe')) 'Update did not install the stable launcher.'
    Assert-True ([IO.File]::ReadAllText((Join-Path $Root 'settings.json')) -ceq '{"legacy":true}') 'Upgrade replaced the 4.2.0 settings.'
    Assert-True (@(Get-ChildItem $Root -Directory -Filter 'app.previous-*').Count -eq 1) 'Upgrade did not keep the previous app.'
}

try {
    $env:EXO_PROBE_RECEIPT_GATE = Build-ReceiptGate
    Copy-Item (Join-Path $NativeTarget 'debug\launch_probe.exe') (Join-Path $payload 'ExoLauncher.exe')
    Copy-Item (Join-Path $NativeTarget 'debug\exo-installer.exe') (Join-Path $payload 'exo-installer.exe')
    foreach ($name in 'ExoLauncher.dll','ExoLauncher.deps.json','ExoLauncher.runtimeconfig.json','exo-ui.exe') {
        Set-Content -LiteralPath (Join-Path $payload $name) -Value $name
    }
    $plain = Build-Engine '4.2.0' $false
    $wrapped = Build-Engine '4.2.1' $true

    $sentinels = @{}
    foreach ($name in 'VERSION','Exo.exe','update-error.log') {
        $path = Join-Path $foreign $name
        [IO.File]::WriteAllText($path, "user-owned $name")
        $sentinels[$name] = (Get-FileHash -LiteralPath $path).Hash
    }
    Assert-True ((Get-ExoInstallIdentity (Resolve-ExoInstallRoot $default)) -ceq (Get-ExoInstallIdentity $default)) 'Bootstrap default root changed.'
    $refused = $false
    try { Resolve-ExoInstallRoot $default $foreign | Out-Null } catch { $refused = $true }
    Assert-True $refused 'Bootstrap accepted a foreign root.'
    Invoke-Engine $plain $foreign $false
    foreach ($name in 'VERSION','Exo.exe','update-error.log') {
        Assert-True ((Get-FileHash -LiteralPath (Join-Path $foreign $name)).Hash -ceq $sentinels[$name]) "Setup modified foreign $name."
    }

    New-Item -ItemType Directory -Path $deniedRoot | Out-Null
    $versionSentinel = Join-Path $deniedRoot 'VERSION'
    [IO.File]::WriteAllText($versionSentinel, 'an unrelated tool owns this folder')
    $acl = Get-Acl -LiteralPath $deniedRoot
    $deny = Get-Acl -LiteralPath $deniedRoot
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
    $deny.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new($sid, 'ListDirectory', 'Deny'))
    $beforeLinks = @(Get-ChildItem $shell -Filter '*.lnk' -Recurse).Count
    try {
        Set-Acl -LiteralPath $deniedRoot -AclObject $deny
        $listingDenied = $false
        try { [IO.Directory]::GetFileSystemEntries($deniedRoot) | Out-Null } catch { $listingDenied = $true }
        Assert-True $listingDenied 'The denied-listing fixture can still be enumerated.'
        Invoke-Engine $plain $deniedRoot $false
    } finally { Set-Acl -LiteralPath $deniedRoot -AclObject $acl }
    Assert-True ([IO.File]::ReadAllText($versionSentinel) -ceq 'an unrelated tool owns this folder') 'Setup changed the unreadable folder sentinel.'
    Assert-True (-not (Test-Path (Join-Path $deniedRoot 'app'))) 'Setup created an app in the unreadable folder.'
    Assert-True (@(Get-ChildItem $shell -Filter '*.lnk' -Recurse).Count -eq $beforeLinks) 'Setup created a shortcut for the unreadable folder.'
    $deniedLock = Get-ExoInstallLockName $deniedRoot
    Assert-True (-not (Test-RegistryKey "$registry\Uninstall\ExoLauncher.$($deniedLock.Substring($deniedLock.Length - 16))")) 'Setup registered the unreadable folder.'
    Write-Output 'Raw NSIS refused a writable folder with denied directory listing.'

    if (-not $DefaultOnly) {
        Initialize-LegacyInstall $blockedPublication
        $oldAppHash = (Get-FileHash (Join-Path $blockedPublication 'app\ExoLauncher.exe')).Hash
        $retained = Join-Path $blockedPublication 'app.previous-419'
        New-Item -ItemType Directory -Path $retained | Out-Null
        Set-Content (Join-Path $retained 'ExoLauncher.exe') 'earlier retained payload'
        $oldRecords = @{
            'update-result.json' = '{"schema":1,"version":"4.2.0","status":"succeeded"}'
            'startup-health.json' = '{"schema":1,"version":"4.2.0","healthyLaunches":2}'
            'update-health.json' = '{"version":"4.2.0","previous_dir":"app.previous-419","attempts":0,"healthy":true,"rolled_back":false,"swapped_at_ms":42}'
            'update-pending.json' = '{"schema":1,"version":"4.2.0","nonce":"11111111111111111111111111111111"}'
        }
        foreach ($name in $oldRecords.Keys) { [IO.File]::WriteAllText((Join-Path $blockedPublication $name), $oldRecords[$name]) }
        $obstruction = [IO.File]::Open((Join-Path $blockedPublication 'update-pending.json'), 'Open', 'Read', 'ReadWrite')
        try { Invoke-Engine $wrapped $blockedPublication $false }
        finally { $obstruction.Dispose() }
        Assert-True ((Get-Content (Join-Path $blockedPublication 'app\VERSION') -Raw).Trim() -eq '4.2.0') 'Setup exposed the promoted tree after failing to publish its pending receipt.'
        Assert-True ((Get-FileHash (Join-Path $blockedPublication 'app\ExoLauncher.exe')).Hash -eq $oldAppHash) 'Setup did not restore the old executable.'
        Assert-True ((Get-Content (Join-Path $retained 'ExoLauncher.exe') -Raw).Trim() -ceq 'earlier retained payload') 'Setup lost the earlier rollback payload.'
        foreach ($name in $oldRecords.Keys) {
            Assert-True ([IO.File]::ReadAllText((Join-Path $blockedPublication $name)) -ceq $oldRecords[$name]) "Setup changed the previous $name on refusal."
        }
        $artifacts = @(Get-ChildItem $blockedPublication -File | Where-Object Name -Match '^(update-(result|health|pending)|startup-health)\.json\.[0-9a-f]{32}\.(new|old|restore)\z')
        Assert-True ($artifacts.Count -eq 0) 'Setup left temporary ledger files after refusal.'
        Assert-True ((Get-Content (Join-Path $blockedPublication 'update-error.log') -Raw) -match 'could not prepare startup verification') 'Setup did not explain its preparation failure.'
        $env:EXO_PROBE_RECEIPT_ROOT = $blockedPublication
        $env:EXO_PROBE_VERSION = '4.2.1'
        try { Invoke-Engine $wrapped $blockedPublication $true }
        finally { Remove-Item Env:EXO_PROBE_RECEIPT_ROOT, Env:EXO_PROBE_VERSION }
        $retried = Get-Content (Join-Path $blockedPublication 'update-result.json') -Raw | ConvertFrom-Json
        Assert-True ($retried.status -ceq 'succeeded' -and $retried.version -ceq '4.2.1') 'Setup could not retry the refused release.'
        Write-Output 'NSIS restored the old app and all four old records when only pending replacement failed; retry succeeded.'

        Test-LedgerRecovery $interruptedPublication
        Test-LedgerRecovery $blockedRestoration -DenyRestore
        Test-OrphanedLedgerStager $orphanedStage
        Test-DirectShortcutPromotion $directShortcut
        Test-DirectShortcutPromotion $nativeShortcut -Native

        Initialize-LegacyInstall $legacyRoot
        $env:EXO_PROBE_RECEIPT_ROOT = $legacyRoot
        $env:EXO_PROBE_VERSION = '4.2.1'
        $env:EXO_PROBE_PRIMARY_LOCK = Join-Path $work 'uncontended.lock'
        $uncontendedPidFile = [IO.Path]::ChangeExtension($env:EXO_PROBE_PRIMARY_LOCK, 'pid')
        try {
            Invoke-Engine $wrapped $legacyRoot $true
            $uncontended = Get-Content (Join-Path $legacyRoot 'update-result.json') -Raw | ConvertFrom-Json
            $uncontendedPid = [int](Get-Content $uncontendedPidFile -Raw)
            Assert-True ($uncontended.status -eq 'succeeded' -and $uncontended.processId -eq $uncontendedPid) 'The worker child did not certify startup.'
            Assert-True ($null -ne (Get-Process -Id $uncontendedPid -ErrorAction SilentlyContinue)) 'The uncontended primary did not survive.'
        } finally {
            if (Test-Path $uncontendedPidFile) { Stop-Process -Id ([int](Get-Content $uncontendedPidFile -Raw)) -ErrorAction SilentlyContinue }
            Remove-Item Env:EXO_PROBE_RECEIPT_ROOT, Env:EXO_PROBE_VERSION, Env:EXO_PROBE_PRIMARY_LOCK
        }
        Assert-LegacyUpdate $legacyRoot
        $null = Get-Registration $legacyRoot
        Write-Output 'NSIS /S updated the shipped app-only 4.2.0 layout.'
        New-Item -ItemType Directory -Path $sibling | Out-Null
        Invoke-Engine $plain $sibling $true
        $env:EXO_PROBE_RECEIPT_ROOT = $sibling
        $env:EXO_PROBE_VERSION = '4.2.1'
        $env:EXO_PROBE_PRIMARY_LOCK = Join-Path $work 'primary.lock'
        $env:EXO_PROBE_SECONDARY_FILE = Join-Path $work 'secondary.pid'
        $env:EXO_PROBE_FILE = Join-Path $work 'activation.txt'
        $primaryPidFile = [IO.Path]::ChangeExtension($env:EXO_PROBE_PRIMARY_LOCK, 'pid')
        $status = Join-Path $work 'race-status.txt'
        $update = Start-Process -FilePath $wrapped -ArgumentList ('/S /NOLAUNCH /ROOT="{0}" /STATUSFILE="{1}"' -f $sibling, $status) -PassThru
        try {
            Wait-Until { (Test-Path $status) -and (Get-Content $status -Raw) -match 'Checking files' } 'NSIS did not reach payload verification.'
            $activation = Start-Process -FilePath (Join-Path $sibling 'Exo.exe') -ArgumentList 'exolauncher://during-nsis-update' -PassThru
            Wait-Until { $update.HasExited } 'The NSIS promotion did not finish.' 45
            if ($update.ExitCode -ne 0) {
                foreach ($path in @('update-result.json','update-error.log') | ForEach-Object { Join-Path $sibling $_ }) {
                    Get-Content $path -Raw -ErrorAction SilentlyContinue | Out-Host
                }
                Get-Content $primaryPidFile, $env:EXO_PROBE_SECONDARY_FILE, $env:EXO_PROBE_FILE -Raw -ErrorAction SilentlyContinue | Out-Host
                throw "The healthy update failed: $(Get-Content $status -Raw)"
            }
            Wait-Until { Test-Path $env:EXO_PROBE_FILE } 'The promoted primary did not record the activation.'
            Assert-True ($activation.HasExited -and $activation.ExitCode -eq 0) 'The queued root launcher failed.'
            $primaryPid = [int](Get-Content $primaryPidFile -Raw)
            $secondaryPid = [int](Get-Content $env:EXO_PROBE_SECONDARY_FILE -Raw)
            $result = Get-Content (Join-Path $sibling 'update-result.json') -Raw | ConvertFrom-Json
            Assert-True ($result.processId -eq $primaryPid -and $primaryPid -ne $secondaryPid) 'The worker did not accept the queued primary receipt.'
            Assert-True ($null -ne (Get-Process -Id $primaryPid -ErrorAction SilentlyContinue)) 'The promoted primary is not alive.'
            Assert-True ($null -eq (Get-Process -Id $secondaryPid -ErrorAction SilentlyContinue)) 'The secondary is still running.'
            $activations = @(Get-Content $env:EXO_PROBE_FILE | Where-Object { $_ -match 'exolauncher://during-nsis-update' })
            Assert-True ($activations.Count -eq 1) 'The activation was not delivered exactly once.'
            Assert-True ((Get-Content (Join-Path $sibling 'VERSION') -Raw).Trim() -eq '4.2.1') 'The new build did not finish finalization.'
        } finally {
            if (Test-Path $primaryPidFile) { Stop-Process -Id ([int](Get-Content $primaryPidFile -Raw)) -ErrorAction SilentlyContinue }
            Remove-Item Env:EXO_PROBE_RECEIPT_ROOT, Env:EXO_PROBE_VERSION, Env:EXO_PROBE_PRIMARY_LOCK, Env:EXO_PROBE_SECONDARY_FILE, Env:EXO_PROBE_FILE
        }
        $result = Get-Content (Join-Path $sibling 'update-result.json') -Raw | ConvertFrom-Json
        Assert-True ($result.status -eq 'succeeded') 'The real NSIS completion worker did not confirm the promoted build.'
        Assert-True (@(Get-ChildItem $sibling -Directory -Filter 'app.previous-*').Count -eq 1) 'NSIS did not retain the previous tree.'
        Write-Output 'NSIS update: promotion marker, completion and retained backup verified.'
        $siblingEntry = Get-Registration $sibling
        $before = Get-Snapshot $sibling $siblingEntry
        foreach ($pair in @(@($plain, 'Uninstall.exe'), @($wrapped, 'ExoSetup.exe'))) {
            if (Test-Path -LiteralPath $fixture) { Remove-Item -LiteralPath $fixture -Recurse -Force }
            Invoke-Engine $pair[0] $fixture $true
            $entry = Get-Registration $fixture
            $resolved = Resolve-ExoInstallRoot $default '' (Join-Path $fixture 'app\Uninstall.exe')
            Assert-True ((Get-ExoInstallIdentity $resolved) -ceq (Get-ExoInstallIdentity $fixture)) 'Uninstaller did not resolve its own root.'
            [IO.File]::WriteAllText((Join-Path $fixture 'settings.json'), 'user-data')
            Test-Uninstall $fixture $entry $pair[1]
            Assert-True ([IO.File]::ReadAllText((Join-Path $fixture 'settings.json')) -ceq 'user-data') 'Uninstall removed user data.'
            Assert-True ((Get-Snapshot $sibling $siblingEntry) -ceq $before) 'Uninstall changed the sibling installation or its shell state.'
            Write-Output "$($pair[1]): registered uninstall clicked, fixture removed, sibling left intact."
        }
        $setup = Join-Path $work 'BootstrapSetup.exe'
        & (Join-Path $launcher 'setup\build.ps1') -Engine $wrapped -Out $setup -JoinOnly
        function Invoke-RestMethod {
            param($Uri, $Headers, $TimeoutSec)
            @{
                epoch = 2; tag = 'v4.2.1'
                files = @{ setup = 'https://updates.getexo.app/test/ExoLauncher-Setup.exe' }
                checks = @{ setup = @{ sha256 = (Get-FileHash -LiteralPath $setup).Hash; size = (Get-Item -LiteralPath $setup).Length } }
            }
        }
        function Invoke-WebRequest {
            param($Uri, $OutFile, [switch]$UseBasicParsing, $Headers, $TimeoutSec)
            Copy-Item -LiteralPath $setup -Destination $OutFile
        }
        $before = Get-Snapshot $sibling (Get-Registration $sibling)
        Initialize-LegacyInstall $bootstrapRoot
        $env:EXO_PROBE_RECEIPT_ROOT = $bootstrapRoot
        $env:EXO_PROBE_VERSION = '4.2.1'
        try { & (Join-Path $launcher 'Install-ExoLauncher.ps1') -InstallRoot $bootstrapRoot }
        finally { Remove-Item Env:EXO_PROBE_RECEIPT_ROOT, Env:EXO_PROBE_VERSION }
        Assert-LegacyUpdate $bootstrapRoot
        $null = Get-Registration $bootstrapRoot
        Assert-True ((Get-Snapshot $sibling (Get-Registration $sibling)) -ceq $before) 'Bootstrap changed the first installation.'
        Write-Output 'Bootstrap: second explicit install, sibling installation left intact.'
    }

    if ($DisposableProfile -or $RedirectedLocalAppData) {
        $setup = Join-Path $foreign 'ExoLauncher-Setup.exe'
        & (Join-Path $launcher 'setup\build.ps1') -Engine $wrapped -Out $setup -JoinOnly
        $foreignAttempt = Start-Process -FilePath $setup -ArgumentList ('/S /ROOT="' + $foreign + '"') -Wait -PassThru
        Assert-True ($foreignAttempt.ExitCode -ne 0) 'Joined setup accepted a foreign explicit root.'
        Initialize-LegacyInstall $default
        $legacyApp = Join-Path $default 'app'
        $legacyKey = Open-RegistryKey "$registry\Uninstall\ExoLauncher" -Create
        $legacyAppKey = Open-RegistryKey "$registry\App Paths\ExoLauncher.exe" -Create
        try {
            $legacyKey.SetValue('InstallLocation', $legacyApp)
            $legacyKey.SetValue('DisplayVersion', '4.2.0')
            $legacyAppKey.SetValue('', (Join-Path $legacyApp 'ExoLauncher.exe'))
        } finally { $legacyKey.Dispose(); $legacyAppKey.Dispose() }
        $registered = Get-Registration $default
        Assert-True (-not (Test-Path (Join-Path $foreign 'app'))) 'Fresh setup targeted Downloads.'
        $updates = Join-Path $default 'updates'
        New-Item -ItemType Directory -Path $updates | Out-Null
        $cached = Join-Path $updates 'ExoLauncher-Setup-1.exe'
        & (Join-Path $launcher 'setup\build.ps1') -Engine $wrapped -Out $cached -JoinOnly
        $env:EXO_PROBE_RECEIPT_ROOT = $default
        $env:EXO_PROBE_VERSION = '4.2.1'
        $env:EXO_PROBE_FILE = Join-Path $work 'reopened.txt'
        $update = Start-Process -FilePath $cached -ArgumentList '/UPDATE' -WorkingDirectory $updates -PassThru
        Wait-Until { $update.HasExited } 'The old /UPDATE handoff did not finish.' 45
        if (-not (Test-Path (Join-Path $default 'VERSION'))) {
            Get-Content (Join-Path $default 'update-result.json') -Raw -ErrorAction SilentlyContinue | Out-Host
        }
        Assert-LegacyUpdate $default
        Assert-True (-not (Test-Path (Join-Path $updates 'app'))) 'The update installed an app in its cache.'
        Assert-True (Test-Path $env:EXO_PROBE_FILE) 'The replacement was not opened.'
        Assert-True (@(Get-ChildItem $default -Directory -Filter 'app.previous-*').Count -eq 1) 'Update did not retain the prior app.'
        Assert-True ((Get-Registration $default).key -eq $registered.key) 'Update retargeted the installation registration.'
        foreach ($name in 'VERSION','Exo.exe','update-error.log') {
            Assert-True ((Get-FileHash -LiteralPath (Join-Path $foreign $name)).Hash -ceq $sentinels[$name]) "Setup modified Downloads\$name."
        }
        Remove-Item Env:EXO_PROBE_RECEIPT_ROOT, Env:EXO_PROBE_VERSION, Env:EXO_PROBE_FILE
        $registered = Get-Registration $default
        Test-Uninstall $default $registered 'ExoSetup.exe'
        Assert-True (Test-Path (Join-Path $default 'settings.json')) 'The uninstaller did not retain the default root.'
        $install = Start-Process -FilePath $setup -ArgumentList '/S' -Wait -PassThru
        Assert-True ($install.ExitCode -eq 0) 'Reinstall over data retained by this build failed.'
        Assert-True ([IO.File]::ReadAllText((Join-Path $default 'settings.json')) -ceq '{"legacy":true}') 'Reinstall changed user settings.'
        Write-Output 'Cached /UPDATE migrated 4.2.0; clicked Uninstall and reinstalled over retained settings.'

        $walkthrough = Build-Engine '4.2.1' $true $walkthroughRoot
        $walkthroughSetup = Join-Path $work 'WalkthroughSetup.exe'
        & (Join-Path $launcher 'setup\build.ps1') -Engine $walkthrough -Out $walkthroughSetup -JoinOnly
        New-Item -ItemType Directory -Path $walkthroughSibling -Force | Out-Null
        Invoke-Engine $plain $walkthroughSibling $true
        $walkthroughEntry = Get-Registration $walkthroughSibling
        $defaultEntry = Get-Registration $default
        $defaultBefore = Get-Snapshot $default $defaultEntry 1
        $siblingBefore = Get-Snapshot $walkthroughSibling $walkthroughEntry
        foreach ($arguments in @('/S', ('/S /ROOT="' + $walkthroughSibling + '"'))) {
            $attempt = Start-Process -FilePath $walkthroughSetup -ArgumentList $arguments -PassThru -Wait
            Assert-True ($attempt.ExitCode -ne 0) "Walkthrough accepted a mismatching root: $arguments"
            Assert-True ((Get-Snapshot $default $defaultEntry 1) -ceq $defaultBefore) 'Walkthrough modified the default root or shell state.'
            Assert-True ((Get-Snapshot $walkthroughSibling $walkthroughEntry) -ceq $siblingBefore) 'Walkthrough modified the sibling root or shell state.'
        }
        Invoke-Engine $walkthrough $walkthroughRoot $true
        $null = Get-Registration $walkthroughRoot
        Write-Output 'Joined walkthrough refused the default and explicitly mismatching roots; its compiled root installed.'

        Remove-Item -LiteralPath (Join-Path $default 'app\ExoLauncher.exe')
        [IO.File]::WriteAllText((Join-Path $default 'app\broken-sentinel'), 'preserve this failed app tree')
        $repair = Start-Process -FilePath $setup -ArgumentList '/S' -Wait -PassThru
        Assert-True ($repair.ExitCode -eq 0 -and (Test-Path (Join-Path $default 'app\ExoLauncher.exe'))) 'Default-root repair failed.'
        Assert-True ([IO.File]::ReadAllText((Join-Path $default 'settings.json')) -ceq '{"legacy":true}') 'Repair changed user settings.'
        Write-Output 'Default-root setup repaired a nonempty app folder with no executable.'
    }
} catch {
    Write-Error -ErrorRecord $_ -ErrorAction Continue
    throw
} finally {
    Remove-Item Env:EXO_PROBE_RECEIPT_GATE -ErrorAction SilentlyContinue
    if ($DisposableProfile -and (Test-Path -LiteralPath $default)) { Remove-Item -LiteralPath $default -Recurse -Force }
    $env:LOCALAPPDATA = $originalLocalAppData
    $env:TEMP = $originalTemp
    $env:TMP = $originalTmp
    $fullWork = [IO.Path]::GetFullPath($work)
    $extendedWork = if ($fullWork.StartsWith('\\')) { '\\?\UNC\' + $fullWork.Substring(2) } else { '\\?\' + $fullWork }
    $cleanupDeadline = [DateTime]::UtcNow.AddSeconds(12)
    while (Test-Path -LiteralPath $work) {
        Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
        if (-not (Test-Path -LiteralPath $work)) { break }
        try { [IO.Directory]::Delete($extendedWork, $true) }
        catch {
            if ([DateTime]::UtcNow -ge $cleanupDeadline) { throw }
            Start-Sleep -Milliseconds 125
        }
    }
}
