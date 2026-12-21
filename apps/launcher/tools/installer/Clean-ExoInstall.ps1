param([string]$InstallRoot)
# After a successful install or update: what earlier runs left behind under Exo's own folder.
# Only these, directly under the root and never through a link: unfinished staging and failed
# trees (app.incoming-*, app.failed-*, and the developer's app.*-dev-* swaps), health receipts
# older than a day, and the last failure note. The live app and user data stay. app.previous-*
# is never touched here: only the app's health ledger retires it.
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath($InstallRoot).TrimEnd('\')
if (-not [IO.Directory]::Exists($root) -or [IO.Path]::GetFileName($root) -notmatch '^ExoLauncher') { exit 0 }
. (Join-Path $PSScriptRoot 'Install-Lock.ps1') -DefinitionsOnly
$engine = Enter-ExoInstallLock $root
if ($null -eq $engine) {
    [Console]::Error.WriteLine('Another Exo update is already running. Your installation was not changed.')
    exit 1
}
try {
    if (Test-Path -LiteralPath (Join-Path $root 'update-ledger.journal')) { exit 1 }
    $removed = 0
    foreach ($dir in [IO.DirectoryInfo]::new($root).GetDirectories()) {
        if ($dir.Name -notmatch '^app\.(incoming|failed)(-dev)?-[0-9A-Za-z]+$') { continue }
        if ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint) { continue }
        try { Remove-Item -LiteralPath $dir.FullName -Recurse -Force; $removed++ }
        catch { Write-Warning "Left $($dir.Name): it is in use." }
    }
    $day = (Get-Date).AddDays(-1)
    foreach ($file in [IO.DirectoryInfo]::new($root).GetFiles('update-health-*.json')) {
        if ($file.LastWriteTime -lt $day) { try { $file.Delete() } catch { } }
    }
    $note = Join-Path $root 'update-error.log'
    if ([IO.File]::Exists($note)) { try { [IO.File]::Delete($note) } catch { } }
    $updates = Join-Path $root 'updates'
    if ([IO.Directory]::Exists($updates)) {
        $old = (Get-Date).AddMinutes(-10)
        foreach ($file in [IO.DirectoryInfo]::new($updates).GetFiles('ExoLauncher-Setup-*')) {
            if ($file.LastWriteTime -lt $old) { try { $file.Delete() } catch { } }
        }
        foreach ($file in [IO.DirectoryInfo]::new($updates).GetFiles('exo-installer-*.exe')) {
            if ($file.LastWriteTime -lt $old) { try { $file.Delete() } catch { } }
        }
    }
    Write-Output "Cleaned $removed leftover folder(s)."
    exit 0
} finally {
    if ($null -ne $engine) {
        try { $engine.ReleaseMutex() }
        finally { $engine.Dispose() }
    }
}
