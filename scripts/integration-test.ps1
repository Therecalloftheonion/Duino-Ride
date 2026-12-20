# Runs the real-arduino-cli integration tests against an isolated Arduino CLI
# configuration (downloads the CLI and the arduino:avr core on first run).
param(
    [string]$Version = '1.6.0',
    [string]$WorkDir = (Join-Path $env:TEMP 'arduino-ride-integration'),
    [string]$CargoToolchain = ''
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$isWindows = $IsWindows -or $env:OS -eq 'Windows_NT'
$cargoPrefix = @()
if ($CargoToolchain) {
    $cargoPrefix = @("+$CargoToolchain")
} elseif ($isWindows) {
    # Prefer the MSVC toolchain when installed: the GNU toolchain's raw-dylib
    # step needs dlltool.exe on PATH and can fail on machines with a crowded PATH.
    $toolchains = (& rustup toolchain list 2>$null) -join "`n"
    if ($toolchains -match 'stable-x86_64-pc-windows-msvc') {
        $cargoPrefix = @('+stable-x86_64-pc-windows-msvc')
    }
}
$exeName = if ($isWindows) { 'arduino-cli.exe' } else { 'arduino-cli' }

$cfgDir = Join-Path $WorkDir 'cfg'
$dataDir = Join-Path $WorkDir 'data'
$userDir = Join-Path $WorkDir 'sketchbook'
New-Item -ItemType Directory -Force -Path $cfgDir, $dataDir, $userDir | Out-Null

$cli = Join-Path $WorkDir $exeName
if (-not (Test-Path $cli)) {
    $asset = if ($isWindows) { "arduino-cli_${Version}_Windows_64bit.zip" } else { "arduino-cli_${Version}_Linux_64bit.tar.gz" }
    $archive = Join-Path $WorkDir $asset
    $url = "https://github.com/arduino/arduino-cli/releases/download/v$Version/$asset"
    Write-Host "Downloading $url"
    Invoke-WebRequest -Uri $url -OutFile $archive -UseBasicParsing
    if ($isWindows) {
        Expand-Archive -Path $archive -DestinationPath $WorkDir -Force
    } else {
        tar -xzf $archive -C $WorkDir
        chmod +x $cli
    }
    Remove-Item $archive -Force
}

& $cli config init --config-dir $cfgDir --overwrite | Out-Null
& $cli config set directories.data $dataDir --config-dir $cfgDir | Out-Null
& $cli config set directories.user $userDir --config-dir $cfgDir | Out-Null
& $cli config set locale en --config-dir $cfgDir | Out-Null
& $cli core update-index --config-dir $cfgDir | Out-Null

$cores = & $cli core list --json --config-dir $cfgDir | ConvertFrom-Json
if (-not ($cores.platforms | Where-Object { $_.id -eq 'arduino:avr' })) {
    Write-Host 'Installing arduino:avr core (one-time download)...'
    & $cli core install arduino:avr --config-dir $cfgDir | Out-Null
}

# Libraries the simulator integration tests compile against (installed once
# into the isolated sketchbook so OLED/LCD protocol decoding is exercised).
& $cli lib update-index --config-dir $cfgDir | Out-Null
$testLibs = @('Adafruit SSD1306', 'LiquidCrystal I2C')
foreach ($lib in $testLibs) {
    $installed = & $cli lib list --json --config-dir $cfgDir | ConvertFrom-Json
    if (-not ($installed.installed_libraries | Where-Object { $_.library.name -eq $lib })) {
        Write-Host "Installing library $lib (one-time download)..."
        & $cli lib install $lib --config-dir $cfgDir | Out-Null
    }
}

$env:ARDUINO_RIDE_TEST_CLI = $cli
$env:ARDUINO_RIDE_TEST_CONFIG_DIR = $cfgDir

Push-Location $root
try {
    cargo @cargoPrefix test --test cli_integration --test sim_integration -- --nocapture --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'integration tests failed' }
} finally {
    Pop-Location
}
