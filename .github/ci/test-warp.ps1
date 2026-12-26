# The hosted system rasterizer loses the DX12 device during glass proofs.
# Load Microsoft's testing DLL by full path before the first D3D call.
# https://devblogs.microsoft.com/directx/warp-is-now-redistributable-with-your-windows-applications/
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:RUNNER_TEMP 'test-warp'
New-Item -ItemType Directory -Path $dir | Out-Null
$archive = Join-Path $dir 'warp.zip'
Invoke-WebRequest 'https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.warp/1.0.23/microsoft.direct3d.warp.1.0.23.nupkg' -OutFile $archive
if ((Get-FileHash $archive).Hash -ne '700769C2BEEEA43561F0A0E4337532FBD712BE37DB8A005AB72F17823F34F3F5') {
    throw 'Unexpected Microsoft.Direct3D.WARP package'
}
$dll = Join-Path $dir 'd3d10warp.dll'
$zip = [IO.Compression.ZipFile]::OpenRead($archive)
try {
    $entry = $zip.GetEntry('build/native/bin/x64/d3d10warp.dll')
    [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $dll)
} finally {
    $zip.Dispose()
}
"Test rasterizer $((Get-Item $dll).VersionInfo.FileVersion)"

# Only the CI test executables link this initializer. An explicit Cargo
# target keeps these linker flags off host build scripts and procedural macros.
$id = (Get-FileHash "$PSScriptRoot/test-warp.c").Hash.Substring(0,12)
$obj = Join-Path $dir "warp-$id.obj"
if ($obj -match '\s') { throw 'Cargo linker arguments require a path without spaces' }
clang-cl /nologo /MD /c "$PSScriptRoot/test-warp.c" "/Fo$obj"
if ($LASTEXITCODE) { throw 'Could not compile test rasterizer setup' }
'CARGO_BUILD_TARGET=x86_64-pc-windows-msvc' >> $env:GITHUB_ENV
"RUSTFLAGS=-C link-arg=/OPT:REF -C link-arg=/OPT:ICF -C link-arg=$obj -C link-arg=/include:setup_warp" >> $env:GITHUB_ENV
"EXO_TEST_WARP=$dll" >> $env:GITHUB_ENV
