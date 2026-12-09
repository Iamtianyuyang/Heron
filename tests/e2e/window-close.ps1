param(
  [Parameter(Mandatory = $true)] [int] $AppPid,
  [Parameter(Mandatory = $true)] [string] $ProjectRoot,
  [Parameter(Mandatory = $true)] [string] $Shot,
  [int] $DialogTimeoutSeconds = 30,
  [int] $ExitTimeoutSeconds = 60
)

$ErrorActionPreference = "Stop"

Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class HeronWin32 {
  public const uint WM_CLOSE = 0x0010;
  public const uint TDM_CLICK_BUTTON = 0x0466;
  public const uint SMTO_ABORTIFHUNG = 0x0002;

  [DllImport("user32.dll")]
  public static extern bool PostMessage(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);

  [DllImport("user32.dll", SetLastError = true)]
  public static extern IntPtr SendMessageTimeout(
    IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam, uint flags, uint timeout, out IntPtr result);

  [DllImport("user32.dll")]
  public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);

  [DllImport("user32.dll")]
  public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);

  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  public static extern int GetClassName(IntPtr hWnd, StringBuilder buffer, int size);

  [DllImport("user32.dll")]
  public static extern bool IsWindowVisible(IntPtr hWnd);

  [DllImport("user32.dll")]
  public static extern bool SetWindowPos(IntPtr hWnd, IntPtr after, int x, int y, int cx, int cy, uint flags);

  public static readonly IntPtr HWND_TOPMOST = new IntPtr(-1);
  public static readonly IntPtr HWND_NOTOPMOST = new IntPtr(-2);
  public const uint SWP_NOSIZE = 0x0001;
  public const uint SWP_NOMOVE = 0x0002;
  public const uint SWP_SHOWWINDOW = 0x0040;

  public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

  public static IntPtr FindDialog(uint processId, string className) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((handle, state) => {
      uint owner;
      GetWindowThreadProcessId(handle, out owner);
      if (owner != processId || !IsWindowVisible(handle)) { return true; }
      StringBuilder buffer = new StringBuilder(64);
      GetClassName(handle, buffer, buffer.Capacity);
      if (buffer.ToString() == className) {
        found = handle;
        return false;
      }
      return true;
    }, IntPtr.Zero);
    return found;
  }
}
"@

function Get-RunnerProcesses {
  param([string] $Root)
  Get-CimInstance Win32_Process -Filter "Name = 'python.exe'" -ErrorAction SilentlyContinue |
    Where-Object {
      $_.CommandLine -and
      $_.CommandLine.IndexOf($Root, [System.StringComparison]::OrdinalIgnoreCase) -ge 0 -and
      $_.CommandLine.IndexOf("runner.py", [System.StringComparison]::OrdinalIgnoreCase) -ge 0
    }
}

function Get-TopWindows {
  return [System.Windows.Automation.AutomationElement]::RootElement.FindAll(
    [System.Windows.Automation.TreeScope]::Children,
    [System.Windows.Automation.Condition]::TrueCondition)
}

function Get-Descendants {
  param($Element)
  return $Element.FindAll(
    [System.Windows.Automation.TreeScope]::Descendants,
    [System.Windows.Automation.Condition]::TrueCondition)
}

function Test-ContainsText {
  param($Element, [string] $Text)
  foreach ($child in Get-Descendants -Element $Element) {
    if ($child.Current.Name -and $child.Current.Name -like "*$Text*") { return $true }
  }
  return $false
}

function Find-CloseDialog {
  param([int] $ProcessId)
  # Match the app's own top-level window that contains the message. The
  # TaskDialog title is not exposed as the window Name, and a global title
  # search could match another running Heron instance.
  foreach ($window in Get-TopWindows) {
    if ($window.Current.ProcessId -ne $ProcessId) { continue }
    if (Test-ContainsText -Element $window -Text "仍在运行") { return $window }
  }
  return $null
}

function Save-ScreenShot {
  param([string] $Path)
  $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bitmap = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)
  $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
  try {
    $graphics.CopyFromScreen($bounds.X, $bounds.Y, 0, 0, $bitmap.Size)
    $bitmap.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
  } finally {
    $graphics.Dispose()
    $bitmap.Dispose()
  }
}

