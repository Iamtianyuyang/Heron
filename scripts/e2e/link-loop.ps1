param(
  [string]$ProjectSource = '',
  [switch]$FailAssert,
  [int]$ReadySeconds = 40,
  [string]$Binary = ''
)

# Windows desktop acceptance for the actual bundled FlashAttention paper and
# implementation. Requires PowerShell 5+, python3.12 and a built heron-gpui.
# -FailAssert deliberately expects two links to test failure reporting.
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'win-input.ps1')
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if (-not $ProjectSource) { $ProjectSource = Join-Path $root 'examples\flash-attention' }
if (-not $Binary) { $Binary = Join-Path $root 'target\debug\heron-gpui.exe' }
$exe = (Resolve-Path -LiteralPath $Binary).Path
$paper = 'papers/flash-attention.pdf'
$codeFile = 'code/flash_attn/flash_blocksparse_attention.py'
$run = Join-Path $root ("tmp\e2e\link-loop-" + (Get-Date -Format yyyyMMdd-HHmmss) + "-$PID")
$project = Join-Path $run 'project'
$data = Join-Path $run 'data'
$db = Join-Path $data 'heron.db'
$steps = @()
$states = [ordered]@{}
$appProc = $null
$hwnd = [IntPtr]::Zero

# Start without an imported registry. Copy only the files exercised here.
New-Item -ItemType Directory -Path $data, "$project\theory", "$project\papers", "$project\code\flash_attn" | Out-Null
foreach ($file in @('project.yaml', $paper, $codeFile)) {
  Copy-Item -LiteralPath (Join-Path $ProjectSource $file) -Destination (Join-Path $project $file)
}
function Get-SourceHash([string]$Base, [string]$File) {
  return (Get-FileHash -LiteralPath (Join-Path $Base $File) -Algorithm SHA256).Hash.ToLower()
}
$pdfHash = Get-SourceHash $ProjectSource $paper
$codeHash = Get-SourceHash $ProjectSource $codeFile

function Add-Result($Name, $Ok, $Detail) {
  $script:steps += [ordered]@{ step = $Name; ok = [bool]$Ok; detail = "$Detail" }
  $mark = if ($Ok) { 'PASS' } else { 'FAIL' }
  Write-Host "  [$mark] $Name - $Detail"
}

function Start-HeronTest {
  $script:hwnd = [IntPtr]::Zero
  $script:appProc = Start-Process -FilePath $exe -ArgumentList ('"' + $project + '"') -WindowStyle Hidden -PassThru
  $deadline = (Get-Date).AddSeconds($ReadySeconds)
  do {
    if ($appProc.HasExited) { throw "Startup failed with code $($appProc.ExitCode)" }
    $script:hwnd = [HeronTest.Window]::Find($appProc.Id)
    if ($hwnd -ne [IntPtr]::Zero -and (Test-Path -LiteralPath $db)) {
      Set-HeronClientSize $deadline -AtEdge
      Start-Sleep -Milliseconds 1400
      return
    }
    Start-Sleep -Milliseconds 250
  } while ((Get-Date) -lt $deadline)
  throw "No GPUI window and database after $ReadySeconds seconds"
}

function Close-HeronTest {
  if (-not $appProc) { return }
  if (-not $appProc.HasExited) {
    if ($hwnd -eq [IntPtr]::Zero) { $script:hwnd = [HeronTest.Window]::Find($appProc.Id) }
    Send-HeronMessage 0x10 0 0 0
    if (-not $appProc.WaitForExit(12000)) { throw "Window $($appProc.Id) did not close" }
  }
  $exitCode = $appProc.ExitCode
  $script:appProc = $null
  Add-Result 'closed-cleanly' ($exitCode -eq 0) "process exit $exitCode"
}

function Get-RegistryState([string]$Name) {
  Save-HeronFrame $Name
  $query = @"
import json, pathlib, sqlite3, sys
db = sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri() + '?mode=ro', uri=True)
db.row_factory = sqlite3.Row
db.execute('BEGIN')
def query(sql):
    return [dict(row) for row in db.execute(sql)]
v = query('SELECT registry_revision, frame_ports, port_bindings FROM workspace_projects')[0]
v['paper'] = query('SELECT id, theory_path, area_page, area_left, area_top, area_right, area_bottom FROM workspace_regions')
v['source'] = query('SELECT id, code_path, start_line, end_line, hash FROM workspace_code_blocks')
v['bindings'] = query('SELECT id, region_id, code_path, code_start, code_end, code_hash FROM workspace_links')
v['regions'], v['links'] = len(v['paper']), len(v['bindings'])
print(json.dumps(v))
"@
  $json = & python3.12 -c $query $db
  if ($LASTEXITCODE -ne 0) { throw "Cannot read SQLite at $Name" }
  $value = $json | ConvertFrom-Json
  $script:states[$Name] = $value
  return $value
}

function Test-EqualRows($Before, $After) {
  return (ConvertTo-Json -InputObject $Before -Compress) -ceq (ConvertTo-Json -InputObject $After -Compress)
}

function Test-Restored($Name, $Original, $ExpectedLinks) {
  $now = Get-RegistryState $Name
  $same = (Test-EqualRows $now.paper $Original.paper) -and (Test-EqualRows $now.source $Original.source) -and
    ($now.frame_ports -eq $Original.frame_ports) -and ($now.port_bindings -eq $Original.port_bindings)
  $match = $now.links -eq $ExpectedLinks -and ($ExpectedLinks -eq 0 -or (Test-EqualRows $now.bindings $Original.bindings))
  Add-Result $Name ($same -and $match) "same blocks and ports=$same links=$($now.links) revision=$($now.registry_revision)"
}

