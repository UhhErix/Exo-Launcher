param(
    [string]$PublishDir = '',
    [string]$AppDir = '',
    [string]$NativeUiPath = '',
    [switch]$Force
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'installer\Close-ExoLauncher.ps1') -DefinitionsOnly

function Fail-Swap([string]$Reason, [int]$Code = 1, [string]$CleanupDir = '') {
    if ($CleanupDir -and (Test-Path -LiteralPath $CleanupDir)) {
        Remove-Item -LiteralPath $CleanupDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    [Console]::Error.WriteLine("swap-dev failed: $Reason")
    exit $Code
}

function Format-Bytes([long]$Bytes) {
    if ($Bytes -ge 1MB) { return ('{0:N2} MB ({1:N0} B)' -f ($Bytes / 1MB), $Bytes) }
    if ($Bytes -ge 1KB) { return ('{0:N1} KB ({1:N0} B)' -f ($Bytes / 1KB), $Bytes) }
    return ('{0:N0} B' -f $Bytes)
}

function Get-RelativeFileMap([string]$RootDir) {
    $rootFull = [IO.Path]::GetFullPath($RootDir).TrimEnd('\') + '\'
    $map = @{}
    foreach ($f in (Get-ChildItem -LiteralPath $RootDir -Recurse -File -ErrorAction SilentlyContinue)) {
        $rel = $f.FullName.Substring($rootFull.Length)
        $map[$rel] = $f
    }
    return $map
}

function Test-FilesIdentical([IO.FileInfo]$A, [IO.FileInfo]$B) {
    if ($A.Length -ne $B.Length) { return $false }
    $ha = (Get-FileHash -LiteralPath $A.FullName -Algorithm SHA256).Hash
    $hb = (Get-FileHash -LiteralPath $B.FullName -Algorithm SHA256).Hash
    return $ha -eq $hb
}

$repo = Split-Path $PSScriptRoot -Parent
$pub = if ($PublishDir) { [IO.Path]::GetFullPath($PublishDir) } else { Join-Path $repo 'ExoLauncher\bin\x64\Release\net11.0-windows10.0.26100.0\win-x64\publish' }
$installedApp = [IO.Path]::GetFullPath((Join-Path $env:LOCALAPPDATA 'ExoLauncher\app'))
$app = if ($AppDir) { [IO.Path]::GetFullPath($AppDir) } else { $installedApp }
$appParent = Split-Path $app -Parent
$nativeUi = if ($NativeUiPath) { [IO.Path]::GetFullPath($NativeUiPath) } else { Join-Path $pub 'exo-ui.exe' }

if (-not (Test-Path -LiteralPath (Join-Path $pub 'ExoLauncher.exe'))) {
    Fail-Swap "publish output is missing ExoLauncher.exe at $pub"
}
if (-not (Test-Path -LiteralPath (Join-Path $app 'ExoLauncher.exe'))) {
    Fail-Swap "installed app directory is missing ExoLauncher.exe at $app"
}
$incoming = Join-Path $appParent ('app.incoming-dev-' + [guid]::NewGuid().ToString('N'))
$previous = Join-Path $appParent ('app.previous-dev-' + [guid]::NewGuid().ToString('N'))

& robocopy $pub $incoming /E /NFL /NDL /NJH /NJS | Out-Null
if ($LASTEXITCODE -gt 7) { Fail-Swap "robocopy failed with exit code $LASTEXITCODE" 1 $incoming }
if (-not (Test-Path -LiteralPath (Join-Path $incoming 'ExoLauncher.exe'))) {
    Fail-Swap 'staged copy is missing ExoLauncher.exe' 1 $incoming
}

$nativeUiSource = 'publish'
if ($nativeUi -ne (Join-Path $pub 'exo-ui.exe') -and [IO.File]::Exists($nativeUi)) {
    Copy-Item -LiteralPath $nativeUi -Destination (Join-Path $incoming 'exo-ui.exe') -Force
    $nativeUiSource = $nativeUi
} elseif (-not [IO.File]::Exists((Join-Path $incoming 'exo-ui.exe'))) {
    Fail-Swap 'staged copy is missing exo-ui.exe' 1 $incoming
}

$installedAddons = Join-Path $app 'addons'
if (Test-Path -LiteralPath $installedAddons) {
    foreach ($addon in Get-ChildItem -LiteralPath $installedAddons -Directory) {
        $target = Join-Path $incoming ('addons\' + $addon.Name)
        if ($addon.Name -in @('lucid', 'shaders', 'mouse') -or (Test-Path -LiteralPath $target)) { continue }
        & robocopy $addon.FullName $target /E /NFL /NDL /NJH /NJS | Out-Null
        if ($LASTEXITCODE -gt 7) { Fail-Swap "robocopy of add-on $($addon.Name) failed with exit code $LASTEXITCODE" 1 $incoming }
    }
}
foreach ($setupFile in @('ExoSetup.exe', 'Uninstall.exe')) {
    $installedSetupFile = Join-Path $app $setupFile
    $stagedSetupFile = Join-Path $incoming $setupFile
    if ((Test-Path -LiteralPath $installedSetupFile) -and -not (Test-Path -LiteralPath $stagedSetupFile)) {
        Copy-Item -LiteralPath $installedSetupFile -Destination $stagedSetupFile
    }
}

$oldMap = Get-RelativeFileMap $app
$newMap = Get-RelativeFileMap $incoming
$updated = [Collections.Generic.List[psobject]]::new()
$added = [Collections.Generic.List[psobject]]::new()
$removed = [Collections.Generic.List[psobject]]::new()

foreach ($rel in ($newMap.Keys | Sort-Object)) {
    $nf = $newMap[$rel]
    if (-not $oldMap.ContainsKey($rel)) {
        $added.Add([pscustomobject]@{ Path = $rel; NewBytes = $nf.Length; OldBytes = 0L })
    } elseif (-not (Test-FilesIdentical $oldMap[$rel] $nf)) {
        $updated.Add([pscustomobject]@{ Path = $rel; NewBytes = $nf.Length; OldBytes = $oldMap[$rel].Length })
    }
}
foreach ($rel in ($oldMap.Keys | Sort-Object)) {
    if (-not $newMap.ContainsKey($rel)) {
        $removed.Add([pscustomobject]@{ Path = $rel; NewBytes = 0L; OldBytes = $oldMap[$rel].Length })
    }
}

$totalChanges = $updated.Count + $added.Count + $removed.Count
if ($totalChanges -eq 0 -and -not $Force) {
    Fail-Swap "no files changed between staged publish ($pub) and installed app ($app); rebuild before swapping or pass -Force" 2 $incoming
}

try {
    if (-not ('ExoRestart' -as [type])) { Add-Type -Path (Join-Path $PSScriptRoot 'ExoRestart.cs') }
    $guardJson = & (Join-Path $PSScriptRoot 'measure-memory.ps1') -CheckGuardsOnly -AppDir $app -DataDir $appParent
    $guardResult = $guardJson | ConvertFrom-Json
} catch {
    Fail-Swap 'Could not verify restart safety.' 2 $incoming
}
if ($LASTEXITCODE -ne 0 -or $guardResult.SafeToRestart -ne $true) {
    Fail-Swap "Restart blocked: $($guardResult.Reasons -join '; ')" 2 $incoming
}

try {
    [ExoRestart]::RequestExit($app)
} catch {
    Fail-Swap "Could not request a clean Exo exit: $($_.Exception.Message)" 1 $incoming
}
$targets = @(Get-Process ExoLauncher -ErrorAction SilentlyContinue | Where-Object { $_.Path -and [IO.Path]::GetFullPath($_.Path) -eq (Join-Path $app 'ExoLauncher.exe') })
foreach ($p in $targets) { try { [void]$p.CloseMainWindow() } catch { } }
$deadline = [DateTime]::UtcNow.AddSeconds(20)
foreach ($p in $targets) {
    $left = [int]($deadline - [DateTime]::UtcNow).TotalMilliseconds
    if ($left -gt 0) { [void]$p.WaitForExit($left) }
}

if (-not (Stop-ExoHostedLucid $app $appParent)) {
    Fail-Swap "Lucid from Exo's folder would not close. Swap canceled." 1 $incoming
}
$appPrefix = $app.TrimEnd('\') + '\'
for ($wait = 0; $wait -lt 30 -and (Get-Process | Where-Object { $_.Path -and [IO.Path]::GetFullPath($_.Path).StartsWith($appPrefix, [StringComparison]::OrdinalIgnoreCase) }); $wait++) {
    Start-Sleep -Milliseconds 500
}
$blocking = @(Get-Process | Where-Object { $_.Path -and [IO.Path]::GetFullPath($_.Path).StartsWith($appPrefix, [StringComparison]::OrdinalIgnoreCase) })
if ($blocking.Count -gt 0) {
    $names = ($blocking | ForEach-Object { "$($_.ProcessName)#$($_.Id)" }) -join ', '
    Fail-Swap "processes from Exo's folder are still running ($names). Swap canceled; no processes were killed." 1 $incoming
}

Rename-Item -LiteralPath $app -NewName (Split-Path $previous -Leaf)
try {
    Rename-Item -LiteralPath $incoming -NewName (Split-Path $app -Leaf)
}
catch {
    if (-not (Test-Path -LiteralPath $app)) { Rename-Item -LiteralPath $previous -NewName (Split-Path $app -Leaf) }
    Fail-Swap "directory rename failed: $($_.Exception.Message)" 1 $incoming
}

if (-not (Test-Path -LiteralPath (Join-Path $app 'ExoLauncher.exe'))) {
    Fail-Swap "post-swap verification failed: ExoLauncher.exe missing in $app" 1
}

if ($app -eq $installedApp) {
    $archive = Join-Path $env:LOCALAPPDATA 'ExoLauncher-backups'
    foreach ($backup in Get-ChildItem -LiteralPath $appParent -Directory -Filter 'app.previous-dev-*') {
        if ($backup.FullName -eq $previous -or $backup.Name -notmatch '^app\.previous-dev-[0-9a-f]{32}$' -or
            ($backup.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            -not [IO.File]::Exists((Join-Path $backup.FullName 'ExoLauncher.exe'))) { continue }
        try {
            [void][IO.Directory]::CreateDirectory($archive)
            [IO.Directory]::Move($backup.FullName, (Join-Path $archive $backup.Name))
            Write-Output "Archived rollback: $($backup.Name)"
        } catch {
            Write-Warning "Kept rollback at $($backup.FullName): $($_.Exception.Message)"
        }
    }
}

$totalBytes = ($newMap.Values | Measure-Object Length -Sum).Sum
Write-Output "Swapped Exo Launcher into: $app"
Write-Output "Backup folder: $previous"
Write-Output "Native UI source: $nativeUiSource"
Write-Output ("Summary: {0} updated, {1} added, {2} removed ({3} total files, {4})" -f $updated.Count, $added.Count, $removed.Count, $newMap.Count, (Format-Bytes $totalBytes))

Write-Output 'Key binaries:'
foreach ($key in @('ExoLauncher.exe', 'ExoLauncher.dll', 'exo-ui.exe')) {
    $kp = Join-Path $app $key
    if (Test-Path -LiteralPath $kp) {
        $len = (Get-Item -LiteralPath $kp).Length
        Write-Output ("  {0,-22} {1}" -f $key, (Format-Bytes $len))
    }
}

$maxPrint = 40
$printed = 0
if ($updated.Count -gt 0) {
    Write-Output 'Updated files:'
    foreach ($u in $updated) {
        if ($printed -ge $maxPrint) { Write-Output ("  ... and {0} more updated file(s)" -f ($updated.Count - $printed)); break }
        Write-Output ("  [updated] {0}  {1} -> {2}" -f $u.Path, (Format-Bytes $u.OldBytes), (Format-Bytes $u.NewBytes))
        $printed++
    }
}
if ($added.Count -gt 0) {
    $pAdd = 0
    Write-Output 'Added files:'
    foreach ($a in $added) {
        if ($pAdd -ge $maxPrint) { Write-Output ("  ... and {0} more added file(s)" -f ($added.Count - $pAdd)); break }
        Write-Output ("  [added]   {0}  {1}" -f $a.Path, (Format-Bytes $a.NewBytes))
        $pAdd++
    }
}
if ($removed.Count -gt 0) {
    $pRem = 0
    Write-Output 'Removed files:'
    foreach ($r in $removed) {
        if ($pRem -ge $maxPrint) { Write-Output ("  ... and {0} more removed file(s)" -f ($removed.Count - $pRem)); break }
        Write-Output ("  [removed] {0}  (was {1})" -f $r.Path, (Format-Bytes $r.OldBytes))
        $pRem++
    }
}
