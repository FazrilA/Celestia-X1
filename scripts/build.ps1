param(
    [switch]$Release,
    [string]$QtRoot = "E:\Dev\Qt\6.9.3\mingw_64",
    [string]$MingwBin = "E:\Dev\Qt\Tools\mingw1310_64\bin"
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot

$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$env:PATH = "$cargoHome\bin;$MingwBin;$QtRoot\bin;$env:PATH"

$cargoProfile = if ($Release) { "--release" } else { "" }
$rustOutDir = if ($Release) { Join-Path $RepoRoot "target\release" } else { Join-Path $RepoRoot "target\debug" }
$cmakeConfig = if ($Release) { "Release" } else { "Debug" }

Write-Host "=== [1/3] Building Rust workspace (core, watchdog, rescue, installer) ===" -ForegroundColor Cyan
if ($Release) {
    cargo build --workspace --release
} else {
    cargo build --workspace
}
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "=== [2/3] Building Qt 6 Quick/QML UI host (celestia_ui.dll) ===" -ForegroundColor Cyan
$uiBuildDir = Join-Path $RepoRoot "ui\build"
$QtRootCmake = $QtRoot -replace '\\','/'
$MingwBinCmake = $MingwBin -replace '\\','/'
cmake -S (Join-Path $RepoRoot "ui") -B $uiBuildDir -G Ninja `
    "-DCMAKE_PREFIX_PATH=$QtRootCmake" `
    "-DCMAKE_BUILD_TYPE=$cmakeConfig" `
    "-DCMAKE_C_COMPILER=$MingwBinCmake/gcc.exe" `
    "-DCMAKE_CXX_COMPILER=$MingwBinCmake/g++.exe" `
    "-DCMAKE_RC_COMPILER=$MingwBinCmake/windres.exe"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

cmake --build $uiBuildDir
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "=== [3/3] Staging unified dist/ bundle & Qt runtime DLLs ===" -ForegroundColor Cyan
$distDir = Join-Path $RepoRoot "dist"
New-Item -ItemType Directory -Force -Path $distDir | Out-Null

# Gracefully stop any running Celestia-X1 instance before replacing binaries in dist/
$running = Get-Process -Name "Celestia-X1","celestia-ui","celestia-core","celestia-watchdog","celestia-rescue" -ErrorAction SilentlyContinue
if ($running) {
    Write-Host "Stopping running Celestia-X1 instance before staging..." -ForegroundColor Yellow
    Stop-Process -Name "Celestia-X1","celestia-ui","celestia-core" -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 500
    Stop-Process -Name "celestia-watchdog","celestia-rescue" -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 200
}

# Remove legacy multi-exe binaries if present in dist/
foreach ($legacy in @("celestia-core.exe","celestia-ui.exe","celestia-watchdog.exe")) {
    $p = Join-Path $distDir $legacy
    if (Test-Path $p) { Remove-Item $p -Force }
}

Copy-Item (Join-Path $rustOutDir "Celestia-X1.exe") $distDir -Force
Copy-Item (Join-Path $rustOutDir "celestia_core.dll") $distDir -Force
Copy-Item (Join-Path $rustOutDir "celestia-rescue.exe") $distDir -Force
Copy-Item (Join-Path $rustOutDir "celestia-setup.exe") $distDir -Force
Copy-Item (Join-Path $uiBuildDir "celestia_ui.dll") $distDir -Force

$windeployqt = Join-Path $QtRoot "bin\windeployqt.exe"
$deployArgs = @("--qmldir", (Join-Path $RepoRoot "ui\qml"), "--no-translations")
if ($Release) {
    $deployArgs += "--release"
}
$deployArgs += (Join-Path $distDir "celestia_ui.dll")
& $windeployqt @deployArgs
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

if ($Release) {
    # Strip QML debugger server DLLs from Release bundle for minimal footprint
    $qmlTooling = Join-Path $distDir "qmltooling"
    if (Test-Path $qmlTooling) {
        Remove-Item $qmlTooling -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# Ensure MinGW runtime DLLs are present beside celestia-ui.exe
foreach ($dll in @("libgcc_s_seh-1.dll", "libstdc++-6.dll", "libwinpthread-1.dll")) {
    $src = Join-Path $MingwBin $dll
    if (Test-Path $src) {
        Copy-Item $src $distDir -Force
    }
}

Write-Host "`nBuild succeeded! Output ready in: $distDir" -ForegroundColor Green
