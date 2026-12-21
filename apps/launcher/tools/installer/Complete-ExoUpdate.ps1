param([string]$InstallRoot, [string]$PreviousDirectory, [string]$Version, [string]$PromotionId, [switch]$DefinitionsOnly)
$ErrorActionPreference = 'Stop'
$updateDefinitionsOnly = $DefinitionsOnly
. (Join-Path $PSScriptRoot 'Verify-Payload.ps1') -DefinitionsOnly
. (Join-Path $PSScriptRoot 'Close-ExoLauncher.ps1') -DefinitionsOnly
. (Join-Path $PSScriptRoot 'Install-Lock.ps1') -DefinitionsOnly
. (Join-Path $PSScriptRoot 'New-PromotionState.ps1') -DefinitionsOnly

function Write-ExoUpdateJson([string]$Path, [object]$Value) {
    $temporary = $Path + '.tmp-' + [guid]::NewGuid().ToString('N')
    try {
        [IO.File]::WriteAllText($temporary, ($Value | ConvertTo-Json -Depth 6 -Compress), [Text.UTF8Encoding]::new($false))
        if ([IO.File]::Exists($Path)) { [IO.File]::Replace($temporary, $Path, [NullString]::Value) }
        else { [IO.File]::Move($temporary, $Path) }
    } finally { if ([IO.File]::Exists($temporary)) { [IO.File]::Delete($temporary) } }
}

