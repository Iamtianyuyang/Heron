# Smoke-test native Tauri pickers without synthesizing desktop-wide keyboard
# or mouse events. Only one exact, isolated, process-owned dialog is eligible.
param(
  [Parameter(Mandatory)]
  [ValidateSet("cancel","paper","same","different","create","reopen","archive","evidence","gitRepo","gitParent","gitCreate","gitStop","gitDirect","gitDirectSkip","gitDirectUse","sourceFolder","sourceAllow","sourceSkip")]
  [string]$Action
)
$ErrorActionPreference = "Stop"
if ($env:HERON_E2E_ISOLATED -ne "1" -or !$env:HERON_E2E_APP_PID -or !$env:CARGO_TARGET_DIR) {
  throw "Use the isolated research-pickers desktop test."
}
$appId = [int]$env:HERON_E2E_APP_PID
$expected = (Get-Item -LiteralPath (Join-Path $env:CARGO_TARGET_DIR "debug/heron-desktop.exe")).FullName
$running = Get-Process -Id $appId
if ($running.Path -ne $expected) { throw "Expected the development build." }
$started = $running.StartTime
$runs = (Get-Item -LiteralPath (Join-Path $PSScriptRoot "../../tmp/dev")).FullName
$data = Get-Item -LiteralPath $env:HERON_DATA_DIR
if ($data.Name -ne "data" -or $data.Parent.Parent.FullName -ne $runs -or $data.Parent.Name -notmatch '^e2e-[A-Za-z0-9_-]+$') {
  throw "Expected a new isolated profile."
}
$fixture = Join-Path $data.Parent.FullName "native-sample"
$title = "仅引用原始 PDF 文件"
$target = switch ($Action) {
  "cancel" { "" }
  "paper" { Join-Path $fixture "reading.pdf" }
  "same" { Join-Path $fixture "moved.pdf" }
  "different" { Join-Path $fixture "wrong.pdf" }
  "create" { $title = "选择新知识库的上级目录"; $fixture }
  "reopen" { $title = "选择包含 heron-library.json 的知识库"; Join-Path $fixture "Heron-验证" }
  "archive" { $title = "选择导出研究项目的上级文件夹"; $fixture }
  "gitRepo" { $title = "选择本地 Git 主仓库"; Join-Path $fixture "code-origin" }
  "gitParent" { $title = "选择 Git 工作树的上级目录"; $fixture }
  "gitDirect" { $title = "导入已有的代码仓库或文档文件夹"; Join-Path $fixture "code-origin" }
  "gitCreate" { $title = "新建 Git 工作树"; Join-Path $fixture "code-origin" }
  "gitStop" { $title = "新建 Git 工作树"; Join-Path $fixture "code-origin" }
  "gitDirectSkip" { $title = "导入原目录"; Join-Path $fixture "code-origin" }
  "gitDirectUse" { $title = "导入原目录"; Join-Path $fixture "code-origin" }
  "sourceFolder" { $title = "选择只读的外部源码目录"; Join-Path $fixture "other-source" }
  "sourceAllow" { $title = "关联外部源码目录"; Join-Path $fixture "other-source" }
  "sourceSkip" { $title = "关联外部源码目录"; Join-Path $fixture "other-source" }
  "evidence" { $title = "引用验证材料 · 仅保存路径"; Join-Path $fixture "evidence.csv" }
}
foreach ($check in @($data.Parent.FullName,$fixture,$target)) {
  if ($check -and ((Get-Item -LiteralPath $check).Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "No redirected fixtures." }
}
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$element = [System.Windows.Automation.AutomationElement]
$all = [System.Windows.Automation.TreeScope]::Descendants
$children = [System.Windows.Automation.TreeScope]::Children
$condition = [System.Windows.Automation.PropertyCondition]
$byProcess = $condition::new($element::ProcessIdProperty,$appId)
$byTitle = $condition::new($element::NameProperty,$title)
$dialog = $null
$deadline = [DateTime]::UtcNow.AddSeconds(14)
while (!$dialog -and [DateTime]::UtcNow -lt $deadline) {
  $apps = $element::RootElement.FindAll($children,$byProcess)
  foreach ($appWindow in $apps) {
    if ($appWindow.Current.Name -eq $title) { $dialog=$appWindow; break }
    $popup = $appWindow.FindFirst($children,$byTitle)
    if ($popup) { $dialog=$popup; break }
  }
  if (!$dialog) { Start-Sleep -Milliseconds 180 }
}
if (!$dialog -or $dialog.Current.ProcessId -ne $appId -or $dialog.Current.ClassName -ne "#32770" -or
    $dialog.Current.Name -ne $title -or (Get-Process -Id $appId).StartTime -ne $started) {
  throw "No matching native picker for this development process."
}
$confirm = if ($Action -eq "cancel") { "2" } else { "1" }
function Find-PickerWidget([string]$className,[string]$automationId){
  $match = [System.Windows.Automation.AndCondition]::new(
    $condition::new($element::ClassNameProperty,$className),
    $condition::new($element::AutomationIdProperty,$automationId)
  )
  $end = [DateTime]::UtcNow.AddSeconds(3)
  do {
    $hits = $dialog.FindAll($all,$match)
    if ($hits.Count -eq 1 -and $hits[0].Current.ProcessId -eq $appId) {return $hits[0]}
    Start-Sleep -Milliseconds 120
  } while ([DateTime]::UtcNow -lt $end)
  $fields = $dialog.FindAll($all,[System.Windows.Automation.Condition]::TrueCondition) | Where-Object {
    $_.Current.ClassName -match 'Edit|Combo' -or $_.Current.AutomationId -match 'FileName|1148|1001'
  } | ForEach-Object { "$($_.Current.ClassName)#$($_.Current.AutomationId)" }
  throw "No unique $className $automationId. Controls $($fields -join ',')."
}
# WebView2 can expose the standard win32 Edit and Button controls as generic
# UIA panes. Use their native handles only after checking owner and control ID.
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class ResearchFilePicker {
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
  [DllImport("user32.dll")] static extern bool IsChild(IntPtr owner, IntPtr widget);
  [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr widget);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeoutW(IntPtr h, uint m, IntPtr w, string value, uint f,uint t,out IntPtr r);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeoutW(IntPtr h, uint m, IntPtr w, StringBuilder value, uint f,uint t,out IntPtr r);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeoutW(IntPtr h, uint m, IntPtr w, IntPtr v, uint f,uint t,out IntPtr r);
  static void Check(uint expected, IntPtr dialog, IntPtr widget, int id){
    uint owned, child;
    if(GetWindowThreadProcessId(dialog,out owned)==0 || GetWindowThreadProcessId(widget,out child)==0 ||
      owned!=expected || child!=expected || !IsChild(dialog,widget) || GetDlgCtrlID(widget)!=id)
      throw new Exception("Unexpected file picker control");
  }
  // https://learn.microsoft.com/en-us/windows/win32/controls/tdm-click-button
  public static void ConfirmFixture(uint pid, IntPtr dialog, int id){
    uint owner;
    IntPtr result;
    if((id!=1000 && id!=1001) || GetWindowThreadProcessId(dialog,out owner)==0 || owner!=pid)
      throw new Exception("Fixture dialog changed");
    if(SendMessageTimeoutW(dialog,1126,(IntPtr)id,IntPtr.Zero,2,4000,out result)==IntPtr.Zero)
      throw new Exception("Cannot invoke fixture button");
  }
  public static void Choose(uint pid, IntPtr dialog, IntPtr button, IntPtr edit, int editId, string path){
    path=path??String.Empty;
    IntPtr result;
    if(path.Length>0){
      Check(pid,dialog,edit,editId);
      if(SendMessageTimeoutW(edit,0x000C,IntPtr.Zero,path,2,2000,out result)==IntPtr.Zero || result==IntPtr.Zero)
        throw new Exception("Cannot enter file name");
      var value=new StringBuilder(path.Length+16);
      Check(pid,dialog,edit,editId);
      if(SendMessageTimeoutW(edit,0x000D,(IntPtr)value.Capacity,value,2,2000,out result)==IntPtr.Zero || value.ToString()!=path)
        throw new Exception("Picker did not retain the fixture path");
    }
    Check(pid,dialog,button,path.Length>0?1:2);
    if(SendMessageTimeoutW(button,0x00F5,IntPtr.Zero,IntPtr.Zero,2,4000,out result)==IntPtr.Zero)
      throw new Exception("Cannot invoke the file picker button");
  }
}
"@
if ($Action -in "gitCreate","gitStop","gitDirectSkip","gitDirectUse","sourceAllow","sourceSkip") {
  $text = ($dialog.FindAll($all,[System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object { $_.Current.Name }) -join " "
  if ($Action -in "sourceAllow","sourceSkip") {
    $project = Join-Path $data.Parent.FullName "project"
    if (!$text.Contains($target) -or !$text.Contains($project) -or !$text.Contains("原文件只读") -or !$text.Contains("theory/links.yaml")) {
      throw "Source folder confirmation must name the isolated project, selected folder and limits."
    }
  } else {
    $expectedHead = [IO.File]::ReadAllText((Join-Path $fixture "test-sha.txt")).Trim()
    if ($expectedHead -notmatch "^[0-9a-f]{40}$") { throw "Missing fixture commit." }
    if (!$text.Contains($target) -or !$text.Contains("master") -or !$text.Contains("未提交")) {
      throw "Expected an isolated source preview. Saw $($text.Substring(0,[Math]::Min(280,$text.Length)))"
    }
  }
  if ($Action -in "gitCreate","gitStop" -and (!$text.Contains((Join-Path $fixture "sample-v1")) -or
      !$text.Contains("heron-sample-v1") -or !$text.Contains($expectedHead))) {
    throw "Wrong worktree, branch or revision."
  }
  $intended = switch ($Action) {
    "gitCreate" { "建工作树并打开" }
    "gitDirectUse" { "导入原目录" }
    "sourceAllow" { "只读关联" }
    default { "取消" }
  }
  $buttonId = if ($intended -eq "取消") {1001} else {1000}
  $button = Find-PickerWidget "CCPushButton" "CommandButton_$buttonId"
  if ($button.Current.Name -ne $intended -or !$button.Current.IsEnabled -or
      $dialog.Current.Name -ne $title -or (Get-Process -Id $appId).StartTime -ne $started) {
    throw "Unexpected fixture confirmation."
  }
  [ResearchFilePicker]::ConfirmFixture($appId,[IntPtr]$dialog.Current.NativeWindowHandle,$buttonId)
  Write-Output "Matched only the isolated fixture. $Action"
  exit 0
}
$button = Find-PickerWidget "Button" $confirm
$entry = [IntPtr]::Zero
$editId = if ($Action -in "create","reopen","archive","gitRepo","gitParent","gitDirect","sourceFolder") { 1152 } else { 1148 }
if ($Action -ne "cancel") {
  $edit = Find-PickerWidget "Edit" "$editId"
  $entry = [IntPtr]$edit.Current.NativeWindowHandle
}
if (!$button.Current.IsEnabled -or $dialog.Current.Name -ne $title -or $dialog.Current.ProcessId -ne $appId) { throw "Dialog changed." }
[ResearchFilePicker]::Choose($appId,[IntPtr]$dialog.Current.NativeWindowHandle,[IntPtr]$button.Current.NativeWindowHandle,$entry,$editId,[string]$target)
Write-Output "Verified native selection $Action."

