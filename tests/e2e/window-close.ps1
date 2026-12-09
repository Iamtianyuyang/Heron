param(
  [Parameter(Mandatory = $true)] [int] $AppPid,
  [Parameter(Mandatory = $true)] [string] $ProjectRoot,
  [Parameter(Mandatory = $true)] [string] $Shot,
  [int] $DialogTimeoutSeconds = 30,
  [int] $ExitTimeoutSeconds = 60
)

$ErrorActionPreference = "Stop"

# UTF-8 on the pipe and in the record file; Windows PowerShell 5.1 otherwise
# writes non-ASCII JSON in the console code page.
. (Join-Path $PSScriptRoot "window-close-result.ps1")
$ShotDir = Split-Path -Parent $Shot
$RecordPath = if ($ShotDir) { Join-Path $ShotDir "close-dialog.json" } else { "close-dialog.json" }

$Commit = $null
try {
  $Commit = (& git -C (Split-Path (Split-Path $PSScriptRoot -Parent) -Parent) rev-parse HEAD 2>$null |
    Select-Object -First 1)
} catch {
  $Commit = $null
}

$before = @()
$dialog = $null
$messageSeen = $false
$buttonNames = @()
$clickedBy = $null
$captureFailureReason = $null
$captured = $false
$exited = $null
$after = $null
$script:RecordWritten = $false

# Every outcome after this point writes one close-dialog.json. Errors that
# escape the explicit paths are recorded here before they abort the run.
trap {
  if (-not $script:RecordWritten) {
    $reason = $_.Exception.Message
    if ($captureFailureReason) { $reason = "$captureFailureReason; $reason" }
    Write-CloseResult -Result ([pscustomobject]@{
      commit                 = $Commit
      dialogSeen             = [bool]$dialog
      messageSeen            = [bool]$messageSeen
      buttons                = @($buttonNames)
      buttonsIncludeRunLabel = @($buttonNames) -contains "运行实验"
      clickedBy              = $clickedBy
      shot                   = if ($captured) { $Shot } else { $null }
      captureFailed          = $true
      captureFailureReason   = $reason
      exited                 = $exited
      runnerBefore           = @($before).Count
      runnerAfter            = if ($null -eq $after) { $null } else { @($after).Count }
    }) -RecordPath $RecordPath
    $script:RecordWritten = $true
  }
  break
}

Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName System.Drawing
. (Join-Path $PSScriptRoot "window-close-render.ps1")
if (-not (Get-Command Test-RenderedDialog -ErrorAction SilentlyContinue)) {
  throw "window-close-render.ps1 did not define Test-RenderedDialog."
}

