param(
  [string]$ProjectSource = '',
  [switch]$FailAssert,   # deliberately wrong expectation: proves this harness can go red
  [int]$ReadySeconds = 40
)

# L2 acceptance loop for the paper <-> code link, driven through the real window
# with synthetic mouse and keyboard input, asserting against SQLite.
#
# What it proves: a user can open a project, open the paper beside the source,
# draw a box on the paper, attach it to a code range, and still see the link
# after closing and reopening the app - without any user file being modified.
#
# Requirements: Windows, PowerShell 5+, `orca` on PATH, python3.12, and a
# debug build of the desktop binary (cargo build -p heron-gpui).

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if (-not $ProjectSource) { $ProjectSource = Join-Path $root 'examples\flash-attention' }
$exe = Join-Path $root 'target\debug\heron-gpui.exe'
$inputScript = Join-Path $PSScriptRoot 'win-input.ps1'
$paper = 'papers/flash-attention.pdf'
$codeFile = 'code/flash_attn/flash_blocksparse_attention.py'

if (-not (Test-Path $exe)) { throw "missing $exe - run: cargo build -p heron-gpui" }
if (-not (Test-Path $ProjectSource)) { throw "missing project source $ProjectSource" }

$ts = Get-Date -Format 'yyyyMMdd-HHmmss'
$run = Join-Path $root "tmp\e2e\link-loop-$ts"
$project = Join-Path $run 'project'
$data = Join-Path $run 'data'
New-Item -ItemType Directory -Force -Path $data | Out-Null
Copy-Item $ProjectSource $project -Recurse
$db = Join-Path $data 'heron.db'

$steps = @()
function Step($name, $ok, $detail) {
  $script:steps += [ordered]@{ step = $name; ok = [bool]$ok; detail = "$detail" }
  $mark = if ($ok) { 'PASS' } else { 'FAIL' }
  Write-Host ("  [{0}] {1} - {2}" -f $mark, $name, $detail)
}

function Stop-App {
  Get-Process heron-gpui -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 600
}

function Shot([string]$name) {
  # Evidence + diagnostics: every step leaves a screenshot in the run folder.
  if (-not (Get-Process heron-gpui -ErrorAction SilentlyContinue)) {
    Write-Host "    (app not running, no screenshot for $name)"
    return
  }
  $json = & orca computer get-app-state --app heron-gpui --json 2>$null | Out-String
  if (-not $json) { return }
  $json | python3.12 -c "import sys,json,shutil;d=json.load(sys.stdin);shutil.copy(d['result']['screenshot']['path'], sys.argv[1])" (Join-Path $run "$name.png") 2>$null
}

function Start-App {
  $env:HERON_DATA_DIR = $data
  $script:appProc = Start-Process -FilePath $exe -ArgumentList $project -PassThru
  $deadline = (Get-Date).AddSeconds($ReadySeconds)
  while ((Get-Date) -lt $deadline) {
    $rect = Get-WindowRect
    if ($rect) { $script:rect = $rect; Start-Sleep -Milliseconds 1500; return $rect }
    Start-Sleep -Milliseconds 500
  }
  throw "window did not appear within $ReadySeconds s"
}

function Get-WindowRect {
  # orca answers with an error object while the app is still starting, so treat
  # "no snapshot yet" as a retry rather than a failure.
  $json = & orca computer get-app-state --app heron-gpui --json 2>$null | Out-String
  if (-not $json -or $json -notmatch '"snapshot"') { return $null }
  $line = $json | python3.12 -c "import sys,json;d=json.load(sys.stdin);s=d.get('result',{}).get('snapshot') or {};w=s.get('window') or {};print(w.get('x'),w.get('y'),w.get('width'),w.get('height'))" 2>$null
  if (-not $line) { return $null }
  $p = ($line.Trim() -split '\s+')
  if ($p.Count -ne 4 -or $p -contains '' -or $p -contains 'None') { return $null }
  return @{ x = [int]$p[0]; y = [int]$p[1]; w = [int]$p[2]; h = [int]$p[3] }
}

function Rel([double]$rx, [double]$ry) {
  $r = $script:rect
  return @([int]($r.x + $r.w * $rx), [int]($r.y + $r.h * $ry))
}

function Click-Rel([double]$rx, [double]$ry) {
  $p = Rel $rx $ry
  & powershell -NoProfile -ExecutionPolicy Bypass -File $inputScript -Mode click -X1 $p[0] -Y1 $p[1] | Out-Null
  Start-Sleep -Milliseconds 700
}

function Drag-Rel([double]$x1, [double]$y1, [double]$x2, [double]$y2) {
  $a = Rel $x1 $y1; $b = Rel $x2 $y2
  & powershell -NoProfile -ExecutionPolicy Bypass -File $inputScript -Mode drag -X1 $a[0] -Y1 $a[1] -X2 $b[0] -Y2 $b[1] | Out-Null
  Start-Sleep -Milliseconds 900
}

function Key($k) { & orca computer press-key --app heron-gpui --key $k --no-screenshot --json | Out-Null; Start-Sleep -Milliseconds 700 }

