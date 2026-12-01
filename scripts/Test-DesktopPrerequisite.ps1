[CmdletBinding()]
param([Parameter(Mandatory)][string]$Executable,
      [ValidateSet('Runtime','ProfileFile','FrontendStall')][string]$Fault='Runtime',
      [switch]$KeepWaiting)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
Add-Type -Namespace LcPrerequisite -Name Native -MemberDefinition @'
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] public static extern IntPtr GetParent(IntPtr window);
    [DllImport("user32.dll")] public static extern int GetDlgCtrlID(IntPtr window);
    [DllImport("user32.dll", SetLastError = true)] public static extern bool PostMessage(IntPtr window, uint message, UIntPtr wParam, IntPtr lParam);
'@
$repo = Split-Path -Parent $PSScriptRoot
$target = (Get-Item -LiteralPath "$repo/target").FullName
$work = Join-Path $target ('webview-prerequisite-' + [guid]::NewGuid().ToString('N'))
$binary = (Get-Item -LiteralPath $Executable).FullName
$emptyRuntime = Join-Path $work 'empty-runtime'
$stallFault = $Fault -eq 'FrontendStall'
if ($KeepWaiting -and !$stallFault) { throw '계속 대기 선택은 시작 지연 시험에서만 사용합니다.' }
$profilePath = Join-Path $work 'profile'
$profileFile = Join-Path $work 'profile-as-file'
$title = if ($stallFault) { 'leafcanvas 시작 지연' } else { 'leafcanvas 시작 오류' }
$controlIds = if ($KeepWaiting) { @(7) } elseif ($stallFault) { @(6) } else { @(1, 2) }
$controlNames = if ($KeepWaiting) { @('아니요', '아니오', 'No') } elseif ($stallFault) { @('예', 'Yes', '&예', '&Yes') } else { @('확인', 'OK') }
$taskButton = if ($stallFault) { "CommandButton_$($controlIds[0])" }
$output = Join-Path $work 'protected.pdf'
$workCreated = $false
$app = $null

