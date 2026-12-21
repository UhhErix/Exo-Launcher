param(
    [string]$OutputDirectory, [string]$RenderInstallRoot, [string]$RenderPreviousDirectory, [string]$RenderVersion,
    [DateTimeOffset]$PreparedAtUtc = [DateTimeOffset]::UtcNow, [string]$StageNonce,
    [switch]$TestPause, [switch]$DefinitionsOnly
)
$ErrorActionPreference = 'Stop'

function New-ExoPromotionState([string]$Executable, [string]$Previous, [string]$Version, [string]$Nonce, [DateTimeOffset]$AtUtc) {
    $now = $AtUtc.ToString('o')
    [ordered]@{
        'update-result.json' = @{ schema=1; version=$Version; status='checking-startup'; atUtc=$now }
        'startup-health.json' = @{ schema=1; healthyLaunches=0; version=$Version }
        'update-health.json' = @{ version=$Version; previous_dir=[IO.Path]::GetFileName($Previous); attempts=0; healthy=$false; rolled_back=$false; swapped_at_ms=0 }
        'update-pending.json' = New-ExoPendingPromotion $Executable $Version $Nonce $AtUtc
    }
}

function New-ExoPendingPromotion([string]$Executable, [string]$Version, [string]$Nonce, [DateTimeOffset]$AtUtc) {
    @{ schema=1; nonce=$Nonce; version=$Version; executable=$Executable; createdUtc=$AtUtc.ToString('o') }
}

if ($DefinitionsOnly) { return }
$nonce = if ($StageNonce) { $StageNonce } else { [guid]::NewGuid().ToString('N') }
if ($nonce -cnotmatch '\A[0-9a-f]{32}\z') { throw 'Invalid promotion identifier.' }
$records = New-ExoPromotionState (Join-Path $RenderInstallRoot 'app\ExoLauncher.exe') $RenderPreviousDirectory $RenderVersion $nonce $PreparedAtUtc
if ($TestPause) {
    [IO.File]::WriteAllText((Join-Path $RenderInstallRoot 'ledger-stage.ready'), "$PID $nonce")
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    while (-not [IO.File]::Exists((Join-Path $RenderInstallRoot 'ledger-stage.go'))) {
        if ([DateTime]::UtcNow -ge $deadline) { throw 'The fixture did not release the stager.' }
        Start-Sleep -Milliseconds 20
    }
}
foreach ($name in $records.Keys) {
    $path = Join-Path $OutputDirectory "$name.$nonce.new"
    $temporary = $path + '.tmp-' + [guid]::NewGuid().ToString('N')
    try {
        $bytes = [Text.Encoding]::UTF8.GetBytes(($records[$name] | ConvertTo-Json -Depth 6 -Compress))
        $file = [IO.File]::Open($temporary, 'CreateNew', 'Write', 'None')
        try { $file.Write($bytes, 0, $bytes.Length); $file.Flush($true) } finally { $file.Dispose() }
        if ([IO.File]::Exists($path)) { [IO.File]::Replace($temporary, $path, [NullString]::Value) }
        else { [IO.File]::Move($temporary, $path) }
    } finally { if ([IO.File]::Exists($temporary)) { [IO.File]::Delete($temporary) } }
}
[Console]::Write($nonce)