function Counts {
  if (-not (Test-Path $db)) { return $null }
  $line = python3.12 -c "import sqlite3,sys;c=sqlite3.connect(sys.argv[1]);print(c.execute('select count(*) from workspace_regions').fetchone()[0],c.execute('select count(*) from workspace_links').fetchone()[0])" $db
  $p = $line.Trim() -split '\s+'
  return @{ regions = [int]$p[0]; links = [int]$p[1] }
}

function Hash($path) { (Get-FileHash -Algorithm SHA256 -Path $path).Hash.ToLower() }

# Ratios measured once on a 2182x1406 window and kept relative so the harness
# survives window moves and minor size changes.
$R = @{
  sideBySide = @(0.8857, 0.0555)
  paperFrom  = @(0.2813, 0.5820); paperTo = @(0.5623, 0.6302)
  linkCode   = @(0.3992, 0.6608)
  codeFrom   = @(0.7200, 0.6750); codeTo = @(0.9670, 0.7212)
  close      = @(0.9812, 0.0135)
}

Write-Host "== link-loop: real window + synthetic input + SQLite assertions =="
Write-Host "run: $run"

Stop-App
$rect = Start-App
Step 'launch' $true "window $($rect.w)x$($rect.h) at $($rect.x),$($rect.y)"

# orca cannot deliver a shortcut to a window that is not frontmost, so focus it first.
& powershell -NoProfile -ExecutionPolicy Bypass -File $inputScript -Mode focus | Out-Null
Start-Sleep -Milliseconds 400
& orca computer hotkey --app heron-gpui --key CmdOrCtrl+P --no-screenshot --json | Out-Null
Start-Sleep -Milliseconds 1200
Shot '02a-palette'
& orca computer type-text --app heron-gpui --text 'flash-attention.pdf' --no-screenshot --json | Out-Null
Shot '02b-typed'
Start-Sleep -Milliseconds 900
Key 'Return'
Start-Sleep -Seconds 3
Step 'open-paper' $true $paper
Shot '02-paper'

Click-Rel $R.sideBySide[0] $R.sideBySide[1]
Start-Sleep -Seconds 2
Shot '03-sidebyside'
$base = Counts
Step 'side-by-side-and-baseline' ($null -ne $base) "baseline regions=$($base.regions) links=$($base.links)"

Drag-Rel $R.paperFrom[0] $R.paperFrom[1] $R.paperTo[0] $R.paperTo[1]
Shot '04-box'
Click-Rel $R.linkCode[0] $R.linkCode[1]
Shot '05-link-mode'
Drag-Rel $R.codeFrom[0] $R.codeFrom[1] $R.codeTo[0] $R.codeTo[1]
Start-Sleep -Seconds 1
Shot '06-linked'
$after = Counts
$wantLinks = if ($FailAssert) { $base.links + 2 } else { $base.links + 1 }
Step 'link-created' (
  ($after.regions -eq $base.regions + 1) -and ($after.links -eq $wantLinks)
) "expect regions=$($base.regions + 1) links=$wantLinks, got regions=$($after.regions) links=$($after.links)"

$pdfHash = Hash (Join-Path $project $paper)
$codeHash = Hash (Join-Path $project $codeFile)
Step 'user-files-untouched' (
  ($pdfHash -eq (Hash (Join-Path $ProjectSource $paper))) -and
  ($codeHash -eq (Hash (Join-Path $ProjectSource $codeFile)))
) "pdf=$($pdfHash.Substring(0,12)) code=$($codeHash.Substring(0,12))"

& orca computer hotkey --app heron-gpui --key Alt+F4 --no-screenshot --json | Out-Null
$closed = $false
for ($i = 0; $i -lt 20; $i++) {
  if (-not (Get-Process heron-gpui -ErrorAction SilentlyContinue)) { $closed = $true; break }
  Start-Sleep -Milliseconds 500
}
Step 'closed-cleanly' $closed 'process exited after the close button'

$rect = Start-App
Start-Sleep -Seconds 2
$reopened = Counts
Step 'persisted-after-reopen' (
  ($reopened.regions -eq $after.regions) -and ($reopened.links -eq $after.links)
) "after reopen regions=$($reopened.regions) links=$($reopened.links)"

& orca computer hotkey --app heron-gpui --key Alt+F4 --no-screenshot --json | Out-Null
Start-Sleep -Seconds 1
Stop-App

$failed = @($steps | Where-Object { -not $_.ok })
$report = [ordered]@{
  run = $run
  binary = $exe
  project = $project
  data = $data
  counts = [ordered]@{ baseline = $base; afterLink = $after; reopened = $reopened }
  hashes = [ordered]@{ pdf = $pdfHash; code = $codeHash }
  failAssertMode = [bool]$FailAssert
  passed = ($failed.Count -eq 0)
  steps = $steps
}
$reportPath = Join-Path $run 'report.json'
# Write without a BOM so json.load() accepts the file on every platform.
[System.IO.File]::WriteAllText($reportPath, ($report | ConvertTo-Json -Depth 6), (New-Object System.Text.UTF8Encoding($false)))

Write-Host ""
Write-Host "report: $reportPath"
if ($failed.Count -eq 0) { Write-Host "RESULT: PASS"; exit 0 }
Write-Host ("RESULT: FAIL ({0} step(s))" -f $failed.Count)
exit 1
