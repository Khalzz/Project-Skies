# Builds the game for players and puts everything it runs with in
# dist\Project-Skies, and zips it. Run from anywhere:  .\package.ps1
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

# The C runtime built in, so the PC needs no Visual C++ redistributable.
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --profile dist --features dist
$built = $LASTEXITCODE
Remove-Item Env:RUSTFLAGS
if ($built -ne 0) { exit $built }

$out = Join-Path $PSScriptRoot 'dist\Project-Skies'
if (Test-Path $out) { Remove-Item -LiteralPath $out -Recurse -Force }
New-Item -ItemType Directory -Force $out | Out-Null

Copy-Item 'target\dist\project-skies.exe' (Join-Path $out 'Project-Skies.exe')
Copy-Item 'SDL2.dll' $out
Copy-Item 'settings' $out -Recurse

# The assets, without the files they were made from.
robocopy assets (Join-Path $out 'assets') /E /XF *.blend *.blend1 *.psd /NFL /NDL /NJH /NJS | Out-Null
if ($LASTEXITCODE -ge 8) { throw "copying the assets failed (robocopy $LASTEXITCODE)" }
# The island's folder also holds its working files: only these two are read.
$island = Join-Path $out 'assets\models\Maps\isla de pascua'
Get-ChildItem -LiteralPath $island |
    Where-Object { $_.Name -notin 'map_gltf', 'trees_merged.glb' } |
    Remove-Item -Recurse -Force

$zip = Join-Path $PSScriptRoot 'dist\Project-Skies-windows.zip'
Compress-Archive -Path $out -DestinationPath $zip -Force

$size = (Get-ChildItem -LiteralPath $out -Recurse -File | Measure-Object Length -Sum).Sum / 1MB
Write-Host ("Packaged: {0} ({1:N0} MB), zip: {2} ({3:N0} MB)" -f $out, $size, $zip, ((Get-Item $zip).Length / 1MB))
exit 0
