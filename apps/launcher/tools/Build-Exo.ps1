#Requires -Version 7.0
[CmdletBinding()]
param(
    [ValidateSet('dev', 'ci', 'ship', 'release')]
    [string]$Mode = 'dev',
    [switch]$Fast,
    [switch]$NoR2R,
    [switch]$Verify,
    [switch]$AllGates,
    [switch]$Swap,
    [switch]$Smoke,
    [switch]$E2E,
    [switch]$IncludeAddons,
    [switch]$Pr,
    [string]$PrTitle,
    [string]$PrBase = 'main',
    [string]$Release,
    [switch]$NoCache,
    [switch]$IsolatedTarget,
    [string]$CacheDir,
    [switch]$DryRun,
    [string]$JsonReport
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$pipelineWatch = [System.Diagnostics.Stopwatch]::StartNew()

$repo = Split-Path -Parent $PSScriptRoot
$workspaceRoot = Split-Path -Parent (Split-Path -Parent $repo)
$version = (Get-Content -LiteralPath (Join-Path $repo 'VERSION') -Raw).Trim()
$tfm = 'net11.0-windows10.0.26100.0'
$publishDir = Join-Path $repo "ExoLauncher\bin\x64\Release\$tfm\win-x64\publish"
$hostStampPath = Join-Path $repo 'ExoLauncher\obj\.exo-host-publish.sha256'

if ($Mode -eq 'release') {
    if ($Fast) { throw '-Fast cannot be used with -Mode release.' }
    if ($NoR2R) { throw '-NoR2R cannot be used with -Mode release.' }
    $Verify = $true
    $AllGates = $true
    $Smoke = $true
    $IncludeAddons = $true
} elseif ($Mode -eq 'ci') {
    $Verify = $true
    $AllGates = $true
    $Smoke = $true
} elseif ($Mode -eq 'ship') {
    $Verify = $true
    $Smoke = $true
}
if ($Swap -or $E2E -or $Pr) {
    $Smoke = $true
}
if ($E2E -and -not $Swap) {
    throw '-E2E requires -Swap so E2E tests the newly swapped installed app.'
}

if ([string]::IsNullOrWhiteSpace($CacheDir)) {
    if (-not [string]::IsNullOrWhiteSpace($env:EXO_BUILD_CACHE)) {
        $CacheDir = $env:EXO_BUILD_CACHE
    } elseif (-not [string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) {
        $CacheDir = Join-Path $env:LOCALAPPDATA 'ExoLauncher\build-cache'
    } else {
        $CacheDir = Join-Path $repo '.exo-build-cache'
    }
}
$layersCacheRoot = Join-Path $CacheDir 'layers'
$cargoTargetDir = if ($IsolatedTarget) {
    Join-Path $repo 'native-ui\target'
} elseif (-not [string]::IsNullOrWhiteSpace($env:EXO_CARGO_TARGET_DIR)) {
    $env:EXO_CARGO_TARGET_DIR
} elseif (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
    $env:CARGO_TARGET_DIR
} else {
    Join-Path $CacheDir 'cargo-target'
}

$mainLauncherRoot = $null
$siblingLauncherRoots = [System.Collections.Generic.List[string]]::new()
try {
    $selfNorm = [IO.Path]::GetFullPath($repo).TrimEnd('\')
    $gitCommon = (& git -C $repo rev-parse --git-common-dir 2>$null | Out-String).Trim()
    if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($gitCommon)) {
        $commonFull = if ([IO.Path]::IsPathRooted($gitCommon)) { $gitCommon } else { [IO.Path]::GetFullPath((Join-Path $repo $gitCommon)) }
        $candidateMain = Join-Path (Split-Path -Parent $commonFull) 'apps\launcher'
        if ((Test-Path -LiteralPath $candidateMain) -and ([IO.Path]::GetFullPath($candidateMain).TrimEnd('\') -ne $selfNorm)) {
            $mainLauncherRoot = $candidateMain
            $siblingLauncherRoots.Add($candidateMain)
        }
    }
    $wtLines = & git -C $repo worktree list --porcelain 2>$null
    if ($LASTEXITCODE -eq 0) {
        foreach ($line in $wtLines) {
            if ($line -match '^worktree\s+(.+)$') {
                $cand = Join-Path ($Matches[1].Trim()) 'apps\launcher'
                if ((Test-Path -LiteralPath $cand) -and ([IO.Path]::GetFullPath($cand).TrimEnd('\') -ne $selfNorm)) {
                    $candNorm = [IO.Path]::GetFullPath($cand).TrimEnd('\')
                    if (-not ($siblingLauncherRoots | Where-Object { [IO.Path]::GetFullPath($_).TrimEnd('\') -eq $candNorm })) {
                        $siblingLauncherRoots.Add($cand)
                    }
                }
            }
        }
    }
} catch {
}

function Get-FilesRecursive {
    param(
        [string]$BaseDir,
        [string[]]$ExcludeDirNames = @()
    )
    if (-not (Test-Path -LiteralPath $BaseDir)) { return @() }
    $excludeSet = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($ex in $ExcludeDirNames) { [void]$excludeSet.Add($ex) }
    $results = [System.Collections.Generic.List[string]]::new()
    $stack = [System.Collections.Generic.Stack[string]]::new()
    $stack.Push([IO.Path]::GetFullPath($BaseDir))
    while ($stack.Count -gt 0) {
        $dir = $stack.Pop()
        foreach ($sub in [IO.Directory]::GetDirectories($dir)) {
            $leaf = [IO.Path]::GetFileName($sub)
            if ($excludeSet.Contains($leaf)) { continue }
            $stack.Push($sub)
        }
        foreach ($f in [IO.Directory]::GetFiles($dir)) {
            $results.Add($f)
        }
    }
    return $results
}

function Get-ContentFingerprint {
    param(
        [string]$BaseRoot,
        [string[]]$FilePaths,
        [string[]]$ExtraTokens = @()
    )
    $sha = [System.Security.Cryptography.IncrementalHash]::CreateHash([System.Security.Cryptography.HashAlgorithmName]::SHA256)
    try {
        $utf8 = [System.Text.Encoding]::UTF8
        $nul = [byte[]]@(0)
        $baseFull = [IO.Path]::GetFullPath($BaseRoot).TrimEnd('\') + '\'
        foreach ($tok in ($ExtraTokens | Sort-Object)) {
            $b = $utf8.GetBytes("T:$tok")
            $sha.AppendData($b)
            $sha.AppendData($nul)
        }
        $unique = [System.Collections.Generic.List[object]]::new()
        $seen = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
        foreach ($p in $FilePaths) {
            if ([string]::IsNullOrWhiteSpace($p)) { continue }
            if (-not [IO.File]::Exists($p)) { continue }
            $full = [IO.Path]::GetFullPath($p)
            if (-not $seen.Add($full)) { continue }
            $rel = if ($full.StartsWith($baseFull, [StringComparison]::OrdinalIgnoreCase)) {
                $full.Substring($baseFull.Length).Replace('\', '/').ToLowerInvariant()
            } else {
                $full.Replace('\', '/').ToLowerInvariant()
            }
            $unique.Add([pscustomobject]@{ Rel = $rel; Full = $full })
        }
        $ordered = $unique | Sort-Object -Property Rel
        $buf = New-Object byte[] 65536
        foreach ($item in $ordered) {
            $sha.AppendData($utf8.GetBytes("F:$($item.Rel)"))
            $sha.AppendData($nul)
            $fs = [IO.File]::OpenRead($item.Full)
            try {
                while (($read = $fs.Read($buf, 0, $buf.Length)) -gt 0) {
                    $sha.AppendData($buf, 0, $read)
                }
            } finally {
                $fs.Dispose()
            }
            $sha.AppendData($nul)
        }
        return ([Convert]::ToHexString($sha.GetHashAndReset())).ToLowerInvariant().Substring(0, 24)
    } finally {
        $sha.Dispose()
    }
}

function Get-VoiceLayerHash {
    param([string]$RootDir)
    $files = [System.Collections.Generic.List[string]]::new()
    foreach ($rel in @('voice\build.ps1', 'voice\fetch.ps1', 'voice\dave-exporter.patch', 'voice\opus-downmix.patch')) {
        $p = Join-Path $RootDir $rel
        if ([IO.File]::Exists($p)) { $files.Add($p) }
    }
    foreach ($sub in @('voice\deepfilter', 'voice\ports', 'voice\licenses')) {
        foreach ($f in (Get-FilesRecursive -BaseDir (Join-Path $RootDir $sub) -ExcludeDirNames @('target', 'build', 'out'))) {
            $files.Add($f)
        }
    }
    foreach ($f in (Get-FilesRecursive -BaseDir (Join-Path $RootDir 'voice\apm') -ExcludeDirNames @('packagecache', 'webrtc-audio-processing', 'abseil-cpp-20240722.0'))) {
        if ([IO.Path]::GetFileName($f) -eq '.wraplock') { continue }
        $files.Add($f)
    }
    return Get-ContentFingerprint -BaseRoot $RootDir -FilePaths $files.ToArray() -ExtraTokens @('layer:voice:v1')
}

function Get-WebLayerHash {
    param([string]$RootDir)
    $files = [System.Collections.Generic.List[string]]::new()
    foreach ($rel in @('CHANGELOG.md', 'tools\build-wwwroot.mjs')) {
        $p = Join-Path $RootDir $rel
        if ([IO.File]::Exists($p)) { $files.Add($p) }
    }
    foreach ($sub in @('mouse\src', 'mouse\scripts', 'mouse\vendor\openmouse-protocol\src')) {
        foreach ($f in (Get-FilesRecursive -BaseDir (Join-Path $RootDir $sub) -ExcludeDirNames @('node_modules', 'dist', '.vite'))) {
            $files.Add($f)
        }
    }
    foreach ($rel in @(
        'mouse\package.json', 'mouse\package-lock.json', 'mouse\tsconfig.json', 'mouse\vite.config.ts', 'mouse\index.html',
        'mouse\vendor\openmouse-protocol\package.json', 'mouse\vendor\openmouse-protocol\tsconfig.json'
    )) {
        $p = Join-Path $RootDir $rel
        if ([IO.File]::Exists($p)) { $files.Add($p) }
    }
    return Get-ContentFingerprint -BaseRoot $RootDir -FilePaths $files.ToArray() -ExtraTokens @('layer:web:v2')
}

function Get-RustVersionToken {
    $v = (& rustc -V 2>$null | Out-String).Trim()
    if ([string]::IsNullOrWhiteSpace($v)) { return 'rustc:unknown' }
    return "rustc:$v"
}

function Get-DotnetVersionToken {
    $v = (& dotnet --version 2>$null | Out-String).Trim()
    if ([string]::IsNullOrWhiteSpace($v)) { return 'dotnet:unknown' }
    return "dotnet:$v"
}

function Get-OAuthEnvTokens {
    $names = @(
        'EXO_OAUTH_SPOTIFY_CLIENT_ID',
        'EXO_OAUTH_DISCORD_CLIENT_ID',
        'EXO_OAUTH_GOOGLE_CLIENT_ID',
        'EXO_OAUTH_TWITCH_CLIENT_ID',
        'EXO_OAUTH_BATTLENET_CLIENT_ID',
        'EXO_OAUTH_MICROSOFT_CLIENT_ID',
        'EXO_OAUTH_RIOT_CLIENT_ID',
        'EXO_OAUTH_EPIC_CLIENT_ID',
        'EXO_DELTA_RELEASE_PUBKEY_HEX'
    )
    $tokens = [System.Collections.Generic.List[string]]::new()
    foreach ($n in $names) {
        $val = [Environment]::GetEnvironmentVariable($n)
        $sig = if ([string]::IsNullOrWhiteSpace($val)) {
            'unset'
        } else {
            ([Convert]::ToHexString([System.Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($val)))).ToLowerInvariant().Substring(0, 12)
        }
        $tokens.Add("env:$n=$sig")
    }
    return $tokens.ToArray()
}

function Get-NativeReleaseHash {
    param([string]$RootDir, [string]$ProfileName, [bool]$IncludeInstaller, [string]$RustTok, [string[]]$EnvToks)
    $files = [System.Collections.Generic.List[string]]::new()
    foreach ($rel in @('native-ui\Cargo.toml', 'native-ui\Cargo.lock', 'native-ui\.cargo\config.toml', 'contracts\whats-new.json', 'CHANGELOG.md', 'VERSION')) {
        $p = Join-Path $RootDir $rel
        if ([IO.File]::Exists($p)) { $files.Add($p) }
    }
    foreach ($sub in @('native-ui\crates', 'contracts')) {
        foreach ($f in (Get-FilesRecursive -BaseDir (Join-Path $RootDir $sub) -ExcludeDirNames @('target'))) {
            $files.Add($f)
        }
    }
    $extra = @('layer:native-release:v1', "profile:$ProfileName", "installer:$IncludeInstaller", $RustTok) + $EnvToks
    return Get-ContentFingerprint -BaseRoot $RootDir -FilePaths $files.ToArray() -ExtraTokens $extra
}

function Get-NativeCdylibHash {
    param([string]$RootDir, [string]$ProfileName, [string]$RustTok)
    $files = [System.Collections.Generic.List[string]]::new()
    foreach ($rel in @('native-ui\Cargo.toml', 'native-ui\Cargo.lock', 'native-ui\.cargo\config.toml')) {
        $p = Join-Path $RootDir $rel
        if ([IO.File]::Exists($p)) { $files.Add($p) }
    }
    foreach ($sub in @('native-ui\crates\exo-voice-ml', 'native-ui\crates\exo-audio-apo', 'native-ui\crates\exo-rpc')) {
        foreach ($f in (Get-FilesRecursive -BaseDir (Join-Path $RootDir $sub) -ExcludeDirNames @('target'))) {
            $files.Add($f)
        }
    }
    return Get-ContentFingerprint -BaseRoot $RootDir -FilePaths $files.ToArray() -ExtraTokens @('layer:native-cdylib:v1', "profile:$ProfileName", $RustTok)
}

function Get-SteamIpcHash {
    param([string]$RootDir, [string]$DotnetTok)
    $files = [System.Collections.Generic.List[string]]::new()
    foreach ($f in (Get-FilesRecursive -BaseDir (Join-Path $RootDir 'ExoLauncher.SteamIpc') -ExcludeDirNames @('bin', 'obj'))) {
        $files.Add($f)
    }
    foreach ($rel in @(
        'ExoLauncher\Assets\ExoLauncher.ico',
        'ExoLauncher\Adapters\SteamIpcStubResolver.cs',
        'ExoLauncher\Adapters\SteamProgressCounters.cs',
        'ExoLauncher\Adapters\SteamStateFlags.cs',
        'ExoLauncher\ExoLauncher.csproj',
        'Directory.Build.props',
        'Directory.Build.targets',
        'global.json',
        'VERSION'
    )) {
        $p = Join-Path $RootDir $rel
        if ([IO.File]::Exists($p)) { $files.Add($p) }
    }
    return Get-ContentFingerprint -BaseRoot $RootDir -FilePaths $files.ToArray() -ExtraTokens @('layer:steam-ipc:v1', $DotnetTok)
}

function Get-HostLayerHash {
    param([string]$RootDir, [bool]$SkipR2R, [string]$DotnetTok, [string[]]$EnvToks)
    $files = [System.Collections.Generic.List[string]]::new()
    foreach ($f in (Get-FilesRecursive -BaseDir (Join-Path $RootDir 'ExoLauncher') -ExcludeDirNames @('bin', 'obj', 'wwwroot'))) {
        $files.Add($f)
    }
    foreach ($f in (Get-FilesRecursive -BaseDir (Join-Path $RootDir 'tools\installer'))) {
        $files.Add($f)
    }
    foreach ($f in (Get-FilesRecursive -BaseDir (Join-Path $RootDir 'native-ui\crates\exo-kit\assets\fonts'))) {
        $files.Add($f)
    }
    foreach ($rel in @(
        'Directory.Build.props', 'Directory.Build.targets', 'BannedSymbols.txt', 'global.json', 'VERSION',
        'LICENSE', 'THIRD_PARTY_NOTICES.md', 'PRIVACY.md', 'ui\public\fonts\Geist-Variable.woff2'
    )) {
        $p = Join-Path $RootDir $rel
        if ([IO.File]::Exists($p)) { $files.Add($p) }
    }
    $extra = @('layer:host:v1', "nor2r:$SkipR2R", $DotnetTok) + $EnvToks
    return Get-ContentFingerprint -BaseRoot $RootDir -FilePaths $files.ToArray() -ExtraTokens $extra
}

function Get-ShadersLayerHash {
    param([string]$RootDir, [string]$DotnetTok)
    $files = Get-FilesRecursive -BaseDir (Join-Path $RootDir 'shaders') -ExcludeDirNames @('bin', 'obj', 'out', 'TestResults')
    return Get-ContentFingerprint -BaseRoot $RootDir -FilePaths $files -ExtraTokens @('layer:shaders:v1', $DotnetTok)
}

function Get-CaptureLayerHash {
    param([string]$RootDir, [string]$DotnetTok)
    $files = Get-FilesRecursive -BaseDir (Join-Path $RootDir 'capture') -ExcludeDirNames @('bin', 'obj', 'out')
    return Get-ContentFingerprint -BaseRoot $RootDir -FilePaths $files -ExtraTokens @('layer:capture:v1', $DotnetTok)
}

function Get-LayerCachePath {
    param([string]$Layer, [string]$Hash)
    return Join-Path (Join-Path $layersCacheRoot $Layer) $Hash
}

function Test-LayerCacheHit {
    param([string]$Layer, [string]$Hash, [string[]]$RequiredRelPaths = @())
    if ($NoCache) { return $false }
    $dir = Get-LayerCachePath -Layer $Layer -Hash $Hash
    $marker = Join-Path $dir '.complete'
    if (-not [IO.File]::Exists($marker)) { return $false }
    foreach ($rel in $RequiredRelPaths) {
        if (-not (Test-Path -LiteralPath (Join-Path $dir $rel))) { return $false }
    }
    return $true
}

function Publish-AtomicCacheDir {
    param([string]$TmpDir, [string]$FinalDir, [bool]$Overwrite)
    if ($Overwrite -and (Test-Path -LiteralPath $FinalDir)) {
        $oldDir = "$FinalDir.old.$([guid]::NewGuid().ToString('N').Substring(0, 8))"
        try {
            Move-Item -LiteralPath $FinalDir -Destination $oldDir -Force
        } catch {
            Remove-Item -LiteralPath $FinalDir -Recurse -Force -ErrorAction SilentlyContinue
            $oldDir = $null
        }
        try {
            Move-Item -LiteralPath $TmpDir -Destination $FinalDir -Force
        } catch {
            if ($oldDir -and (Test-Path -LiteralPath $oldDir) -and -not (Test-Path -LiteralPath $FinalDir)) {
                Move-Item -LiteralPath $oldDir -Destination $FinalDir -Force -ErrorAction SilentlyContinue
            }
            throw
        } finally {
            if ($oldDir -and (Test-Path -LiteralPath $oldDir)) {
                Remove-Item -LiteralPath $oldDir -Recurse -Force -ErrorAction SilentlyContinue
            }
        }
        return
    }
    try {
        Move-Item -LiteralPath $TmpDir -Destination $FinalDir -Force
    } catch {
        if (-not [IO.File]::Exists((Join-Path $FinalDir '.complete'))) { throw }
        Remove-Item -LiteralPath $TmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

function Save-LayerCacheFromFiles {
    param([string]$Layer, [string]$Hash, [hashtable]$FileMap, [switch]$Force)
    $overwrite = [bool]$Force -or [bool]$NoCache
    $finalDir = Get-LayerCachePath -Layer $Layer -Hash $Hash
    if (-not $overwrite -and [IO.File]::Exists((Join-Path $finalDir '.complete'))) { return }
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $finalDir) | Out-Null
    $tmpDir = "$finalDir.tmp.$([guid]::NewGuid().ToString('N').Substring(0, 8))"
    New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
    try {
        foreach ($entry in $FileMap.GetEnumerator()) {
            if (-not (Test-Path -LiteralPath $entry.Value)) { continue }
            $dst = Join-Path $tmpDir $entry.Key
            New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dst) | Out-Null
            Copy-Item -LiteralPath $entry.Value -Destination $dst -Force
        }
        Set-Content -LiteralPath (Join-Path $tmpDir '.complete') -Value $Hash -NoNewline -Encoding ascii
        Publish-AtomicCacheDir -TmpDir $tmpDir -FinalDir $finalDir -Overwrite $overwrite
    } catch {
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
        throw
    }
}

function Save-LayerCacheFromDir {
    param([string]$Layer, [string]$Hash, [string]$SourceDir, [hashtable]$ExtraFiles = $null, [switch]$Force)
    $overwrite = [bool]$Force -or [bool]$NoCache
    $finalDir = Get-LayerCachePath -Layer $Layer -Hash $Hash
    if (-not $overwrite -and [IO.File]::Exists((Join-Path $finalDir '.complete'))) { return }
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $finalDir) | Out-Null
    $tmpDir = "$finalDir.tmp.$([guid]::NewGuid().ToString('N').Substring(0, 8))"
    New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
    try {
        $payloadDir = Join-Path $tmpDir 'payload'
        & robocopy $SourceDir $payloadDir /MIR /MT:16 /NFL /NDL /NJH /NJS /NP | Out-Null
        if ($LASTEXITCODE -ge 8) { throw "robocopy cache save for $Layer failed ($LASTEXITCODE)." }
        if ($ExtraFiles) {
            foreach ($entry in $ExtraFiles.GetEnumerator()) {
                if (-not (Test-Path -LiteralPath $entry.Value)) { continue }
                $dst = Join-Path $tmpDir $entry.Key
                New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dst) | Out-Null
                Copy-Item -LiteralPath $entry.Value -Destination $dst -Force
            }
        }
        Set-Content -LiteralPath (Join-Path $tmpDir '.complete') -Value $Hash -NoNewline -Encoding ascii
        Publish-AtomicCacheDir -TmpDir $tmpDir -FinalDir $finalDir -Overwrite $overwrite
    } catch {
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
        throw
    }
}

function Restore-DirMirrored {
    param([string]$SourceDir, [string]$DestDir)
    New-Item -ItemType Directory -Force -Path $DestDir | Out-Null
    & robocopy $SourceDir $DestDir /MIR /MT:16 /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "robocopy restore $SourceDir -> $DestDir failed ($LASTEXITCODE)." }
}

function Test-AssembliesPrecompiled {
    param([string]$Dir)
    $names = @('ExoLauncher.dll', 'Microsoft.WinUI.dll')
    $plain = [System.Collections.Generic.List[string]]::new()
    foreach ($name in $names) {
        $full = Join-Path $Dir $name
        if (-not [IO.File]::Exists($full)) {
            $plain.Add("$name (missing)")
            continue
        }
        $stream = [IO.File]::OpenRead($full)
        try {
            $reader = [System.Reflection.PortableExecutable.PEReader]::new($stream)
            try {
                if ($null -eq $reader.PEHeaders.CorHeader -or $reader.PEHeaders.CorHeader.ManagedNativeHeaderDirectory.Size -eq 0) {
                    $plain.Add($name)
                }
            } finally {
                $reader.Dispose()
            }
        } finally {
            $stream.Dispose()
        }
    }
    return $plain.ToArray()
}

function Ensure-NodeModules {
    param([string]$PkgDir)
    $lockFile = Join-Path $PkgDir 'package-lock.json'
    $nmDir = Join-Path $PkgDir 'node_modules'
    $stamp = Join-Path $nmDir '.exo-lock.sha256'
    $lockHash = (Get-FileHash -LiteralPath $lockFile -Algorithm SHA256).Hash.ToLowerInvariant()
    if ((Test-Path -LiteralPath $nmDir) -and [IO.File]::Exists($stamp)) {
        if ((Get-Content -LiteralPath $stamp -Raw).Trim() -eq $lockHash) {
            return 'skipped'
        }
    }
    if ((Test-Path -LiteralPath $nmDir) -and (Test-Path -LiteralPath (Join-Path $nmDir '.package-lock.json'))) {
        $pkgTime = (Get-Item -LiteralPath $lockFile).LastWriteTimeUtc
        $nmTime = (Get-Item -LiteralPath (Join-Path $nmDir '.package-lock.json')).LastWriteTimeUtc
        if ($nmTime -ge $pkgTime) {
            Set-Content -LiteralPath $stamp -Value $lockHash -NoNewline -Encoding ascii
            return 'stamped'
        }
    }
    Push-Location $PkgDir
    try {
        & npm ci --no-audit --no-fund --prefer-offline
        if ($LASTEXITCODE) { throw "npm ci failed in $PkgDir ($LASTEXITCODE)." }
    } finally {
        Pop-Location
    }
    Set-Content -LiteralPath $stamp -Value $lockHash -NoNewline -Encoding ascii
    return 'installed'
}

function Invoke-ParallelTasks {
    param([object[]]$Tasks)
    if ($Tasks.Count -eq 0) { return @() }
    $logDir = Join-Path ([IO.Path]::GetTempPath()) ("exo-pipe-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
    New-Item -ItemType Directory -Force -Path $logDir | Out-Null
    $running = [System.Collections.Generic.List[object]]::new()
    try {
        foreach ($task in $Tasks) {
            $outLog = Join-Path $logDir "$($task.Name).out.log"
            $errLog = Join-Path $logDir "$($task.Name).err.log"
            $psi = [System.Diagnostics.ProcessStartInfo]::new()
            $psi.FileName = $task.FileName
            $psi.Arguments = $task.Arguments
            $psi.WorkingDirectory = $task.WorkingDirectory
            $psi.UseShellExecute = $false
            $psi.RedirectStandardOutput = $true
            $psi.RedirectStandardError = $true
            $psi.CreateNoWindow = $true
            if ($task.Env) {
                foreach ($kv in $task.Env.GetEnumerator()) {
                    if ($null -eq $kv.Value) {
                        [void]$psi.Environment.Remove($kv.Key)
                    } else {
                        $psi.Environment[$kv.Key] = [string]$kv.Value
                    }
                }
            }
            $proc = [System.Diagnostics.Process]::new()
            $proc.StartInfo = $psi
            $sw = [System.Diagnostics.Stopwatch]::StartNew()
            [void]$proc.Start()
            $outTask = $proc.StandardOutput.ReadToEndAsync()
            $errTask = $proc.StandardError.ReadToEndAsync()
            $running.Add([pscustomobject]@{
                Name = $task.Name
                Process = $proc
                OutTask = $outTask
                ErrTask = $errTask
                OutLog = $outLog
                ErrLog = $errLog
                Watch = $sw
            })
        }
        $results = [System.Collections.Generic.List[object]]::new()
        foreach ($r in $running) {
            $r.Process.WaitForExit()
            $r.Watch.Stop()
            $elapsedMs = try {
                [int][math]::Max(0, ($r.Process.ExitTime - $r.Process.StartTime).TotalMilliseconds)
            } catch {
                [int]$r.Watch.ElapsedMilliseconds
            }
            $stdout = $r.OutTask.GetAwaiter().GetResult()
            $stderr = $r.ErrTask.GetAwaiter().GetResult()
            $exitCode = $r.Process.ExitCode
            $r.Process.Dispose()
            $combined = ($stdout + "`n" + $stderr).Trim()
            $errorLines = @($combined -split '\r?\n' | Where-Object {
                $_ -match 'error|FAIL|failed|Exception|fatal|panicked|✖' -and $_ -notmatch '0 error|failed:\s*0'
            } | Select-Object -Last 12)
            $results.Add([pscustomobject]@{
                Name = $r.Name
                Ok = ($exitCode -eq 0)
                ExitCode = $exitCode
                Ms = $elapsedMs
                Output = $combined
                Errors = $errorLines
            })
        }
        return $results.ToArray()
    } finally {
        Remove-Item -LiteralPath $logDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

function Fetch-GitHubReleaseVars {
    $hasGh = $null -ne (Get-Command gh -ErrorAction SilentlyContinue)
    if (-not $hasGh) { return }
    $wanted = @(
        'EXO_OAUTH_SPOTIFY_CLIENT_ID',
        'EXO_OAUTH_DISCORD_CLIENT_ID',
        'EXO_OAUTH_GOOGLE_CLIENT_ID',
        'EXO_OAUTH_TWITCH_CLIENT_ID',
        'EXO_OAUTH_BATTLENET_CLIENT_ID',
        'EXO_OAUTH_MICROSOFT_CLIENT_ID',
        'EXO_OAUTH_RIOT_CLIENT_ID',
        'EXO_OAUTH_EPIC_CLIENT_ID',
        'EXO_DELTA_RELEASE_PUBKEY_HEX'
    )
    $needAny = $wanted | Where-Object { [string]::IsNullOrWhiteSpace([Environment]::GetEnvironmentVariable($_)) }
    if (-not $needAny) { return }
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $raw = (& gh variable list --json name,value 2>$null | Out-String).Trim()
        if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($raw)) {
            foreach ($item in ($raw | ConvertFrom-Json)) {
                if ($wanted -contains $item.name -and [string]::IsNullOrWhiteSpace([Environment]::GetEnvironmentVariable($item.name)) -and -not [string]::IsNullOrWhiteSpace($item.value)) {
                    [Environment]::SetEnvironmentVariable($item.name, $item.value, 'Process')
                }
            }
        }
    } catch {
    } finally {
        $ErrorActionPreference = $prevEap
    }
}

if ($Mode -eq 'release' -and -not $DryRun) {
    Fetch-GitHubReleaseVars
}

$rustProfile = if ($Fast) { 'release-fast' } else { 'release' }
$cdylibProfile = if ($Fast) { 'release-cdylib-fast' } else { 'release-cdylib' }
$includeInstallerBin = ($Mode -eq 'release')

$hashWatch = [System.Diagnostics.Stopwatch]::StartNew()
$rustTok = Get-RustVersionToken
$dotnetTok = Get-DotnetVersionToken
$oauthToks = Get-OAuthEnvTokens

$voiceHash = Get-VoiceLayerHash -RootDir $repo
$webHash = Get-WebLayerHash -RootDir $repo
$nativeRelHash = Get-NativeReleaseHash -RootDir $repo -ProfileName $rustProfile -IncludeInstaller $includeInstallerBin -RustTok $rustTok -EnvToks $oauthToks
$nativeCdylibHash = Get-NativeCdylibHash -RootDir $repo -ProfileName $cdylibProfile -RustTok $rustTok
$steamIpcHash = Get-SteamIpcHash -RootDir $repo -DotnetTok $dotnetTok
$hostHash = Get-HostLayerHash -RootDir $repo -SkipR2R ([bool]$NoR2R) -DotnetTok $dotnetTok -EnvToks $oauthToks
$shadersHash = if ($IncludeAddons) { Get-ShadersLayerHash -RootDir $repo -DotnetTok $dotnetTok } else { $null }
$captureHash = if ($IncludeAddons) { Get-CaptureLayerHash -RootDir $repo -DotnetTok $dotnetTok } else { $null }
$hashWatch.Stop()

$voiceRequired = @('dave.dll', 'opus.dll', 'exo_apm.dll', 'exo-deepfilter.dll')
$nativeRelRequired = @('exo-ui.exe', 'exo-apo-helper.exe', 'exo-power-guard.exe')
if ($includeInstallerBin) { $nativeRelRequired += 'exo-installer.exe' }
$nativeCdylibRequired = @('exo_voice_ml.dll', 'exo_apo.dll')

$localVoiceStamp = Join-Path $repo 'ExoLauncher\obj\.exo-voice-out.sha256'
$voiceCacheRequired = @($voiceRequired | ForEach-Object { "payload\$_" })
$localVoiceReady = (-not $NoCache) -and [IO.File]::Exists($localVoiceStamp) -and ((Get-Content -LiteralPath $localVoiceStamp -Raw).Trim() -eq $voiceHash) -and -not ($voiceRequired | Where-Object { -not [IO.File]::Exists((Join-Path $repo "voice\out\$_")) })
$voiceSeedRoot = $null
if (-not $localVoiceReady -and -not $NoCache) {
    foreach ($sib in $siblingLauncherRoots) {
        $sibVoiceOut = Join-Path $sib 'voice\out'
        $sibHasAll = -not ($voiceRequired | Where-Object { -not [IO.File]::Exists((Join-Path $sibVoiceOut $_)) })
        if ($sibHasAll -and ((Get-VoiceLayerHash -RootDir $sib) -eq $voiceHash)) {
            $voiceSeedRoot = $sib
            break
        }
    }
}
$voiceStatus = if ($localVoiceReady) {
    'local-hit'
} elseif (Test-LayerCacheHit -Layer 'voice' -Hash $voiceHash -RequiredRelPaths $voiceCacheRequired) {
    'cache-hit'
} elseif ($voiceSeedRoot) {
    'worktree-hit'
} else {
    'miss'
}

$localWebStamp = Join-Path $repo 'ExoLauncher\obj\.exo-web-wwwroot.sha256'
$localWebReady = (-not $NoCache) -and [IO.File]::Exists($localWebStamp) -and ((Get-Content -LiteralPath $localWebStamp -Raw).Trim() -eq $webHash) -and [IO.File]::Exists((Join-Path $repo 'ExoLauncher\wwwroot\changelog.gz')) -and [IO.File]::Exists((Join-Path $repo 'ExoLauncher\wwwroot\mouse\index.html'))
$webSeedRoot = $null
if (-not $localWebReady -and -not $NoCache) {
    foreach ($sib in $siblingLauncherRoots) {
        $sibWww = Join-Path $sib 'ExoLauncher\wwwroot'
        if ([IO.File]::Exists((Join-Path $sibWww 'changelog.gz')) -and [IO.File]::Exists((Join-Path $sibWww 'mouse\index.html')) -and ((Get-WebLayerHash -RootDir $sib) -eq $webHash)) {
            $webSeedRoot = $sib
            break
        }
    }
}
$webStatus = if ($localWebReady) {
    'local-hit'
} elseif (Test-LayerCacheHit -Layer 'web' -Hash $webHash -RequiredRelPaths @('payload\changelog.gz', 'payload\mouse\index.html')) {
    'cache-hit'
} elseif ($webSeedRoot) {
    'worktree-hit'
} else {
    'miss'
}

$localNativeRelStamp = Join-Path $repo 'ExoLauncher\obj\.exo-native-release.sha256'
$localNativeRelReady = (-not $NoCache) -and [IO.File]::Exists($localNativeRelStamp) -and ((Get-Content -LiteralPath $localNativeRelStamp -Raw).Trim() -eq $nativeRelHash) -and -not ($nativeRelRequired | Where-Object { -not [IO.File]::Exists((Join-Path $repo "native-ui\target\release\$_")) })
$nativeRelStatus = if ($localNativeRelReady) {
    'local-hit'
} elseif (Test-LayerCacheHit -Layer 'native-release' -Hash $nativeRelHash -RequiredRelPaths $nativeRelRequired) {
    'cache-hit'
} else {
    'miss'
}

$localNativeCdylibStamp = Join-Path $repo 'ExoLauncher\obj\.exo-native-cdylib.sha256'
$localNativeCdylibReady = (-not $NoCache) -and [IO.File]::Exists($localNativeCdylibStamp) -and ((Get-Content -LiteralPath $localNativeCdylibStamp -Raw).Trim() -eq $nativeCdylibHash) -and -not ($nativeCdylibRequired | Where-Object { -not [IO.File]::Exists((Join-Path $repo "native-ui\target\release-cdylib\$_")) })
$nativeCdylibStatus = if ($localNativeCdylibReady) {
    'local-hit'
} elseif (Test-LayerCacheHit -Layer 'native-cdylib' -Hash $nativeCdylibHash -RequiredRelPaths $nativeCdylibRequired) {
    'cache-hit'
} else {
    'miss'
}

$localSteamIpcExe = Join-Path $repo 'ExoLauncher.SteamIpc\bin\x64\Release\native-publish\ExoLauncher.SteamIpc.exe'
$localSteamIpcStamp = Join-Path $repo 'ExoLauncher\obj\.exo-steam-ipc.sha256'
$localSteamIpcReady = (-not $NoCache) -and [IO.File]::Exists($localSteamIpcStamp) -and ((Get-Content -LiteralPath $localSteamIpcStamp -Raw).Trim() -eq $steamIpcHash) -and [IO.File]::Exists($localSteamIpcExe)
$steamIpcStatus = if ($localSteamIpcReady) {
    'local-hit'
} elseif (Test-LayerCacheHit -Layer 'steam-ipc' -Hash $steamIpcHash -RequiredRelPaths @('ExoLauncher.SteamIpc.exe')) {
    'cache-hit'
} else {
    'miss'
}

$localHostReady = (-not $NoCache) -and [IO.File]::Exists($hostStampPath) -and ((Get-Content -LiteralPath $hostStampPath -Raw).Trim() -eq $hostHash) -and [IO.File]::Exists((Join-Path $publishDir 'ExoLauncher.exe')) -and ($NoR2R -or (Test-AssembliesPrecompiled -Dir $publishDir).Count -eq 0)
$hostStatus = if ($localHostReady) {
    'local-hit'
} elseif (Test-LayerCacheHit -Layer 'host' -Hash $hostHash -RequiredRelPaths @('payload\ExoLauncher.exe', 'payload\ExoLauncher.dll')) {
    'cache-hit'
} else {
    'miss'
}

$shadersStatus = if (-not $IncludeAddons) {
    'skipped'
} elseif (Test-LayerCacheHit -Layer 'shaders' -Hash $shadersHash -RequiredRelPaths @('payload\engine\ExoShaders.Service.exe')) {
    'cache-hit'
} else {
    'miss'
}

$captureStatus = if (-not $IncludeAddons) {
    'skipped'
} elseif (Test-LayerCacheHit -Layer 'capture' -Hash $captureHash -RequiredRelPaths @('payload\ExoCapture.exe')) {
    'cache-hit'
} else {
    'miss'
}

$planLayers = [ordered]@{
    voice = [ordered]@{ hash = $voiceHash; status = $voiceStatus; ms = 0 }
    web = [ordered]@{ hash = $webHash; status = $webStatus; ms = 0 }
    'native-release' = [ordered]@{ hash = $nativeRelHash; status = $nativeRelStatus; profile = $rustProfile; ms = 0 }
    'native-cdylib' = [ordered]@{ hash = $nativeCdylibHash; status = $nativeCdylibStatus; profile = $cdylibProfile; ms = 0 }
    'steam-ipc' = [ordered]@{ hash = $steamIpcHash; status = $steamIpcStatus; ms = 0 }
    host = [ordered]@{ hash = $hostHash; status = $hostStatus; r2r = (-not $NoR2R); ms = 0 }
    shaders = [ordered]@{ hash = $shadersHash; status = $shadersStatus; ms = 0 }
    capture = [ordered]@{ hash = $captureHash; status = $captureStatus; ms = 0 }
}

$report = [ordered]@{
    mode = $Mode
    version = $version
    repo = $repo
    mainCheckout = $mainLauncherRoot
    cacheDir = $CacheDir
    cargoTargetDir = $cargoTargetDir
    sccache = ($null -ne (Get-Command sccache -ErrorAction SilentlyContinue))
    dryRun = [bool]$DryRun
    fast = [bool]$Fast
    r2r = (-not $NoR2R)
    hashMs = [int]$hashWatch.ElapsedMilliseconds
    layers = $planLayers
    gates = @()
    smoke = $null
    swapped = $false
    prUrl = $null
    totalMs = 0
}

Write-Host ''
Write-Host ("Exo One-Shot Pipeline [{0}] v{1} (hash: {2} ms)" -f $Mode, $version, $report.hashMs) -ForegroundColor Cyan
Write-Host ("  Cargo target : {0} (sccache: {1})" -f $cargoTargetDir, $report.sccache) -ForegroundColor DarkGray
Write-Host ("  Layer cache  : {0}" -f $layersCacheRoot) -ForegroundColor DarkGray
foreach ($k in $planLayers.Keys) {
    $l = $planLayers[$k]
    if ($l.status -eq 'skipped') { continue }
    $color = if ($l.status -eq 'miss') { 'Yellow' } else { 'Green' }
    Write-Host ("  [{0,-9}] {1,-15} {2}" -f $l.status, $k, $l.hash) -ForegroundColor $color
}

if ($DryRun) {
    $pipelineWatch.Stop()
    $report.totalMs = [int]$pipelineWatch.ElapsedMilliseconds
    if (-not [string]::IsNullOrWhiteSpace($JsonReport)) {
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent ([IO.Path]::GetFullPath($JsonReport))) | Out-Null
        Set-Content -LiteralPath $JsonReport -Value ($report | ConvertTo-Json -Depth 6) -Encoding utf8NoBOM
    }
    Write-Host ("Dry-run complete in {0} ms (no files modified)." -f $report.totalMs) -ForegroundColor Cyan
    exit 0
}

New-Item -ItemType Directory -Force -Path (Join-Path $repo 'ExoLauncher\obj'), $layersCacheRoot, $cargoTargetDir | Out-Null

$swVoice = [System.Diagnostics.Stopwatch]::StartNew()
$voiceOutDir = Join-Path $repo 'voice\out'
if ($voiceStatus -eq 'cache-hit') {
    Restore-DirMirrored -SourceDir (Join-Path (Get-LayerCachePath -Layer 'voice' -Hash $voiceHash) 'payload') -DestDir $voiceOutDir
    Set-Content -LiteralPath $localVoiceStamp -Value $voiceHash -NoNewline -Encoding ascii
} elseif ($voiceStatus -eq 'worktree-hit') {
    Restore-DirMirrored -SourceDir (Join-Path $voiceSeedRoot 'voice\out') -DestDir $voiceOutDir
    Save-LayerCacheFromDir -Layer 'voice' -Hash $voiceHash -SourceDir $voiceOutDir -Force
    Set-Content -LiteralPath $localVoiceStamp -Value $voiceHash -NoNewline -Encoding ascii
} elseif ($voiceStatus -eq 'local-hit') {
    if (-not (Test-LayerCacheHit -Layer 'voice' -Hash $voiceHash -RequiredRelPaths $voiceCacheRequired)) {
        Save-LayerCacheFromDir -Layer 'voice' -Hash $voiceHash -SourceDir $voiceOutDir -Force
    }
}
$swVoice.Stop()
$planLayers['voice'].ms = [int]$swVoice.ElapsedMilliseconds

$swWeb = [System.Diagnostics.Stopwatch]::StartNew()
$wwwDir = Join-Path $repo 'ExoLauncher\wwwroot'
if ($webStatus -eq 'cache-hit') {
    Restore-DirMirrored -SourceDir (Join-Path (Get-LayerCachePath -Layer 'web' -Hash $webHash) 'payload') -DestDir $wwwDir
    Set-Content -LiteralPath $localWebStamp -Value $webHash -NoNewline -Encoding ascii
} elseif ($webStatus -eq 'worktree-hit') {
    Restore-DirMirrored -SourceDir (Join-Path $webSeedRoot 'ExoLauncher\wwwroot') -DestDir $wwwDir
    Save-LayerCacheFromDir -Layer 'web' -Hash $webHash -SourceDir $wwwDir
    Set-Content -LiteralPath $localWebStamp -Value $webHash -NoNewline -Encoding ascii
} elseif ($webStatus -eq 'local-hit') {
    if (-not (Test-LayerCacheHit -Layer 'web' -Hash $webHash -RequiredRelPaths @('payload\index.html', 'payload\mouse\index.html'))) {
        Save-LayerCacheFromDir -Layer 'web' -Hash $webHash -SourceDir $wwwDir
    }
}
$swWeb.Stop()
$planLayers['web'].ms = [int]$swWeb.ElapsedMilliseconds

$localTargetRel = Join-Path $repo 'native-ui\target\release'
$localTargetCdylib = Join-Path $repo 'native-ui\target\release-cdylib'
$swNR = [System.Diagnostics.Stopwatch]::StartNew()
if ($nativeRelStatus -eq 'cache-hit') {
    New-Item -ItemType Directory -Force -Path $localTargetRel | Out-Null
    Copy-Item (Join-Path (Get-LayerCachePath -Layer 'native-release' -Hash $nativeRelHash) '*') $localTargetRel -Force -Exclude '.complete'
    Set-Content -LiteralPath $localNativeRelStamp -Value $nativeRelHash -NoNewline -Encoding ascii
}
$swNR.Stop()
$planLayers['native-release'].ms = [int]$swNR.ElapsedMilliseconds

$swNC = [System.Diagnostics.Stopwatch]::StartNew()
if ($nativeCdylibStatus -eq 'cache-hit') {
    New-Item -ItemType Directory -Force -Path $localTargetCdylib | Out-Null
    Copy-Item (Join-Path (Get-LayerCachePath -Layer 'native-cdylib' -Hash $nativeCdylibHash) '*') $localTargetCdylib -Force -Exclude '.complete'
    Set-Content -LiteralPath $localNativeCdylibStamp -Value $nativeCdylibHash -NoNewline -Encoding ascii
}
$swNC.Stop()
$planLayers['native-cdylib'].ms = [int]$swNC.ElapsedMilliseconds

$swSteam = [System.Diagnostics.Stopwatch]::StartNew()
if ($steamIpcStatus -eq 'cache-hit') {
    $steamOutDir = Split-Path -Parent $localSteamIpcExe
    New-Item -ItemType Directory -Force -Path $steamOutDir | Out-Null
    Copy-Item (Join-Path (Get-LayerCachePath -Layer 'steam-ipc' -Hash $steamIpcHash) '*') $steamOutDir -Force -Exclude '.complete'
    (Get-Item -LiteralPath $localSteamIpcExe).LastWriteTimeUtc = [DateTime]::UtcNow
    Set-Content -LiteralPath $localSteamIpcStamp -Value $steamIpcHash -NoNewline -Encoding ascii
}
$swSteam.Stop()
$planLayers['steam-ipc'].ms = [int]$swSteam.ElapsedMilliseconds

$buildTasks = [System.Collections.Generic.List[object]]::new()
$pwshExe = (Get-Command pwsh).Source
$vsInstaller = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer'
$pathWithVs = if ((Test-Path -LiteralPath $vsInstaller) -and (($env:PATH -split ';') -notcontains $vsInstaller)) {
    "$vsInstaller;$env:PATH"
} else {
    $env:PATH
}

if ($voiceStatus -eq 'miss') {
    $buildTasks.Add([pscustomobject]@{
        Name = 'voice'
        FileName = $pwshExe
        Arguments = "-NoProfile -File `"$(Join-Path $repo 'voice\build.ps1')`""
        WorkingDirectory = $repo
        Env = @{}
    })
}
if ($webStatus -eq 'miss') {
    $null = Ensure-NodeModules -PkgDir (Join-Path $repo 'mouse')
    $buildTasks.Add([pscustomobject]@{
        Name = 'web'
        FileName = 'node'
        Arguments = 'tools/build-wwwroot.mjs'
        WorkingDirectory = $repo
        Env = @{}
    })
}
if ($nativeRelStatus -eq 'miss' -or $nativeCdylibStatus -eq 'miss') {
    $cargoCommands = [System.Collections.Generic.List[string]]::new()
    if ($nativeRelStatus -eq 'miss') {
        $relArgs = "cargo build --profile $rustProfile --locked -p exo-ui -p exo-audio-apo -p exo-power-guard --bin exo-ui --bin exo-apo-helper --bin exo-power-guard"
        if ($includeInstallerBin) {
            $relArgs = "$relArgs -p exo-installer --bin exo-installer"
        }
        $cargoCommands.Add($relArgs)
    }
    if ($nativeCdylibStatus -eq 'miss') {
        $cargoCommands.Add("cargo build --profile $cdylibProfile --locked -p exo-voice-ml -p exo-audio-apo --lib")
    }
    $cargoEnv = @{ CARGO_TARGET_DIR = $cargoTargetDir }
    $sccacheCmd = Get-Command sccache -ErrorAction SilentlyContinue
    if ($sccacheCmd -and [string]::IsNullOrWhiteSpace($env:RUSTC_WRAPPER)) {
        $cargoEnv['RUSTC_WRAPPER'] = $sccacheCmd.Source
        $cargoEnv['CARGO_INCREMENTAL'] = '0'
    }
    $buildTasks.Add([pscustomobject]@{
        Name = 'native-rust'
        FileName = 'cmd.exe'
        Arguments = '/c ' + ($cargoCommands -join ' && ')
        WorkingDirectory = (Join-Path $repo 'native-ui')
        Env = $cargoEnv
    })
}
if ($steamIpcStatus -eq 'miss') {
    $steamOutDir = Split-Path -Parent $localSteamIpcExe
    $steamProj = Join-Path $repo 'ExoLauncher.SteamIpc\ExoLauncher.SteamIpc.csproj'
    $buildTasks.Add([pscustomobject]@{
        Name = 'steam-ipc'
        FileName = 'dotnet'
        Arguments = "publish `"$steamProj`" -c Release -r win-x64 -p:Platform=x64 --self-contained true -p:PublishAot=true --output `"$steamOutDir`" -v q -nologo"
        WorkingDirectory = $repo
        Env = @{ PATH = $pathWithVs }
    })
}
if ($IncludeAddons -and $captureStatus -eq 'miss') {
    $buildTasks.Add([pscustomobject]@{
        Name = 'capture'
        FileName = $pwshExe
        Arguments = "-NoProfile -File `"$(Join-Path $repo 'capture\build.ps1')`""
        WorkingDirectory = $repo
        Env = @{ PATH = $pathWithVs }
    })
}
$shadersStageTmp = $null
if ($IncludeAddons -and $shadersStatus -eq 'miss') {
    $allowDirtyArg = if ($Mode -eq 'release') { '' } else { '-AllowDirty' }
    $shadersStageTmp = Join-Path ([IO.Path]::GetTempPath()) ("exo-shaders-out-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
    $buildTasks.Add([pscustomobject]@{
        Name = 'shaders'
        FileName = $pwshExe
        Arguments = "-NoProfile -Command `"`$s = & '$(Join-Path $repo 'tools\Build-ShadersEngine.ps1')' $allowDirtyArg; New-Item -ItemType Directory -Force -Path '$shadersStageTmp' | Out-Null; robocopy `$s '$shadersStageTmp' /MIR /NFL /NDL /NJH /NJS /NP | Out-Null; if (`$LASTEXITCODE -ge 8) { exit `$LASTEXITCODE }; Remove-Item `$s -Recurse -Force`""
        WorkingDirectory = $repo
        Env = @{}
    })
}

if ($buildTasks.Count -gt 0) {
    Write-Host ("Building {0} missed upstream layer(s) in parallel: {1}" -f $buildTasks.Count, (($buildTasks | ForEach-Object Name) -join ', ')) -ForegroundColor Cyan
    $buildResults = Invoke-ParallelTasks -Tasks $buildTasks.ToArray()
    $failedBuilds = @($buildResults | Where-Object { -not $_.Ok })
    foreach ($res in $buildResults) {
        $col = if ($res.Ok) { 'Green' } else { 'Red' }
        Write-Host ("  layer {0,-12} {1} ({2} ms)" -f $res.Name, $(if ($res.Ok) { 'OK' } else { 'FAIL' }), $res.Ms) -ForegroundColor $col
        if ($res.Name -eq 'native-rust') {
            if ($nativeRelStatus -eq 'miss') { $planLayers['native-release'].ms = $res.Ms }
            if ($nativeCdylibStatus -eq 'miss') { $planLayers['native-cdylib'].ms = $res.Ms }
        } elseif ($planLayers.Contains($res.Name)) {
            $planLayers[$res.Name].ms = $res.Ms
        }
        if (-not $res.Ok) {
            foreach ($line in $res.Errors) { Write-Host "    $line" -ForegroundColor Red }
        }
    }
    if ($failedBuilds.Count -gt 0) {
        throw "Upstream layer build failed: $(($failedBuilds | ForEach-Object Name) -join ', ')"
    }
}

if ($voiceStatus -eq 'miss') {
    Save-LayerCacheFromDir -Layer 'voice' -Hash $voiceHash -SourceDir $voiceOutDir
    Set-Content -LiteralPath $localVoiceStamp -Value $voiceHash -NoNewline -Encoding ascii
}
if ($webStatus -eq 'miss') {
    Save-LayerCacheFromDir -Layer 'web' -Hash $webHash -SourceDir $wwwDir
    Set-Content -LiteralPath $localWebStamp -Value $webHash -NoNewline -Encoding ascii
}
if ($nativeRelStatus -eq 'miss') {
    $srcDir = Join-Path $cargoTargetDir $rustProfile
    New-Item -ItemType Directory -Force -Path $localTargetRel | Out-Null
    $map = @{}
    foreach ($fname in @('exo-ui.exe', 'exo_ui.pdb', 'exo-apo-helper.exe', 'exo_apo_helper.pdb', 'exo-power-guard.exe', 'exo-installer.exe', 'exo_installer.pdb')) {
        $src = Join-Path $srcDir $fname
        if ([IO.File]::Exists($src)) {
            $dst = Join-Path $localTargetRel $fname
            if ([IO.Path]::GetFullPath($src) -ne [IO.Path]::GetFullPath($dst)) {
                Copy-Item -LiteralPath $src -Destination $dst -Force
            }
            $map[$fname] = $dst
        }
    }
    Save-LayerCacheFromFiles -Layer 'native-release' -Hash $nativeRelHash -FileMap $map
    Set-Content -LiteralPath $localNativeRelStamp -Value $nativeRelHash -NoNewline -Encoding ascii
}
if ($nativeCdylibStatus -eq 'miss') {
    $srcDir = Join-Path $cargoTargetDir $cdylibProfile
    New-Item -ItemType Directory -Force -Path $localTargetCdylib | Out-Null
    $map = @{}
    foreach ($fname in @('exo_voice_ml.dll', 'exo_voice_ml.pdb', 'exo_apo.dll', 'exo_apo.pdb')) {
        $src = Join-Path $srcDir $fname
        if ([IO.File]::Exists($src)) {
            $dst = Join-Path $localTargetCdylib $fname
            if ([IO.Path]::GetFullPath($src) -ne [IO.Path]::GetFullPath($dst)) {
                Copy-Item -LiteralPath $src -Destination $dst -Force
            }
            $map[$fname] = $dst
        }
    }
    Save-LayerCacheFromFiles -Layer 'native-cdylib' -Hash $nativeCdylibHash -FileMap $map
    Set-Content -LiteralPath $localNativeCdylibStamp -Value $nativeCdylibHash -NoNewline -Encoding ascii
}
if ($steamIpcStatus -eq 'miss') {
    $steamOutDir = Split-Path -Parent $localSteamIpcExe
    $map = @{}
    foreach ($fname in @('ExoLauncher.SteamIpc.exe', 'ExoLauncher.SteamIpc.pdb')) {
        $src = Join-Path $steamOutDir $fname
        if ([IO.File]::Exists($src)) { $map[$fname] = $src }
    }
    Save-LayerCacheFromFiles -Layer 'steam-ipc' -Hash $steamIpcHash -FileMap $map
    Set-Content -LiteralPath $localSteamIpcStamp -Value $steamIpcHash -NoNewline -Encoding ascii
}
if ($IncludeAddons -and $captureStatus -eq 'miss') {
    Save-LayerCacheFromDir -Layer 'capture' -Hash $captureHash -SourceDir (Join-Path $repo 'capture\out')
}
if ($IncludeAddons -and $shadersStatus -eq 'miss' -and $shadersStageTmp) {
    Save-LayerCacheFromDir -Layer 'shaders' -Hash $shadersHash -SourceDir $shadersStageTmp
    Remove-Item -LiteralPath $shadersStageTmp -Recurse -Force -ErrorAction SilentlyContinue
}

$swHost = [System.Diagnostics.Stopwatch]::StartNew()
$hostPdbPath = Join-Path $repo "ExoLauncher\bin\x64\Release\$tfm\win-x64\ExoLauncher.pdb"
if ($hostStatus -eq 'cache-hit') {
    $hostCacheDir = Get-LayerCachePath -Layer 'host' -Hash $hostHash
    Restore-DirMirrored -SourceDir (Join-Path $hostCacheDir 'payload') -DestDir $publishDir
    $cachedHostPdb = Join-Path $hostCacheDir 'symbols\ExoLauncher.pdb'
    if ([IO.File]::Exists($cachedHostPdb)) {
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $hostPdbPath) | Out-Null
        Copy-Item -LiteralPath $cachedHostPdb -Destination $hostPdbPath -Force
    }
    if (-not $NoR2R) {
        $plainCached = Test-AssembliesPrecompiled -Dir $publishDir
        if ($plainCached.Count -gt 0) {
            throw "Cached host publish failed ReadyToRun check ($($plainCached -join ', ')); re-run with -NoCache."
        }
    }
    Set-Content -LiteralPath $hostStampPath -Value $hostHash -NoNewline -Encoding ascii
} elseif ($hostStatus -eq 'miss') {
    Get-ChildItem -Recurse -Directory (Join-Path $repo 'ExoLauncher\bin'), (Join-Path $repo 'ExoLauncher\obj') -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match 'Release\\.*win-x64\\(publish|R2R)$' } |
        ForEach-Object { Remove-Item -Recurse -Force $_.FullName }
    $pubArgs = @(
        'publish', (Join-Path $repo 'ExoLauncher\ExoLauncher.csproj'),
        '-c', 'Release', '-p:Platform=x64', '-r', 'win-x64', '--self-contained',
        '-p:SkipWebUiBuild=true', '-v', 'q', '-nologo'
    )
    if ($NoR2R) {
        $pubArgs += @('-p:PublishReadyToRun=false', '-p:PublishTrimmed=false')
    }
    $prevPath = $env:PATH
    $env:PATH = $pathWithVs
    try {
        & dotnet @pubArgs
        if ($LASTEXITCODE) { throw "dotnet publish failed ($LASTEXITCODE)." }
    } finally {
        $env:PATH = $prevPath
    }
    if (-not $NoR2R) {
        $plain = Test-AssembliesPrecompiled -Dir $publishDir
        if ($plain.Count -gt 0) {
            throw "Publish produced non-ReadyToRun assemblies: $($plain -join ', ')"
        }
    }
    $hostExtra = if ([IO.File]::Exists($hostPdbPath)) { @{ 'symbols\ExoLauncher.pdb' = $hostPdbPath } } else { $null }
    Save-LayerCacheFromDir -Layer 'host' -Hash $hostHash -SourceDir $publishDir -ExtraFiles $hostExtra
    Set-Content -LiteralPath $hostStampPath -Value $hostHash -NoNewline -Encoding ascii
}

foreach ($overlay in @(
    @{ Src = (Join-Path $localTargetRel 'exo-ui.exe'); Dst = (Join-Path $publishDir 'exo-ui.exe') },
    @{ Src = (Join-Path $localTargetRel 'exo-apo-helper.exe'); Dst = (Join-Path $publishDir 'exo-apo-helper.exe') },
    @{ Src = (Join-Path $localTargetRel 'exo-power-guard.exe'); Dst = (Join-Path $publishDir 'exo-power-guard.exe') },
    @{ Src = (Join-Path $localTargetCdylib 'exo_voice_ml.dll'); Dst = (Join-Path $publishDir 'exo_voice_ml.dll') },
    @{ Src = (Join-Path $localTargetCdylib 'exo_apo.dll'); Dst = (Join-Path $publishDir 'exo_apo.dll') },
    @{ Src = $localSteamIpcExe; Dst = (Join-Path $publishDir 'steam-ipc\ExoLauncher.SteamIpc.exe') }
)) {
    if ([IO.File]::Exists($overlay.Src)) {
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $overlay.Dst) | Out-Null
        $needsCopy = -not [IO.File]::Exists($overlay.Dst) -or
            ((Get-Item -LiteralPath $overlay.Src).Length -ne (Get-Item -LiteralPath $overlay.Dst).Length) -or
            ((Get-Item -LiteralPath $overlay.Src).LastWriteTimeUtc -ne (Get-Item -LiteralPath $overlay.Dst).LastWriteTimeUtc)
        if ($needsCopy) {
            Copy-Item -LiteralPath $overlay.Src -Destination $overlay.Dst -Force
        }
    }
}
foreach ($vFile in Get-ChildItem -LiteralPath $voiceOutDir -File -ErrorAction SilentlyContinue) {
    if ($vFile.Extension -in @('.dll', '.txt')) {
        $dst = Join-Path $publishDir $vFile.Name
        $needsCopy = -not [IO.File]::Exists($dst) -or
            ((Get-Item -LiteralPath $dst).Length -ne $vFile.Length) -or
            ((Get-Item -LiteralPath $dst).LastWriteTimeUtc -ne $vFile.LastWriteTimeUtc)
        if ($needsCopy) {
            Copy-Item -LiteralPath $vFile.FullName -Destination $dst -Force
        }
    }
}
foreach ($webSub in @('mouse', 'pay')) {
    $srcSub = Join-Path $wwwDir $webSub
    if (Test-Path -LiteralPath $srcSub) {
        Restore-DirMirrored -SourceDir $srcSub -DestDir (Join-Path $publishDir "wwwroot\$webSub")
    }
}
$clGz = Join-Path $wwwDir 'changelog.gz'
if ([IO.File]::Exists($clGz)) {
    New-Item -ItemType Directory -Force -Path (Join-Path $publishDir 'wwwroot') | Out-Null
    Copy-Item -LiteralPath $clGz -Destination (Join-Path $publishDir 'wwwroot\changelog.gz') -Force
}

$voiceModelsList = @(& (Join-Path $repo 'tools\Fetch-VoiceModels.ps1') -Destination $publishDir)

if ($IncludeAddons) {
    $shadersCachePayload = Join-Path (Get-LayerCachePath -Layer 'shaders' -Hash $shadersHash) 'payload'
    $shadersAddon = Join-Path $publishDir 'addons\shaders'
    Restore-DirMirrored -SourceDir (Join-Path $shadersCachePayload 'engine') -DestDir (Join-Path $shadersAddon 'engine')
    foreach ($notice in @('LICENSE', 'LICENSE-EXCEPTION.txt', 'THIRD-PARTY-NOTICES.md')) {
        $srcNotice = Join-Path $shadersCachePayload $notice
        if ([IO.File]::Exists($srcNotice)) { Copy-Item -LiteralPath $srcNotice -Destination (Join-Path $shadersAddon $notice) -Force }
    }
    $captureCachePayload = Join-Path (Get-LayerCachePath -Layer 'capture' -Hash $captureHash) 'payload'
    $captureAddon = Join-Path $publishDir 'addons\capture'
    New-Item -ItemType Directory -Force -Path $captureAddon | Out-Null
    Copy-Item -LiteralPath (Join-Path $captureCachePayload 'ExoCapture.exe') -Destination $captureAddon -Force
    Copy-Item -LiteralPath (Join-Path $repo 'capture\LICENSE') -Destination $captureAddon -Force
    Restore-DirMirrored -SourceDir (Join-Path $captureCachePayload 'obs') -DestDir (Join-Path $captureAddon 'obs')
}
$swHost.Stop()
$planLayers['host'].ms = [int]$swHost.ElapsedMilliseconds

if ($Verify) {
    $changedFiles = @()
    if (-not $AllGates) {
        $diffOut = (& git -C $workspaceRoot diff --name-only origin/main...HEAD 2>$null)
        $statusOut = (& git -C $workspaceRoot status --porcelain 2>$null | ForEach-Object { $_.Substring(3).Trim() })
        $changedFiles = @($diffOut + $statusOut | Where-Object { $_ } | Sort-Object -Unique)
    }
    $runMouse = $AllGates -or ($changedFiles | Where-Object { $_ -match '^apps/launcher/mouse/' }).Count -gt 0
    $runRust = $AllGates -or ($changedFiles | Where-Object { $_ -match '^apps/launcher/(native-ui|contracts)/' }).Count -gt 0
    $runDotnet = $AllGates -or ($changedFiles | Where-Object { $_ -match '^apps/launcher/(ExoLauncher|Directory\.Build|BannedSymbols|global\.json|VERSION)' }).Count -gt 0

    $tsPath = Join-Path $repo 'mouse\node_modules\typescript\lib\typescript.js'
    if (-not [IO.File]::Exists($tsPath)) {
        foreach ($sib in $siblingLauncherRoots) {
            $sibTs = Join-Path $sib 'mouse\node_modules\typescript\lib\typescript.js'
            if ([IO.File]::Exists($sibTs)) {
                $tsPath = $sibTs
                break
            }
        }
    }
    $commentsEnv = @{}
    if ([IO.File]::Exists($tsPath)) { $commentsEnv['EXO_COMMENTS_TS_PATH'] = ([Uri]$tsPath).AbsoluteUri }

    $gateTasks = [System.Collections.Generic.List[object]]::new()
    $gateTasks.Add([pscustomobject]@{
        Name = 'comments'
        FileName = 'node'
        Arguments = 'tools/check-comments.mjs'
        WorkingDirectory = $repo
        Env = $commentsEnv
    })
    $gateTasks.Add([pscustomobject]@{
        Name = 'contracts'
        FileName = 'node'
        Arguments = 'tools/check-contracts.mjs'
        WorkingDirectory = $repo
        Env = @{}
    })
    $toolsTests = @('tools/exo.test.mjs')
    if ([IO.File]::Exists((Join-Path $repo 'tools\e2e\lib\affected.test.mjs'))) {
        $toolsTests += 'tools/e2e/lib/affected.test.mjs'
    }
    if ([IO.File]::Exists((Join-Path $repo 'tools\build-exo.test.mjs'))) {
        $toolsTests += 'tools/build-exo.test.mjs'
    }
    $gateTasks.Add([pscustomobject]@{
        Name = 'tools-test'
        FileName = 'node'
        Arguments = '--test ' + ($toolsTests -join ' ')
        WorkingDirectory = $repo
        Env = @{}
    })
    if ($runMouse) {
        $null = Ensure-NodeModules -PkgDir (Join-Path $repo 'mouse')
        $gateTasks.Add([pscustomobject]@{
            Name = 'mouse-check'
            FileName = 'cmd.exe'
            Arguments = '/c npm run -s check'
            WorkingDirectory = (Join-Path $repo 'mouse')
            Env = @{}
        })
    }
    if ($runRust) {
        $rustEnv = @{ CARGO_TARGET_DIR = $cargoTargetDir }
        $gateTasks.Add([pscustomobject]@{
            Name = 'rust-gates'
            FileName = 'cmd.exe'
            Arguments = '/c cargo fmt --all -- --check && cargo clippy --workspace --locked && cargo test --workspace --locked'
            WorkingDirectory = (Join-Path $repo 'native-ui')
            Env = $rustEnv
        })
    }
    if ($runDotnet) {
        $gateTasks.Add([pscustomobject]@{
            Name = 'dotnet-test'
            FileName = 'dotnet'
            Arguments = "test --project ExoLauncher.Tests\ExoLauncher.Tests.csproj -c Release -p:Platform=x64 -p:SkipWebUiBuild=true -nologo"
            WorkingDirectory = $repo
            Env = @{ PATH = $pathWithVs }
        })
    }

    Write-Host ("Running {0} verification gate(s) in parallel: {1}" -f $gateTasks.Count, (($gateTasks | ForEach-Object Name) -join ', ')) -ForegroundColor Cyan
    $gateResults = Invoke-ParallelTasks -Tasks $gateTasks.ToArray()
    $report.gates = @($gateResults | ForEach-Object { [ordered]@{ name = $_.Name; ok = $_.Ok; ms = $_.Ms; exitCode = $_.ExitCode } })
    foreach ($g in $gateResults) {
        $col = if ($g.Ok) { 'Green' } else { 'Red' }
        Write-Host ("  gate  {0,-12} {1} ({2} ms)" -f $g.Name, $(if ($g.Ok) { 'PASS' } else { 'FAIL' }), $g.Ms) -ForegroundColor $col
        if (-not $g.Ok) {
            foreach ($line in $g.Errors) { Write-Host "    $line" -ForegroundColor Red }
        }
    }
    $failedGates = @($gateResults | Where-Object { -not $_.Ok })
    if ($failedGates.Count -gt 0) {
        throw "Verification gate(s) failed: $(($failedGates | ForEach-Object Name) -join ', ')"
    }
}

if ($Smoke) {
    $swSmoke = [System.Diagnostics.Stopwatch]::StartNew()
    $nativeAudio = @('dave.dll', 'opus.dll', 'exo_apm.dll', 'exo-deepfilter.dll', 'exo_voice_ml.dll', 'onnxruntime.dll', 'exo_apo.dll')
    if ([IO.File]::Exists((Join-Path $publishDir 'sherpa-onnx-c-api.dll'))) {
        throw 'sherpa-onnx-c-api.dll must not ship; exo_voice_ml.dll replaces it.'
    }
    $requiredParts = $nativeAudio + @(
        'ExoLauncher.exe', 'exo-ui.exe', 'exo-apo-helper.exe', 'exo-power-guard.exe',
        'wwwroot\mouse\index.html', 'wwwroot\changelog.gz', 'steam-ipc\ExoLauncher.SteamIpc.exe'
    ) + $voiceModelsList
    if ($IncludeAddons) {
        $requiredParts += @('addons\shaders\engine\ExoShaders.Service.exe', 'addons\capture\ExoCapture.exe')
    }
    $missingParts = @($requiredParts | Where-Object { -not (Test-Path -LiteralPath (Join-Path $publishDir $_)) })
    if ($missingParts.Count -gt 0) {
        throw "Publish folder lacks required parts: $($missingParts -join ', ')"
    }
    $leakedPdbs = @(Get-ChildItem -Recurse -File -Filter '*.pdb' -Path $publishDir)
    if ($leakedPdbs.Count -gt 0) {
        throw "Debug symbols leaked into publish: $(($leakedPdbs | ForEach-Object Name) -join ', ')"
    }
    $deadDlls = @($nativeAudio | Where-Object {
        $handle = [IntPtr]::Zero
        -not [System.Runtime.InteropServices.NativeLibrary]::TryLoad((Join-Path $publishDir $_), [ref]$handle)
    })
    if ($deadDlls.Count -gt 0) {
        throw "Native audio/voice libraries failed to load: $($deadDlls -join ', ')"
    }
    $plainAssemblies = @()
    if (-not $NoR2R) {
        $plainAssemblies = Test-AssembliesPrecompiled -Dir $publishDir
        if ($plainAssemblies.Count -gt 0) {
            throw "ReadyToRun verification failed; plain IL found in: $($plainAssemblies -join ', ')"
        }
    }
    & (Join-Path $repo 'tools\Test-ExeMetadata.ps1') -Root $publishDir -ExpectedVersion $version | Out-Null
    if ($LASTEXITCODE) { throw "Test-ExeMetadata.ps1 failed ($LASTEXITCODE)." }
    $swSmoke.Stop()
    $report.smoke = [ordered]@{
        ok = $true
        ms = [int]$swSmoke.ElapsedMilliseconds
        checkedParts = $requiredParts.Count
        nativeDllsLoaded = $nativeAudio.Count
        r2rVerified = (-not $NoR2R)
    }
    Write-Host ("  smoke headless     PASS ({0} ms; {1} parts, {2} native DLLs loaded, R2R={3})" -f $report.smoke.ms, $requiredParts.Count, $nativeAudio.Count, (-not $NoR2R)) -ForegroundColor Green
}

if ($Mode -eq 'release') {
    $relArgs = @('-NoProfile', '-File', (Join-Path $repo 'tools\Build-Release.ps1'), '-PackageOnly')
    if (-not [string]::IsNullOrWhiteSpace($Release)) { $relArgs += @('-Release', $Release) }
    & $pwshExe @relArgs
    if ($LASTEXITCODE) { throw "Build-Release.ps1 packaging failed ($LASTEXITCODE)." }
}

if ($Swap) {
    Write-Host 'Swapping staged publish into installed ExoLauncher...' -ForegroundColor Cyan
    & $pwshExe -NoProfile -File (Join-Path $repo 'tools\swap-dev.ps1')
    if ($LASTEXITCODE) { throw "swap-dev.ps1 failed ($LASTEXITCODE)." }
    $report.swapped = $true
}

if ($E2E) {
    Write-Host 'Running live E2E verification...' -ForegroundColor Cyan
    Push-Location $repo
    try {
        & node tools\e2e\run.mjs
        if ($LASTEXITCODE) { throw "E2E suite failed ($LASTEXITCODE)." }
    } finally {
        Pop-Location
    }
}

if ($Pr) {
    $dirty = (& git -C $workspaceRoot status --porcelain 2>$null | Out-String).Trim()
    if (-not [string]::IsNullOrWhiteSpace($dirty)) {
        throw 'Cannot create PR with uncommitted changes. Commit first, then re-run with -Pr.'
    }
    $branch = (& git -C $workspaceRoot rev-parse --abbrev-ref HEAD).Trim()
    if ($branch -eq 'main' -or $branch -eq 'HEAD') {
        throw "Refusing to open PR from branch '$branch'."
    }
    & git -C $workspaceRoot push -u origin $branch
    if ($LASTEXITCODE) { throw "git push failed ($LASTEXITCODE)." }
    $existingPr = (& gh pr view $branch --json url --jq '.url' 2>$null | Out-String).Trim()
    if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($existingPr)) {
        $report.prUrl = $existingPr
    } else {
        $title = if (-not [string]::IsNullOrWhiteSpace($PrTitle)) { $PrTitle } else { $branch }
        $body = "Built and verified via tools/Build-Exo.ps1 (-Mode $Mode, total $([math]::Round($pipelineWatch.Elapsed.TotalSeconds, 1))s)."
        $createdUrl = (& gh pr create --base $PrBase --head $branch --title $title --body $body | Out-String).Trim()
        if ($LASTEXITCODE) { throw "gh pr create failed ($LASTEXITCODE)." }
        $report.prUrl = $createdUrl
    }
    Write-Host ("  PR ready: {0}" -f $report.prUrl) -ForegroundColor Green
}

$pipelineWatch.Stop()
$report.totalMs = [int]$pipelineWatch.ElapsedMilliseconds
if (-not [string]::IsNullOrWhiteSpace($JsonReport)) {
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent ([IO.Path]::GetFullPath($JsonReport))) | Out-Null
    Set-Content -LiteralPath $JsonReport -Value ($report | ConvertTo-Json -Depth 6) -Encoding utf8NoBOM
}
Write-Host ("Exo One-Shot Pipeline complete in {0:N2} s -> {1}" -f $pipelineWatch.Elapsed.TotalSeconds, $publishDir) -ForegroundColor Green
