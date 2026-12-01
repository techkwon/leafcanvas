[CmdletBinding()]
param([string]$Fixture = 'fixtures/synthetic/text.numbers', [string]$Executable, [switch]$UseOpenDialog, [string]$OutputDirectory)
# Open a synthetic fixture, edit in WebView2, save through the native dialog,
# and verify the result with the CLI. The picker variant also rejects a broken replacement.
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
if (!$Executable) { $Executable = Join-Path $repo 'apps/desktop/src-tauri/target/release/leafcanvas.exe' }
$exe = (Resolve-Path -LiteralPath $Executable).Path
$fixturePath = (Resolve-Path (Join-Path $repo $Fixture)).Path
if ($fixturePath -notlike "$repo\fixtures\*") { throw '합성 fixture만 사용할 수 있습니다.' }
$out = Join-Path $repo 'target/phase16-desktop'
if ($OutputDirectory) {
  . "$PSScriptRoot/Measure-Export.ps1" -Executable $exe
  $target = Get-LcCanonicalPath (Join-Path $repo 'target')
  $out = Get-LcCanonicalPath $OutputDirectory
  if ($out -eq $target -or !(Test-LcWithin $out $target) -or (Test-Path -LiteralPath $out)) {
    throw '새 합성 검사 폴더를 저장소 target 아래에 지정하세요.'
  }
}
New-Item -ItemType Directory -Force $out | Out-Null
function Remove-TestProfile([string]$Path) {
  $item = Get-Item -LiteralPath $Path -ErrorAction SilentlyContinue
  if ($item -and $item.Parent.FullName -ceq $out -and !$item.LinkType) {
    Remove-Item -LiteralPath $item.FullName -Recurse -Force -ErrorAction SilentlyContinue
  }
}
if (!('LcDesktopGui.ProcessLauncher' -as [type])) {
  Add-Type -TypeDefinition @'
using System.Diagnostics;
using System.Threading.Tasks;

namespace LcDesktopGui
{
    public static class ProcessLauncher
    {
        public static Task<Process> StartAsync(ProcessStartInfo start) =>
            Task.Run(() => Process.Start(start) ?? throw new System.InvalidOperationException("GUI test process was not started."));
    }
}
'@
}
function Start-TestApp([Diagnostics.ProcessStartInfo]$Start, [string]$Profile) {
  $launch = [LcDesktopGui.ProcessLauncher]::StartAsync($Start)
  if (!$launch.Wait(30000)) {
    throw "Windows에서 시험 앱의 프로세스 생성이 30초 안에 끝나지 않았습니다. 시험 프로필 경로를 보존합니다. $Profile"
  }
  $launch.GetAwaiter().GetResult()
}
function Stop-TestApp([Diagnostics.Process]$App, [string]$Profile) {
  try {
    if (!$App.HasExited) {
      try { $App.Kill($true) } catch [InvalidOperationException] { if (!$App.HasExited) { throw } }
      if (!$App.WaitForExit(5000)) {
        throw "시험 앱의 종료를 5초 안에 확인하지 못했습니다. 시험 프로필을 보존합니다. $Profile"
      }
    }
  } finally { $App.Dispose() }
}
$replacementPath = ''
if ($UseOpenDialog) {
  $pickerPath = Join-Path $out '합성 학습지'
  New-Item -ItemType Directory -Force $pickerPath | Out-Null
  $pickerFixture = Join-Path $pickerPath '수학 활동지 1.numbers'
  Copy-Item -LiteralPath $fixturePath -Destination $pickerFixture
  $fixturePath = $pickerFixture
  $replacementPath = Join-Path $repo 'fixtures/synthetic/truncated.numbers'
}
$edited = Join-Path $out 'gui-edited.numbers'
$ops = Join-Path $out 'gui-ops.json'
Remove-Item -LiteralPath $edited, $ops -ErrorAction SilentlyContinue
$profile = Join-Path $out ('lc-desktop-gui-' + [guid]::NewGuid().ToString('N'))
$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0); $listener.Start(); $port = $listener.LocalEndpoint.Port; $listener.Stop()
$start = [Diagnostics.ProcessStartInfo]::new($exe)
$start.UseShellExecute = $false
if (!$UseOpenDialog) { $start.ArgumentList.Add($fixturePath) }
$start.Environment['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] = "--remote-debugging-port=$port --remote-debugging-address=127.0.0.1"
$start.Environment['WEBVIEW2_USER_DATA_FOLDER'] = $profile
$app = Start-TestApp $start $profile
# Both dialogs are native. Match their process and title before using their controls.
$dialogScript = @'
param($PidValue, $Target, $OpenTarget, $ReplacementTarget)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -Namespace LcWin -Name Api -MemberDefinition @"
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern System.IntPtr SendMessage(System.IntPtr h, int m, System.IntPtr w, string l);
[DllImport("user32.dll")] public static extern System.IntPtr SendMessage(System.IntPtr h, int m, System.IntPtr w, System.IntPtr l);
"@
$root = [Windows.Automation.AutomationElement]::RootElement
function Complete-FileDialog([string]$Title, [string]$Path) {
  $cond = New-Object Windows.Automation.AndCondition(
    (New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ProcessIdProperty, [int]$PidValue)),
    (New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::NameProperty, $Title)))
  $deadline = (Get-Date).AddSeconds(45)
  $fileNameId = if ($Title -eq '학습지 열기') { '1148' } else { '1001' }
  while ((Get-Date) -lt $deadline) {
    $dlg = $root.FindFirst([Windows.Automation.TreeScope]::Descendants, $cond)
    if (!$dlg) { Start-Sleep -Milliseconds 250; continue }
    $byIdClass = { param($id, $class) $dlg.FindFirst([Windows.Automation.TreeScope]::Descendants, (New-Object Windows.Automation.AndCondition(
      (New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::AutomationIdProperty, $id)),
      (New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ClassNameProperty, $class))))) }
    $edit = & $byIdClass $fileNameId 'Edit'
    $confirm = & $byIdClass '1' 'Button'
    if (!$edit -or !$confirm) { Start-Sleep -Milliseconds 250; continue }
    $null = [LcWin.Api]::SendMessage([IntPtr]$edit.Current.NativeWindowHandle, 0x000C, [IntPtr]::Zero, $Path)  # WM_SETTEXT
    Start-Sleep -Milliseconds 300
    $null = [LcWin.Api]::SendMessage([IntPtr]$confirm.Current.NativeWindowHandle, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero)  # BM_CLICK
    while ((Get-Date) -lt $deadline) {
      if (!$root.FindFirst([Windows.Automation.TreeScope]::Descendants, $cond)) { return 'dialog-answered' }
      Start-Sleep -Milliseconds 100
    }
    break
  }
  throw "네이티브 대화 상자를 완료하지 못했습니다. $Title"
}
if ($ReplacementTarget) {
  Complete-FileDialog '학습지 열기' $OpenTarget
  Complete-FileDialog '학습지 열기' $ReplacementTarget
}
Complete-FileDialog '편집본 저장' $Target
'@
$dialogFile = Join-Path $out ('lc-file-dialog-' + [guid]::NewGuid().ToString('N') + '.ps1')
[IO.File]::WriteAllText($dialogFile, $dialogScript, [Text.UTF8Encoding]::new($true))
try {
  $dialog = Start-Job -ScriptBlock {
    param($file, $appPid, $target, $openTarget, $replacement)
    $ErrorActionPreference = 'Stop'
    $arguments = @('-NoProfile', '-File', $file, '-PidValue', $appPid, '-Target', $target)
    if ($replacement) { $arguments += @('-OpenTarget', $openTarget, '-ReplacementTarget', $replacement) }
    & powershell.exe @arguments
    if ($LASTEXITCODE -ne 0) { throw '네이티브 대화 상자 검증 실패' }
  } -ArgumentList $dialogFile, $app.Id, $edited, $fixturePath, $replacementPath
  $driverArgs = @($port, $ops, (Split-Path $fixturePath -Leaf))
  if ($UseOpenDialog) { $driverArgs += '--open-dialog' }
  $ui = & node (Join-Path $PSScriptRoot 'desktop-edit.mjs') @driverArgs 2>&1
  $uiExit = $LASTEXITCODE
  $ui
  if ($uiExit -ne 0) {
    Receive-Job $dialog -ErrorAction Continue
    throw 'UI 조작 실패'
  }
  if (!(Wait-Job $dialog -Timeout 45) -or $dialog.State -ne 'Completed') { throw '네이티브 대화 상자 검증 실패' }
  $signals = @(Receive-Job $dialog)
  $signals
  $expectedDialogs = if ($UseOpenDialog) { 3 } else { 1 }
  if (@($signals | Where-Object { $_ -ceq 'dialog-answered' }).Count -ne $expectedDialogs) { throw '네이티브 대화 상자 확인 누락' }
  $deadline = (Get-Date).AddSeconds(30)
  while (-not (Test-Path -LiteralPath $edited) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 300 }
  if (-not (Test-Path -LiteralPath $edited)) { throw '저장본이 만들어지지 않았습니다.' }
  Start-Sleep -Seconds 1
} finally {
  try { Stop-TestApp $app $profile } finally {
    if ($dialog) { Remove-Job -Job $dialog -Force -ErrorAction SilentlyContinue }
    Remove-Item -LiteralPath $dialogFile -ErrorAction SilentlyContinue
  }
  Remove-TestProfile $profile
}
& (Join-Path $repo 'target/release/leafcanvas.exe') verify $fixturePath $edited --expect $ops --json
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
# Media under the packaged CSP: native lcmedia images must load, no CSP violation.
$mediaFixture = (Resolve-Path (Join-Path $repo 'fixtures/synthetic/media.numbers')).Path
$mediaProfile = Join-Path $out ('lc-desktop-gui-' + [guid]::NewGuid().ToString('N'))
$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0); $listener.Start(); $mediaPort = $listener.LocalEndpoint.Port; $listener.Stop()
$start = [Diagnostics.ProcessStartInfo]::new($exe)
$start.UseShellExecute = $false
$start.ArgumentList.Add($mediaFixture)
$start.Environment['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] = "--remote-debugging-port=$mediaPort --remote-debugging-address=127.0.0.1"
$start.Environment['WEBVIEW2_USER_DATA_FOLDER'] = $mediaProfile
$mediaApp = Start-TestApp $start $mediaProfile
try {
  & node (Join-Path $PSScriptRoot 'desktop-media.mjs') $mediaPort
  $mediaExit = $LASTEXITCODE
} finally {
  Stop-TestApp $mediaApp $mediaProfile
  Start-Sleep -Milliseconds 300
  Remove-TestProfile $mediaProfile
}
exit $mediaExit
