# Startup / idle-memory / idle-CPU benchmark: Arduino Ride vs official Arduino IDE 2.x.
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/benchmark.ps1
#   powershell -ExecutionPolicy Bypass -File scripts/benchmark.ps1 -ArduinoIdeExe "C:\path\Arduino IDE.exe" -Runs 5
#
# Measures the median of N warm runs for each app:
#   * startup until the first window title and until the app-specific "ready" title
#   * total private bytes and working set of the process tree after an idle wait
#   * idle CPU time consumed over a 5 s window
# It writes measured samples to benchmark-results.json next to this script's parent.
param(
    [int]$Runs = 5,
    [int]$IdleSeconds = 12,
    [int]$CpuSampleSeconds = 5,
    [string]$OurExe = '',
    [string]$ArduinoIdeExe = '',
    [string]$WorkDir = (Join-Path $env:TEMP 'arduino-ride-benchmark')
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $OurExe) { $OurExe = Join-Path $root 'target\release\arduino-ride.exe' }
if (-not (Test-Path $OurExe)) { throw "Release binary not found at $OurExe. Build it first: cargo build --release" }

$bundledCli = Join-Path $root 'tools\arduino-cli\arduino-cli.exe'
if (-not $ArduinoIdeExe) {
    $candidates = @(
        $env:ARDUINO_IDE_EXE,
        (Join-Path ${env:ProgramFiles} 'Arduino IDE\Arduino IDE.exe')
    ) | Where-Object { $_ -and (Test-Path $_) }
    if ($candidates) { $ArduinoIdeExe = @($candidates)[0] }
}
$haveUpstream = $ArduinoIdeExe -and (Test-Path $ArduinoIdeExe)

function Get-Median([double[]]$values) {
    if (-not $values -or $values.Count -eq 0) { return $null }
    $sorted = @($values | Sort-Object)
    $mid = [int][math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2 -eq 1) { return [double]$sorted[$mid] }
    return ([double]$sorted[$mid - 1] + [double]$sorted[$mid]) / 2.0
}

function Get-TreeProcesses([int]$rootPid) {
    $all = @(Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name, WorkingSetSize, PrivatePageCount, KernelModeTime, UserModeTime)
    $ids = [System.Collections.Generic.HashSet[int]]::new()
    [void]$ids.Add($rootPid)
    $changed = $true
    while ($changed) {
        $changed = $false
        foreach ($p in $all) {
            if ($ids.Contains([int]$p.ParentProcessId) -and -not $ids.Contains([int]$p.ProcessId)) {
                [void]$ids.Add([int]$p.ProcessId)
                $changed = $true
            }
        }
    }
    return @($all | Where-Object { $ids.Contains([int]$_.ProcessId) })
}

function Stop-Tree([int]$rootPid) {
    if ($rootPid -le 0) { return }
    & taskkill.exe /PID $rootPid /T /F 2>$null | Out-Null
    Start-Sleep -Milliseconds 300
}

function Get-ExeVersion([string]$path) {
    try { return (Get-Item $path).VersionInfo.ProductVersion } catch { return '' }
}

# ---- Prepare a small sketchbook -------------------------------------------------
New-Item -ItemType Directory -Force -Path $WorkDir | Out-Null
$sketchRoot = Join-Path $WorkDir 'sketchbook'
$blinkDir = Join-Path $sketchRoot 'Blink'
New-Item -ItemType Directory -Force -Path $blinkDir | Out-Null
$blinkCode = @'
// the setup function runs once when you press reset or power the board
void setup() {
  pinMode(LED_BUILTIN, OUTPUT);
}

// the loop function runs over and over again forever
void loop() {
  digitalWrite(LED_BUILTIN, HIGH);
  delay(1000);
  digitalWrite(LED_BUILTIN, LOW);
  delay(1000);
}
'@
[IO.File]::WriteAllText((Join-Path $blinkDir 'Blink.ino'), $blinkCode, [Text.UTF8Encoding]::new($false))