function Save-DialogShot {
  param($Dialog, [string] $Path)
  $rect = $Dialog.Current.BoundingRectangle
  if ($rect.IsEmpty -or $rect.Width -le 0 -or $rect.Height -le 0) {
    Save-ScreenShot -Path $Path
    return
  }
  # Another Heron instance can cover the app. Raise the app window (its owned
  # dialog stays above it) so CopyFromScreen captures the confirmation, then
  # restore the normal z-order.
  $window = [IntPtr]$Dialog.Current.NativeWindowHandle
  $raised = $false
  if ($window -ne [IntPtr]::Zero) {
    $flags = [HeronWin32]::SWP_NOMOVE -bor [HeronWin32]::SWP_NOSIZE -bor [HeronWin32]::SWP_SHOWWINDOW
    $raised = [bool][HeronWin32]::SetWindowPos($window, [HeronWin32]::HWND_TOPMOST, 0, 0, 0, 0, $flags)
    Start-Sleep -Milliseconds 300
  }
  # The comma operator binds tighter than arithmetic, so compute each bound
  # before building the rectangle.
  $left = [int][Math]::Floor($rect.X) - 12
  $top = [int][Math]::Floor($rect.Y) - 12
  $width = [int][Math]::Ceiling($rect.Width) + 24
  $height = [int][Math]::Ceiling($rect.Height) + 24
  $bounds = [System.Drawing.Rectangle]::new($left, $top, $width, $height)
  $bitmap = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)
  $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
  try {
    $graphics.CopyFromScreen($bounds.X, $bounds.Y, 0, 0, $bitmap.Size)
    $bitmap.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
  } finally {
    $graphics.Dispose()
    $bitmap.Dispose()
    if ($raised) {
      $flags = [HeronWin32]::SWP_NOMOVE -bor [HeronWin32]::SWP_NOSIZE
      [HeronWin32]::SetWindowPos($window, [HeronWin32]::HWND_NOTOPMOST, 0, 0, 0, 0, $flags) | Out-Null
    }
  }
}

$app = Get-Process -Id $AppPid -ErrorAction SilentlyContinue
if (-not $app) { throw "Heron process $AppPid is not running." }
$handle = $app.MainWindowHandle
if ($handle -eq [IntPtr]::Zero) { throw "Heron process $AppPid has no main window." }

$before = @(Get-RunnerProcesses -Root $ProjectRoot)
if ($before.Count -eq 0) {
  throw "No active runner process for $ProjectRoot before closing; the scenario did not start a run."
}

[HeronWin32]::PostMessage($handle, [HeronWin32]::WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null

$dialog = $null
$deadline = (Get-Date).AddSeconds($DialogTimeoutSeconds)
while ((Get-Date) -lt $deadline) {
  $dialog = Find-CloseDialog -ProcessId $AppPid
  if ($dialog) { break }
  Start-Sleep -Milliseconds 300
}
if (-not $dialog) {
  Save-ScreenShot -Path $Shot
  throw "The close confirmation dialog did not appear within $DialogTimeoutSeconds seconds."
}

$messageSeen = Test-ContainsText -Element $dialog -Text "仍在运行"
if (-not $messageSeen) {
  Save-ScreenShot -Path $Shot
  throw "The dialog did not show the unsettled-run message."
}

Save-DialogShot -Dialog $dialog -Path $Shot

$clickedBy = $null
$buttonNames = @()
foreach ($element in Get-Descendants -Element $dialog) {
  if ($element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and $element.Current.Name) {
    $buttonNames += $element.Current.Name
    if ($element.Current.Name -eq "取消并退出") {
      $invoke = $element.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
      $invoke.Invoke()
      $clickedBy = "uia"
    }
  }
}

if (-not $clickedBy) {
  # TaskDialog custom buttons are not exposed through UIA here, so click the
  # custom OK button through the TaskDialog message. rfd assigns it ID 1000;
  # the plugin maps that result to the first custom label ("取消并退出").
  $dialogHandle = [IntPtr]$dialog.Current.NativeWindowHandle
  if ($dialogHandle -eq [IntPtr]::Zero) {
    $dialogHandle = [HeronWin32]::FindDialog([uint32]$AppPid, "#32770")
  }
  if ($dialogHandle -eq [IntPtr]::Zero) { throw "The confirmation dialog has no window handle." }
  $unused = [IntPtr]::Zero
  $sent = [HeronWin32]::SendMessageTimeout(
    $dialogHandle, [HeronWin32]::TDM_CLICK_BUTTON, [IntPtr]1000, [IntPtr]::Zero,
    [HeronWin32]::SMTO_ABORTIFHUNG, 5000, [ref]$unused)
  if ($sent -eq [IntPtr]::Zero) { throw "TDM_CLICK_BUTTON was not accepted by the confirmation dialog." }
  $clickedBy = "task-dialog-custom-ok"
}

$deadline = (Get-Date).AddSeconds($ExitTimeoutSeconds)
while ((Get-Date) -lt $deadline) {
  if (-not (Get-Process -Id $AppPid -ErrorAction SilentlyContinue)) { break }
  Start-Sleep -Milliseconds 250
}
$exited = -not [bool](Get-Process -Id $AppPid -ErrorAction SilentlyContinue)

# The runner is killed by the exit cleanup; allow a moment for reaping.
Start-Sleep -Milliseconds 800
$after = @(Get-RunnerProcesses -Root $ProjectRoot)

[pscustomobject]@{
  dialogSeen   = $true
  messageSeen  = $messageSeen
  buttons      = $buttonNames
  clickedBy    = $clickedBy
  shot         = $Shot
  exited       = $exited
  runnerBefore = $before.Count
  runnerAfter  = $after.Count
} | ConvertTo-Json -Compress

if (-not $exited) { throw "Heron did not exit within $ExitTimeoutSeconds seconds after confirming the close." }
if ($after.Count -gt 0) {
  throw "The runner process tree survived the close: $($after.ProcessId -join ', ')"
}
