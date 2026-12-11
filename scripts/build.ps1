# NetSpeedLite build + packaging script (Windows PowerShell 5.1+)
# Usage (from the repository root):
#   powershell -ExecutionPolicy Bypass -File .\scripts\build.ps1
#   powershell -ExecutionPolicy Bypass -File .\scripts\build.ps1 -SkipTests
# Output: dist\NetSpeedLite\ (exe + README) and dist\netspeedlite-v<Version>-win-x64.zip
# ASCII-only on purpose: Windows PowerShell 5.1 misreads BOM-less UTF-8.
param(
    [string]$Version = "1.0.0",
    [switch]$SkipTests
)
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw "cargo not found. Install the Rust MSVC toolchain and Visual Studio Build Tools (C++ desktop workload) first."
}

if (-not $SkipTests) {
    Write-Host "== cargo test =="
    cargo test
    if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }
}

Write-Host "== cargo build --release =="
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

$Exe = Join-Path $Root "target\release\netspeedlite.exe"
if (-not (Test-Path $Exe)) { throw "built exe not found: $Exe" }

$Dist = Join-Path $Root "dist"
$Stage = Join-Path $Dist "NetSpeedLite"
New-Item -ItemType Directory -Force -Path $Stage | Out-Null
Copy-Item $Exe (Join-Path $Stage "netspeedlite.exe") -Force
Copy-Item (Join-Path $Root "README.md") (Join-Path $Stage "README.md") -Force

$Zip = Join-Path $Dist "netspeedlite-v$Version-win-x64.zip"
if (Test-Path $Zip) { Remove-Item $Zip -Force }
Compress-Archive -Path $Stage -DestinationPath $Zip -CompressionLevel Optimal

$Hash = (Get-FileHash $Exe -Algorithm SHA256).Hash
$Size = (Get-Item $Exe).Length
Write-Host "Done."
Write-Host "Exe : $Exe"
Write-Host "Zip : $Zip"
Write-Host "Size: $Size bytes"
Write-Host "SHA256: $Hash"
