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
if ($Swap -or $Pr) {
    $Smoke = $true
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
        [string[]]$ExcludeDirNames = @(),
        [switch]$RejectLinks
    )
    if (-not (Test-Path -LiteralPath $BaseDir)) { return @() }
    $excludeSet = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($ex in $ExcludeDirNames) { [void]$excludeSet.Add($ex) }
    $results = [System.Collections.Generic.List[string]]::new()
    $stack = [System.Collections.Generic.Stack[string]]::new()
    $stack.Push([IO.Path]::GetFullPath($BaseDir))
    while ($stack.Count -gt 0) {
        $dir = $stack.Pop()
        if ($RejectLinks -and ([IO.File]::GetAttributes($dir) -band [IO.FileAttributes]::ReparsePoint)) { throw "Linked cache directory" }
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
        [string[]]$ExtraTokens = @(),
        [switch]$OutputDigest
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
            if ($OutputDigest -and ([IO.File]::GetAttributes($p) -band [IO.FileAttributes]::ReparsePoint)) { throw "Linked cache output" }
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
                if ($OutputDigest) { $sha.AppendData([BitConverter]::GetBytes([long]$fs.Length)) }
                while (($read = $fs.Read($buf, 0, $buf.Length)) -gt 0) {
                    $sha.AppendData($buf, 0, $read)
                }
            } finally {
                $fs.Dispose()
            }
            $sha.AppendData($nul)
        }
        $hex = [Convert]::ToHexString($sha.GetHashAndReset()).ToLowerInvariant()
        if ($OutputDigest) { return $hex }
        return $hex.Substring(0, 24)
    } finally {
        $sha.Dispose()
    }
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
    foreach ($rel in @('native-ui\Cargo.toml', 'native-ui\Cargo.lock', 'native-ui\.cargo\config.toml', 'contracts\whats-new.json', 'VERSION')) {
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

function Get-SteamIpcHash {
    param([string]$RootDir, [string]$DotnetTok)
    $files = [System.Collections.Generic.List[string]]::new()
    foreach ($f in (Get-FilesRecursive -BaseDir (Join-Path $RootDir 'ExoLauncher.SteamIpc') -ExcludeDirNames @('bin', 'obj'))) {
        $files.Add($f)
    }
    $helperDir = Join-Path $RootDir 'ExoLauncher.SteamIpc'
    $project = Join-Path $helperDir 'ExoLauncher.SteamIpc.csproj'
    if ([IO.File]::Exists($project)) {
        $root = [IO.Path]::GetFullPath($RootDir).TrimEnd('\') + '\'
        $doc = [Xml.XmlDocument]::new()
        $doc.XmlResolver = $null
        $doc.Load($project)
        foreach ($compile in $doc.SelectNodes('/Project/ItemGroup/Compile[@Include]')) {
            $include = $compile.GetAttribute('Include')
            $path = [IO.Path]::GetFullPath($include, $helperDir)
            if (-not $path.StartsWith($root, [StringComparison]::OrdinalIgnoreCase) -or -not [IO.File]::Exists($path)) {
                throw "Invalid Steam helper source: $include"
            }
            $files.Add($path)
        }
    }
    foreach ($rel in @(
        'ExoLauncher\Assets\ExoLauncher.ico',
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
        'LICENSE', 'THIRD_PARTY_NOTICES.md', 'PRIVACY.md'
    )) {
        $p = Join-Path $RootDir $rel
        if ([IO.File]::Exists($p)) { $files.Add($p) }
    }
    $extra = @('layer:host:v1', "nor2r:$SkipR2R", $DotnetTok) + $EnvToks
    return Get-ContentFingerprint -BaseRoot $RootDir -FilePaths $files.ToArray() -ExtraTokens $extra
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

function Get-OutputStamp {
    param([string]$Dir, [string]$Hash, [string[]]$Required = @())
    $files = [Collections.Generic.List[string]]::new()
    if ($Required.Count) {
        foreach ($name in $Required) {
            $file = Join-Path $Dir $name
            if (-not [IO.File]::Exists($file) -or [IO.FileInfo]::new($file).Length -eq 0) { throw "Missing output: $name" }
            $files.Add($file)
        }
    } else {
        $marker = [IO.Path]::GetFullPath((Join-Path $Dir '.complete'))
        foreach ($file in (Get-FilesRecursive -BaseDir $Dir -RejectLinks)) {
            if ($file -ne $marker) { $files.Add($file) }
        }
    }
    if (!$files.Count) { throw "No outputs in $Dir" }
    $digest = Get-ContentFingerprint -BaseRoot $Dir -FilePaths $files.ToArray() -OutputDigest
    return "${Hash}:$digest"
}

function Test-OutputStamp {
    param([string]$Stamp, [string]$Dir, [string]$Hash, [string[]]$Required = @())
    if ($NoCache -or ![IO.File]::Exists($Stamp)) { return $false }
    try {
        if ([IO.FileInfo]::new($Stamp).Length -ne 89) { return $false }
        $saved = [IO.File]::ReadAllText($Stamp)
        return $saved.StartsWith("${Hash}:") -and $saved -ceq (Get-OutputStamp $Dir $Hash $Required)
    } catch { return $false }
}

function Test-LayerCacheHit {
    param([string]$Layer, [string]$Hash, [string[]]$RequiredRelPaths = @())
    $dir = Get-LayerCachePath -Layer $Layer -Hash $Hash
    foreach ($rel in $RequiredRelPaths) {
        $file = Join-Path $dir $rel
        if (-not [IO.File]::Exists($file) -or [IO.FileInfo]::new($file).Length -eq 0) { return $false }
    }
    return Test-OutputStamp (Join-Path $dir '.complete') $dir $Hash
}

function Publish-AtomicCacheDir {
    param([string]$TmpDir, [string]$FinalDir, [bool]$Overwrite)
    $oldDir = $null
    $hash = Split-Path -Leaf $FinalDir
    if ([IO.Directory]::Exists($FinalDir)) {
        if (!$Overwrite -and (Test-OutputStamp (Join-Path $FinalDir '.complete') $FinalDir $hash)) {
            Remove-Item -LiteralPath $TmpDir -Recurse -Force
            return
        }
        $oldDir = "$FinalDir.old.$([guid]::NewGuid().ToString('N'))"
        [IO.Directory]::Move($FinalDir, $oldDir)
    }
    try {
        [IO.Directory]::Move($TmpDir, $FinalDir)
    } catch {
        if ($oldDir -and ![IO.Directory]::Exists($FinalDir)) {
            [IO.Directory]::Move($oldDir, $FinalDir)
        }
        if ($Overwrite -or !(Test-OutputStamp (Join-Path $FinalDir '.complete') $FinalDir $hash)) { throw }
        Remove-Item -LiteralPath $TmpDir -Recurse -Force
    }
    if ($oldDir) { Remove-Item -LiteralPath $oldDir -Recurse -Force -ErrorAction SilentlyContinue }
}


function Save-LayerCacheFromFiles {
    param([string]$Layer, [string]$Hash, [hashtable]$FileMap, [switch]$Force)
    $overwrite = [bool]$Force -or [bool]$NoCache
    $finalDir = Get-LayerCachePath -Layer $Layer -Hash $Hash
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
        Set-Content -LiteralPath (Join-Path $tmpDir '.complete') -Value (Get-OutputStamp $tmpDir $Hash) -NoNewline -Encoding ascii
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
        Set-Content -LiteralPath (Join-Path $tmpDir '.complete') -Value (Get-OutputStamp $tmpDir $Hash) -NoNewline -Encoding ascii
        Publish-AtomicCacheDir -TmpDir $tmpDir -FinalDir $finalDir -Overwrite $overwrite
    } catch {
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
        throw
    }
}

function Restore-DirMirrored {
    param([string]$SourceDir, [string]$DestDir)
    New-Item -ItemType Directory -Force -Path $DestDir | Out-Null
    & robocopy $SourceDir $DestDir /MIR /IS /IT /MT:16 /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "robocopy restore $SourceDir -> $DestDir failed ($LASTEXITCODE)." }
}

function Test-AssembliesPrecompiled {
    param([string]$Dir)
    $names = @('ExoLauncher.dll')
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
$includeInstallerBin = ($Mode -eq 'release')

$hashWatch = [System.Diagnostics.Stopwatch]::StartNew()
$rustTok = Get-RustVersionToken
$dotnetTok = Get-DotnetVersionToken
$oauthToks = Get-OAuthEnvTokens

$nativeRelHash = Get-NativeReleaseHash -RootDir $repo -ProfileName $rustProfile -IncludeInstaller $includeInstallerBin -RustTok $rustTok -EnvToks $oauthToks
$steamIpcHash = Get-SteamIpcHash -RootDir $repo -DotnetTok $dotnetTok
$sourceRevision = (& git -C $repo rev-parse --verify HEAD 2>$null | Out-String).Trim()
if ($LASTEXITCODE) { $sourceRevision = 'unversioned' }
$hostHash = Get-HostLayerHash -RootDir $repo -SkipR2R ([bool]$NoR2R) -DotnetTok $dotnetTok -EnvToks (@($oauthToks) + "revision:$sourceRevision")
$captureHash = if ($IncludeAddons) { Get-CaptureLayerHash -RootDir $repo -DotnetTok $dotnetTok } else { $null }
$hashWatch.Stop()

$nativeRelRequired = @('exo-ui.exe')
if ($includeInstallerBin) { $nativeRelRequired += 'exo-installer.exe' }
$localTargetRel = Join-Path $repo 'native-ui\target\release'
$localNativeRelStamp = Join-Path $repo 'ExoLauncher\obj\.exo-native-release.sha256'
$localNativeRelReady = Test-OutputStamp $localNativeRelStamp $localTargetRel $nativeRelHash $nativeRelRequired
$nativeRelStatus = if ($localNativeRelReady) {
    'local-hit'
} elseif (Test-LayerCacheHit -Layer 'native-release' -Hash $nativeRelHash -RequiredRelPaths $nativeRelRequired) {
    'cache-hit'
} else {
    'miss'
}

$localSteamIpcExe = Join-Path $repo 'ExoLauncher.SteamIpc\bin\x64\Release\native-publish\ExoLauncher.SteamIpc.exe'
$localSteamIpcStamp = Join-Path $repo 'ExoLauncher\obj\.exo-steam-ipc.sha256'
$localSteamIpcReady = Test-OutputStamp $localSteamIpcStamp (Split-Path -Parent $localSteamIpcExe) $steamIpcHash @('ExoLauncher.SteamIpc.exe')
$steamIpcStatus = if ($localSteamIpcReady) {
    'local-hit'
} elseif (Test-LayerCacheHit -Layer 'steam-ipc' -Hash $steamIpcHash -RequiredRelPaths @('ExoLauncher.SteamIpc.exe')) {
    'cache-hit'
} else {
    'miss'
}

$localHostReady = ([bool]$IncludeAddons -eq [IO.Directory]::Exists((Join-Path $publishDir 'addons\capture'))) -and
    (Test-OutputStamp $hostStampPath $publishDir $hostHash) -and ($NoR2R -or (Test-AssembliesPrecompiled -Dir $publishDir).Count -eq 0)
$hostStatus = if ($localHostReady) {
    'local-hit'
} elseif (Test-LayerCacheHit -Layer 'host' -Hash $hostHash -RequiredRelPaths @('payload\ExoLauncher.exe', 'payload\ExoLauncher.dll')) {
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
    'native-release' = [ordered]@{ hash = $nativeRelHash; status = $nativeRelStatus; profile = $rustProfile; ms = 0 }
    'steam-ipc' = [ordered]@{ hash = $steamIpcHash; status = $steamIpcStatus; ms = 0 }
    host = [ordered]@{ hash = $hostHash; status = $hostStatus; r2r = (-not $NoR2R); ms = 0 }
    capture = [ordered]@{ hash = $captureHash; status = $captureStatus; ms = 0 }
}

function Write-BuildReport {
    if ([string]::IsNullOrWhiteSpace($JsonReport)) { return }
    $path = [IO.Path]::GetFullPath($JsonReport)
    [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($path)) | Out-Null
    $tmp = "$path.$([guid]::NewGuid().ToString('N')).tmp"
    $json = $report | ConvertTo-Json -Depth 6
    $stream = [IO.File]::Open($tmp, 'CreateNew', 'Write', 'None')
    try {
        try {
            $bytes = [Text.Encoding]::UTF8.GetBytes($json)
            $stream.Write($bytes, 0, $bytes.Length)
        } finally { $stream.Dispose() }
        [IO.File]::Move($tmp, $path, $true)
    } finally {
        if ([IO.File]::Exists($tmp)) { [IO.File]::Delete($tmp) }
    }
}

$report = [ordered]@{
    mode = $Mode
    version = $version
    sourceRevision = $sourceRevision
    publishDir = $null
    artifacts = @()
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
    Write-BuildReport
    Write-Host ("Dry-run complete in {0} ms (no files modified)." -f $report.totalMs) -ForegroundColor Cyan
    exit 0
}

New-Item -ItemType Directory -Force -Path (Join-Path $repo 'ExoLauncher\obj'), $layersCacheRoot, $cargoTargetDir | Out-Null

$swNR = [System.Diagnostics.Stopwatch]::StartNew()
if ($nativeRelStatus -eq 'cache-hit') {
    New-Item -ItemType Directory -Force -Path $localTargetRel | Out-Null
    Copy-Item (Join-Path (Get-LayerCachePath -Layer 'native-release' -Hash $nativeRelHash) '*') $localTargetRel -Force -Exclude '.complete'
    Set-Content -LiteralPath $localNativeRelStamp -Value (Get-OutputStamp $localTargetRel $nativeRelHash $nativeRelRequired) -NoNewline -Encoding ascii
}
$swNR.Stop()
$planLayers['native-release'].ms = [int]$swNR.ElapsedMilliseconds

$swSteam = [System.Diagnostics.Stopwatch]::StartNew()
if ($steamIpcStatus -eq 'cache-hit') {
    $steamOutDir = Split-Path -Parent $localSteamIpcExe
    New-Item -ItemType Directory -Force -Path $steamOutDir | Out-Null
    Copy-Item (Join-Path (Get-LayerCachePath -Layer 'steam-ipc' -Hash $steamIpcHash) '*') $steamOutDir -Force -Exclude '.complete'
    (Get-Item -LiteralPath $localSteamIpcExe).LastWriteTimeUtc = [DateTime]::UtcNow
    Set-Content -LiteralPath $localSteamIpcStamp -Value (Get-OutputStamp (Split-Path -Parent $localSteamIpcExe) $steamIpcHash @('ExoLauncher.SteamIpc.exe')) -NoNewline -Encoding ascii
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

if ($nativeRelStatus -eq 'miss') {
    $cargoCommands = [System.Collections.Generic.List[string]]::new()
    if ($nativeRelStatus -eq 'miss') {
        $relArgs = "cargo build --profile $rustProfile --locked -p exo-ui --bin exo-ui"
        if ($includeInstallerBin) {
            $relArgs = "$relArgs -p exo-installer --bin exo-installer"
        }
        $cargoCommands.Add($relArgs)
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
if ($buildTasks.Count -gt 0) {
    Write-Host ("Building {0} missed upstream layer(s) in parallel: {1}" -f $buildTasks.Count, (($buildTasks | ForEach-Object Name) -join ', ')) -ForegroundColor Cyan
    $buildResults = Invoke-ParallelTasks -Tasks $buildTasks.ToArray()
    $failedBuilds = @($buildResults | Where-Object { -not $_.Ok })
    foreach ($res in $buildResults) {
        $col = if ($res.Ok) { 'Green' } else { 'Red' }
        Write-Host ("  layer {0,-12} {1} ({2} ms)" -f $res.Name, $(if ($res.Ok) { 'OK' } else { 'FAIL' }), $res.Ms) -ForegroundColor $col
        if ($res.Name -eq 'native-rust') {
            if ($nativeRelStatus -eq 'miss') { $planLayers['native-release'].ms = $res.Ms }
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

if ($nativeRelStatus -eq 'miss') {
    $srcDir = Join-Path $cargoTargetDir $rustProfile
    New-Item -ItemType Directory -Force -Path $localTargetRel | Out-Null
    $map = @{}
    foreach ($fname in @('exo-ui.exe', 'exo_ui.pdb', 'exo-installer.exe', 'exo_installer.pdb')) {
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
    Set-Content -LiteralPath $localNativeRelStamp -Value (Get-OutputStamp $localTargetRel $nativeRelHash $nativeRelRequired) -NoNewline -Encoding ascii
}
if ($steamIpcStatus -eq 'miss') {
    $steamOutDir = Split-Path -Parent $localSteamIpcExe
    $map = @{}
    foreach ($fname in @('ExoLauncher.SteamIpc.exe', 'ExoLauncher.SteamIpc.pdb')) {
        $src = Join-Path $steamOutDir $fname
        if ([IO.File]::Exists($src)) { $map[$fname] = $src }
    }
    Save-LayerCacheFromFiles -Layer 'steam-ipc' -Hash $steamIpcHash -FileMap $map
    Set-Content -LiteralPath $localSteamIpcStamp -Value (Get-OutputStamp (Split-Path -Parent $localSteamIpcExe) $steamIpcHash @('ExoLauncher.SteamIpc.exe')) -NoNewline -Encoding ascii
}
if ($IncludeAddons -and $captureStatus -eq 'miss') {
    Save-LayerCacheFromDir -Layer 'capture' -Hash $captureHash -SourceDir (Join-Path $repo 'capture\out')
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
} elseif ($hostStatus -eq 'miss') {
    Get-ChildItem -Recurse -Directory (Join-Path $repo 'ExoLauncher\bin'), (Join-Path $repo 'ExoLauncher\obj') -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match 'Release\\.*win-x64\\(publish|R2R)$' } |
        ForEach-Object { Remove-Item -Recurse -Force $_.FullName }
    $pubArgs = @(
        'publish', (Join-Path $repo 'ExoLauncher\ExoLauncher.csproj'),
        '-c', 'Release', '-p:Platform=x64', '-r', 'win-x64', '--self-contained',
        '-v', 'q', '-nologo'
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
}

foreach ($overlay in @(
    @{ Src = (Join-Path $localTargetRel 'exo-ui.exe'); Dst = (Join-Path $publishDir 'exo-ui.exe') },
    @{ Src = $localSteamIpcExe; Dst = (Join-Path $publishDir 'steam-ipc\ExoLauncher.SteamIpc.exe') }
)) {
    if ([IO.File]::Exists($overlay.Src)) {
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $overlay.Dst) | Out-Null
        if (-not [IO.File]::Exists($overlay.Dst) -or (Get-FileHash -LiteralPath $overlay.Src).Hash -ne (Get-FileHash -LiteralPath $overlay.Dst).Hash) {
            Copy-Item -LiteralPath $overlay.Src -Destination $overlay.Dst -Force
        }
    } else { throw "Missing required overlay: $($overlay.Src)" }
}

if ($IncludeAddons) {
    $captureCachePayload = Join-Path (Get-LayerCachePath -Layer 'capture' -Hash $captureHash) 'payload'
    $captureAddon = Join-Path $publishDir 'addons\capture'
    New-Item -ItemType Directory -Force -Path $captureAddon | Out-Null
    Copy-Item -LiteralPath (Join-Path $captureCachePayload 'ExoCapture.exe') -Destination $captureAddon -Force
    Copy-Item -LiteralPath (Join-Path $repo 'capture\LICENSE') -Destination $captureAddon -Force
    Restore-DirMirrored -SourceDir (Join-Path $captureCachePayload 'obs') -DestDir (Join-Path $captureAddon 'obs')
}
foreach ($required in @('ExoLauncher.exe', 'ExoLauncher.dll')) {
    $item = [IO.FileInfo]::new((Join-Path $publishDir $required))
    if (!$item.Exists -or !$item.Length) { throw "Missing host output: $required" }
}
Set-Content -LiteralPath $hostStampPath -Value (Get-OutputStamp $publishDir $hostHash) -NoNewline -Encoding ascii
$swHost.Stop()
$planLayers['host'].ms = [int]$swHost.ElapsedMilliseconds

if ($Verify) {
    $changedFiles = @()
    if (-not $AllGates) {
        $diffOut = (& git -C $workspaceRoot diff --name-only origin/main...HEAD 2>$null)
        $statusOut = (& git -C $workspaceRoot status --porcelain 2>$null | ForEach-Object { $_.Substring(3).Trim() })
        $changedFiles = @($diffOut + $statusOut | Where-Object { $_ } | Sort-Object -Unique)
    }
    $runRust = $AllGates -or ($changedFiles | Where-Object { $_ -match '^apps/launcher/(native-ui|contracts)/' }).Count -gt 0
    $runDotnet = $AllGates -or ($changedFiles | Where-Object { $_ -match '^apps/launcher/(ExoLauncher|Directory\.Build|BannedSymbols|global\.json|VERSION)' }).Count -gt 0

    $null = Ensure-NodeModules -PkgDir (Join-Path $repo 'tools')
    $tsPath = Join-Path $repo 'tools\node_modules\typescript\lib\typescript.js'
    if (-not [IO.File]::Exists($tsPath)) {
        foreach ($sib in $siblingLauncherRoots) {
            $sibTs = Join-Path $sib 'tools\node_modules\typescript\lib\typescript.js'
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
    $toolsTests = @(Get-ChildItem -LiteralPath (Join-Path $repo 'tools') -File -Filter '*.test.mjs' |
        Where-Object { $_.Name -ne 'check-agent-docs.test.mjs' } |
        Sort-Object Name |
        ForEach-Object { "tools/$($_.Name)" })
    if ($toolsTests.Count -eq 0) { $toolsTests = @('tools/exo.test.mjs') }
    $gateTasks.Add([pscustomobject]@{
        Name = 'tools-test'
        FileName = 'node'
        Arguments = '--test ' + ($toolsTests -join ' ')
        WorkingDirectory = $repo
        Env = @{}
    })
    if ($runRust) {
        $rustEnv = @{ CARGO_TARGET_DIR = $cargoTargetDir }
        $gateTasks.Add([pscustomobject]@{
            Name = 'rust-gates'
            FileName = 'cmd.exe'
            Arguments = '/c cargo fmt --all -- --check && cargo clippy --workspace --locked -- -D warnings && node ../tools/run-rust-tests.mjs'
            WorkingDirectory = (Join-Path $repo 'native-ui')
            Env = $rustEnv
        })
    }
    if ($runDotnet) {
        $gateTasks.Add([pscustomobject]@{
            Name = 'dotnet-test'
            FileName = 'dotnet'
            Arguments = "test --project ExoLauncher.Tests\ExoLauncher.Tests.csproj -c Release -p:Platform=x64 -nologo"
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
    $requiredParts = @(
        'ExoLauncher.exe', 'exo-ui.exe',
        'steam-ipc\ExoLauncher.SteamIpc.exe'
    )
    if ($IncludeAddons) {
        $requiredParts += @('addons\capture\ExoCapture.exe')
    }
    $missingParts = @($requiredParts | Where-Object { -not (Test-Path -LiteralPath (Join-Path $publishDir $_)) })
    if ($missingParts.Count -gt 0) {
        throw "Publish folder lacks required parts: $($missingParts -join ', ')"
    }
    $leakedPdbs = @(Get-ChildItem -Recurse -File -Filter '*.pdb' -Path $publishDir)
    if ($leakedPdbs.Count -gt 0) {
        throw "Debug symbols leaked into publish: $(($leakedPdbs | ForEach-Object Name) -join ', ')"
    }
    $plainAssemblies = @()
    if (-not $NoR2R) {
        $plainAssemblies = Test-AssembliesPrecompiled -Dir $publishDir
        if ($plainAssemblies.Count -gt 0) {
            throw "ReadyToRun verification failed; plain IL found in: $($plainAssemblies -join ', ')"
        }
    }
    try {
        & (Join-Path $repo 'tools\Test-ExeMetadata.ps1') -Root $publishDir -ExpectedVersion $version | Out-Null
    } catch {
        throw "Test-ExeMetadata.ps1 failed: $($_.Exception.Message)"
    }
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

if (-not [string]::IsNullOrWhiteSpace($JsonReport)) {
    $binaries = @('ExoLauncher.exe', 'ExoLauncher.dll', 'exo-ui.exe', 'steam-ipc/ExoLauncher.SteamIpc.exe')
    if ($IncludeAddons) { $binaries += 'addons/capture/ExoCapture.exe' }
    $report.artifacts = @(foreach ($name in $binaries) {
        $stream = [IO.File]::OpenRead((Join-Path $publishDir $name))
        try {
            if (!$stream.Length) { throw "Empty publish output: $name" }
            [ordered]@{
                file = $name
                bytes = $stream.Length
                sha256 = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash.ToLowerInvariant()
            }
        } finally { $stream.Dispose() }
    })
    $report.publishDir = $publishDir
}

if ($Swap) {
    Write-Host 'Swapping staged publish into installed ExoLauncher...' -ForegroundColor Cyan
    & $pwshExe -NoProfile -File (Join-Path $repo 'tools\swap-dev.ps1')
    if ($LASTEXITCODE) { throw "swap-dev.ps1 failed ($LASTEXITCODE)." }
    $report.swapped = $true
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
Write-BuildReport
Write-Host ("Exo One-Shot Pipeline complete in {0:N2} s -> {1}" -f $pipelineWatch.Elapsed.TotalSeconds, $publishDir) -ForegroundColor Green
