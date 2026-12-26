# Run the project's own AOT target while NuGet restores the unrelated host
# packages. The normal build still checks inputs and copies the helper.
$ErrorActionPreference = 'Stop'
$helper = Start-ThreadJob -ArgumentList $PWD.Path -ScriptBlock {
    param($dir)
    Set-Location -LiteralPath $dir
    dotnet msbuild ExoLauncher/ExoLauncher.csproj -t:PrepareSteamIpc -p:Configuration=Release -p:Platform=x64 -nologo
    if ($LASTEXITCODE) { throw "Native helper build failed ($LASTEXITCODE)" }
}
try {
    dotnet restore ExoLauncher.Tests/ExoLauncher.Tests.csproj -p:Configuration=Release -p:Platform=x64 -nologo
    if ($LASTEXITCODE) { throw "Host restore failed ($LASTEXITCODE)" }
} finally {
    Receive-Job -Job $helper -Wait -AutoRemoveJob -ErrorAction Stop
}
