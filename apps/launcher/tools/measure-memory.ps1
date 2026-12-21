# Memory, CPU, handle and cold-launch measurement for Exo Launcher (passive or -Measure mode).
# Usage: pwsh -File tools\measure-memory.ps1 [-Label after] [-OutputPath out.json]
#        pwsh -File tools\measure-memory.ps1 -Measure [-ColdLaunches 3] [-IdleSeconds 30] [-CompareWith before.json] [-OutputPath after.json]
param(
    [string]$Label = '',
    [int]$ExoProcessId = 0,
    [int]$UiProcessId = 0,
    [ValidateRange(1, 60)][int]$SampleSeconds = 5,
    [string]$OutputPath = '',
    [switch]$Measure,
    [ValidateRange(1, 20)][int]$ColdLaunches = 3,
    [ValidateRange(1, 600)][int]$IdleSeconds = 30,
    [ValidateRange(0, 600)][int]$SettleSeconds = 10,
    [string]$AppDir = '',
    [string]$DataDir = '',
    [string]$CompareWith = '',
    [switch]$CheckGuardsOnly,
    [string]$GameSignalName = 'Local\ExoLauncher.GameRunning',
    [string]$VoiceSignalName = 'Local\ExoLauncher.VoiceCall',
    [ValidateRange(5, 120)][int]$WindowTimeoutSeconds = 30
)

$ErrorActionPreference = 'Stop'
if ($OutputPath -and -not (Test-Path -LiteralPath (Split-Path -Parent ([IO.Path]::GetFullPath($OutputPath))) -PathType Container)) {
    throw 'The output directory must already exist.'
}
if ($OutputPath -and (Test-Path -LiteralPath $OutputPath)) { throw 'Choose a new output filename; captured measurements are not overwritten.' }

if (-not ('ExoResourceWindows' -as [type])) {
    Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class ExoResourceWindows {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }
    private delegate bool Callback(IntPtr window, IntPtr state);
    [DllImport("user32.dll")] private static extern bool EnumWindows(Callback callback, IntPtr state);
    [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr window, uint command);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr window, System.Text.StringBuilder text, int maxCount);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, System.Text.StringBuilder text, int maxCount);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr window, out RECT rect);
    public static IntPtr MainWindow(int targetPid, IntPtr fallback) {
        IntPtr exact = IntPtr.Zero, visible = IntPtr.Zero, any = IntPtr.Zero;
        var cls = new System.Text.StringBuilder(128);
        var title = new System.Text.StringBuilder(256);
        EnumWindows((window, state) => {
            GetWindowThreadProcessId(window, out var pid);
            if ((int)pid != targetPid) return true;
            cls.Clear();
            GetClassName(window, cls, cls.Capacity);
            if (cls.ToString() != "WinUIDesktopWin32WindowClass") return true;
            if (any == IntPtr.Zero) any = window;
            if (visible == IntPtr.Zero && IsWindowVisible(window)) visible = window;
            title.Clear();
            GetWindowText(window, title, title.Capacity);
            if (title.ToString() == "Exo Launcher") { exact = window; return false; }
            return true;
        }, IntPtr.Zero);
        return exact != IntPtr.Zero ? exact : (visible != IntPtr.Zero ? visible : (any != IntPtr.Zero ? any : fallback));
    }
    public static IntPtr VisibleAppWindow(int targetPid) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, state) => {
            GetWindowThreadProcessId(window, out var pid);
            if ((int)pid != targetPid) return true;
            if (!IsWindowVisible(window)) return true;
            if (GetWindowRect(window, out var r) && (r.Right - r.Left) > 80 && (r.Bottom - r.Top) > 80) {
                found = window;
                return false;
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static uint ForegroundProcess() {
        GetWindowThreadProcessId(GetForegroundWindow(), out var pid);
        return pid;
    }
    public static uint[] OwnedProcesses(IntPtr owner) {
        var ids = new HashSet<uint>();
        if (!EnumWindows((window, state) => {
            if (GetWindow(window, 4) == owner) {
                GetWindowThreadProcessId(window, out var pid);
                ids.Add(pid);
            }
            return true;
        }, IntPtr.Zero)) throw new InvalidOperationException("Window ownership could not be enumerated.");
        var result = new uint[ids.Count];
        ids.CopyTo(result);
        return result;
    }
}
'@
}