Add-Type @"
using System;
using System.Collections.Generic;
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
  public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdcBlt, uint flags);

  public const uint PW_RENDERFULLCONTENT = 0x0002;
  public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

  public static IntPtr[] FindDialogs(uint processId) {
    var found = new List<IntPtr>();
    EnumWindows((handle, state) => {
      uint owner;
      GetWindowThreadProcessId(handle, out owner);
      if (owner != processId || !IsWindowVisible(handle)) { return true; }
      StringBuilder buffer = new StringBuilder(64);
      GetClassName(handle, buffer, buffer.Capacity);
      if (buffer.ToString() == "#32770") { found.Add(handle); }
      return true;
    }, IntPtr.Zero);
    return found.ToArray();
  }

  public static IntPtr FindMainWindow(uint processId) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((handle, state) => {
      uint owner;
      GetWindowThreadProcessId(handle, out owner);
      if (owner != processId || !IsWindowVisible(handle)) { return true; }
      StringBuilder buffer = new StringBuilder(64);
      GetClassName(handle, buffer, buffer.Capacity);
      if (buffer.ToString() == "Tauri Window") {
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
  # UIA may expose an owned TaskDialog as a descendant of the main window.
  # Start from native dialog handles so the owner's bounds never match.
  foreach ($handle in [HeronWin32]::FindDialogs([uint32]$ProcessId)) {
    try {
      $window = [System.Windows.Automation.AutomationElement]::FromHandle($handle)
      if ([IntPtr]$window.Current.NativeWindowHandle -ne $handle) { continue }
      if (Test-ContainsText -Element $window -Text "仍在运行") { return $window }
    } catch {
      # A candidate can be destroyed between EnumWindows and UIA access.
      continue
    }
  }
  return $null
}

function Save-DialogShot {
  param($Dialog, [int] $ProcessId, [string] $Path)
  $window = [IntPtr]$Dialog.Current.NativeWindowHandle
  $owner = [uint32]0
  if ([HeronWin32]::GetWindowThreadProcessId($window, [ref]$owner) -eq 0 -or $owner -ne $ProcessId) {
    throw "The confirmation dialog has no valid window handle for process $ProcessId."
  }
  $rect = $Dialog.Current.BoundingRectangle
  if ($rect.IsEmpty -or $rect.Width -le 0 -or $rect.Height -le 0) {
    throw "The confirmation dialog has no renderable bounds."
  }
  $bitmap = [System.Drawing.Bitmap]::new(
    [int][Math]::Ceiling($rect.Width), [int][Math]::Ceiling($rect.Height),
    [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
  try {
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    try {
      foreach ($flags in @([HeronWin32]::PW_RENDERFULLCONTENT, 0)) {
        $graphics.Clear([System.Drawing.Color]::Black)
        $hdc = $graphics.GetHdc()
        try {
          $rendered = [HeronWin32]::PrintWindow($window, $hdc, $flags)
        } finally {
          $graphics.ReleaseHdc($hdc)
        }
        if ($rendered -and (Test-RenderedDialog -Bitmap $bitmap)) { break }
        $rendered = $false
      }
    } finally {
      $graphics.Dispose()
    }
    if (-not $rendered) { throw "PrintWindow could not render the confirmation dialog (failed or blank)." }

    # Publish the PNG only after encoding succeeds; this run owns $Shot.
    $partial = "$Path.$PID.tmp"
    try {
      $bitmap.Save($partial, [System.Drawing.Imaging.ImageFormat]::Png)
      [System.IO.File]::Move($partial, $Path)
    } finally {
      if (Test-Path -LiteralPath $partial) { Remove-Item -LiteralPath $partial }
    }
  } finally {
    $bitmap.Dispose()
  }
}

$before = @(Get-RunnerProcesses -Root $ProjectRoot)

$app = Get-Process -Id $AppPid -ErrorAction SilentlyContinue
if (-not $app) { throw "Heron process $AppPid is not running." }
# MainWindowHandle can name a WebView2 auxiliary window; the close handler is
# only on the Tauri window.
$handle = [HeronWin32]::FindMainWindow([uint32]$AppPid)
if ($handle -eq [IntPtr]::Zero) { throw "Heron process $AppPid has no main window." }
if ($before.Count -eq 0) {
  throw "No active runner process for $ProjectRoot before closing; the scenario did not start a run."
}

# This run owns the shot path: a failed capture must not leave an older image
# that reads as this run's evidence.
if (Test-Path -LiteralPath $Shot) { Remove-Item -LiteralPath $Shot -Force }

[HeronWin32]::PostMessage($handle, [HeronWin32]::WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null

$dialog = $null
$deadline = (Get-Date).AddSeconds($DialogTimeoutSeconds)
while ((Get-Date) -lt $deadline) {
  $dialog = Find-CloseDialog -ProcessId $AppPid
  if ($dialog) { break }
  Start-Sleep -Milliseconds 300
}
$messageSeen = $false
if ($dialog) {
  try { $messageSeen = Test-ContainsText -Element $dialog -Text "仍在运行" } catch { $messageSeen = $false }
}
if (-not $messageSeen) {
  $reason = if (-not $dialog) {
    "The close confirmation dialog did not appear within $DialogTimeoutSeconds seconds."
  } else {
    "The dialog did not show the unsettled-run message."
  }
  Write-CloseResult -Result ([pscustomobject]@{
    commit                 = $Commit
    dialogSeen             = [bool]$dialog
    messageSeen            = $false
    buttons                = @()
    buttonsIncludeRunLabel = $false
    clickedBy              = $null
    shot                   = $null
    captureFailed          = $true
    captureFailureReason   = $reason
    exited                 = $null
    runnerBefore           = $before.Count
    runnerAfter            = $null
  }) -RecordPath $RecordPath
  $script:RecordWritten = $true
  throw $reason
}

$captureFailureReason = $null
try {
  Save-DialogShot -Dialog $dialog -ProcessId $AppPid -Path $Shot
  $captured = $true
} catch {
  $captureFailureReason = $_.Exception.Message
}

$clickedBy = $null
$buttonNames = @()
try {
  foreach ($element in Get-Descendants -Element $dialog) {
    if ($element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and $element.Current.Name) {
      $buttonNames += $element.Current.Name
      if ($element.Current.Name -eq "取消并退出") {
        $invoke = $element.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
        # Treat the click as delivered before invoking: a throw from a dialog
        # being destroyed must not send a second click through the TaskDialog.
        $clickedBy = "uia"
        $invoke.Invoke()
      }
    }
  }
} catch {
  # A dialog dismissed during the scan falls through to the TaskDialog message.
}

if (-not $clickedBy) {
  # TaskDialog custom buttons are not exposed through UIA here, so click the
  # custom OK button through the TaskDialog message. rfd assigns it ID 1000;
  # the plugin maps that result to the first custom label ("取消并退出").
  $dialogHandle = [IntPtr]$dialog.Current.NativeWindowHandle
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

$result = [pscustomobject]@{
  commit                 = $Commit
  dialogSeen             = $true
  messageSeen            = $messageSeen
  buttons                = $buttonNames
  buttonsIncludeRunLabel = $buttonNames -contains "运行实验"
  clickedBy              = $clickedBy
  shot                   = if (-not $captureFailureReason) { $Shot } else { $null }
  captureFailed          = [bool]$captureFailureReason
  captureFailureReason   = $captureFailureReason
  exited                 = $exited
  runnerBefore           = $before.Count
  runnerAfter            = $after.Count
}
Write-CloseResult -Result $result -RecordPath $RecordPath
$script:RecordWritten = $true

if (-not $exited) { throw "Heron did not exit within $ExitTimeoutSeconds seconds after confirming the close." }
if ($after.Count -gt 0) {
  throw "The runner process tree survived the close: $($after.ProcessId -join ', ')"
}
