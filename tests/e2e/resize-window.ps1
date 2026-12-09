param([int]$ProcessId, [int]$Width, [int]$Height)
Add-Type @'
using System;using System.Text;using System.Runtime.InteropServices;
public class WinSize{public delegate bool EnumProc(IntPtr h,IntPtr l);[DllImport("user32.dll")]public static extern bool EnumWindows(EnumProc cb,IntPtr l);[DllImport("user32.dll")]public static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);[DllImport("user32.dll")]public static extern int GetClassName(IntPtr h,StringBuilder s,int m);[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out RECT r);[DllImport("user32.dll")]public static extern bool GetClientRect(IntPtr h,out RECT r);[DllImport("user32.dll")]public static extern bool ShowWindow(IntPtr h,int n);[DllImport("user32.dll")]public static extern bool SetForegroundWindow(IntPtr h);[DllImport("user32.dll")]public static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int cx,int cy,uint f);[StructLayout(LayoutKind.Sequential)]public struct RECT{public int Left,Top,Right,Bottom;} public static IntPtr Find(uint pid){IntPtr f=IntPtr.Zero;EnumWindows((h,l)=>{uint p;GetWindowThreadProcessId(h,out p);var c=new StringBuilder(256);GetClassName(h,c,256);if(p==pid&&c.ToString()=="Tauri Window"){f=h;return false;}return true;},IntPtr.Zero);return f;}}
'@
$h=[WinSize]::Find($ProcessId); if($h -eq [IntPtr]::Zero){throw "window not found for $ProcessId"}
$wr=New-Object WinSize+RECT;$cr=New-Object WinSize+RECT;[WinSize]::ShowWindow($h,9)|Out-Null;[WinSize]::GetWindowRect($h,[ref]$wr)|Out-Null;[WinSize]::GetClientRect($h,[ref]$cr)|Out-Null
$fw=($wr.Right-$wr.Left)-$cr.Right;$fh=($wr.Bottom-$wr.Top)-$cr.Bottom
[WinSize]::SetWindowPos($h,[IntPtr]::Zero,30,10,$Width+$fw,$Height+$fh,0x0004)|Out-Null;[WinSize]::SetForegroundWindow($h)|Out-Null
Start-Sleep -Milliseconds 900
[WinSize]::GetClientRect($h,[ref]$cr)|Out-Null
"resized $Width x $Height -> client $($cr.Right)x$($cr.Bottom)"
