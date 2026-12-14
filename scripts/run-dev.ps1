$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$coreExe = Join-Path $RepoRoot "dist\Celestia-X1.exe"

if (-not (Test-Path $coreExe)) {
    Write-Host "dist\Celestia-X1.exe not found. Running build first..." -ForegroundColor Yellow
    & (Join-Path $PSScriptRoot "build.ps1")
}

Write-Host "Launching Celestia-X1 (Safe Companion Mode by default)..." -ForegroundColor Cyan
Write-Host "Tip: Run dist\celestia-rescue.exe anytime to restore standard Windows desktop." -ForegroundColor DarkGray
& $coreExe
