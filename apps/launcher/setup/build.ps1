# Builds Exo Setup's window (setup\out\ExoSetup.exe): Exo's setup window (native-ui crate exo-setup), told about Exo
# Launcher by native-ui crate exo-launcher-setup. The same window installs Exo Browser and Exo Cinema. -Engine appends
# Exo's NSIS install engine and writes the finished installer to -Out (Build-Release does this).
#   pwsh -File setup\build.ps1 [-Engine path\to\engine.exe -AppBytes n -Out path\to\ExoLauncher-Setup.exe] [-JoinOnly]
[CmdletBinding()]
param([string]$Engine, [long]$AppBytes, [string]$Out, [switch]$JoinOnly)
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$repo = Split-Path -Parent $here
$nativeUi = Join-Path $repo 'native-ui'
$outDir = Join-Path $here 'out'
$shell = Join-Path $outDir 'ExoSetup.exe'
if (-not $JoinOnly) {
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null
    Push-Location $nativeUi
    try {
        $cargoArgs = @('build', '--release', '--locked', '-p', 'exo-launcher-setup')
        & cargo @cargoArgs
        if ($LASTEXITCODE) { throw "Exo Setup build failed ($LASTEXITCODE)." }
        $target = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
    } finally { Pop-Location }
    Copy-Item (Join-Path $target 'release\exo-launcher-setup.exe') $shell -Force
    Write-Output "Exo Setup window: $shell"
} elseif (-not (Test-Path -LiteralPath $shell)) {
    throw "ExoSetup.exe not found at $shell for -JoinOnly."
}

# The finished installer: the window, then the engine, its size, the app's size (for progress) and the mark.
if ($Engine) {
    $target = [IO.File]::Open($Out, [IO.FileMode]::Create)
    try {
        foreach ($part in $shell, $Engine) { $source = [IO.File]::OpenRead($part); $source.CopyTo($target); $source.Dispose() }
        $tail = [IO.BinaryWriter]::new($target)
        $tail.Write([uint64](Get-Item $Engine).Length)
        $tail.Write([uint64]$AppBytes)
        $tail.Write([Text.Encoding]::ASCII.GetBytes('EXOSETUP'))
        $tail.Flush()
    } finally { $target.Dispose() }
    Write-Output "Exo Launcher Setup: $Out"
}
