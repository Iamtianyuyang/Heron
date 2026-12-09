param(
  [string]$Scenario = "tests/e2e/agent-smoke.mjs",
  [ValidateRange(1024, 65535)] [int]$CdpPort = 9224,
  [switch]$KeepApp
)

$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
Set-Location $Root

function Test-PortInUse([int]$Port) {
  return [bool](Get-NetTCPConnection -State Listen -LocalPort $Port -ErrorAction SilentlyContinue)
}

if (Test-PortInUse $CdpPort) { throw "CDP port $CdpPort is already in use." }
if (Test-PortInUse 1477) { throw "Vite port 1477 is already in use." }

if ($Scenario -like "*external-link*") { $env:HERON_SEED_EXTERNAL_LINK = "1" }
$LogDir = node tests/e2e/seed.mjs
if ($LASTEXITCODE -ne 0 -or -not $LogDir) { throw "Seeding failed." }
$Stdout = Join-Path $LogDir "e2e-app.log"
$Stderr = Join-Path $LogDir "e2e-app.err.log"
$Shots = Join-Path $LogDir "e2e-shots"
New-Item -ItemType Directory -Force -Path $Shots | Out-Null

$env:HERON_DATA_DIR = Join-Path $LogDir "data"
$env:HERON_PLUGINS_DIR = Join-Path $LogDir "data\plugins"
$env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $LogDir "webview"
$env:HERON_E2E_ISOLATED = "1"
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$CdpPort"
$env:CDP_URL = "http://127.0.0.1:$CdpPort"
$env:HERON_E2E_SHOTS = $Shots
$OpenCode = (Get-Command opencode -ErrorAction SilentlyContinue).Source
if ($OpenCode) { $env:HERON_E2E_OPENCODE = $OpenCode }

Write-Host "Starting Heron (isolated identifier dev.heron.desktop.e2e, data $($env:HERON_DATA_DIR))..."
$Command = "npm run tauri dev -- --no-watch --config tests/e2e/tauri.audit.conf.json"
$Process = Start-Process -FilePath "cmd.exe" `
  -ArgumentList @("/c", $Command) `
  -WorkingDirectory $Root `
  -PassThru `
  -WindowStyle Hidden `
  -RedirectStandardOutput $Stdout `
  -RedirectStandardError $Stderr

$Ready = $false
$Code = 1
$Deadline = (Get-Date).AddMinutes(20)
try {
  while ((Get-Date) -lt $Deadline) {
    if ($Process.HasExited) {
      $Tail = ""
      if (Test-Path $Stderr) { $Tail = (Get-Content $Stderr -Tail 60) -join "`n" }
      if (Test-Path $Stdout) { $Tail += "`n" + ((Get-Content $Stdout -Tail 60) -join "`n") }
      throw "Heron exited before CDP was ready.`n$Tail"
    }
    try {
      $null = Invoke-RestMethod "http://127.0.0.1:$CdpPort/json/version" -TimeoutSec 2
      $Ready = $true
      break
    } catch {
      Start-Sleep -Seconds 2
    }
  }
  if (-not $Ready) {
    throw "CDP did not become ready at http://127.0.0.1:$CdpPort within 20 minutes. See $Stdout and $Stderr."
  }

  Write-Host "CDP ready. Running $Scenario..."
  node tests/e2e/run.mjs $Scenario
  $Code = $LASTEXITCODE
  if ($Code -ne 0) {
    Write-Host "E2E failed with exit code $Code."
    if (Test-Path $Stderr) { Write-Host ((Get-Content $Stderr -Tail 40) -join "`n") }
    if (Test-Path $Stdout) { Write-Host ((Get-Content $Stdout -Tail 40) -join "`n") }
  } else {
    Write-Host "E2E passed. Screenshots: $Shots"
  }
} finally {
  if (-not $KeepApp -and $Process -and -not $Process.HasExited) {
    Write-Host "Stopping Heron process tree $($Process.Id)..."
    & taskkill.exe /PID $Process.Id /T /F | Out-Null
  }
  if ($KeepApp) {
    Write-Host "App left running (PID $($Process.Id)). Logs: $Stdout"
  }
}

exit $Code
