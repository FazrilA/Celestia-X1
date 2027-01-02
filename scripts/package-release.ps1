param(
    [ValidatePattern('^[0-9A-Za-z][0-9A-Za-z.+-]*$')]
    [string]$Version = "0.5.0",
    [switch]$SkipBuild,
    [switch]$Standalone
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot

if ($Standalone -and $Version -ne '0.5.0') {
    throw 'Standalone setup must match the native installer version (0.5.0).'
}

if (-not $SkipBuild) {
    Write-Host "Building fresh Release bundle..." -ForegroundColor Cyan
    & (Join-Path $PSScriptRoot "build.ps1") -Release
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

$distDir = Join-Path $RepoRoot "dist"
if (-not (Test-Path (Join-Path $distDir "Celestia-X1.exe"))) {
    Write-Error "dist\Celestia-X1.exe not found. Run scripts\build.ps1 -Release first."
}

# A reused dist can have the new UI DLL without its new QML imports.
foreach ($file in @(
    'imageformats\qgif.dll', 'imageformats\qjpeg.dll',
    'Qt6QuickControls2.dll', 'Qt6QuickControls2Basic.dll', 'Qt6QuickControls2BasicStyleImpl.dll',
    'Qt6QuickControls2Impl.dll', 'Qt6QuickTemplates2.dll', 'Qt6QuickEffects.dll',
    'qml\QtQuick\Effects\qmldir', 'qml\QtQuick\Effects\effectsplugin.dll',
    'qml\QtQuick\Controls\Basic\qmldir', 'qml\QtQuick\Controls\Basic\qtquickcontrols2basicstyleplugin.dll',
    'qml\QtQuick\Controls\Basic\impl\qmldir', 'qml\QtQuick\Controls\Basic\impl\qtquickcontrols2basicstyleimplplugin.dll',
    'qml\QtQuick\Templates\qmldir', 'qml\QtQuick\Templates\qtquicktemplates2plugin.dll'
)) {
    if (-not (Test-Path -LiteralPath (Join-Path $distDir $file) -PathType Leaf)) {
        throw "Missing dist\$file. Refresh the Qt runtime with windeployqt before packaging."
    }
}

$releaseDir = Join-Path $RepoRoot "release"
$stageDir = Join-Path $releaseDir "Celestia-X1-v$Version-Windows-x64"
$bundleDir = Join-Path $stageDir "bundle"
$zipPath = Join-Path $releaseDir "Celestia-X1-v$Version-Windows-x64.zip"

if (Test-Path $stageDir) { Remove-Item $stageDir -Recurse -Force }
if (Test-Path $zipPath)  { Remove-Item $zipPath -Force }
New-Item -ItemType Directory -Force -Path $bundleDir | Out-Null

# Copy clean binaries & Qt6 runtime into bundle/ (ZERO personal config, lyrics, wallpapers, or shortcuts!)
Copy-Item (Join-Path $distDir "*") $bundleDir -Recurse -Force

# Place celestia-setup.exe right at the root for one-click install
Copy-Item (Join-Path $distDir "celestia-setup.exe") (Join-Path $stageDir "celestia-setup.exe") -Force

$readme = @"
============================================================
         Celestia-X1 Desktop Shell v$Version (Windows 11)
============================================================

Cara Install (Per-User; satu persetujuan admin saat install):
1. Ekstrak seluruh isi ZIP ini ke folder sementara.
2. Klik dua kali celestia-setup.exe di sebelah folder bundle.
3. Di jendela setup, pilih folder instalasi lewat Browse.
4. Aktifkan Auto-start jika diperlukan, lalu klik Install.
5. Setujui UAC jika diminta untuk menyiapkan helper keyboard dan penghitung jaringan lokal.
   Persetujuan juga dapat diperlukan bila proses instalasi lama perlu dibersihkan.

Fitur Aman & Privasi:
- Cuaca otomatis mendeteksi lokasi IP pengguna (bisa diganti manual di widget Weather).
- Konfigurasi pribadi tersimpan di: %USERPROFILE%\.config\Celestia-X1\
- Untuk kembali ke Windows standar, gunakan Start Menu -> "Uninstall Celestia-X1" atau "Celestia-X1 Emergency Rescue".
"@
Set-Content -Path (Join-Path $stageDir "README-INSTALL.txt") -Value $readme -Encoding UTF8

Write-Host "Creating shareable archive: $zipPath" -ForegroundColor Cyan
Compress-Archive -Path $stageDir -DestinationPath $zipPath -CompressionLevel Optimal -Force

if ($Standalone) {
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    $setupPath = Join-Path $releaseDir "Celestia-X1-Setup-v$Version-Windows-x64.exe"
    & $compiler /nologo /target:winexe /platform:x64 /optimize+ /reference:System.IO.Compression.dll `
        /reference:System.IO.Compression.FileSystem.dll "/resource:$zipPath,bundle.zip" `
        "/out:$setupPath" "/win32icon:$(Join-Path $RepoRoot 'assets/celestia.ico')" (Join-Path $PSScriptRoot 'StandaloneSetup.cs')
    if ($LASTEXITCODE -ne 0) { throw "Standalone setup compilation failed ($LASTEXITCODE)" }
    Write-Host "  Setup : $setupPath" -ForegroundColor Green
}

$zipSizeMb = [math]::Round((Get-Item $zipPath).Length / 1MB, 2)
Write-Host "`nShareable Release package ready!" -ForegroundColor Green
Write-Host "  ZIP   : $zipPath ($zipSizeMb MB)" -ForegroundColor White
Write-Host "  Folder: $stageDir" -ForegroundColor White