$rideConfig = Join-Path $WorkDir 'ride-config'
New-Item -ItemType Directory -Force -Path $rideConfig | Out-Null
$settings = @{
    theme              = 'dark'
    sketchbook_dir     = $sketchRoot
    last_sketch        = $blinkDir
    last_fqbn          = 'arduino:avr:uno'
    last_board_name    = 'Arduino UNO'
    recent_sketches    = @($blinkDir)
    window_width       = 1200
    window_height      = 800
    editor_font_size   = 14.0
} | ConvertTo-Json
[IO.File]::WriteAllText((Join-Path $rideConfig 'settings.json'), $settings, [Text.UTF8Encoding]::new($false))
$env:ARDUINO_RIDE_CONFIG_DIR = $rideConfig
$env:ARDUINO_RIDE_HIDE_SHOT_TOAST = '1'
if (Test-Path $bundledCli) { $env:ARDUINO_CLI_PATH = $bundledCli } else { Remove-Item Env:ARDUINO_CLI_PATH -ErrorAction SilentlyContinue }
Remove-Item Env:ARDUINO_RIDE_SCREENSHOT_ON_START -ErrorAction SilentlyContinue
Remove-Item Env:ARDUINO_RIDE_DEMO_SERIAL -ErrorAction SilentlyContinue
Remove-Item Env:ARDUINO_RIDE_CLI_CONFIG -ErrorAction SilentlyContinue

$upstreamData = Join-Path $WorkDir 'upstream-user-data'

