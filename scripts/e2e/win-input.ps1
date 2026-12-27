# Private helpers for the Windows desktop tests. Send window messages only to the GPUI
# window owned by the process the test created. Never move the system pointer.
Add-Type -AssemblyName System.Drawing
if (-not ('HeronTest.Window' -as [type])) {
  Add-Type -Namespace HeronTest -Name Window -MemberDefinition @"
[DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
[DllImport("user32.dll")] public static extern int GetDpiForWindow(IntPtr h);
[DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
[DllImport("user32.dll")] public static extern bool EnumWindows(Callback cb, IntPtr data);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint process);
[DllImport("user32.dll")] public static extern int GetWindowTextLength(IntPtr h);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect rect);
[DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out Rect rect);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int height, uint flags);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr key, IntPtr point);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageTimeout(IntPtr h, uint msg, IntPtr key, IntPtr point, uint flags, uint ms, out IntPtr result);
[DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
public delegate bool Callback(IntPtr h, IntPtr data);
public struct Rect { public int left, top, right, bottom; }
public static bool Owned(IntPtr h, int processId) {
    uint owner;
    return GetWindowThreadProcessId(h, out owner) != 0 && owner == processId;
}
public static IntPtr Find(int processId) {
    IntPtr result = IntPtr.Zero;
    EnumWindows(delegate(IntPtr h, IntPtr unused) {
        if (!Owned(h, processId)) return true;
        var name = new System.Text.StringBuilder(128);
        GetClassName(h, name, name.Capacity);
        if (name.ToString() != "Zed::Window" || GetWindowTextLength(h) == 0) return true;
        result = h;
        return false;
    }, IntPtr.Zero);
    return result;
}
"@
}

function Assert-HeronWindow {
  if ($appProc.HasExited -or -not [HeronTest.Window]::Owned($hwnd, $appProc.Id)) {
    throw 'The test window exited or changed ownership'
  }
}

function Set-HeronClientSize([datetime]$Until, [switch]$AtEdge) {
  Assert-HeronWindow
  $script:scale = [HeronTest.Window]::GetDpiForWindow($hwnd) / 96.0
  # Keep a sliver on the primary display so GPUI continues painting.
  # Never activate the test window or change its z-order.
  $left = if ($AtEdge) { [Math]::Max(0, [HeronTest.Window]::GetSystemMetrics(0) - 60) } else { 0 }
  $flags = if ($AtEdge) { 0x455 } else { 0x57 }
  if (-not [HeronTest.Window]::SetWindowPos($hwnd, [IntPtr]::Zero, $left, 0, 0, 0, $flags)) {
    throw 'Cannot show the GPUI test window'
  }
  Wait-HeronPaint 0 0 $Until -FitLeft $left
  Wait-HeronPaint ([int](1920 * $scale)) ([int](1080 * $scale)) $Until -FitLeft $left
}

function Set-HeronTestBounds([int]$cw, [int]$ch, [int]$left) {
  Assert-HeronWindow
  $outer = New-Object HeronTest.Window+Rect
  $inner = New-Object HeronTest.Window+Rect
  if ($cw -lt 1 -or -not [HeronTest.Window]::GetWindowRect($hwnd, [ref]$outer) -or
      -not [HeronTest.Window]::GetClientRect($hwnd, [ref]$inner)) { throw 'No window geometry' }
  $w = $cw + $outer.right - $outer.left - $inner.right
  $h = $ch + $outer.bottom - $outer.top - $inner.bottom
  # NOSENDCHANGING | SHOWWINDOW | NOACTIVATE | NOZORDER. Avoid the monitor
  # size clamp without changing the display mode, focus or cursor position.
  if (-not [HeronTest.Window]::SetWindowPos($hwnd, [IntPtr]::Zero, $left, 0, $w, $h, 0x454)) {
    throw 'Cannot size the GPUI test window'
  }
}

function Get-HeronFrame([int]$Width, [int]$Height) {
  Assert-HeronWindow
  $bitmap = [Drawing.Bitmap]::new($Width, $Height)
  try {
    $g = [Drawing.Graphics]::FromImage($bitmap)
    try {
      $dc = $g.GetHdc()
      try {
        # PW_CLIENTONLY | PW_RENDERFULLCONTENT even behind another window.
        if (-not [HeronTest.Window]::PrintWindow($hwnd, $dc, 3)) { throw 'Cannot print test window' }
      } finally {
        $g.ReleaseHdc($dc)
      }
    } finally {
      $g.Dispose()
    }
    return $bitmap
  } catch {
    $bitmap.Dispose()
    throw
  }
}

