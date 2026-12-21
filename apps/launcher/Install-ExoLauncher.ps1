# Exo Launcher bootstrap installer.
# Asks Exo's update address for the newest launcher, downloads its installer, verifies the SHA-256 and size
# the manifest gives, and launches it. The installer itself is also at https://getexo.app/download/launcher.
param([switch]$Force, [string]$InstallRoot, [switch]$DefinitionsOnly)

function Resolve-ExoInstallRoot([string]$DefaultRoot, [string]$ExplicitRoot, [string]$Uninstaller) {
    $root = $DefaultRoot
    if ($ExplicitRoot) { $root = $ExplicitRoot }
    if ($Uninstaller) {
        $app = [IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($Uninstaller))
        if ([IO.Path]::GetFileName($app) -ne 'app') { throw 'This uninstall command does not name an Exo installation.' }
        $root = [IO.Path]::GetDirectoryName($app)
    }
    $root = [IO.Path]::GetFullPath($root)
    $runnable = [IO.File]::Exists((Join-Path $root 'app\ExoLauncher.exe'))
    $isDefault = [StringComparer]::OrdinalIgnoreCase.Equals($root.TrimEnd('\'), [IO.Path]::GetFullPath($DefaultRoot).TrimEnd('\'))
    if (($Uninstaller -and (-not $runnable -or -not [IO.File]::Exists((Join-Path $root 'VERSION')))) -or
        [IO.File]::Exists($root) -or
        (-not $isDefault -and -not $runnable -and [IO.Directory]::Exists($root) -and
            @(Get-ChildItem -LiteralPath $root -Force | Select-Object -First 1).Count -gt 0)) {
        throw 'This folder does not contain an Exo installation. Its files were left unchanged.'
    }
    $root
}

if ($DefinitionsOnly) { return }

$ErrorActionPreference = 'Stop'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) { throw 'Windows only.' }
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Manifest = 'https://updates.getexo.app/v1/launcher/latest'
Write-Host ''
Write-Host '  Exo Launcher - checking for the newest release...' -ForegroundColor Cyan
Write-Host ''

$headers = @{ 'User-Agent' = 'ExoLauncher-Installer/1.0' }

try {
    $release = Invoke-RestMethod -Uri $Manifest -Headers $headers -TimeoutSec 30
}
catch {
    Write-Host '  No release published yet (or network error).' -ForegroundColor Yellow
    Write-Host '  Get the installer from https://getexo.app/download/launcher' -ForegroundColor Yellow
    Write-Host ''
    return
}

function Test-ExoReleaseEpoch {
    param([AllowNull()][object]$Epoch)
    if ($null -eq $Epoch) { return $false }
    if ($Epoch -is [int] -or $Epoch -is [long]) { return $Epoch -ge 2 }
    return $false
}

if (-not (Test-ExoReleaseEpoch $release.epoch)) {
    throw 'The update address returned a retired release line. Nothing was installed.'
}

$setupUrl = [string]$release.files.setup
$check = $release.checks.setup

if (-not $setupUrl) {
    Write-Host "  Latest release $($release.tag) has no installer yet." -ForegroundColor Yellow
    Write-Host '  Build from source with Run-ExoLauncher.ps1.' -ForegroundColor Yellow
    Write-Host ''
    return
}

# The installer must come from Exo's own update address, and its manifest must give a size and SHA-256 to check against.
$expectedHash = ([string]$check.sha256).ToLowerInvariant()
if (-not $setupUrl.StartsWith('https://updates.getexo.app/', [StringComparison]::Ordinal)) {
    throw 'The update address named an installer outside updates.getexo.app. Nothing was installed.'
}
if ($expectedHash -notmatch '^[0-9a-f]{64}$' -or -not $check.size -or [long]$check.size -le 0) {
    throw 'The update address gave no usable SHA-256 and size for the installer. Nothing was installed.'
}

$installRoot = Resolve-ExoInstallRoot (Join-Path $env:LOCALAPPDATA 'ExoLauncher') $InstallRoot
$destDir = Join-Path $installRoot 'app'
$sfx = Join-Path $env:TEMP ('ExoLauncher-setup-' + [guid]::NewGuid().ToString('N') + '.exe')

Write-Host "[*] $($release.tag) -> $sfx" -ForegroundColor DarkGray
Invoke-WebRequest -Uri $setupUrl -OutFile $sfx -UseBasicParsing -Headers $headers -TimeoutSec 300

$downloaded = Get-Item -LiteralPath $sfx
if ($downloaded.Length -ne [long]$check.size) {
    Remove-Item -LiteralPath $sfx -Force -ErrorAction SilentlyContinue
    throw "Downloaded installer has the wrong size ($($downloaded.Length); expected $($check.size))."
}

$actualHash = (Get-FileHash -LiteralPath $sfx -Algorithm SHA256).Hash.ToLowerInvariant()
if ($actualHash -ne $expectedHash) {
    Remove-Item -LiteralPath $sfx -Force -ErrorAction SilentlyContinue
    throw 'Downloaded installer failed its SHA-256 integrity check.'
}
Write-Host '[+] SHA-256 and size verified' -ForegroundColor Green

function Test-ExoInstallerProductName {
    param([AllowNull()][object]$ProductName)
    if ($ProductName -isnot [string]) { return $false }
    return $ProductName -cmatch '^(?:Exo Launcher|Exo Launcher Beta 0\.(?:[1-9]\d*\.(?:0|[1-9]\d*)|0\.[1-9]\d*)(?:-[A-Za-z0-9]+(?:-[A-Za-z0-9]+)*(?:\.[A-Za-z0-9]+(?:-[A-Za-z0-9]+)*)*)?)\z'
}

$versionInfo = [Diagnostics.FileVersionInfo]::GetVersionInfo($sfx)
if (-not (Test-ExoInstallerProductName $versionInfo.ProductName) -or
    $versionInfo.FileDescription -cne 'Exo Launcher Setup') {
    Remove-Item -LiteralPath $sfx -Force -ErrorAction SilentlyContinue
    throw 'The verified release asset is not an Exo Launcher installer.'
}

# The release asset is an NSIS installer, not the installed application. Let it
# perform its atomic app.incoming -> app swap; never rename it to ExoLauncher.exe.
try {
    $installer = Start-Process -FilePath $sfx -ArgumentList ('/S /ROOT="' + $installRoot + '"') -WorkingDirectory ([IO.Path]::GetDirectoryName($sfx)) -Wait -PassThru -WindowStyle Hidden
}
finally { Remove-Item -LiteralPath $sfx -Force -ErrorAction SilentlyContinue }
if ($installer.ExitCode -ne 0) { throw "Installer failed with exit code $($installer.ExitCode)." }
$target = Join-Path $destDir 'ExoLauncher.exe'
if (-not (Test-Path -LiteralPath $target)) { throw 'Installer completed but ExoLauncher.exe was not found.' }
Write-Host "[+] Installed to $target" -ForegroundColor Green
Start-Process -FilePath $target -WorkingDirectory $destDir

Write-Host ''