function Measure-Launch {
    param(
        [string]$Kind,
        [string]$Exe,
        [string[]]$Arguments = @()
    )
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $proc = if ($Arguments.Count -gt 0) {
        Start-Process -FilePath $Exe -ArgumentList $Arguments -PassThru
    } else {
        Start-Process -FilePath $Exe -PassThru
    }
    $firstTitle = $null
    $ready = $null
    $readyTitle = ''
    $deadline = 45.0
    while ($sw.Elapsed.TotalSeconds -lt $deadline) {
        Start-Sleep -Milliseconds 25
        $p = Get-Process -Id $proc.Id -ErrorAction SilentlyContinue
        if (-not $p) { break }
        try { $p.Refresh() } catch {}
        $title = $p.MainWindowTitle
        if ($title) {
            if (-not $firstTitle) { $firstTitle = $sw.Elapsed.TotalSeconds }
            if ($Kind -eq 'ride') {
                if ($title -match '\| Arduino Ride') { $ready = $sw.Elapsed.TotalSeconds; $readyTitle = $title; break }
            } else {
                if ($title -match 'Arduino IDE 2\.') { $ready = $sw.Elapsed.TotalSeconds; $readyTitle = $title; break }
            }
        }
    }
    if (-not $ready) {
        $titleInfo = ''
        try { $pp = Get-Process -Id $proc.Id -ErrorAction SilentlyContinue; if ($pp) { $titleInfo = " title=[$($pp.MainWindowTitle)]" } } catch {}
        Stop-Tree $proc.Id
        throw "$Kind did not reach ready title in ${deadline}s$titleInfo"
    }
    # Let startup work settle, then measure memory + idle CPU.
    Start-Sleep -Seconds $IdleSeconds
    $tree = @(Get-TreeProcesses $proc.Id)
    $workingSet = ($tree | Measure-Object WorkingSetSize -Sum).Sum
    $private = ($tree | Measure-Object PrivatePageCount -Sum).Sum
    $cpuBefore = ($tree | ForEach-Object { [double]$_.KernelModeTime + [double]$_.UserModeTime } | Measure-Object -Sum).Sum
    $cpuSw = [System.Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Seconds $CpuSampleSeconds
    $cpuSw.Stop()
    $tree2 = @(Get-TreeProcesses $proc.Id)
    $cpuAfter = ($tree2 | ForEach-Object { [double]$_.KernelModeTime + [double]$_.UserModeTime } | Measure-Object -Sum).Sum
    $cpuMsPerSec = (($cpuAfter - $cpuBefore) / 10000.0) / $cpuSw.Elapsed.TotalSeconds
    $result = [pscustomobject]@{
        kind              = $Kind
        firstWindowSec    = [math]::Round($firstTitle, 3)
        readySec          = [math]::Round($ready, 3)
        readyTitle        = $readyTitle
        privateMB         = [math]::Round($private / 1MB, 1)
        workingSetMB      = [math]::Round($workingSet / 1MB, 1)
        processCount      = $tree.Count
        idleCpuMsPerSec   = [math]::Round($cpuMsPerSec, 1)
        pids              = ($tree | ForEach-Object { "$($_.Name):$($_.ProcessId)" })
    }
    Stop-Tree $proc.Id
    return $result
}

Write-Host "Warm-up launches..."
[void](Measure-Launch -Kind 'ride' -Exe $OurExe)
if ($haveUpstream) {
    [void](Measure-Launch -Kind 'ide' -Exe $ArduinoIdeExe -Arguments @('--user-data-dir', $upstreamData))
}

$rideSamples = @()
$ideSamples = @()
for ($i = 1; $i -le $Runs; $i++) {
    Write-Host "Run $i/$Runs ..."
    $rideSamples += Measure-Launch -Kind 'ride' -Exe $OurExe
    if ($haveUpstream) {
        $ideSamples += Measure-Launch -Kind 'ide' -Exe $ArduinoIdeExe -Arguments @('--user-data-dir', $upstreamData)
    }
    Start-Sleep -Milliseconds 500
}

# ---- Size / environment info -----------------------------------------------------
$rideSizeMB = [math]::Round((Get-Item $OurExe).Length / 1MB, 1)
$cliSizeMB = if (Test-Path $bundledCli) { [math]::Round((Get-Item $bundledCli).Length / 1MB, 1) } else { 0 }
$ideFolderMB = $null
$ideVersion = ''
if ($haveUpstream) {
    $ideVersion = Get-ExeVersion $ArduinoIdeExe
    $folder = Split-Path -Parent $ArduinoIdeExe
    $ideFolderMB = [math]::Round(((Get-ChildItem $folder -Recurse -File | Measure-Object Length -Sum).Sum) / 1MB, 1)
}
$cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1)
$os = Get-CimInstance Win32_OperatingSystem
$summary = [ordered]@{
    timestamp = (Get-Date).ToString('s')
    host = [ordered]@{
        os = "$($os.Caption) $($os.Version)"
        cpu = "$($cpu.Name.Trim())"
        logicalCores = $cpu.NumberOfLogicalProcessors
        memoryGB = [math]::Round($os.TotalVisibleMemorySize / 1MB, 1)
    }
    sizes = [ordered]@{
        arduinoRideExeMB = $rideSizeMB
        bundledCliMB = $cliSizeMB
        arduinoRideWithCliMB = [math]::Round($rideSizeMB + $cliSizeMB, 1)
        upstreamFolderMB = $ideFolderMB
        upstreamVersion = $ideVersion
    }
    runs = $Runs
    idleSeconds = $IdleSeconds
    cpuSampleSeconds = $CpuSampleSeconds
    arduinoRide = [ordered]@{
        startupFirstWindowSec = [ordered]@{ samples = @($rideSamples.firstWindowSec); median = (Get-Median @($rideSamples.firstWindowSec)) }
        startupReadySec = [ordered]@{ samples = @($rideSamples.readySec); median = (Get-Median @($rideSamples.readySec)) }
        privateMB = [ordered]@{ samples = @($rideSamples.privateMB); median = (Get-Median @($rideSamples.privateMB)) }
        workingSetMB = [ordered]@{ samples = @($rideSamples.workingSetMB); median = (Get-Median @($rideSamples.workingSetMB)) }
        processCount = (Get-Median @($rideSamples.processCount))
        idleCpuMsPerSec = [ordered]@{ samples = @($rideSamples.idleCpuMsPerSec); median = (Get-Median @($rideSamples.idleCpuMsPerSec)) }
    }
    arduinoIde = if ($haveUpstream) {
        [ordered]@{
            startupFirstWindowSec = [ordered]@{ samples = @($ideSamples.firstWindowSec); median = (Get-Median @($ideSamples.firstWindowSec)) }
            startupReadySec = [ordered]@{ samples = @($ideSamples.readySec); median = (Get-Median @($ideSamples.readySec)) }
            privateMB = [ordered]@{ samples = @($ideSamples.privateMB); median = (Get-Median @($ideSamples.privateMB)) }
            workingSetMB = [ordered]@{ samples = @($ideSamples.workingSetMB); median = (Get-Median @($ideSamples.workingSetMB)) }
            processCount = (Get-Median @($ideSamples.processCount))
            idleCpuMsPerSec = [ordered]@{ samples = @($ideSamples.idleCpuMsPerSec); median = (Get-Median @($ideSamples.idleCpuMsPerSec)) }
        }
    } else { $null }
}
$jsonPath = Join-Path $root 'benchmark-results.json'
[IO.File]::WriteAllText($jsonPath, ($summary | ConvertTo-Json -Depth 8), [Text.UTF8Encoding]::new($false))