function Get-ExoManagedUpdatePaths([string]$Root, [string]$Previous) {
    $full = [IO.Path]::GetFullPath($Root).TrimEnd('\')
    $backup = [IO.Path]::GetFullPath($Previous).TrimEnd('\')
    if (-not [StringComparer]::OrdinalIgnoreCase.Equals([IO.Path]::GetDirectoryName($backup), $full) -or
        [IO.Path]::GetFileName($backup) -notmatch '^app\.previous-[0-9]+$') { throw 'Unexpected rollback location.' }
    foreach ($path in @($full, $backup, (Join-Path $full 'app'))) {
        if ([IO.Directory]::Exists($path) -and ([IO.File]::GetAttributes($path) -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw 'Managed update paths cannot be links.' }
    }
    @{ root=$full; previous=$backup; app=(Join-Path $full 'app') }
}

function Get-ExoUpdateHosts([string]$Executable) {
    Get-CimInstance Win32_Process -Filter "Name = 'ExoLauncher.exe'" | Where-Object {
        $_.ExecutablePath -and [StringComparer]::OrdinalIgnoreCase.Equals([IO.Path]::GetFullPath($_.ExecutablePath), $Executable)
    }
}

function Test-ExoStartupReceipt([string]$Path, [string]$Nonce, [string]$Version, [string]$Executable, [int]$ProcessId = 0) {
    try {
        if (-not [IO.File]::Exists($Path) -or ([IO.FileInfo]$Path).Length -gt 4096 -or
            ([IO.File]::GetAttributes($Path) -band [IO.FileAttributes]::ReparsePoint) -ne 0) { return $false }
        $receipt = [IO.File]::ReadAllText($Path) | ConvertFrom-Json
        if ($receipt.schema -ne 1 -or $receipt.healthy -ne $true -or $receipt.nonce -cne $Nonce -or
            $receipt.version -cne $Version -or
            -not [StringComparer]::OrdinalIgnoreCase.Equals([IO.Path]::GetFullPath($receipt.executable), $Executable)) { return $false }
        if ($ProcessId) { return $receipt.processId -eq $ProcessId }
        return ($receipt.processId -is [int] -or $receipt.processId -is [long]) -and $receipt.processId -gt 0
    } catch { return $false }
}

function Restore-ExoUpdateBackup([string]$Root, [string]$Previous) {
    $paths = Get-ExoManagedUpdatePaths $Root $Previous
    if (-not [IO.File]::Exists((Join-Path $paths.previous 'ExoLauncher.exe'))) { throw 'The previous app payload is unavailable.' }
    # Resolve and verify both whole-tree moves beneath the explicitly named managed root.
    $failed = Join-Path $paths.root ('app.failed-' + [guid]::NewGuid().ToString('N'))
    $hadApp = [IO.Directory]::Exists($paths.app)
    if ($hadApp) { Move-Item -LiteralPath $paths.app -Destination $failed }
    try {
        # A plain rename (Move-Item moves *into* an existing folder and leaves an empty one behind when it fails, so a
        # retry would nest the payload). A scanner holding the just-renamed tree usually lets go within a second or two.
        for ($attempt = 1; ; $attempt++) {
            try { [IO.Directory]::Move($paths.previous, $paths.app); break }
            catch { if ($attempt -ge 5) { throw }; Start-Sleep -Milliseconds 500 }
        }
    } catch {
        # Never leave the install with no app folder: put the replacement back so the shortcut still opens something.
        if ($hadApp -and -not [IO.Directory]::Exists($paths.app)) { [IO.Directory]::Move($failed, $paths.app) }
        throw
    }
    return $failed
}

if ($updateDefinitionsOnly) { return }
$engine = Enter-ExoInstallLock $InstallRoot
if ($null -eq $engine) {
    [Console]::Error.WriteLine('Another Exo update is already running. Your installation was not changed.')
    exit 1
}
try {
    try { $paths = Get-ExoManagedUpdatePaths $InstallRoot $PreviousDirectory }
    catch {
        Write-Error $_.Exception.Message -ErrorAction Continue
        exit 1
    }
    $ledgerJournal = Join-Path $paths.root 'update-ledger.journal'
    if (Test-Path -LiteralPath $ledgerJournal) { exit 2 }
    $promotion = Join-Path $paths.app '.exo-promotion'
    function Test-CurrentPromotion {
        return $PromotionId -cmatch '\A[0-9a-f]{32}\z' -and [IO.File]::Exists($promotion) -and
            ([IO.FileInfo]$promotion).Length -le 64 -and
            ([IO.File]::GetAttributes($promotion) -band [IO.FileAttributes]::ReparsePoint) -eq 0 -and
            [IO.File]::ReadAllText($promotion).Trim() -ceq $PromotionId
    }
    if (-not (Test-CurrentPromotion)) {
        [Console]::Error.WriteLine('Exo update completion skipped: a different promotion is live.')
        exit 2
    }
    $exe = Join-Path $paths.app 'ExoLauncher.exe'
    $nonce = $PromotionId
    $pending = Join-Path $paths.root 'update-pending.json'
    $receipt = Join-Path $paths.root ('update-health-' + $nonce + '.json')
    $outcome = Join-Path $paths.root 'update-result.json'
    function Confirm-CompletionLock {
        if ($null -eq $script:engine) { $script:engine = Enter-ExoInstallLock $InstallRoot }
        $script:ownsPromotion = $null -ne $script:engine -and -not (Test-Path -LiteralPath $ledgerJournal) -and (Test-CurrentPromotion)
        return $script:ownsPromotion
    }
    $child = $null
    $ownsPromotion = $true
    try {
        $manifest = Test-ExoPayload $paths.app -PromotionMarker
        if ($manifest.version -cne $Version) { throw 'The installed payload version does not match this update.' }
        $prepared = $null
        $usable = $false
        try {
            if (([IO.FileInfo]$pending).Length -le 4096 -and
                ([IO.File]::GetAttributes($pending) -band [IO.FileAttributes]::ReparsePoint) -eq 0) {
                $prepared = [IO.File]::ReadAllText($pending) | ConvertFrom-Json
                $age = [DateTimeOffset]::UtcNow - [DateTimeOffset]$prepared.createdUtc
                $usable = $prepared.schema -eq 1 -and $prepared.version -ceq $Version -and
                    [StringComparer]::OrdinalIgnoreCase.Equals($prepared.executable, $exe) -and
                    $age -ge [TimeSpan]::Zero -and $age -le [TimeSpan]::FromMinutes(5)
            }
        } catch { }
        if (-not $usable -or $prepared.nonce -cne $PromotionId) {
            Write-ExoUpdateJson $pending (New-ExoPendingPromotion $exe $Version $nonce ([DateTimeOffset]::UtcNow))
        }
        $start = [Diagnostics.ProcessStartInfo]::new($exe)
        $start.UseShellExecute = $false; $start.CreateNoWindow = $true; $start.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
        $start.WorkingDirectory = $paths.app
        $start.EnvironmentVariables['EXO_FROM_SETUP'] = '1'
        $start.EnvironmentVariables['EXO_UPDATE_HEALTH_NONCE'] = $nonce
        $child = [Diagnostics.Process]::Start($start)
        if ($null -eq $child) { throw 'Windows did not start the replacement app.' }
        # Longer than the app's own 45 s after its page loads: a cold first start of a new build on a slow disk takes a while.
        $deadline = [DateTime]::UtcNow.AddSeconds(180)
        $healthy = $false
        while ([DateTime]::UtcNow -lt $deadline) {
            if (Test-ExoStartupReceipt $receipt $nonce $Version $exe) { $healthy = $true; break }
            if ($child.HasExited) {
                if (-not (Get-ExoUpdateHosts $exe)) {
                    $healthy = Test-ExoStartupReceipt $receipt $nonce $Version $exe
                    break
                }
                if ($null -ne $engine) {
                    # The direct shortcut's primary is waiting for the publishing writer to leave.
                    $engine.ReleaseMutex()
                    $engine.Dispose()
                    $engine = $null
                    $ownsPromotion = $false
                }
            }
            Start-Sleep -Milliseconds 200
        }
        if (-not $healthy) { throw 'The replacement did not reach a usable startup within three minutes.' }

        if (-not (Confirm-CompletionLock)) { exit 2 }
        Write-ExoUpdateJson $outcome @{ schema=1; version=$Version; status='succeeded'; atUtc=[DateTimeOffset]::UtcNow.ToString('o'); processId=([IO.File]::ReadAllText($receipt) | ConvertFrom-Json).processId }
        Write-Output 'The previous payload is kept until several healthy launches have been confirmed.'
        exit 0
    } catch {
        if (-not (Confirm-CompletionLock)) {
            [Console]::Error.WriteLine('Exo rollback skipped: a different promotion is live.')
            exit 2
        }
        $message = $_.Exception.Message
        $status = 'failed-preserved'; $failedPayload = $null
        try {
            if ((Stop-ExoInstalledApp $paths.app $paths.root $PID) -ne 0) { throw 'The replacement is still running; the rollback payload remains preserved.' }
            $failedPayload = Restore-ExoUpdateBackup $paths.root $paths.previous
            $status = 'rolled-back'
            try { Write-ExoUpdateJson (Join-Path $paths.root 'update-health.json') @{ version=$Version; previous_dir=$null; attempts=0; healthy=$false; rolled_back=$true; swapped_at_ms=0 } } catch { }
            # Said before the old build starts: it reads this to drop the update it kept and not run it again (AppUpdateService.SettleKeptUpdate).
            Write-ExoUpdateJson $outcome @{ schema=1; version=$Version; status=$status; message=$message; atUtc=[DateTimeOffset]::UtcNow.ToString('o'); failedPayload=$failedPayload }
            $restart = [Diagnostics.ProcessStartInfo]::new((Join-Path $paths.app 'ExoLauncher.exe'))
            $restart.UseShellExecute = $false; $restart.CreateNoWindow = $true; $restart.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
            $restart.WorkingDirectory = $paths.app
            $restart.EnvironmentVariables['EXO_FROM_SETUP'] = '1'
            $old = [Diagnostics.Process]::Start($restart)
            if ($null -ne $old) { $old.Dispose() }
        } catch { $message += ' ' + $_.Exception.Message }
        Write-ExoUpdateJson $outcome @{ schema=1; version=$Version; status=$status; message=$message; atUtc=[DateTimeOffset]::UtcNow.ToString('o'); failedPayload=$failedPayload }
        [IO.File]::WriteAllText((Join-Path $paths.root 'update-error.log'), $message)
        Write-Error $message -ErrorAction Continue
        exit 1
    } finally {
        if ($null -ne $child) { $child.Dispose() }
        if ($ownsPromotion) {
            try {
                $pendingNonce = ([IO.File]::ReadAllText($pending) | ConvertFrom-Json).nonce
                if ($pendingNonce -ceq $nonce) { [IO.File]::Delete($pending) }
            } catch { }
            try { [IO.File]::Delete($receipt) } catch { }
        }
    }
} finally {
    if ($null -ne $engine) {
        try { $engine.ReleaseMutex() }
        finally { $engine.Dispose() }
    }
}