Write-Host "Run folder $run"
$oldDpi = [HeronTest.Window]::SetThreadDpiAwarenessContext([IntPtr](-4))
$oldProfile = $env:HERON_DATA_DIR
$oldIndex = $env:HERON_CODE_MEMORY_CACHE_DIR
$oldRuntime = $env:CBM_RUNTIME_DIR
try {
  $env:HERON_DATA_DIR = $data
  $env:HERON_CODE_MEMORY_CACHE_DIR = Join-Path $run 'index'
  $env:CBM_RUNTIME_DIR = $env:HERON_CODE_MEMORY_CACHE_DIR
  Start-HeronTest
  $base = Get-RegistryState 'baseline'
  Add-Result 'empty-registry' ($base.regions -eq 0 -and $base.links -eq 0 -and $base.source.Count -eq 0) "scale=$scale"

  # Expand code/flash_attn and open the file alongside the PDF.
  Invoke-HeronPointer 22 184
  Invoke-HeronPointer 23 216
  Invoke-HeronPointer 85 248
  Start-Sleep -Milliseconds 700
  Save-HeronFrame 'pair'
  # Box the abstract's block-sparse extension. Keep the block, select the
  # FlashBlocksparseAttention declaration and docstring, then drag the ports.
  Invoke-HeronPointer 366 632 931 662
  Save-HeronFrame 'passage'
  Invoke-HeronPointer 555 691
  Invoke-HeronPointer 1136 382 1270 563
  Save-HeronFrame 'selection'
  Invoke-HeronPointer 1320 600
  $blocks = Get-RegistryState 'blocks'
  $p = $blocks.paper[0]
  $s = $blocks.source[0]
  $passage = $blocks.regions -eq 1 -and $p.theory_path -eq $paper -and $p.area_page -eq 1 -and
    [Math]::Abs($p.area_left - 154601) -lt 5000 -and [Math]::Abs($p.area_right - 847853) -lt 5000 -and
    [Math]::Abs($p.area_top - 508057) -lt 5000 -and [Math]::Abs($p.area_bottom - 536493) -lt 5000
  $source = $blocks.source.Count -eq 1 -and $s.code_path -eq $codeFile -and $s.start_line -eq 15 -and $s.end_line -eq 24
  Add-Result 'unlinked-blocks' ($passage -and $source -and $blocks.links -eq 0) "passage=$passage source=$source"
  Invoke-HeronPointer 931 647 1084 376
  Invoke-HeronPointer 69 68
  $created = Get-RegistryState 'afterLink'
  $want = if ($FailAssert) { 2 } else { 1 }
  $link = $created.bindings[0]
  $exact = $link.region_id -eq $p.id -and $link.code_path -eq $codeFile -and
    $link.code_start -eq 15 -and $link.code_end -eq 24 -and $link.code_hash -eq $s.hash -and
    (Test-EqualRows $blocks.paper $created.paper) -and (Test-EqualRows $blocks.source $created.source)
  Add-Result 'link-created' ($created.links -eq $want -and $exact) "expected $want actual $($created.links) exact=$exact"
  Close-HeronTest

  Start-HeronTest
  Test-Restored 'reopened' $created 1
  Invoke-HeronPointer 1895 67
  Invoke-HeronPointer 1707 116
  Test-Restored 'undone' $created 0
  Close-HeronTest

  Start-HeronTest
  Test-Restored 'reopenedAfterUndo' $created 0
  Invoke-HeronPointer 1895 67
  Invoke-HeronPointer 1707 146
  Test-Restored 'redone' $created 1
  Close-HeronTest

  Start-HeronTest
  Test-Restored 'reopenedAfterRedo' $created 1
  Close-HeronTest
  foreach ($folder in @($project, $ProjectSource)) {
    $unchanged = (Get-SourceHash $folder $paper) -eq $pdfHash -and (Get-SourceHash $folder $codeFile) -eq $codeHash
    Add-Result 'user-files-untouched' $unchanged $folder
  }
} catch {
  Add-Result 'execution' $false $_.Exception.Message
  if ($appProc -and $hwnd -ne [IntPtr]::Zero -and -not $appProc.HasExited) {
    try { Save-HeronFrame 'failure' } catch { Add-Result 'capture' $false $_.Exception.Message }
  }
} finally {
  try { Close-HeronTest } catch { Add-Result 'close' $false $_.Exception.Message }
  $env:HERON_DATA_DIR = $oldProfile
  $env:HERON_CODE_MEMORY_CACHE_DIR = $oldIndex
  $env:CBM_RUNTIME_DIR = $oldRuntime
  if ($oldDpi -ne [IntPtr]::Zero) { [void][HeronTest.Window]::SetThreadDpiAwarenessContext($oldDpi) }
}
$failed = @($steps | Where-Object { -not $_.ok })
$report = [ordered]@{
  run = $run
  binary = $exe
  project = $project
  data = $data
  counts = $states
  hashes = [ordered]@{ pdf = $pdfHash; code = $codeHash; binary = (Get-FileHash -LiteralPath $exe).Hash.ToLower() }
  failAssertMode = [bool]$FailAssert
  passed = ($failed.Count -eq 0)
  steps = $steps
}
$reportPath = Join-Path $run 'report.json'
[IO.File]::WriteAllText($reportPath, ($report | ConvertTo-Json -Depth 7), [Text.UTF8Encoding]::new($false))
Write-Host "Report $reportPath"
if ($report.passed) { Write-Host 'RESULT PASS'; exit 0 }
Write-Host "RESULT FAIL ($($failed.Count) steps)"
exit 1
