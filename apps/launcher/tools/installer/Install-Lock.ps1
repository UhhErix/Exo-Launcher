param([string]$LockRoot, [switch]$DefinitionsOnly)
$installLockDefinitionsOnly = $DefinitionsOnly
$ErrorActionPreference = 'Stop'

function Get-ExoInstallIdentity([string]$Path) {
    $full = [IO.Path]::GetFullPath($Path.Replace('/', '\'))
    if ($full.StartsWith('\\?\UNC\', [StringComparison]::OrdinalIgnoreCase)) { $full = '\\' + $full.Substring(8) }
    elseif ($full.StartsWith('\\?\', [StringComparison]::Ordinal)) { $full = $full.Substring(4) }
    $identity = $full.TrimEnd('\').ToCharArray()
    for ($i = 0; $i -lt $identity.Length; $i++) {
        $code = [int]$identity[$i]
        if ($code -ge 65 -and $code -le 90) { $identity[$i] = [char]($code + 32) }
    }
    -join $identity
}

function Get-ExoInstallLockName([string]$Root, [string]$DefaultRoot = (Join-Path $env:LOCALAPPDATA 'ExoLauncher')) {
    $identity = Get-ExoInstallIdentity $Root
    $name = 'Local\ExoLauncher.Installing'
    if ([StringComparer]::Ordinal.Equals($identity, (Get-ExoInstallIdentity $DefaultRoot))) { return $name }
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $hash = $sha.ComputeHash([Text.Encoding]::Unicode.GetBytes($identity)) }
    finally { $sha.Dispose() }
    $name + '.' + [BitConverter]::ToString($hash, 0, 8).Replace('-', '').ToLowerInvariant()
}

function Enter-ExoInstallLock([string]$Root, [int]$TimeoutMilliseconds = 60000) {
    $engine = [Threading.Mutex]::new($false, (Get-ExoInstallLockName $Root))
    $owned = $false
    try {
        try { $owned = $engine.WaitOne($TimeoutMilliseconds) }
        catch [Threading.AbandonedMutexException] { $owned = $true }
        if ($owned) { return $engine }
    } finally {
        if (-not $owned) { $engine.Dispose() }
    }
}

if (-not $installLockDefinitionsOnly) { [Console]::Write((Get-ExoInstallLockName $LockRoot)) }
