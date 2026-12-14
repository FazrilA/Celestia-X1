param(
    [ValidateSet("interactive", "app-only", "full", "rescue-only")]
    [string]$Mode = "interactive"
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$SetupExe = Join-Path $RepoRoot "dist\celestia-setup.exe"

if (-not (Test-Path $SetupExe)) {
    Write-Error "celestia-setup.exe not found in dist\. Run scripts\build.ps1 -Release first."
    exit 1
}

if ($Mode -eq "interactive") {
    & $SetupExe --uninstall
} else {
    & $SetupExe --uninstall --mode $Mode
}
