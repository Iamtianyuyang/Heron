param(
  [string]$Scenario = "tests/e2e/agent-smoke.mjs",
  [ValidateRange(1024, 65535)] [int]$CdpPort = 9224,
  [ValidateRange(1024, 65535)] [int]$VitePort = 1477,
  [string]$Config = "tests/e2e/tauri.audit.conf.json",
  [string]$FaultMode = $env:HERON_E2E_CLOSE_FAULT,
  [switch]$KeepApp
)

$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
Set-Location $Root

function Test-PortInUse([int]$Port) {
  return [bool](Get-NetTCPConnection -State Listen -LocalPort $Port -ErrorAction SilentlyContinue)
}

function Resolve-Python {
  if ($env:HERON_E2E_PYTHON) { return $env:HERON_E2E_PYTHON }
  $candidates = @()
  $uv = Get-Command uv -ErrorAction SilentlyContinue
  if ($uv) {
    $found = & $uv.Source python find 2>$null
    if ($LASTEXITCODE -eq 0 -and $found) { $candidates += "$found".Trim() }
  }
  foreach ($name in @("python3", "python")) {
    $command = Get-Command $name -ErrorAction SilentlyContinue
    if ($command -and $command.Source) { $candidates += $command.Source }
  }
  foreach ($candidate in $candidates) {
    if (-not (Test-Path $candidate)) { continue }
    if ($candidate -like "*\WindowsApps\*") { continue }
    $probe = & $candidate -c "print(1)" 2>$null
    if ($LASTEXITCODE -eq 0 -and "$probe".Trim() -eq "1") { return $candidate }
  }
  throw "No usable Python interpreter found for the close-active-run scenario. Set HERON_E2E_PYTHON."
}

function Test-ProcessDescendsFrom([int]$ChildId, [int]$AncestorId) {
  $current = $ChildId
  for ($i = 0; $i -lt 12 -and $current -gt 0; $i++) {
    if ($current -eq $AncestorId) { return $true }
    $parent = (Get-CimInstance Win32_Process -Filter "ProcessId = $current" -ErrorAction SilentlyContinue).ParentProcessId
    if (-not $parent) { return $false }
    $current = [int]$parent
  }
  return $false
}

if (Test-PortInUse $CdpPort) { throw "CDP port $CdpPort is already in use." }
if (Test-PortInUse $VitePort) { throw "Vite port $VitePort is already in use." }

# $env: values survive an interactive &/dot-source call; clear a previous
# scenario's selectors so its fixture cannot seed this run.
Remove-Item Env:HERON_SEED_SCENARIO, Env:HERON_SEED_EXTERNAL_LINK, Env:HERON_SEED_UI_V2, Env:HERON_ISSUE14_PROJECT, Env:HERON_ISSUE14_BASE -ErrorAction SilentlyContinue

if ($Scenario -like "*external-link*") { $env:HERON_SEED_EXTERNAL_LINK = "1" }
if ($Scenario -like "*ui-v2-shots*") { $env:HERON_SEED_UI_V2 = "1" }
if ($Scenario -like "*issue14-formula-identity*") { $env:HERON_SEED_SCENARIO = "issue14" }
if ($Scenario -like "*close-active-run*") {
  $env:HERON_SEED_SCENARIO = "close-active-run"
  $env:HERON_PYTHON = Resolve-Python
}
if ($Scenario -like "*close-cleanup-timeout*") {
  $env:HERON_SEED_SCENARIO = "close-active-run"
  $env:HERON_PYTHON = Resolve-Python
}
if ($Scenario -like "*reference-contract*") {
  $env:HERON_SEED_SCENARIO = "reference-contract"
}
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
if ($Scenario -like "*close-*" -or $Scenario -like "*agent-exit*") { $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS += " --force-renderer-accessibility" }
$env:CDP_URL = "http://127.0.0.1:$CdpPort"
$env:HERON_E2E_SHOTS = $Shots
if ($Scenario -like "*issue8-acp-apply*") {
  $env:HERON_E2E_ALLOW_CONSOLE_ERRORS = "no diff result available"
  $env:HERON_E2E_ALLOWED_COUNT = "2"
}
if ($Scenario -like "*issue14-formula-identity*") {
  $env:HERON_ISSUE14_PROJECT = Join-Path $LogDir "project"
  $env:HERON_ISSUE14_BASE = Join-Path $LogDir "links-base.yaml"
}
if ($Scenario -like "*agent-*") {
  # Agent E2E fixtures spawn a tool descendant only when these are set; keep
  # the files inside this run's isolated output directory.
  $env:FAKE_ACP_DESCENDANT_PID_FILE = Join-Path $LogDir "agent-descendant.pid"
  $env:FAKE_ACP_DESCENDANT_HEARTBEAT_FILE = Join-Path $LogDir "agent-descendant-heartbeat.txt"
}
# Get-Command prefers the npm .ps1 shim, which CreateProcess cannot launch.
# Pass the .exe/.cmd variant so the app gets a spawnable program.
$OpenCode = Get-Command opencode -All -ErrorAction SilentlyContinue |
  Where-Object { $_.Source -match '\.(exe|cmd)$' } |
  Select-Object -First 1 -ExpandProperty Source
if ($OpenCode) { $env:HERON_E2E_OPENCODE = $OpenCode }
if ($Scenario -like "*close-*" -or $Scenario -like "*agent-exit*") { $env:__COMPAT_LAYER = "DPIUNAWARE" }

if ($FaultMode) {
  $env:HERON_E2E_CLOSE_FAULT = $FaultMode
} else {
  Remove-Item Env:HERON_E2E_CLOSE_FAULT -ErrorAction SilentlyContinue
}

Write-Host "Starting Heron (isolated identifier dev.heron.desktop.e2e, data $($env:HERON_DATA_DIR))..."
$Command = "npm run tauri dev -- --no-watch --config $Config"
if ($FaultMode) { $Command += " --features e2e-faults" }
$LaunchedAt = Get-Date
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

  if ($Scenario -like "*close-*" -or $Scenario -like "*agent-exit*" -or $Scenario -like "*ui-v2-shots*") {
    $App = Get-Process heron-desktop -ErrorAction SilentlyContinue |
      Where-Object { Test-ProcessDescendsFrom $_.Id $Process.Id } |
      Select-Object -First 1
    if (-not $App) {
      # Fall back only to a binary launched from this worktree after this run
      # started; a bare StartTime match could pick an unrelated checkout.
      $App = Get-Process heron-desktop -ErrorAction SilentlyContinue |
        Where-Object {
          $_.StartTime -ge $LaunchedAt -and
          $_.Path -and
          $_.Path.StartsWith($Root, [StringComparison]::OrdinalIgnoreCase)
        } |
        Select-Object -First 1
    }
    if (-not $App) { throw "Cannot find the heron-desktop process for the close scenario." }
    $env:HERON_E2E_APP_PID = "$($App.Id)"
    $env:HERON_WINDOW_PID = "$($App.Id)"
    $env:HERON_RESIZE_SCRIPT = Join-Path $PSScriptRoot "resize-window.ps1"
    Write-Host "Heron app PID $($App.Id) for the close scenario (native resize)."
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
