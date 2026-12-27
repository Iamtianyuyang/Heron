#Requires -Version 7.4
<#
.SYNOPSIS
Build and stage the matching Heron desktop and stdio server for Windows.
.EXAMPLE
pwsh -NoProfile -File ./scripts/package-windows.ps1 -Destination C:\builds\Heron
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateNotNullOrEmpty()]
    [string] $Destination
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows) { throw 'Build the Windows pair on Windows.' }
$directory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
function Assert-EmptyHeronDestination {
    if ((Test-Path -LiteralPath $directory) -and
        (-not (Test-Path -LiteralPath $directory -PathType Container) -or
         (Get-ChildItem -LiteralPath $directory -Force | Select-Object -First 1))) {
        throw 'Choose a new or empty destination. No existing files will be replaced.'
    }
}
Assert-EmptyHeronDestination
Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    $json = cargo metadata --no-deps --format-version 1 --locked
    if ($LASTEXITCODE) { throw 'Cannot determine Cargo target directory.' }
    $target = ($json | ConvertFrom-Json).target_directory
    cargo build --release --locked -p heron-gpui -p heron-mcp
    if ($LASTEXITCODE) { throw 'Cargo release build failed.' }
    $artifacts = foreach ($app in 'heron-gpui.exe', 'heron-mcp.exe') {
        Get-Item -LiteralPath (Join-Path $target 'release' $app) -ErrorAction Stop
    }
    Assert-EmptyHeronDestination
    [void][IO.Directory]::CreateDirectory($directory)
    foreach ($item in $artifacts) {
        $dest = Join-Path $directory $item.Name
        $expected = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash
        [IO.File]::Copy($item.FullName, $dest, $false)
        if ((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -ne $expected) {
            throw "Hash mismatch for $dest"
        }
        Write-Output "$expected  $($item.Name)"
    }
} finally {
    Pop-Location
}
