# Publishes the built artifacts in dist/ as a GitHub Release.
# Authentication: uses $env:GH_TOKEN / $env:GITHUB_TOKEN if set, otherwise
# reads the existing GitHub credential from Git Credential Manager (same
# credential used by `git push`). Tokens are never printed.
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/publish-release.ps1 -Tag v0.2.0
param(
    [string]$Tag = 'v0.2.0',
    [string]$Title = 'Arduino Ride v0.2.0 - Quick Setup + Arduino IDE Import',
    [string]$Repo = 'Therecalloftheonion/Arduino-ride',
    [string]$NotesFile = '',
    [switch]$Draft,
    [switch]$Prerelease
)

$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$root = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $root 'dist'
if (-not $NotesFile) { $NotesFile = Join-Path $root "docs\release-notes-$Tag.md" }
if (-not (Test-Path $NotesFile)) { throw "Release notes file not found: $NotesFile" }

function Get-GitHubToken {
    if ($env:GH_TOKEN) { return $env:GH_TOKEN.Trim() }
    if ($env:GITHUB_TOKEN) { return $env:GITHUB_TOKEN.Trim() }
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = 'git'
    $psi.Arguments = 'credential fill'
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.EnvironmentVariables['GIT_TERMINAL_PROMPT'] = '0'
    $psi.EnvironmentVariables['GCM_INTERACTIVE'] = 'never'
    $proc = [System.Diagnostics.Process]::Start($psi)
    $proc.StandardInput.Write("protocol=https`nhost=github.com`n`n")
    $proc.StandardInput.Close()
    $out = $proc.StandardOutput.ReadToEnd()
    $proc.WaitForExit(20000) | Out-Null
    foreach ($line in ($out -split "`n")) {
        if ($line -match '^password=(.*)$') { return $matches[1].Trim() }
    }
    throw 'No GitHub token found. Set GH_TOKEN or sign in with Git Credential Manager.'
}

$token = Get-GitHubToken
$headers = @{
    Authorization          = "token $token"
    Accept                 = 'application/vnd.github+json'
    'X-GitHub-Api-Version' = '2022-11-28'
    'User-Agent'           = 'arduino-ride-release'
}
$api = "https://api.github.com/repos/$Repo"
$notes = [string](Get-Content $NotesFile -Raw -Encoding UTF8)

# ---- Create or find the release by tag -------------------------------------------
$release = $null
try {
    $release = Invoke-RestMethod -Uri "$api/releases/tags/$Tag" -Headers $headers -Method Get
} catch {
    $release = $null
}
if (-not $release) {
    $payload = @{
        tag_name         = $Tag
        target_commitish = 'main'
        name             = $Title
        body             = $notes
        draft            = [bool]$Draft
        prerelease       = [bool]$Prerelease
    } | ConvertTo-Json -Depth 4
    $bytes = [Text.Encoding]::UTF8.GetBytes($payload)
    $release = Invoke-RestMethod -Uri "$api/releases" -Headers $headers -Method Post -ContentType 'application/json' -Body $bytes
    Write-Host "Created release $($release.html_url)"
} else {
    Write-Host "Updating existing release $($release.html_url)"
    $payload = @{
        name       = $Title
        body       = $notes
        draft      = [bool]$Draft
        prerelease = [bool]$Prerelease
    } | ConvertTo-Json -Depth 4
    $bytes = [Text.Encoding]::UTF8.GetBytes($payload)
    $release = Invoke-RestMethod -Uri "$api/releases/$($release.id)" -Headers $headers -Method Patch -ContentType 'application/json' -Body $bytes
}

# ---- Upload assets ---------------------------------------------------------------
$assetNames = @('ArduinoRide-Setup.exe', 'ArduinoRide-MCP.exe', 'arduino-ride-windows-x64.zip', 'arduino-ride.exe', 'SHA256SUMS.txt')
foreach ($name in $assetNames) {
    $path = Join-Path $dist $name
    if (-not (Test-Path $path)) { throw "Missing release asset: $path" }
    $existing = @($release.assets | Where-Object { $_.name -eq $name })
    foreach ($asset in $existing) {
        Invoke-RestMethod -Uri "$api/releases/assets/$($asset.id)" -Headers $headers -Method Delete | Out-Null
        Write-Host "Removed previous asset $name"
    }
    $sizeMb = [math]::Round((Get-Item $path).Length / 1MB, 2)
    Write-Host "Uploading $name ($sizeMb MB)..."
    $uploadUrl = "https://uploads.github.com/repos/$Repo/releases/$($release.id)/assets?name=$name"
    $uploaded = Invoke-RestMethod -Uri $uploadUrl -Headers $headers -Method Post -ContentType 'application/octet-stream' -InFile $path -TimeoutSec 900
    Write-Host "  -> $($uploaded.browser_download_url) ($($uploaded.size) bytes)"
}

$final = Invoke-RestMethod -Uri "$api/releases/tags/$Tag" -Headers $headers -Method Get
Write-Host ''
Write-Host "Release published: $($final.html_url)"
Write-Host "Tag: $($final.tag_name)  Assets: $(@($final.assets).Count)"