function Test-NamedEventSignaled([string]$EventName) {
    if ([string]::IsNullOrWhiteSpace($EventName)) { return $false }
    $ev = $null
    try {
        if ([System.Threading.EventWaitHandle]::TryOpenExisting($EventName, [ref]$ev)) {
            return $ev.WaitOne(0)
        }
    } catch {
        return $false
    } finally {
        if ($ev) { $ev.Dispose() }
    }
    return $false
}

function Get-LibraryInstallDirs([string]$ResolvedDataDir) {
    $dirs = [Collections.Generic.List[string]]::new()
    $cachePath = Join-Path $ResolvedDataDir 'library-cache.json'
    if (-not (Test-Path -LiteralPath $cachePath)) { return @() }
    try {
        $raw = Get-Content -LiteralPath $cachePath -Raw | ConvertFrom-Json
        $items = if ($raw -is [System.Array]) { $raw } elseif ($raw.games) { @($raw.games) } elseif ($raw.Games) { @($raw.Games) } else { @() }
        foreach ($g in $items) {
            foreach ($prop in @('installPath', 'InstallPath', 'installDir', 'InstallDir')) {
                $val = $g.$prop
                if ($val -and -not [string]::IsNullOrWhiteSpace([string]$val)) {
                    $norm = [IO.Path]::GetFullPath([string]$val).TrimEnd('\') + '\'
                    if ($norm.Length -gt 6 -and -not $dirs.Contains($norm)) { $dirs.Add($norm) }
                }
            }
        }
    } catch { }
    return $dirs.ToArray()
}

function Get-DiscordCaptureState {
    $ids = @(Get-Process -Name Discord,DiscordPTB,DiscordCanary,DiscordDevelopment -ErrorAction SilentlyContinue | ForEach-Object Id)
    if (!$ids.Count) { return 'idle' }
    try {
        if (-not ('ExoRestartAudio' -as [type])) {
            $src = Join-Path (Split-Path $PSScriptRoot -Parent) 'ExoLauncher'
            Add-Type -CompilerOptions '/nullable:enable' -Path @(
                (Join-Path $src 'Helpers\CoreAudioInterop.cs')
                (Join-Path $src 'Services\DiscordHost\DiscordAudioBusy.cs')
                (Join-Path $PSScriptRoot 'ExoRestartAudio.cs')
            )
        }
        return [ExoRestartAudio]::Capture([int[]]$ids)
    } catch {
        return 'unknown'
    }
}

function Test-RestartSafetyGuard {
    param(
        [string]$ResolvedAppDir,
        [string]$ResolvedDataDir,
        [string]$GameEvent,
        [string]$VoiceEvent
    )
    $reasons = [Collections.Generic.List[string]]::new()

    if ($env:EXO_MEASURE_FORCE_GAME_RUNNING -eq '1') {
        $reasons.Add('game: forced via EXO_MEASURE_FORCE_GAME_RUNNING=1')
    }
    if (Test-NamedEventSignaled $GameEvent) {
        $reasons.Add("game: named event '$GameEvent' is signaled")
    }

    $installDirs = @(Get-LibraryInstallDirs $ResolvedDataDir)
    if ($installDirs.Count -gt 0) {
        $appPrefix = $ResolvedAppDir.TrimEnd('\') + '\'
        $procs = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | Where-Object { $_.ExecutablePath })
        foreach ($p in $procs) {
            $exe = [string]$p.ExecutablePath
            if ($exe.StartsWith($appPrefix, [StringComparison]::OrdinalIgnoreCase)) { continue }
            foreach ($dir in $installDirs) {
                if ($exe.StartsWith($dir, [StringComparison]::OrdinalIgnoreCase)) {
                    $reasons.Add("game: running library game process '$($p.Name)' ($exe)")
                    break
                }
            }
        }
    }

    if ($env:EXO_MEASURE_FORCE_VOICE_CALL -eq '1') {
        $reasons.Add('voice: forced via EXO_MEASURE_FORCE_VOICE_CALL=1')
    }
    if (Test-NamedEventSignaled $VoiceEvent) {
        $reasons.Add("voice: named event '$VoiceEvent' is signaled")
    }

    $capture = Get-DiscordCaptureState
    if ($capture -ne 'idle') { $reasons.Add("voice: Discord microphone capture is $capture") }

    $exoPids = @(Get-Process ExoLauncher -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Id)
    if ($exoPids.Count -gt 0) {
        $udp = @(Get-NetUDPEndpoint -ErrorAction SilentlyContinue | Where-Object { $exoPids -contains $_.OwningProcess })
        if ($udp.Count -gt 0) {
            $first = $udp[0]
            $reasons.Add("voice: ExoLauncher PID $($first.OwningProcess) holds active UDP voice socket (port $($first.LocalPort))")
        }
    }

    $micRoot = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged'
    if (Test-Path -LiteralPath $micRoot) {
        foreach ($item in (Get-ChildItem -LiteralPath $micRoot -ErrorAction SilentlyContinue)) {
            $childName = $item.PSChildName
            if ($childName -notmatch 'ExoLauncher\.exe|exo-ui\.exe') { continue }
            $props = Get-ItemProperty -LiteralPath $item.PSPath -ErrorAction SilentlyContinue
            if ($props -and $props.LastUsedTimeStart -gt 0 -and $props.LastUsedTimeStop -eq 0) {
                $reasons.Add("voice: active microphone capture session for $childName")
            }
        }
    }

    return [pscustomobject]@{
        SafeToRestart = ($reasons.Count -eq 0)
        Reasons = @($reasons | Sort-Object -Unique)
    }
}

function Get-Percentile([double[]]$SortedValues, [double]$Pct) {
    if ($SortedValues.Count -eq 0) { return 0.0 }
    if ($SortedValues.Count -eq 1) { return [Math]::Round($SortedValues[0], 2) }
    $idx = [Math]::Ceiling(($Pct / 100.0) * $SortedValues.Count) - 1
    $idx = [Math]::Max(0, [Math]::Min($SortedValues.Count - 1, [int]$idx))
    return [Math]::Round($SortedValues[$idx], 2)
}

function Stop-AppProcesses([string]$ResolvedAppDir) {
    $appPrefix = $ResolvedAppDir.TrimEnd('\') + '\'
    [ExoRestart]::RequestExit($ResolvedAppDir)
    $targets = @(Get-Process ExoLauncher -ErrorAction SilentlyContinue | Where-Object {
        $_.Path -and [IO.Path]::GetFullPath($_.Path) -eq (Join-Path $ResolvedAppDir 'ExoLauncher.exe')
    })
    foreach ($p in $targets) { try { [void]$p.CloseMainWindow() } catch { } }
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    while ([DateTime]::UtcNow -lt $deadline) {
        $still = @(Get-Process -ErrorAction SilentlyContinue | Where-Object {
            $_.Path -and [IO.Path]::GetFullPath($_.Path).StartsWith($appPrefix, [StringComparison]::OrdinalIgnoreCase)
        })
        if ($still.Count -eq 0) { return }
        Start-Sleep -Milliseconds 200
    }
    $left = @(Get-Process -ErrorAction SilentlyContinue | Where-Object {
        $_.Path -and [IO.Path]::GetFullPath($_.Path).StartsWith($appPrefix, [StringComparison]::OrdinalIgnoreCase)
    })
    if ($left.Count -gt 0) {
        $desc = ($left | ForEach-Object { "$($_.ProcessName)#$($_.Id)" }) -join ', '
        throw "Could not cleanly stop Exo processes under $ResolvedAppDir ($desc); refusing to force-kill."
    }
}

function Get-ExoCustodians {
    Get-CimInstance Win32_Process -Filter "Name='ExoLauncher.exe'" -Property ProcessId,ParentProcessId,CommandLine |
        Where-Object { $_.CommandLine -match '(?:^|\s)"?--discord-custodian"?(?:\s|$)' } |
        Select-Object ProcessId,ParentProcessId
}

function Read-ProcessSnapshot([int]$TargetPid) {
    $proc = Get-Process -Id $TargetPid -ErrorAction Stop
    try {
        $proc.Refresh()
        return [pscustomobject]@{
            Pid = $TargetPid
            Name = $proc.ProcessName
            StartedUtcTicks = $proc.StartTime.ToUniversalTime().Ticks
            WorkingSetBytes = $proc.WorkingSet64
            PrivateBytes = $proc.PrivateMemorySize64
            Handles = $proc.HandleCount
            Threads = $proc.Threads.Count
            CpuMilliseconds = $proc.TotalProcessorTime.TotalMilliseconds
            Timestamp = [Diagnostics.Stopwatch]::GetTimestamp()
        }
    } finally {
        $proc.Dispose()
    }
}

function Build-Comparison($BaselineObj, $CurrentObj) {
    if (-not $BaselineObj) { return $null }
    $baseLaunch = $BaselineObj.LaunchToWindow.MedianMs
    $curLaunch = $CurrentObj.LaunchToWindow.MedianMs
    $launchDelta = if ($null -ne $baseLaunch -and $null -ne $curLaunch) { [Math]::Round($curLaunch - $baseLaunch, 2) } else { $null }
    $launchPct = if ($baseLaunch -and $baseLaunch -gt 0 -and $null -ne $curLaunch) { [Math]::Round((($curLaunch - $baseLaunch) / $baseLaunch) * 100.0, 2) } else { $null }

    $baseTargets = @{}
    foreach ($t in @($BaselineObj.Targets)) { $baseTargets[$t.Proc] = $t }
    $targetDeltas = @()
    foreach ($t in @($CurrentObj.Targets)) {
        $b = $baseTargets[$t.Proc]
        if ($b -and $b.Present -and $t.Present) {
            $targetDeltas += [pscustomobject]@{
                Proc = $t.Proc
                PrivateMBDelta = [Math]::Round($t.PrivateMB - $b.PrivateMB, 2)
                WorkingSetMBDelta = [Math]::Round($t.WorkingSetMB - $b.WorkingSetMB, 2)
                HandlesDelta = $t.Handles - $b.Handles
                ThreadsDelta = $t.Threads - $b.Threads
                CpuPercentDelta = [Math]::Round($t.CpuPercentOneCore - $b.CpuPercentOneCore, 3)
            }
        }
    }
    return [pscustomobject]@{
        BaselineLabel = $BaselineObj.Label
        BaselineSampledAtUtc = $BaselineObj.SampledAtUtc
        LaunchToWindowMedianDeltaMs = $launchDelta
        LaunchToWindowMedianDeltaPct = $launchPct
        Targets = $targetDeltas
    }
}

if ($CheckGuardsOnly -or $Measure) {
    $resolvedDataDir = if ($DataDir) { [IO.Path]::GetFullPath($DataDir) } else { Join-Path $env:LOCALAPPDATA 'ExoLauncher' }
    $resolvedAppDir = if ($AppDir) { [IO.Path]::GetFullPath($AppDir) } else { Join-Path $resolvedDataDir 'app' }
    $guard = Test-RestartSafetyGuard -ResolvedAppDir $resolvedAppDir -ResolvedDataDir $resolvedDataDir -GameEvent $GameSignalName -VoiceEvent $VoiceSignalName

    if ($CheckGuardsOnly) {
        $guardOut = [pscustomobject]@{
            Mode = 'guard-check'
            AppDir = $resolvedAppDir
            SafeToRestart = $guard.SafeToRestart
            Reasons = $guard.Reasons
        }
        $guardOut | ConvertTo-Json -Depth 4
        if (-not $guard.SafeToRestart) { exit 2 }
        exit 0
    }

    if (-not $guard.SafeToRestart) {
        [Console]::Error.WriteLine("Refusing to restart Exo Launcher: $($guard.Reasons -join '; ')")
        exit 2
    }

    $exoExe = Join-Path $resolvedAppDir 'ExoLauncher.exe'
    if (-not (Test-Path -LiteralPath $exoExe)) {
        throw "ExoLauncher.exe not found at $exoExe"
    }

    $baselineObj = $null
    if ($CompareWith) {
        if (-not (Test-Path -LiteralPath $CompareWith)) { throw "CompareWith file not found: $CompareWith" }
        $baselineObj = Get-Content -LiteralPath $CompareWith -Raw | ConvertFrom-Json
    }

    if (-not ('ExoRestart' -as [type])) { Add-Type -Path (Join-Path $PSScriptRoot 'ExoRestart.cs') }
    $launchRuns = [Collections.Generic.List[psobject]]::new()
    $lastExoPid = 0
    $lastUiPid = 0
    $appPrefix = $resolvedAppDir.TrimEnd('\') + '\'

    for ($run = 1; $run -le $ColdLaunches; $run++) {
        $recheck = Test-RestartSafetyGuard -ResolvedAppDir $resolvedAppDir -ResolvedDataDir $resolvedDataDir -GameEvent $GameSignalName -VoiceEvent $VoiceSignalName
        if (-not $recheck.SafeToRestart) {
            [Console]::Error.WriteLine("Refusing to restart Exo Launcher before launch #${run}: $($recheck.Reasons -join '; ')")
            exit 2
        }
        Stop-AppProcesses $resolvedAppDir
        $launchStartedUtc = [DateTime]::UtcNow.AddMilliseconds(-50)
        $sw = [Diagnostics.Stopwatch]::StartNew()
        $startedHost = Start-Process -FilePath $exoExe -WorkingDirectory $resolvedAppDir -PassThru
        $deadline = [DateTime]::UtcNow.AddSeconds($WindowTimeoutSeconds)
        $foundUiPid = 0
        $windowMs = $null
        while ([DateTime]::UtcNow -lt $deadline) {
            $uiProcs = @(Get-Process 'exo-ui' -ErrorAction SilentlyContinue | Where-Object {
                try {
                    $_.Path -and [IO.Path]::GetFullPath($_.Path).StartsWith($appPrefix, [StringComparison]::OrdinalIgnoreCase) -and $_.StartTime.ToUniversalTime() -ge $launchStartedUtc
                } catch { $false }
            })
            foreach ($u in $uiProcs) {
                $hwnd = [ExoResourceWindows]::VisibleAppWindow($u.Id)
                if ($hwnd -ne [IntPtr]::Zero) {
                    $sw.Stop()
                    $windowMs = [Math]::Round($sw.Elapsed.TotalMilliseconds, 2)
                    $foundUiPid = $u.Id
                    break
                }
            }
            if ($null -ne $windowMs) { break }
            Start-Sleep -Milliseconds 25
        }
        if ($null -eq $windowMs) {
            throw "Cold launch #${run} timed out after ${WindowTimeoutSeconds}s waiting for a visible exo-ui window."
        }
        $lastExoPid = $startedHost.Id
        $lastUiPid = $foundUiPid
        $launchRuns.Add([pscustomobject]@{
            Run = $run
            ExoPid = $lastExoPid
            UiPid = $lastUiPid
            LaunchToWindowMs = $windowMs
        })
        if ($run -lt $ColdLaunches) { Start-Sleep -Milliseconds 500 }
    }

    if ($SettleSeconds -gt 0) { Start-Sleep -Seconds $SettleSeconds }

    $targetNames = @('exo-ui', 'ExoLauncher', 'ExoCapture', 'custodian')
    $pidByTarget = @{ 'ExoLauncher' = $lastExoPid; 'exo-ui' = $lastUiPid }
    $capture = Get-CimInstance Win32_Process -Filter "ParentProcessId=$lastExoPid AND Name='ExoCapture.exe'" |
        Where-Object { $_.ExecutablePath -and [IO.Path]::GetFullPath($_.ExecutablePath).StartsWith($appPrefix, [StringComparison]::OrdinalIgnoreCase) } |
        Select-Object -First 1
    if ($capture) { $pidByTarget['ExoCapture'] = [int]$capture.ProcessId }
    $keeper = Get-ExoCustodians | Where-Object ParentProcessId -eq $lastExoPid | Select-Object -First 1
    if ($keeper) { $pidByTarget['custodian'] = [int]$keeper.ProcessId }


    $beforeSnap = @{}
    foreach ($tName in $targetNames) {
        if ($pidByTarget.ContainsKey($tName)) {
            $beforeSnap[$tName] = Read-ProcessSnapshot $pidByTarget[$tName]
        }
    }

    $idleWatch = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Seconds $IdleSeconds
    $idleWatch.Stop()

    $targetResults = @()
    foreach ($tName in $targetNames) {
        if (-not $beforeSnap.ContainsKey($tName)) {
            $targetResults += [pscustomobject]@{
                Proc = $tName
                Present = $false
                Pid = $null
                WorkingSetBytes = 0L
                WorkingSetMB = 0.0
                PrivateBytes = 0L
                PrivateMB = 0.0
                Handles = 0
                HandlesStart = 0
                HandlesDelta = 0
                Threads = 0
                CpuPercentOneCore = 0.0
            }
            continue
        }
        $b = $beforeSnap[$tName]
        $a = Read-ProcessSnapshot $b.Pid
        $elapsedMs = ($a.Timestamp - $b.Timestamp) * 1000.0 / [Diagnostics.Stopwatch]::Frequency
        $cpuPct = if ($a.StartedUtcTicks -eq $b.StartedUtcTicks -and $a.CpuMilliseconds -ge $b.CpuMilliseconds -and $elapsedMs -gt 0) {
            [Math]::Round(($a.CpuMilliseconds - $b.CpuMilliseconds) / $elapsedMs * 100.0, 3)
        } else { 0.0 }
        $targetResults += [pscustomobject]@{
            Proc = $tName
            Present = $true
            Pid = $a.Pid
            WorkingSetBytes = $a.WorkingSetBytes
            WorkingSetMB = [Math]::Round($a.WorkingSetBytes / 1MB, 2)
            PrivateBytes = $a.PrivateBytes
            PrivateMB = [Math]::Round($a.PrivateBytes / 1MB, 2)
            Handles = $a.Handles
            HandlesStart = $b.Handles
            HandlesDelta = ($a.Handles - $b.Handles)
            Threads = $a.Threads
            CpuPercentOneCore = $cpuPct
        }
    }

    $sortedMs = @($launchRuns | ForEach-Object { [double]$_.LaunchToWindowMs } | Sort-Object)
    $meanMs = [Math]::Round((($sortedMs | Measure-Object -Average).Average), 2)
    $launchSummary = [pscustomobject]@{
        Count = $sortedMs.Count
        MinMs = [Math]::Round($sortedMs[0], 2)
        MedianMs = Get-Percentile $sortedMs 50
        P95Ms = Get-Percentile $sortedMs 95
        MaxMs = [Math]::Round($sortedMs[$sortedMs.Count - 1], 2)
        MeanMs = $meanMs
        Runs = $launchRuns.ToArray()
    }

    $presentTargets = @($targetResults | Where-Object { $_.Present })
    $totals = [pscustomobject]@{
        WorkingSetMB = [Math]::Round((($presentTargets | Measure-Object WorkingSetBytes -Sum).Sum / 1MB), 2)
        PrivateMB = [Math]::Round((($presentTargets | Measure-Object PrivateBytes -Sum).Sum / 1MB), 2)
        Handles = [int](($presentTargets | Measure-Object Handles -Sum).Sum)
        Threads = [int](($presentTargets | Measure-Object Threads -Sum).Sum)
        CpuPercentOneCore = [Math]::Round((($presentTargets | Measure-Object CpuPercentOneCore -Sum).Sum), 3)
    }

    $measureResult = [pscustomobject]@{
        SchemaVersion = 2
        Mode = 'measure'
        Label = $Label
        SampledAtUtc = [DateTime]::UtcNow.ToString('o')
        AppDir = $resolvedAppDir
        SettleSeconds = $SettleSeconds
        IdleWindowSeconds = [Math]::Round($idleWatch.Elapsed.TotalSeconds, 3)
        LaunchToWindow = $launchSummary
        Targets = $targetResults
        Totals = $totals
        Comparison = $null
    }
    if ($baselineObj) {
        $measureResult.Comparison = Build-Comparison $baselineObj $measureResult
    }
    $jsonText = $measureResult | ConvertTo-Json -Depth 6
    if ($OutputPath) { $jsonText | Set-Content -LiteralPath $OutputPath -Encoding utf8 }
    $jsonText
    exit 0
}

$custodians = @(Get-ExoCustodians)
$hosts = @(Get-Process ExoLauncher -ErrorAction Stop | Where-Object {
    $_.Id -notin $custodians.ProcessId -and (-not $ExoProcessId -or $_.Id -eq $ExoProcessId)
})
if ($hosts.Count -ne 1) { throw 'Select one running Exo instance with -ExoProcessId.' }
$main = $hosts[0]
$mainWindow = [ExoResourceWindows]::MainWindow($main.Id, $main.MainWindowHandle)
$mainStarted = $main.StartTime.ToUniversalTime().Ticks
$all = @(Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, ExecutablePath, CreationDate)
$byId = @{}
$children = @{}
foreach ($entry in $all) {
    $byId[[int]$entry.ProcessId] = $entry
    $parentId = [int]$entry.ParentProcessId
    if (-not $children.ContainsKey($parentId)) { $children[$parentId] = [Collections.Generic.List[int]]::new() }
    $children[$parentId].Add([int]$entry.ProcessId)
}
function Get-TreeIds([int]$RootId) {
    $seen = [Collections.Generic.HashSet[int]]::new()
    $queue = [Collections.Generic.Queue[int]]::new()
    $queue.Enqueue($RootId)
    while ($queue.Count) {
        $current = $queue.Dequeue()
        if (-not $seen.Add($current)) { continue }
        $current
        foreach ($childId in $children[$current]) {
            if ($byId[$childId].CreationDate -ge $byId[$current].CreationDate) { $queue.Enqueue($childId) }
        }
    }
}
$issues = [Collections.Generic.List[string]]::new()
$membership = @{}
$membership[$main.Id] = 'exo'
if ($UiProcessId -gt 0 -and $byId.ContainsKey($UiProcessId)) {
    $membership[$UiProcessId] = 'exo-ui'
}
$owned = if ($mainWindow -ne [IntPtr]::Zero) { @([ExoResourceWindows]::OwnedProcesses($mainWindow) | Sort-Object -Unique) } else { @() }
$hostedTrees = [Collections.Generic.HashSet[int]]::new()
$nativeCohorts = @{
    'exo-ui.exe'     = 'exo-ui'
    'ExoCapture.exe' = 'capture'
}
foreach ($candidateId in @(Get-TreeIds $main.Id)) {
    if ($hostedTrees.Contains($candidateId) -or $membership.ContainsKey($candidateId)) { continue }
    $candidate = $byId[$candidateId]
    if ($candidate.Name -eq 'ExoLauncher.exe' -and $candidateId -in $custodians.ProcessId) {
        $membership[$candidateId] = 'custodian'
        continue
    }
    if ($nativeCohorts.ContainsKey($candidate.Name)) {
        $membership[$candidateId] = $nativeCohorts[$candidate.Name]
        continue
    }
    if ($candidate.Name -ne 'msedgewebview2.exe') { continue }
    if (-not $candidate.ExecutablePath) { $issues.Add("WebView process $candidateId path is unreadable."); continue }
    if ($candidate.ExecutablePath -match '\\Microsoft\\EdgeWebView\\Application\\') { $membership[$candidateId] = 'webview' }
}
if ($mainWindow -eq [IntPtr]::Zero -and -not ($membership.Values -contains 'exo-ui')) {
    throw 'Exo has no main window and no native exo-ui process; wait until startup completes.'
}
function Read-Members {
    foreach ($memberId in ($membership.Keys | Sort-Object)) {
        try {
            $process = Get-Process -Id $memberId -ErrorAction Stop
            try {
                $started = $process.StartTime.ToUniversalTime().Ticks
                if ([Math]::Abs(($process.StartTime.ToUniversalTime() - $byId[$memberId].CreationDate.ToUniversalTime()).TotalMilliseconds) -gt 1) {
                    $issues.Add("Process $memberId identity changed."); continue
                }
                $process.Refresh()
                [pscustomobject]@{
                    Pid = $memberId; StartedUtcTicks = $started; Group = $membership[$memberId]; Name = $process.ProcessName
                    WorkingSetBytes = $process.WorkingSet64; PrivateBytes = $process.PrivateMemorySize64
                    Handles = $process.HandleCount
                    CpuMilliseconds = $process.TotalProcessorTime.TotalMilliseconds
                    SampleTimestamp = [Diagnostics.Stopwatch]::GetTimestamp(); Threads = $process.Threads.Count
                }
            }
            finally { $process.Dispose() }
        }
        catch { $issues.Add("Process $memberId could not be sampled.") }
    }
}
$foregroundBefore = [ExoResourceWindows]::ForegroundProcess()
$clock = [Diagnostics.Stopwatch]::StartNew()
$before = @(Read-Members)
Start-Sleep -Seconds $SampleSeconds
$after = @(Read-Members)
$clock.Stop()
$foregroundAfter = [ExoResourceWindows]::ForegroundProcess()
$beforeById = @{}
foreach ($row in $before) { $beforeById[$row.Pid] = $row }
$rows = @($after | ForEach-Object {
        $prior = $beforeById[$_.Pid]
        $cpu = if ($prior -and $prior.StartedUtcTicks -eq $_.StartedUtcTicks -and $_.CpuMilliseconds -ge $prior.CpuMilliseconds) {
            $elapsedMilliseconds = ($_.SampleTimestamp - $prior.SampleTimestamp) * 1000.0 / [Diagnostics.Stopwatch]::Frequency
            [Math]::Round(($_.CpuMilliseconds - $prior.CpuMilliseconds) / $elapsedMilliseconds * 100, 3)
        }
        else { $issues.Add("Process $($_.Pid) has no comparable CPU sample."); $null }
        $_ | Add-Member CpuPercentOneCore $cpu -PassThru
    })
$main.Refresh()
if ($main.HasExited -or $main.StartTime.ToUniversalTime().Ticks -ne $mainStarted) { throw 'Exo exited or restarted during measurement.' }
$mainWindowAfter = [ExoResourceWindows]::MainWindow($main.Id, $main.MainWindowHandle)
$ownedAfter = if ($mainWindowAfter -ne [IntPtr]::Zero) { @([ExoResourceWindows]::OwnedProcesses($mainWindowAfter) | Sort-Object -Unique) } else { @() }
if (($owned -join ',') -ne ($ownedAfter -join ',')) { $issues.Add('Owned windows changed during measurement; repeat in a stable room.') }
$allAfter = @(Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, CreationDate)
foreach ($entry in $allAfter) {
    $previous = $byId[[int]$entry.ProcessId]
    if ($membership.ContainsKey([int]$entry.ParentProcessId) -and
        (-not $previous -or $entry.CreationDate -ne $previous.CreationDate)) {
        $issues.Add('A managed process started a new child during measurement; repeat in a stable room.')
    }
}
$groups = @($rows | Group-Object Group | ForEach-Object {
        [pscustomobject]@{
            Key = $_.Name; Processes = $_.Count
            WorkingSetBytes = ($_.Group | Measure-Object WorkingSetBytes -Sum).Sum
            PrivateBytes = ($_.Group | Measure-Object PrivateBytes -Sum).Sum
            Handles = ($_.Group | Measure-Object Handles -Sum).Sum
            CpuPercentOneCore = [Math]::Round(($_.Group | Measure-Object CpuPercentOneCore -Sum).Sum, 3)
            Threads = ($_.Group | Measure-Object Threads -Sum).Sum
        }
    })
$result = [pscustomobject]@{
    Label = $Label; SampledAtUtc = [DateTime]::UtcNow.ToString('o'); ExoPid = $main.Id
    Executable = $main.Path; UptimeSeconds = [int]((Get-Date) - $main.StartTime).TotalSeconds
    ManagedAssemblySha256 = (Get-FileHash -LiteralPath ([IO.Path]::Combine([IO.Path]::GetDirectoryName($main.Path), 'ExoLauncher.dll')) -Algorithm SHA256).Hash
    Scope = 'Exo host, native UI, Capture, Discord custodian and descendant WebViews. External clients are excluded.'
    CpuBasis = 'Percent of one logical CPU; 100 means one core fully occupied. Working sets are summed, not unique physical RAM.'
    SampleSeconds = [Math]::Round($clock.Elapsed.TotalSeconds, 3)
    ForegroundBefore = $foregroundBefore; ForegroundAfter = $foregroundAfter
    ManagedForeground = $membership.ContainsKey([int]$foregroundAfter)
    ForegroundChanged = $foregroundBefore -ne $foregroundAfter
    ExpectedProcesses = $membership.Count; ReadableProcesses = $rows.Count
    Complete = $issues.Count -eq 0 -and $before.Count -eq $membership.Count -and $rows.Count -eq $membership.Count
    Groups = $groups; Processes = $rows; Issues = @($issues | Sort-Object -Unique)
}
if ($OutputPath) { $result | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $OutputPath -Encoding utf8 }
$result | ConvertTo-Json -Depth 6
$main.Dispose()