# ---- Report -----------------------------------------------------------------------
Write-Host ''
Write-Host "Environment: $($summary.host.cpu) / $($summary.host.logicalCores) logical cores / $($summary.host.memoryGB) GB RAM / $($summary.host.os)"
Write-Host "Sizes: Arduino Ride exe $rideSizeMB MB (+ bundled CLI $cliSizeMB MB = $($summary.sizes.arduinoRideWithCliMB) MB); upstream extracted folder $ideFolderMB MB"
$rows = @()
foreach ($s in $rideSamples) {
    $rows += [pscustomobject]@{ App = 'Arduino Ride'; FirstWindowSec = $s.firstWindowSec; ReadySec = $s.readySec; PrivateMB = $s.privateMB; WorkingSetMB = $s.workingSetMB; Processes = $s.processCount; IdleCpuMsPerSec = $s.idleCpuMsPerSec }
}
foreach ($s in $ideSamples) {
    $rows += [pscustomobject]@{ App = 'Arduino IDE 2.x'; FirstWindowSec = $s.firstWindowSec; ReadySec = $s.readySec; PrivateMB = $s.privateMB; WorkingSetMB = $s.workingSetMB; Processes = $s.processCount; IdleCpuMsPerSec = $s.idleCpuMsPerSec }
}
$rows | Format-Table -AutoSize
Write-Host ''
$report = @(
    [pscustomobject]@{ Metric = 'Startup to ready title (s, median)'; 'Arduino Ride' = $summary.arduinoRide.startupReadySec.median; 'Arduino IDE 2.x' = if ($haveUpstream) { $summary.arduinoIde.startupReadySec.median } else { 'n/a' } },
    [pscustomobject]@{ Metric = 'Private memory MB (median)'; 'Arduino Ride' = $summary.arduinoRide.privateMB.median; 'Arduino IDE 2.x' = if ($haveUpstream) { $summary.arduinoIde.privateMB.median } else { 'n/a' } },
    [pscustomobject]@{ Metric = 'Working set MB (median)'; 'Arduino Ride' = $summary.arduinoRide.workingSetMB.median; 'Arduino IDE 2.x' = if ($haveUpstream) { $summary.arduinoIde.workingSetMB.median } else { 'n/a' } },
    [pscustomobject]@{ Metric = 'Processes (median)'; 'Arduino Ride' = $summary.arduinoRide.processCount; 'Arduino IDE 2.x' = if ($haveUpstream) { $summary.arduinoIde.processCount } else { 'n/a' } },
    [pscustomobject]@{ Metric = 'Idle CPU ms per second (median)'; 'Arduino Ride' = $summary.arduinoRide.idleCpuMsPerSec.median; 'Arduino IDE 2.x' = if ($haveUpstream) { $summary.arduinoIde.idleCpuMsPerSec.median } else { 'n/a' } }
)
$report | Format-Table -AutoSize
Write-Host "Raw JSON: $jsonPath"
if (-not $haveUpstream) {
    Write-Host 'Upstream Arduino IDE was not measured. Pass -ArduinoIdeExe "C:\path\Arduino IDE.exe" for a head-to-head comparison.'
}
