param(
  [string]$Scenario = "tests/e2e/agent-smoke.mjs",
  [ValidateRange(1024, 65535)] [int]$CdpPort = 9224,
  [ValidateRange(1024, 65535)] [int]$VitePort = 1477,
  [string]$Config = "tests/e2e/tauri.audit.conf.json",
  [string]$FaultMode = $env:HERON_E2E_CLOSE_FAULT,
  [ValidatePattern('^e2e-[a-zA-Z0-9_-]+$')] [string]$ReuseDevBuildFrom,
  [ValidatePattern('^e2e-[a-zA-Z0-9_-]+$')] [string]$ResumeFixture,
  [switch]$SmallCache,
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

if ($ReuseDevBuildFrom -and ($Config -ne "tests/e2e/tauri.audit.conf.json" -or $VitePort -ne 1477 -or $FaultMode -or $KeepApp)) {
  throw "Only the default isolated development build can be reused."
}
if (Test-PortInUse $CdpPort) { throw "CDP port $CdpPort is already in use." }
if (Test-PortInUse $VitePort) { throw "Vite port $VitePort is already in use." }

# $env: values survive an interactive &/dot-source call; clear a previous
# scenario's selectors so its fixture cannot seed this run.
Remove-Item Env:HERON_SEED_SCENARIO, Env:HERON_SEED_EXTERNAL_LINK, Env:HERON_SEED_UI_V2, Env:HERON_ISSUE14_PROJECT, Env:HERON_ISSUE14_BASE -ErrorAction SilentlyContinue

if ($Scenario -like "*external-link*") { $env:HERON_SEED_EXTERNAL_LINK = "1" }
if ($Scenario -like "*ui-v2-shots*") { $env:HERON_SEED_UI_V2 = "1" }
if ($Scenario -like "*issue14-formula-identity*") { $env:HERON_SEED_SCENARIO = "issue14" }
if ((Split-Path -Leaf $Scenario) -eq "issue4-connectors.mjs") { $env:HERON_SEED_SCENARIO = "desk-connectors" }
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
if ($Scenario -like "*source-tree-scale*") {
  $env:HERON_SEED_SCENARIO = "source-tree-scale"
  if (-not $env:HERON_E2E_LARGE_REPO) {
    throw "source-tree-scale needs HERON_E2E_LARGE_REPO pointing at a real repository checkout."
  }
}
if ($Scenario -like "*code-memory*") {
  $env:HERON_SEED_SCENARIO = "code-memory"
}
if ($Scenario -like "*editor-files*") {
  $env:HERON_SEED_SCENARIO = "editor-files"
}
if ($Scenario -like "*sidebar-layout*") {
  $env:HERON_SEED_SCENARIO = "sidebar-layout"
}
if ($Scenario -like "*flash-attention*") {
  $env:HERON_SEED_SCENARIO = "flash-attention"
}
if ((Split-Path -Leaf $Scenario) -in @("issue4-reading-visual.mjs", "issue4-scrollbar.mjs")) {
  $env:HERON_SEED_SCENARIO = "reading-layout"
}
$ResultDir = $null
if ($ResumeFixture) {
  $actualScenario = (Resolve-Path -LiteralPath $Scenario).Path
  $crossDay = $actualScenario -eq (Resolve-Path -LiteralPath 'tests/e2e/research-next-day.mjs').Path
  $restart = $actualScenario -eq (Resolve-Path -LiteralPath 'tests/e2e/research-restart.mjs').Path
  if ((!$crossDay -and !$restart) -or $FaultMode -or $KeepApp -or $SmallCache -or
    $Config -ne 'tests/e2e/tauri.audit.conf.json') { throw 'Only the restart and next-day checks may reuse a saved profile.' }
  $LogDir = Join-Path $Root 'tmp/dev' $ResumeFixture
  foreach ($where in @((Join-Path $Root 'tmp'), (Join-Path $Root 'tmp/dev'), $LogDir)) {
    if ((Get-Item -LiteralPath $where).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Expected a local test fixture.' }
  }
  if (Get-ChildItem -LiteralPath $LogDir -Recurse -Force -Attributes ReparsePoint | Select-Object -First 1) {
    throw 'Cannot reuse a fixture with reparse points.'
  }
  $receipt = Get-Item -LiteralPath (Join-Path $LogDir 'e2e-shots/startup-pinned.png')
  if ($crossDay -and $receipt.LastWriteTime.Date -ge (Get-Date).Date) { throw 'Reopen this fixture on a later local date.' }
  if ($restart) {
    $record = Get-Content -LiteralPath (Join-Path $LogDir 'e2e-shots/restart.json') -Raw | ConvertFrom-Json
    if ($record.profile -ne $ResumeFixture -or $record.scenario -ne 'research-resume' -or
        $record.mode -ne 'pinned' -or $record.version -ne 1) { throw 'Missing isolated restart receipt.' }
  }
  foreach ($needed in @('data/heron.db','project/theory/links.yaml','project/papers/ddpm.pdf','webview/EBWebView/Default/IndexedDB')) {
    if (-not (Test-Path -LiteralPath (Join-Path $LogDir $needed))) { throw "Missing fixture input $needed" }
  }
  $settings = Get-Content -LiteralPath (Join-Path $LogDir 'data/config.json') -Raw | ConvertFrom-Json
  if (@($settings.recent_projects).Count -ne 1 -or $settings.recent_projects[0].root -ne (Join-Path $LogDir 'project')) {
    throw 'Unexpected recent project in the saved test profile.'
  }
  # A discarded WebView can keep LevelDB locked after the desktop and its
  # listening ports have exited. Wait only for this validated test profile.
  $webviewDir = Join-Path $LogDir 'webview/EBWebView'
  $profileFlag = '(?:^|\s)--user-data-dir="?'+[regex]::Escape($webviewDir)+'"?(?:\s|$)'
  $owners = Get-CimInstance Win32_Process -Filter "Name = 'msedgewebview2.exe'" |
    Where-Object { $_.CommandLine -match $profileFlag -and $_.CommandLine -notmatch '(?:^|\s)--type=' }
  foreach ($owner in $owners) {
    $browser = Get-Process -Id $owner.ProcessId -ErrorAction SilentlyContinue
    if (!$browser -or $browser.ProcessName -ne 'msedgewebview2') { continue }
    Write-Host "Waiting for WebView2 to release the isolated profile $ResumeFixture."
    if (!$browser.WaitForExit(120000)) { throw 'The saved test profile is still open. No second instance was started.' }
  }
  $ResultDir = Join-Path $LogDir ('reopen-' + [guid]::NewGuid().ToString('N'))
  New-Item -ItemType Directory -Path $ResultDir | Out-Null
} else {
  $LogDir = node tests/e2e/seed.mjs
  if ($LASTEXITCODE -ne 0 -or -not $LogDir) { throw "Seeding failed." }
  $ResultDir = $LogDir
}
# E2E profiles contain a full WebView2 cache and data directory (~30 MB+ per
# run). Keep the latest few for debugging and prune older ignored runs so the
# project's tmp/dev folder cannot grow to hundreds of fixtures again.
try {
  $devRoot = Join-Path (Split-Path -Parent (Split-Path -Parent $PSScriptRoot)) "tmp\dev"
  $current = $LogDir
  Get-ChildItem -LiteralPath $devRoot -Directory -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -like "e2e-*" -and $_.FullName -ne $current -and $_.LastWriteTime -lt (Get-Date).AddHours(-6) } |
    Sort-Object LastWriteTime -Descending |
    Select-Object -Skip 5 |
    ForEach-Object { Remove-Item -LiteralPath $_.FullName -Recurse -Force -ErrorAction SilentlyContinue }
} catch { }
if ($env:HERON_SEED_SCENARIO -eq "reading-layout") {
  $env:HERON_DISCLOSURE_PROJECT = Join-Path $LogDir "project"
}
$Stdout = Join-Path $ResultDir "e2e-app.log"
$Stderr = Join-Path $ResultDir "e2e-app.err.log"
$Shots = Join-Path $ResultDir "e2e-shots"
New-Item -ItemType Directory -Force -Path $Shots | Out-Null

$env:HERON_DATA_DIR = Join-Path $LogDir "data"
$env:HERON_PLUGINS_DIR = Join-Path $LogDir "data\plugins"
$env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $LogDir "webview"
$env:HERON_E2E_ISOLATED = "1"
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$CdpPort"
# Bound new HTTP caches for resource-constrained test machines. Does not change any installed profile.
if ($SmallCache) { $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS += " --disk-cache-size=1048576" }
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
$launcher = @{
  FilePath = 'cmd.exe'; ArgumentList = @('/c', $Command)
  WorkingDirectory = $Root; PassThru = $true; WindowStyle = 'Hidden'
  RedirectStandardOutput = $Stdout; RedirectStandardError = $Stderr
}
if ($ReuseDevBuildFrom) {
  $launcher.FilePath = 'pwsh.exe'
  $launcher.ArgumentList = @('-NoProfile','-File','tests/e2e/reuse-dev.ps1','-FromRun',$ReuseDevBuildFrom)
}
$Process = Start-Process @launcher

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

  $ResearchPicker = $Scenario -in @('tests/e2e/research-pickers.mjs','tests/e2e/zotero-library.mjs','tests/e2e/research-worktree.mjs','tests/e2e/research-folders.mjs')
  if ($ResearchPicker -or $Scenario -like "*close-*" -or $Scenario -like "*agent-exit*" -or $Scenario -like "*ui-v2-shots*" -or $Scenario -like "*sidebar-layout*") {
    $App = Get-Process heron-desktop -ErrorAction SilentlyContinue |
      Where-Object { Test-ProcessDescendsFrom $_.Id $Process.Id } |
      Select-Object -First 1
    if (-not $App -and -not $ResearchPicker) {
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
    if (-not $App) { throw "Cannot find the isolated heron-desktop process for this scenario." }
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
    # Give the actual app a normal close when the next test reuses its
    # database. Never send a close request to another checkout or instance.
    $normalClose = $ResumeFixture -or $Scenario -eq 'tests/e2e/research-resume.mjs' -or
      ($Scenario -like "*code-memory*" -and $env:HERON_E2E_NORMAL_CLOSE -eq "1")
    if (!$KeepApp -and $normalClose) {
      $owned = @(Get-Process -Name 'heron-desktop' -ErrorAction SilentlyContinue |
        Where-Object { $_.StartTime -ge $LaunchedAt -and (Test-ProcessDescendsFrom $_.Id $Process.Id) })
      if ($owned.Count -ne 1) { throw 'Expected exactly one isolated desktop in the launcher process tree.' }
      $window = $owned[0]
      [void]$window.Handle
      if (!$window.CloseMainWindow() -or !$window.WaitForExit(18000) -or $window.ExitCode -ne 0) {
        throw 'The isolated research desktop did not close normally.'
      }
      Write-Host 'Research desktop exited normally.'
    }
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
