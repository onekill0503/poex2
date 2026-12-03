# Build the MSVC release and zip it into dist\ (run from anywhere).
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
$ver = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).packages |
    Where-Object name -eq 'poex2' | Select-Object -ExpandProperty version
$name = "poex2-$ver-windows-x64"
$stage = "dist\$name"
Remove-Item -Recurse -Force $stage, "dist\$name.zip" -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$stage\assets" | Out-Null
Copy-Item target\release\poex2.exe $stage
Copy-Item -Recurse assets\items "$stage\assets\items"
Copy-Item -Recurse parser\data "$stage\data"
Copy-Item data\mods.json, data\bases.json, data\README "$stage\data"
Copy-Item LICENSE-MIT, LICENSE-APACHE, NOTICE, README.md $stage
Compress-Archive -Path $stage -DestinationPath "dist\$name.zip"
Write-Output "dist\$name.zip"
