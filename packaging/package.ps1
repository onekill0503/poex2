# Build the MSVC release as one exe and a small zip in dist\ (run from anywhere).
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
cargo build --release --target x86_64-pc-windows-msvc
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
$ver = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).packages |
    Where-Object name -eq 'poex2' | Select-Object -ExpandProperty version
$name = "poex2-$ver-windows-x64"
$stage = "dist\$name"
Remove-Item -Recurse -Force $stage, "dist\$name.zip", "dist\$name.exe" -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null
$exe = 'target\x86_64-pc-windows-msvc\release\poex2.exe'
Copy-Item $exe "dist\$name.exe"
Copy-Item $exe, LICENSE-MIT, LICENSE-APACHE, NOTICE, README.md $stage
Compress-Archive -Path $stage -DestinationPath "dist\$name.zip"
Remove-Item -Recurse -Force $stage
Write-Output "dist\$name.exe", "dist\$name.zip"
