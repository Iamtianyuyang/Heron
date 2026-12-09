# Render heuristic for the close-confirmation dialog. Kept separate from the
# window logic so it can be tested against synthetic bitmaps without a running app.
function Test-RenderedDialog {
  param([System.Drawing.Bitmap] $Bitmap)
  # Some windows return success without painting the client area. Sample the
  # middle band below the title bar, where the icon and message text paint.
  $left = [int]($Bitmap.Width / 8)
  $top = [int]($Bitmap.Height / 3)
  $first = $Bitmap.GetPixel($left, $top).ToArgb()
  for ($y = $top; $y -lt ($Bitmap.Height - $top); $y += 4) {
    for ($x = $left; $x -lt ($Bitmap.Width - $left); $x += 4) {
      if ($Bitmap.GetPixel($x, $y).ToArgb() -ne $first) { return $true }
    }
  }
  return $false
}
