param(
  [Parameter(Mandatory = $true)] [int] $AppPid,
  [string] $ExpectFocusName = "",
  [int] $TimeoutSeconds = 20,
  [switch] $CountOnly
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new()

Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class HeronCloseWindow {
  public const uint WM_CLOSE = 0x0010;
  public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr hWnd, StringBuilder buffer, int size);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
  public static IntPtr Find(uint processId, string wanted) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((handle, state) => {
      uint owner;
      GetWindowThreadProcessId(handle, out owner);
      if (owner != processId || !IsWindowVisible(handle)) { return true; }
      var buffer = new StringBuilder(64);
      GetClassName(handle, buffer, buffer.Capacity);
      if (buffer.ToString() == wanted) { found = handle; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }
  public static int Count(uint processId, string wanted) {
    int count = 0;
    EnumWindows((handle, state) => {
      uint owner;
      GetWindowThreadProcessId(handle, out owner);
      if (owner != processId || !IsWindowVisible(handle)) { return true; }
      var buffer = new StringBuilder(64);
      GetClassName(handle, buffer, buffer.Capacity);
      if (buffer.ToString() == wanted) { count += 1; }
      return true;
    }, IntPtr.Zero);
    return count;
  }
}
"@

if ($CountOnly) {
  [pscustomobject]@{
    nativeDialogs = [HeronCloseWindow]::Count([uint32]$AppPid, "#32770")
  } | ConvertTo-Json -Compress
  exit 0
}

$handle = [HeronCloseWindow]::Find([uint32]$AppPid, "Tauri Window")
if ($handle -eq [IntPtr]::Zero) { throw "Heron process $AppPid has no main window." }
$posted = [HeronCloseWindow]::PostMessage($handle, [HeronCloseWindow]::WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)

$focused = $null
$buttonHadFocus = $false
if ($ExpectFocusName) {
  $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
  do {
    try {
      $focused = [System.Windows.Automation.AutomationElement]::FocusedElement
      if ($focused -and $focused.Current.Name -eq $ExpectFocusName) { break }
      $window = [System.Windows.Automation.AutomationElement]::FromHandle($handle)
      $safe = $window.FindFirst(
        [System.Windows.Automation.TreeScope]::Descendants,
        [System.Windows.Automation.PropertyCondition]::new(
          [System.Windows.Automation.AutomationElement]::ClassNameProperty, "close-safe"))
      if ($safe -and $safe.Current.Name -eq $ExpectFocusName) {
        $buttonHadFocus = $buttonHadFocus -or [bool]$safe.Current.HasKeyboardFocus
        if ($buttonHadFocus) {
          # The WebView2 UIA provider can keep FocusedElement on the document
          # group even when the button has keyboard focus. Synchronize only
          # after observing HasKeyboardFocus on the expected button.
          $safe.SetFocus()
          Start-Sleep -Milliseconds 100
        }
      }
    } catch {
      $focused = $null
    }
    Start-Sleep -Milliseconds 200
  } while ((Get-Date) -lt $deadline)
} else {
  Start-Sleep -Milliseconds 400
  try { $focused = [System.Windows.Automation.AutomationElement]::FocusedElement } catch { $focused = $null }
}

$focusSeen = $false
$controlType = $null
$focusName = $null
if ($focused) {
  try {
    $controlType = $focused.Current.ControlType.ProgrammaticName
    $focusName = $focused.Current.Name
    $focusSeen = [bool]($ExpectFocusName -and $focusName -eq $ExpectFocusName)
  } catch {
    $focused = $null
  }
}
$nativeDialogs = [HeronCloseWindow]::Count([uint32]$AppPid, "#32770")
[pscustomobject]@{
  posted = [bool]$posted
  focusSeen = $focusSeen
  buttonHadFocus = $buttonHadFocus
  focusedControlType = $controlType
  focusedName = $focusName
  nativeDialogs = $nativeDialogs
  mainWindow = $handle.ToInt64()
} | ConvertTo-Json -Compress
