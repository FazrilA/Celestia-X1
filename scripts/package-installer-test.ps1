param(
    [Parameter(Mandatory = $true)][string]$BundleSource,
    [Parameter(Mandatory = $true)][string]$NativeSetup,
    [Parameter(Mandatory = $true)][string]$RescueExecutable,
    [Parameter(Mandatory = $true)][string]$OutputDirectory
)

$ErrorActionPreference = 'Stop'
$repository = Split-Path -Parent $PSScriptRoot
$source = (Resolve-Path -LiteralPath $BundleSource).Path
$setup = (Resolve-Path -LiteralPath $NativeSetup).Path
$rescue = (Resolve-Path -LiteralPath $RescueExecutable).Path
$output = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $output) { throw 'Choose a new output directory. Existing output is preserved.' }
if ($output.StartsWith($source.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Output must be outside the source bundle.'
}
foreach ($required in @('Celestia-X1.exe', 'celestia_core.dll', 'celestia_ui.dll', 'Qt6Core.dll', 'platforms/qwindows.dll')) {
    if (-not (Test-Path -LiteralPath (Join-Path $source $required) -PathType Leaf)) {
        throw "Bundle is missing $required"
    }
}
$compiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
if (-not (Test-Path -LiteralPath $compiler -PathType Leaf)) { throw 'The .NET Framework C# compiler is unavailable.' }
$stage = Join-Path $output 'Celestia-X1-v0.5.0-Windows-x64'
$bundle = Join-Path $stage 'bundle'
New-Item -ItemType Directory -Path $bundle | Out-Null
Get-ChildItem -LiteralPath $source -Force | Copy-Item -Destination $bundle -Recurse
Copy-Item -LiteralPath $setup -Destination (Join-Path $bundle 'celestia-setup.exe') -Force
Copy-Item -LiteralPath $rescue -Destination (Join-Path $bundle 'celestia-rescue.exe') -Force
Copy-Item -LiteralPath $setup -Destination (Join-Path $stage 'celestia-setup.exe')
@'
Celestia-X1 Cosmic Setup test build

Open celestia-setup.exe to review the installer. No installation starts until you choose Install.
The bundle contains the current shell payload and an updated setup and rescue executable.
Setup may request administrator approval for the keyboard and local network-usage helper.
Uninstall (keep config) preserves user settings, usage history and caches.

For isolated command-line verification, use a new directory with
celestia-setup.exe install --sandbox <new-directory>
Do not use the sandbox switch for a normal installation.
'@ | Set-Content -LiteralPath (Join-Path $stage 'README-INSTALLER-TEST.txt') -Encoding UTF8
foreach ($file in Get-ChildItem -LiteralPath $source -File -Recurse) {
    $relative = $file.FullName.Substring($source.TrimEnd('\').Length + 1)
    if ($relative -in @('celestia-setup.exe', 'celestia-rescue.exe')) { continue }
    $copy = Join-Path $bundle $relative
    if ((Get-FileHash -LiteralPath $file.FullName).Hash -ne (Get-FileHash -LiteralPath $copy).Hash) {
        throw "Copied payload does not match $relative"
    }
}
$zip = Join-Path $output 'Celestia-X1-cosmic-installer-test.zip'
Compress-Archive -LiteralPath $stage -DestinationPath $zip -CompressionLevel Optimal
$standalone = Join-Path $output 'Celestia-X1-Cosmic-Setup-test.exe'
& $compiler /nologo /target:winexe /platform:x64 /optimize+ /reference:System.IO.Compression.dll `
    /reference:System.IO.Compression.FileSystem.dll "/resource:$zip,bundle.zip" "/out:$standalone" `
    "/win32icon:$(Join-Path $repository 'assets/celestia.ico')" (Join-Path $PSScriptRoot 'StandaloneSetup.cs')
if ($LASTEXITCODE -ne 0) { throw "Standalone compilation failed ($LASTEXITCODE)." }
foreach ($executable in @($setup, $standalone)) {
    $binary = [IO.File]::ReadAllBytes($executable)
    $header = [BitConverter]::ToInt32($binary, 0x3c)
    if ([BitConverter]::ToUInt16($binary, $header + 24 + 68) -ne 2) { throw "Executable must use the Windows GUI subsystem at $executable" }
}
Get-ChildItem -LiteralPath $output -File -Recurse | Where-Object { $_.Name -ne 'SHA256SUMS.txt' } | ForEach-Object {
    '{0}  {1}' -f (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash, $_.FullName.Substring($output.TrimEnd('\').Length + 1)
} | Set-Content -LiteralPath (Join-Path $output 'SHA256SUMS.txt') -Encoding UTF8
Write-Output "Installer ready at $standalone"
Write-Output 'Only the new output directory was written. No running shell was stopped. No installation, registry, task or user configuration was changed.'
