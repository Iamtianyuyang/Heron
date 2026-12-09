# Result emission for the close scenario. Kept separate from the window logic so
# the console encoding contract can be tested without a running app.
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

function Write-CloseResult {
  param($Result, [string] $RecordPath)
  $json = $Result | ConvertTo-Json -Compress
  if ($RecordPath) {
    # A failed write must not replace the result it was meant to preserve.
    try {
      $directory = Split-Path -Parent $RecordPath
      if ($directory -and -not (Test-Path -LiteralPath $directory)) {
        New-Item -ItemType Directory -Force -Path $directory | Out-Null
      }
      [System.IO.File]::WriteAllText($RecordPath, "$json`r`n", [System.Text.UTF8Encoding]::new($false))
    } catch {
      [Console]::Error.WriteLine("close record not written to ${RecordPath}: $($_.Exception.Message)")
    }
  }
  Write-Output $json
}
