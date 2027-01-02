param([string]$OutputDirectory = (Join-Path $env:TEMP ('Celestia-bootstrap-tests-' + [Guid]::NewGuid().ToString('N'))))
$ErrorActionPreference = 'Stop'
$output = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $output) { throw 'Choose a new test output directory.' }
New-Item -ItemType Directory -Path $output | Out-Null
$compiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
$source = Join-Path $PSScriptRoot 'StandaloneSetup.cs'
$unit = Join-Path $output 'unit.exe'
& $compiler /nologo /target:exe /platform:x64 /main:StandaloneSetupTests /reference:System.IO.Compression.dll /reference:System.IO.Compression.FileSystem.dll "/out:$unit" $source (Join-Path $PSScriptRoot 'tests/StandaloneSetupTests.cs')
if ($LASTEXITCODE -ne 0) { throw 'Unit test compilation failed.' }
& $unit
if ($LASTEXITCODE -ne 0) { throw 'Bootstrap unit checks failed.' }
$fixtureRoot = Join-Path $output 'fixture'
$releaseRoot = Join-Path $fixtureRoot 'Celestia-X1-v0.5.0-Windows-x64'
New-Item -ItemType Directory -Path $releaseRoot | Out-Null
& $compiler /nologo /target:exe /platform:x64 "/out:$(Join-Path $releaseRoot 'celestia-setup.exe')" (Join-Path $PSScriptRoot 'tests/BootstrapChild.cs')
if ($LASTEXITCODE -ne 0) { throw 'Child fixture compilation failed.' }
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = Join-Path $output 'fixture.zip'
[IO.Compression.ZipFile]::CreateFromDirectory($fixtureRoot, $zip)
$standalone = Join-Path $output 'standalone.exe'
& $compiler /nologo /target:winexe /platform:x64 /reference:System.IO.Compression.dll /reference:System.IO.Compression.FileSystem.dll "/resource:$zip,bundle.zip" "/out:$standalone" $source
if ($LASTEXITCODE -ne 0) { throw 'Bootstrap fixture compilation failed.' }

function Invoke-BootstrapFixture([string]$Executable, [string]$Arguments, [string]$Name) {
    $record = Join-Path $output ($Name + '.txt')
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = $Executable
    $start.Arguments = $Arguments
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.EnvironmentVariables['CELESTIA_BOOTSTRAP_TEST_RECORD'] = $record
    $process = [Diagnostics.Process]::Start($start)
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    if (-not $process.WaitForExit(15000)) { $process.Kill(); throw "Fixture $Name timed out." }
    $result = [PSCustomObject]@{ Code = $process.ExitCode; Out = $stdout.GetAwaiter().GetResult();
        Error = $stderr.GetAwaiter().GetResult(); Record = $record }
    $process.Dispose()
    return $result
}

$bytes = [IO.File]::ReadAllBytes($standalone)
$header = [BitConverter]::ToInt32($bytes, 0x3c)
if ([BitConverter]::ToUInt16($bytes, $header + 24 + 68) -ne 2) { throw 'Bootstrap subsystem is not GUI.' }
foreach ($arguments in @('', '--gui')) {
    $result = Invoke-BootstrapFixture $standalone $arguments ('gui' + $arguments.Length)
    $record = Get-Content -LiteralPath $result.Record
    if ($result.Code -ne 0 -or $record[0] -ne 'no-console-window' -or
        [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($record[2])) -ne '--gui') {
        throw 'GUI startup did not remain GUI or opened a child console window.'
    }
    if (Test-Path -LiteralPath $record[1]) { throw 'Extracted temporary payload was not cleaned.' }
}
$result = Invoke-BootstrapFixture $standalone '--cli install --dir "E:\test path\\"' 'cli'
$record = Get-Content -LiteralPath $result.Record
if ($result.Code -ne 23 -or $record[0] -ne 'no-console-window' -or
    ($result.Out -split 'Fixture stdout ').Count -ne 501 -or
    ($result.Error -split 'Fixture stderr ').Count -ne 501 -or
    $result.Out -notmatch ('Fixture UTF8 ' + [char]0x2665) -or
    $result.Error -notmatch ('Fixture UTF8 error ' + [char]0x2665) -or
    [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($record[5])) -ne 'E:\test path\') {
    throw 'CLI streams, argument quoting, exit code or hidden child regression.'
}
$newSandbox = Join-Path $output 'new sandbox'
$result = Invoke-BootstrapFixture $standalone ('install --sandbox "' + $newSandbox + '"') 'sandbox'
if ($result.Code -ne 23) { throw 'Legacy sandbox CLI was not forwarded.' }
$result = Invoke-BootstrapFixture $standalone ('install --sandbox "' + $output + '"') 'existing'
if ($result.Code -ne 2 -or $result.Error -notmatch 'Choose a new directory' -or (Test-Path -LiteralPath $result.Record)) {
    throw 'An existing sandbox was not protected.'
}
$missing = Join-Path $output 'missing-payload.exe'
& $compiler /nologo /target:winexe /platform:x64 /reference:System.IO.Compression.dll /reference:System.IO.Compression.FileSystem.dll "/out:$missing" $source
if ($LASTEXITCODE -ne 0) { throw 'Missing-payload fixture compilation failed.' }
$result = Invoke-BootstrapFixture $missing '--cli' 'missing'
if ($result.Code -ne 1 -or $result.Error -notmatch 'Installer payload is missing') { throw 'Missing payload did not return a useful error.' }
Write-Output "7 isolated bootstrap integration checks passed. Results saved to $output"