function Start-WithPrerequisiteFault([switch]$AutomaticPdf) {
    $start = [Diagnostics.ProcessStartInfo]::new($binary)
    $start.UseShellExecute = $false
    $start.RedirectStandardError = $true
    if ($Fault -eq 'Runtime') {
        $start.Environment['WEBVIEW2_BROWSER_EXECUTABLE_FOLDER'] = $emptyRuntime
        $start.Environment['WEBVIEW2_USER_DATA_FOLDER'] = Join-Path $work 'profile'
    } else {
        $null = $start.Environment.Remove('WEBVIEW2_BROWSER_EXECUTABLE_FOLDER')
        $start.Environment['WEBVIEW2_USER_DATA_FOLDER'] = if ($stallFault) { $profilePath } else { $profileFile }
    }
    $null = $start.Environment.Remove('WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS')
    if ($stallFault) {
        $start.Environment['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] = '--blink-settings=scriptEnabled=false'
    }
    $null = $start.Environment.Remove('LC_PDF_DIAGNOSTICS')
    if ($AutomaticPdf) {
        $start.Environment['LC_PDF_DIAGNOSTICS'] = '1'
        $start.ArgumentList.Add('--export-pdf')
        $start.ArgumentList.Add("$repo/fixtures/synthetic/text.numbers")
        $start.ArgumentList.Add($output)
    }
    $process = [Diagnostics.Process]::Start($start)
    $null = $process.StandardError.ReadToEndAsync()
    $process
}

try {
    $null = New-Item -ItemType Directory -Path $work
    $workCreated = $true
    $message = if ($Fault -eq 'Runtime') {
        $null = New-Item -ItemType Directory -Path $emptyRuntime
        'Microsoft Edge WebView2 Runtime을 찾지 못했습니다.'
    } elseif ($Fault -eq 'ProfileFile') {
        [IO.File]::WriteAllText($profileFile, 'preserve-existing-profile-file')
        'WebView2 프로필 폴더를 열 수 없습니다.'
    } else {
        '파일 선택 화면이 아직 준비되지 않았습니다.'
    }
    $noticeClock = [Diagnostics.Stopwatch]::StartNew()
    $app = Start-WithPrerequisiteFault
    $root = [Windows.Automation.AutomationElement]::RootElement
    $byOwner = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ProcessIdProperty, $app.Id)
    $byTitle = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty, $title)
    $byWindow = [Windows.Automation.AndCondition]::new($byOwner, $byTitle)
    $dialog = $null
    $waitSeconds = if ($stallFault) { 45 } else { 20 }
    $deadline = [DateTime]::UtcNow.AddSeconds($waitSeconds)
    while (!$dialog -and !$app.HasExited -and [DateTime]::UtcNow -lt $deadline) {
        $dialog = $root.FindFirst([Windows.Automation.TreeScope]::Children, $byWindow)
        if (!$dialog) { Start-Sleep -Milliseconds 100 }
    }
    if (!$dialog) { throw '시험 프로세스의 한국어 WebView2 안내가 표시되지 않았습니다.' }
    $noticeClock.Stop()
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    $button = $null
    while (!$button -and !$app.HasExited -and [DateTime]::UtcNow -lt $deadline) {
        $descendants = $dialog.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition)
        $hasMessage = @($descendants | Where-Object { $_.Current.Name -like "*$message*" }).Count -gt 0
        $buttons = @($descendants | Where-Object {
            $info = $_.Current
            # Some Windows UIA providers expose a native Button as a Pane.
            # The window handle, parent, PID and native control ID are checked below.
            ($info.ControlType.Id -eq [Windows.Automation.ControlType]::Button.Id -or $info.ClassName -ceq 'Button') -and $info.IsEnabled -and
            ($info.AutomationId -in $controlIds -or ($taskButton -and $info.AutomationId -ceq $taskButton) -or
                ([string]$info.Name).Trim() -in $controlNames)
        })
        if ($hasMessage -and $buttons.Count -eq 1) { $button = $buttons[0] }
        else { Start-Sleep -Milliseconds 100 }
    }
    if (!$button) { throw 'WebView2 안내문과 확인 단추를 같은 시험 창에서 확인하지 못했습니다.' }
    $parent = [IntPtr]::new($dialog.Current.NativeWindowHandle)
    [uint32]$owner = 0
    $null = [LcPrerequisite.Native]::GetWindowThreadProcessId($parent, [ref]$owner)
    if ($owner -ne $app.Id -or $app.HasExited -or $dialog.Current.ClassName -cne '#32770') {
        throw '시험 프로세스의 안내 창을 확인하지 못했습니다.'
    }
    if ($taskButton -and $button.Current.AutomationId -ceq $taskButton) {
        # Common Controls exposes the button through UIA without a native control ID.
        if (![LcPrerequisite.Native]::PostMessage($parent, 0x0466, [UIntPtr]::new([uint32]($controlIds[0])), [IntPtr]::Zero)) {
            throw '시험 시작 지연 안내에서 단추를 누르지 못했습니다.'
        }
    } else {
        $handle = [IntPtr]::new($button.Current.NativeWindowHandle)
        $null = [LcPrerequisite.Native]::GetWindowThreadProcessId($handle, [ref]$owner)
        $command = [LcPrerequisite.Native]::GetDlgCtrlID($handle)
        if ($owner -ne $app.Id -or [LcPrerequisite.Native]::GetParent($handle) -ne $parent -or $command -notin $controlIds -or
            ![LcPrerequisite.Native]::PostMessage($parent, 0x0111, [UIntPtr]::new([uint32]$command), $handle)) {
            throw '시험 프로세스의 안내 창에서 확인 명령을 실행하지 못했습니다.'
        }
    }
    if ($KeepWaiting) {
        if ($app.WaitForExit(1500)) { throw '계속 기다리기를 선택했는데 앱이 종료됐습니다.' }
        if ($root.FindFirst([Windows.Automation.TreeScope]::Children, $byWindow)) { throw '대기 안내 창이 닫히지 않았습니다.' }
        [pscustomobject]@{
            payloadSha256 = (Get-FileHash -LiteralPath $binary).Hash
            keptWaiting = $true
        } | ConvertTo-Json -Compress
        return
    }
    if (!$app.WaitForExit(10000) -or $app.ExitCode -ne 1) { throw '안내를 닫은 뒤 종료 코드가 일치하지 않습니다.' }
    $app.Dispose()
    $app = $null

    if ($stallFault) {
        $profilePath = Join-Path $work 'automatic-profile'
    }

    [IO.File]::WriteAllText($output, 'preserve-existing-output')
    $app = Start-WithPrerequisiteFault -AutomaticPdf
    $autoWait = if ($stallFault) { 140000 } else { 10000 }
    $autoFailure = if ($stallFault) { 48 } else { 49 }
    $autoOwner = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ProcessIdProperty, $app.Id)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (!$app.WaitForExit(250) -and $clock.ElapsedMilliseconds -lt $autoWait) {
        $dialogs = $root.FindAll([Windows.Automation.TreeScope]::Children, $autoOwner)
        if ($dialogs | Where-Object { $_.Current.Name -in @('leafcanvas 시작 오류', 'leafcanvas 시작 지연') }) {
            throw '자동 PDF의 시작 단계에서 대화상자가 표시됐습니다.'
        }
    }
    if (!$app.HasExited -or $app.ExitCode -ne $autoFailure) {
        $observedExit = if ($app.HasExited) { $app.ExitCode } else { '미종료' }
        throw "자동 PDF의 시작 실패 코드가 일치하지 않습니다. 예상=$autoFailure 실제=$observedExit 경과=$($clock.ElapsedMilliseconds)ms"
    }
    if ([IO.File]::ReadAllText($output) -cne 'preserve-existing-output') { throw '기존 PDF 출력 위치가 변경됐습니다.' }
    if ($Fault -eq 'ProfileFile' -and [IO.File]::ReadAllText($profileFile) -cne 'preserve-existing-profile-file') {
        throw '기존 프로필 위치의 파일이 변경됐습니다.'
    }

    [pscustomobject]@{
        payloadSha256 = (Get-FileHash -LiteralPath $binary).Hash
        missingRuntimeDialog = ($Fault -eq 'Runtime')
        invalidProfileDialog = ($Fault -eq 'ProfileFile')
        startupDelayDialog = $stallFault
        interactiveExitCode = 1
        interactiveNoticeMs = $noticeClock.ElapsedMilliseconds
        automaticPdfExitCode = $autoFailure
        automaticDialogAbsent = $true
        automaticExitMs = $clock.ElapsedMilliseconds
        existingOutputPreserved = $true
    } | ConvertTo-Json -Compress
} finally {
    if ($app) {
        if (!$app.HasExited) { $app.Kill($true); $null = $app.WaitForExit(5000) }
        $app.Dispose()
    }
    if ($workCreated -and (Test-Path -LiteralPath $work)) {
        $owned = Get-Item -LiteralPath $work -Force
        if (!$owned.PSIsContainer -or $owned.LinkType -or $owned.Parent.FullName -ine $target -or
            $owned.Name -notmatch '^webview-prerequisite-[a-f0-9]{32}$') { throw '시험 폴더 경계 오류' }
        Remove-Item -LiteralPath $owned.FullName -Recurse -Force
    }
}
