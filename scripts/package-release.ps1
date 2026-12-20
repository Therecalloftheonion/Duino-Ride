# Builds Arduino Ride, the AI MCP simulator, the self-contained Windows setup
# and the portable zip.
# Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/package-release.ps1
#   powershell -ExecutionPolicy Bypass -File scripts/package-release.ps1 -CargoToolchain stable-x86_64-pc-windows-msvc
param(
    [string]$CargoToolchain = ''
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$cargoPrefix = @()
if ($CargoToolchain) { $cargoPrefix = @("+$CargoToolchain") }

function Invoke-Cargo {
    param([string[]]$Arguments)
    & cargo @cargoPrefix @Arguments
    if ($LASTEXITCODE -ne 0) { throw "cargo $($Arguments -join ' ') failed with exit code $LASTEXITCODE" }
}

Push-Location $root
try {
    Write-Host '[1/5] Building Arduino Ride and the AI MCP simulator (release)...'
    Invoke-Cargo @('build', '--release', '--bin', 'arduino-ride', '--bin', 'arduino-ride-mcp')
    Copy-Item (Join-Path $root 'target\release\arduino-ride.exe') (Join-Path $dist 'arduino-ride.exe') -Force
    Copy-Item (Join-Path $root 'target\release\arduino-ride-mcp.exe') (Join-Path $dist 'ArduinoRide-MCP.exe') -Force

    Write-Host '[2/5] Building self-contained setup (embeds app, MCP server, bundled CLI and examples)...'
    # The setup binary embeds dist/arduino-ride.exe and dist/ArduinoRide-MCP.exe
    # at compile time, so it must be built after the fresh executables above.
    Invoke-Cargo @('build', '--release', '--bin', 'arduino-ride-setup')
    Copy-Item (Join-Path $root 'target\release\arduino-ride-setup.exe') (Join-Path $dist 'ArduinoRide-Setup.exe') -Force

    Write-Host '[3/5] Packaging portable zip...'
    $stage = Join-Path $env:TEMP ("arduino-ride-package-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path (Join-Path $stage 'arduino-cli'), (Join-Path $stage 'docs') | Out-Null
    Copy-Item (Join-Path $dist 'arduino-ride.exe') (Join-Path $stage 'arduino-ride.exe') -Force
    Copy-Item (Join-Path $dist 'ArduinoRide-MCP.exe') (Join-Path $stage 'ArduinoRide-MCP.exe') -Force
    Copy-Item (Join-Path $root 'tools\arduino-cli\arduino-cli.exe') (Join-Path $stage 'arduino-cli\arduino-cli.exe') -Force
    Copy-Item (Join-Path $root 'tools\arduino-cli\README.md') (Join-Path $stage 'arduino-cli\README.md') -Force
    Copy-Item (Join-Path $root 'examples') (Join-Path $stage 'examples') -Recurse -Force
    Copy-Item (Join-Path $root 'README.md') (Join-Path $stage 'README.md') -Force
    Copy-Item (Join-Path $root 'LICENSE.txt') (Join-Path $stage 'LICENSE.txt') -Force
    Copy-Item (Join-Path $root 'docs\mcp.md') (Join-Path $stage 'docs\mcp.md') -Force
    Copy-Item (Join-Path $root 'docs\screenshots') (Join-Path $stage 'docs') -Recurse -Force
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = Join-Path $dist 'arduino-ride-windows-x64.zip'
    if (Test-Path $zip) { Remove-Item $zip -Force }
    [System.IO.Compression.ZipFile]::CreateFromDirectory($stage, $zip, [System.IO.Compression.CompressionLevel]::Optimal, $false)
    Remove-Item $stage -Recurse -Force

    Write-Host '[4/5] Writing SHA256SUMS.txt...'
    $assets = @('ArduinoRide-Setup.exe', 'ArduinoRide-MCP.exe', 'arduino-ride.exe', 'arduino-ride-windows-x64.zip')
    $lines = foreach ($asset in $assets) {
        $path = Join-Path $dist $asset
        $hash = (Get-FileHash $path -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $asset"
    }
    [IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS.txt'), (($lines -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))

    Write-Host '[5/5] Done.'
    Get-ChildItem $dist -File | Where-Object { $_.Name -in @($assets + 'SHA256SUMS.txt') } | ForEach-Object {
        '{0,-34} {1,8:N2} MB' -f $_.Name, ($_.Length / 1MB)
    }
} finally {
    Pop-Location
}
