param(
  [Parameter(Mandatory=$true)][ValidateSet('focus','click','drag')] [string]$Mode,
  [int]$X1, [int]$Y1, [int]$X2, [int]$Y2 = 0,
  [string]$WindowTitle = 'Heron'
)

# Synthetic input for GPUI windows.
#
# Two things must both hold, otherwise the click is silently lost:
#   1. the process is DPI aware. The reference desktop runs at 150%, so an
#      unaware process has every coordinate rescaled by Windows and clicks land
#      about 1.5x away from the requested pixel.
#   2. the target window is the foreground window. A window started with
#      Start-Process is not guaranteed to be active, and synthetic input does
#      not reach a GPUI window that is not in front.

Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public class Native {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, int data, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern IntPtr FindWindow(string cls, string title);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  public const uint LEFTDOWN = 0x0002, LEFTUP = 0x0004;
}
"@

[Native]::SetProcessDPIAware() | Out-Null

# Match by process, not by title: the GPUI title bar is painted by the app, so
# the OS window title is not the string a screenshot shows.
$proc = Get-Process -Name 'heron-gpui' -ErrorAction SilentlyContinue |
        Where-Object { $_.MainWindowHandle -ne 0 } |
        Select-Object -First 1
if (-not $proc) {
  Write-Error "no heron-gpui window found"
  exit 2
}
$h = [IntPtr]$proc.MainWindowHandle
[Native]::ShowWindow($h, 9) | Out-Null
[Native]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Milliseconds 250

function Move-To([int]$x, [int]$y) {
  [Native]::SetCursorPos($x, $y) | Out-Null
  Start-Sleep -Milliseconds 30
}
function Press-Down { [Native]::mouse_event([Native]::LEFTDOWN, 0, 0, 0, [UIntPtr]::Zero) }
function Press-Up   { [Native]::mouse_event([Native]::LEFTUP, 0, 0, 0, [UIntPtr]::Zero) }

if ($Mode -eq 'focus') {
  Write-Output "focused $WindowTitle"
}
elseif ($Mode -eq 'click') {
  Move-To $X1 $Y1
  Press-Down; Start-Sleep -Milliseconds 60; Press-Up
  Write-Output "click $X1,$Y1"
} else {
  Move-To $X1 $Y1
  Press-Down
  $steps = 12
  for ($i = 1; $i -le $steps; $i++) {
    $x = [int]($X1 + ($X2 - $X1) * $i / $steps)
    $y = [int]($Y1 + ($Y2 - $Y1) * $i / $steps)
    Move-To $x $y
  }
  Start-Sleep -Milliseconds 60
  Press-Up
  Write-Output "drag $X1,$Y1 -> $X2,$Y2"
}
