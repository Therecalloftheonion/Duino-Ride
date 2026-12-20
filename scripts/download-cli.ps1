# Downloads the pinned Arduino CLI release into tools/arduino-cli/.
# The app auto-detects tools/arduino-cli/arduino-cli(.exe) next to the repo.
param(
    [string]$Version = '1.6.0'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dest = Join-Path $root 'tools\arduino-cli'
New-Item -ItemType Directory -Force -Path $dest | Out-Null

$isWindows = $IsWindows -or $env:OS -eq 'Windows_NT'
$arch = if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64') { 'ARM64' } else { '64bit' }

if ($isWindows) {
    $asset = "arduino-cli_${Version}_Windows_64bit.zip"
    $archive = Join-Path $dest 'arduino-cli.zip'
    $url = "https://github.com/arduino/arduino-cli/releases/download/v$Version/$asset"
    Write-Host "Downloading $url"
    Invoke-WebRequest -Uri $url -OutFile $archive -UseBasicParsing
    Expand-Archive -Path $archive -DestinationPath $dest -Force
    Remove-Item $archive -Force
    $exe = Join-Path $dest 'arduino-cli.exe'
} else {
    $os = if ($IsMacOS) { 'macOS' } else { 'Linux' }
    $asset = "arduino-cli_${Version}_${os}_${arch}.tar.gz"
    $archive = Join-Path $dest 'arduino-cli.tar.gz'
    $url = "https://github.com/arduino/arduino-cli/releases/download/v$Version/$asset"
    Write-Host "Downloading $url"
    Invoke-WebRequest -Uri $url -OutFile $archive -UseBasicParsing
    tar -xzf $archive -C $dest
    Remove-Item $archive -Force
    $exe = Join-Path $dest 'arduino-cli'
    if (-not $isWindows) { chmod +x $exe }
}

& $exe version
if ($LASTEXITCODE -ne 0) { throw 'arduino-cli did not run correctly' }
Write-Host "Arduino CLI installed at $exe"
