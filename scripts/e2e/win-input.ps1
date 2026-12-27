# Private helpers for link-loop.ps1. Send window messages only to the GPUI
# window owned by the process the test created. Never move the system pointer.
Add-Type -AssemblyName System.Drawing
if (-not ('HeronTest.Window' -as [type])) {
  Add-Type -Namespace HeronTest -Name Window -MemberDefinition @"
[DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
[DllImport("user32.dll")] public static extern int GetDpiForWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool EnumWindows(Callback cb, IntPtr data);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint process);
[DllImport("user32.dll")] public static extern int GetWindowTextLength(IntPtr h);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect rect);
[DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out Rect rect);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int height, uint flags);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr key, IntPtr point);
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

function Set-HeronClientSize {
  Assert-HeronWindow
  $script:scale = [HeronTest.Window]::GetDpiForWindow($hwnd) / 96.0
  $outer = New-Object HeronTest.Window+Rect
  $inner = New-Object HeronTest.Window+Rect
  $cw = [int](1920 * $scale)
  $ch = [int](1080 * $scale)
  if ($cw -lt 1 -or -not [HeronTest.Window]::GetWindowRect($hwnd, [ref]$outer) -or
      -not [HeronTest.Window]::GetClientRect($hwnd, [ref]$inner)) { throw 'No window geometry' }
  $w = $cw + $outer.right - $outer.left - $inner.right
  $h = $ch + $outer.bottom - $outer.top - $inner.bottom
  # NOSENDCHANGING | SHOWWINDOW | NOACTIVATE | NOZORDER. Avoid the monitor
  # size clamp without changing the display mode, focus or cursor position.
  if (-not [HeronTest.Window]::SetWindowPos($hwnd, [IntPtr]::Zero, 0, 0, $w, $h, 0x454)) {
    throw 'Cannot size the GPUI test window'
  }
  Start-Sleep -Milliseconds 1200
  if (-not [HeronTest.Window]::GetClientRect($hwnd, [ref]$inner) -or
      $inner.right -ne $cw -or $inner.bottom -ne $ch) { throw 'Expected 1920 x 1080 logical client' }
}

function Save-HeronFrame([string]$Name) {
  Assert-HeronWindow
  $bitmap = [Drawing.Bitmap]::new([int](1920 * $scale), [int](1080 * $scale))
  try {
    $g = [Drawing.Graphics]::FromImage($bitmap)
    $dc = $g.GetHdc()
    try {
      # PW_CLIENTONLY | PW_RENDERFULLCONTENT works even behind another window.
      if (-not [HeronTest.Window]::PrintWindow($hwnd, $dc, 3)) { throw "Cannot capture $Name" }
    } finally {
      $g.ReleaseHdc($dc)
      $g.Dispose()
    }
    $bitmap.Save((Join-Path $run "$Name.png"), [Drawing.Imaging.ImageFormat]::Png)
  } finally {
    $bitmap.Dispose()
  }
}

function Send-HeronMessage([int]$Message, [int]$Buttons, [int]$X, [int]$Y) {
  Assert-HeronWindow
  $point = ([int]($Y * $scale) -shl 16) -bor [int]($X * $scale)
  if (-not [HeronTest.Window]::PostMessage($hwnd, $Message, $Buttons, $point)) {
    throw "Cannot deliver message $Message"
  }
}

function Invoke-HeronPointer([int]$X, [int]$Y, [int]$ToX = $X, [int]$ToY = $Y) {
  Send-HeronMessage 0x200 0 $X $Y
  Start-Sleep -Milliseconds 100
  Send-HeronMessage 0x201 1 $X $Y
  Start-Sleep -Milliseconds 120
  if ($ToX -ne $X -or $ToY -ne $Y) {
    for ($i = 1; $i -le 15; $i++) {
      Send-HeronMessage 0x200 1 ($X + ($ToX-$X)*$i/15) ($Y + ($ToY-$Y)*$i/15)
      Start-Sleep -Milliseconds 35
    }
  }
  Send-HeronMessage 0x202 0 $ToX $ToY
  Start-Sleep -Milliseconds 420
}
