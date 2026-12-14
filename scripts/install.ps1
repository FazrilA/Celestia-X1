param(
    [string]$InstallDir = "E:\Apps\Celestia-X1",
    [switch]$AutoStart
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$SetupExe = Join-Path $RepoRoot "dist\celestia-setup.exe"

if (-not (Test-Path $SetupExe)) {
    Write-Host "Release bundle not found. Building Release first..." -ForegroundColor Yellow
    & (Join-Path $PSScriptRoot "build.ps1") -Release
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

$argsList = @("install", "--source", (Join-Path $RepoRoot "dist"), "--dir", $InstallDir)
if ($AutoStart) { $argsList += "--autostart" }
& $SetupExe @argsList