function Test-HeronStatusStrip([Drawing.Bitmap]$Frame) {
  # The 28-pixel status strip spans the entire client. Check for its thin top
  # rule near the far edge without assuming a particular palette or language.
  $top = $Frame.Height - [int](28 * $scale)
  foreach ($ratio in @(0.81, 0.84, 0.87)) {
    $x = [int]($Frame.Width * $ratio)
    $fill = $Frame.GetPixel($x, $top + [int](6 * $scale)).GetBrightness()
    $border = $false
    for ($y = $top - 2; $y -le $top + 2; $y++) {
      if ([Math]::Abs($Frame.GetPixel($x, $y).GetBrightness() - $fill) -gt 0.03) { $border = $true; break }
    }
    if (-not $border) { return $false }
  }
  return $true
}

function Wait-HeronPaint([int]$Width, [int]$Height, [datetime]$Until, [int]$FitLeft = -1) {
  # HWND and SQLite can exist before GPUI installs its resize listener. Wait
  # for a real initial frame before sizing and for the new layout before input.
  # A late restore can reset a just-sized client. Only resize a windowed
  # fixture. F11 runs must observe the actual fullscreen geometry.
  $stable = 0
  $retryShow = (Get-Date).AddSeconds(2)
  do {
    Assert-HeronWindow
    $rect = New-Object HeronTest.Window+Rect
    $valid = [HeronTest.Window]::GetClientRect($hwnd, [ref]$rect) -and
        $rect.right -gt 0 -and $rect.bottom -gt 40 * $scale
    $matchesSize = !$Width -or ($rect.right -eq $Width -and $rect.bottom -eq $Height)
    $painted = $false
    if ($valid -and $matchesSize) {
      $frame = Get-HeronFrame $rect.right $rect.bottom
      try {
        $painted = Test-HeronStatusStrip $frame
      } finally {
        $frame.Dispose()
      }
    }
    if ($painted) {
      $stable++
      if ($FitLeft -lt 0 -or $stable -ge 2) { return }
    } else {
      $stable = 0
      if ($valid -and $FitLeft -ge 0 -and !$matchesSize) {
        Set-HeronTestBounds $Width $Height $FitLeft
      } elseif ($FitLeft -ge 0 -and (Get-Date) -ge $retryShow) {
        # Starting hidden can race the initial show. Reassert SHOWWINDOW
        # on our own HWND without focus, z-order or system input changes.
        Assert-HeronWindow
        if (-not [HeronTest.Window]::SetWindowPos($hwnd, [IntPtr]::Zero, $FitLeft, 0, 0, 0, 0x455)) {
          throw 'Cannot show the GPUI test window'
        }
        $retryShow = (Get-Date).AddSeconds(2)
      }
    }
    Start-Sleep -Milliseconds 150
  } while ((Get-Date) -lt $Until)
  throw "Timed out waiting for the GPUI status strip in client $($rect.right) x $($rect.bottom)"
}

function Save-HeronFrame([string]$Name) {
  $bitmap = Get-HeronFrame ([int](1920 * $scale)) ([int](1080 * $scale))
  try {
    $bitmap.Save((Join-Path $run "$Name.png"), [Drawing.Imaging.ImageFormat]::Png)
    if (-not (Test-HeronStatusStrip $bitmap)) { throw "Unexpected GPUI viewport at $Name" }
  } finally {
    $bitmap.Dispose()
  }
}

function Send-HeronMessage([int]$Message, [int]$Buttons, [int]$X, [int]$Y) {
  Assert-HeronWindow
  $point = ([int]($Y * $scale) -shl 16) -bor [int]($X * $scale)
  if ($Message -eq 0x10) {
    if (-not [HeronTest.Window]::PostMessage($hwnd, $Message, 0, 0)) { throw 'Cannot close test window' }
    return
  }
  # Deliver the button transition and every motion in order. An unrelated
  # queued mouse move with no button held would correctly cancel a GPUI drag.
  $result = [IntPtr]::Zero
  if ([HeronTest.Window]::SendMessageTimeout($hwnd, $Message, $Buttons, $point, 2, 4000, [ref]$result) -eq [IntPtr]::Zero) {
    throw "The test window did not process message $Message"
  }
}

function Invoke-HeronPointer([int]$X, [int]$Y, [int]$ToX = $X, [int]$ToY = $Y) {
  Send-HeronMessage 0x200 0 $X $Y
  Start-Sleep -Milliseconds 100
  Send-HeronMessage 0x201 1 $X $Y
  if ($ToX -ne $X -or $ToY -ne $Y) {
    for ($i = 1; $i -le 15; $i++) {
      Send-HeronMessage 0x200 1 ($X + ($ToX-$X)*$i/15) ($Y + ($ToY-$Y)*$i/15)
      Start-Sleep -Milliseconds 10
    }
  }
  Send-HeronMessage 0x202 0 $ToX $ToY
  Start-Sleep -Milliseconds 420
}
