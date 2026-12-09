import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import path from "node:path";
import { test } from "node:test";

const root = path.resolve(import.meta.dirname, "..", "..");
const renderScript = path.join(root, "tests", "e2e", "window-close-render.ps1");

test(
  "render check accepts a painted dialog and rejects partial or empty renders",
  { skip: process.platform !== "win32" && "System.Drawing bitmap test on Windows only" },
  () => {
    const quote = (value) => `'${value.replaceAll("'", "''")}'`;
    const command = `
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
. ${quote(renderScript)}
function New-Shape([int] $width, [int] $height, [scriptblock] $paint) {
  $bitmap = [System.Drawing.Bitmap]::new($width, $height, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
  $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
  $graphics.Clear([System.Drawing.Color]::White)
  try { & $paint $graphics $width $height | Out-Null } finally { $graphics.Dispose() }
  return $bitmap
}
$dialog = New-Shape 750 198 {
  param($g, $w, $h)
  $bar = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(160, 160, 160))
  $g.FillRectangle($bar, 0, 0, $w, 30)
  $bar.Dispose()
  $icon = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(0, 90, 158))
  $g.FillEllipse($icon, 20, 60, 30, 30)
  $icon.Dispose()
  $text = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::Black)
  $g.FillRectangle($text, 70, 75, 500, 8)
  $g.FillRectangle($text, 70, 95, 420, 8)
  $text.Dispose()
}
$titleOnly = New-Shape 750 198 {
  param($g, $w, $h)
  $bar = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(160, 160, 160))
  $g.FillRectangle($bar, 0, 0, $w, 30)
  $bar.Dispose()
}
$frameOnly = New-Shape 750 198 {
  param($g, $w, $h)
  $pen = [System.Drawing.Pen]::new([System.Drawing.Color]::Black, 1)
  $g.DrawRectangle($pen, 0, 0, $w - 1, $h - 1)
  $pen.Dispose()
}
$uniformWhite = New-Shape 750 198 { param($g, $w, $h) }
$uniformBlack = New-Shape 750 198 { param($g, $w, $h) $g.Clear([System.Drawing.Color]::Black) }
$results = [ordered]@{
  dialog = Test-RenderedDialog $dialog
  titleOnly = Test-RenderedDialog $titleOnly
  frameOnly = Test-RenderedDialog $frameOnly
  uniformWhite = Test-RenderedDialog $uniformWhite
  uniformBlack = Test-RenderedDialog $uniformBlack
}
@($dialog, $titleOnly, $frameOnly, $uniformWhite, $uniformBlack) | ForEach-Object { $_.Dispose() }
ConvertTo-Json -InputObject $results -Compress
`;
    const { stdout, status, error } = spawnSync(
      "powershell",
      ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", command],
      { encoding: "utf8", timeout: 60000, stdio: ["ignore", "pipe", "pipe"] },
    );
    assert.ifError(error);
    assert.equal(status, 0);
    assert.deepEqual(JSON.parse(stdout.trim().split(/\r?\n/).filter(Boolean).pop()), {
      dialog: true,
      titleOnly: false,
      frameOnly: false,
      uniformWhite: false,
      uniformBlack: false,
    });
  },
);
