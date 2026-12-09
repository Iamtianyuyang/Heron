# Result emission for the close scenario. Kept separate from the window logic so
# the console encoding contract can be tested without a running app.
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

function Write-CloseResult {
  param($Result, [string] $RecordPath)
  $json = $Result | ConvertTo-Json -Compress
  if ($RecordPath) {
    [System.IO.File]::WriteAllText($RecordPath, "$json`r`n", [System.Text.UTF8Encoding]::new($false))
  }
  Write-Output $json
}
