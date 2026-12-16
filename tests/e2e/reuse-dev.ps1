# Optional fast path only for frontend-only changes after a successful run
# of the stock isolated desktop harness, in this checkout and target dir.
param(
  [Parameter(Mandatory)] [ValidatePattern('^e2e-[a-zA-Z0-9_-]+$')] [string]$FromRun
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
Set-Location -LiteralPath $root
if (-not $env:CARGO_TARGET_DIR -or $env:HERON_E2E_ISOLATED -ne '1') { throw 'Use run-desktop.ps1 with an explicit development target.' }
$runs = (Resolve-Path -LiteralPath 'tmp/dev').Path
$sourceRun = Join-Path $runs $FromRun
$log = Get-Item -LiteralPath (Join-Path $sourceRun 'e2e-app.err.log')
$binary = Get-Item -LiteralPath (Join-Path $env:CARGO_TARGET_DIR 'debug/heron-desktop.exe')
$depinfo = Join-Path $binary.DirectoryName 'heron-desktop.d'
foreach ($f in @($sourceRun, $log.FullName, $binary.FullName, $depinfo)) {
  if ((Get-Item -LiteralPath $f).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Expected local development files.' }
}
if ($binary.LastWriteTime -lt $log.CreationTime -or $binary.LastWriteTime -gt $log.LastWriteTime) {
  throw 'The debug build has changed or was not produced by this run.'
}
$report = (Get-Content -LiteralPath $log.FullName -Raw).Replace('/', '\') -replace '\x1b\[[0-9;]*m',''
if (-not $report.Contains('Running DevCommand') -or -not $report.Contains('Running ' + [char]96 + $binary.FullName + [char]96)) {
  throw 'Only previous Tauri development runs are supported.'
}
$deps = (Get-Content -LiteralPath $depinfo -Raw).Replace('\ ',' ').Replace('/','\')
if (-not $deps.Contains((Join-Path $root 'src-tauri\src\main.rs'))) { throw 'The previous build is from another workspace.' }
foreach ($path in @('Cargo.lock','Cargo.toml','src-tauri/src','src-tauri/build.rs','src-tauri/Cargo.toml','src-tauri/tauri.conf.json','crates','services/heron-network','tests/e2e/tauri.audit.conf.json')) {
  if (Get-ChildItem -LiteralPath $path -Recurse -File | Where-Object LastWriteTime -gt $binary.LastWriteTime | Select-Object -First 1) {
    throw "Native inputs changed under $path. Run the normal development build."
  }
}
$signature = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($binary.FullName))
if (-not $signature.Contains('dev.heron.desktop.audit') -or -not $signature.Contains('http://localhost:1477')) {
  throw 'The binary does not contain the isolated development identifier and URL.'
}
$signature = $null
$hash = (Get-FileHash -LiteralPath $binary.FullName).Hash
Write-Output "Reusing Tauri development build $hash from $FromRun."
$server = Start-Process -FilePath 'cmd.exe' -ArgumentList @('/c','npm run dev --workspace frontend -- --port 1477 --strictPort') `
  -WindowStyle Hidden -PassThru -WorkingDirectory $root
try {
  $ready = $false
  for ($attempt=0; $attempt -lt 120; $attempt++) {
    if ($server.HasExited) { throw 'Vite exited before startup.' }
    try {
      $null = Invoke-WebRequest -Uri 'http://localhost:1477' -TimeoutSec 2 -UseBasicParsing
      $ready = $true
      break
    } catch { Start-Sleep -Milliseconds 300 }
  }
  if (-not $ready -or $server.HasExited -or $hash -ne (Get-FileHash -LiteralPath $binary.FullName).Hash) { throw 'Development server or build changed.' }
  $app = Start-Process -FilePath $binary.FullName -WorkingDirectory (Join-Path $root 'src-tauri') -WindowStyle Hidden -PassThru -Wait
  exit $app.ExitCode
} finally {
  if (-not $server.HasExited) { & taskkill.exe /PID $server.Id /T /F | Out-Null }
}

