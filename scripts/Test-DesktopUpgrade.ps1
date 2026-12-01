[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$PreviousInstaller,
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$PreviousVersion,
    [Parameter(Mandatory)][string]$NextInstaller,
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$NextVersion,
    [string]$ArchiveTool,
    [switch]$SameVersion,
    [switch]$Interactive,
    # Longest wait, in seconds, for a security notice that stays on screen. An unanswered notice closed after about 180 seconds.
    [ValidateRange(30, 1800)][int]$SecurityHoldSeconds = 300
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
. "$PSScriptRoot/Measure-Export.ps1"
$versionOrder = ([version]$NextVersion).CompareTo([version]$PreviousVersion)
if ($SameVersion -and $versionOrder -ne 0) { throw '동일 버전 시험에는 두 설치 파일의 버전이 같아야 합니다.' }
if (!$SameVersion -and $versionOrder -le 0) { throw '이전 버전보다 높은 설치 파일을 지정하세요.' }
if (!$ArchiveTool) {
    $ArchiveTool = "$repo/target/tools/7zip/full/7z.exe"
    if (!(Test-Path -LiteralPath $ArchiveTool -PathType Leaf)) {
        $ArchiveTool = (Get-Command 7z -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source
    }
}
if (!$ArchiveTool) { throw '설치 파일 검증에는 7-Zip이 필요합니다.' }

$target = Get-LcCanonicalPath "$repo/target"
$testDirectory = Join-Path $target ('lc-nsis-upgrade-' + [guid]::NewGuid().ToString('N'))
$install = Join-Path $testDirectory 'installed app'
$binary = Join-Path $install 'leafcanvas.exe'
$uninstaller = Join-Path $install 'uninstall.exe'
$userFiles = Join-Path $testDirectory 'worksheet'
$saved = Join-Path $userFiles 'gui-edited.numbers'
$noticeName = 'THIRD-PARTY-NOTICES.txt'
$registration = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\leafcanvas'
$manufacturer = 'HKCU:\Software\leafcanvas'
$product = "$manufacturer\leafcanvas"
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$installerPending = $false
$securityHolds = 0
$securityBlocked = $false
$blockedMessage = '보안 프로그램(AhnLab V3)의 프로그램 실행 알림이 시험 프로그램의 실행을 차단했습니다. 알림에 답하지 않으면 약 3분 뒤 차단됩니다.'
$guarded = @($registration, $manufacturer,
    'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\leafcanvas',
    'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\leafcanvas',
    'HKCU:\Software\Classes\AppUserModelId\dev.leafcanvas.desktop',
    'HKCU:\Software\Classes\AppUserModelId\leafcanvas')

function Assert-NoMachineInstallation {
    foreach ($root in 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall',
                     'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall') {
        $registeredProducts = @(Get-ChildItem -LiteralPath $root | Where-Object { $_.GetValue('DisplayName') -eq 'leafcanvas' })
        if ($registeredProducts.Count) { throw '시험에서 건드릴 수 없는 컴퓨터 범위의 leafcanvas 설치가 있습니다.' }
    }
}

function Assert-NoExistingInstallation {
    Assert-NoMachineInstallation
    if (@($guarded | Where-Object { Test-Path -LiteralPath $_ }).Count -or
        (Get-ItemProperty -LiteralPath $runKey -Name 'leafcanvas' -ErrorAction SilentlyContinue) -or
        (Test-Path -LiteralPath "$env:LOCALAPPDATA/leafcanvas") -or
        (Test-Path -LiteralPath "$env:LOCALAPPDATA/Programs/leafcanvas") -or
        (Get-Process -Name leafcanvas -ErrorAction SilentlyContinue)) {
        throw '기존 leafcanvas 설치 또는 실행을 확인했습니다. 설치 시험을 시작할 수 없습니다.'
    }
}

function Read-TestBundle([string]$Path, [string]$Version, [string]$Stage) {
    $setup = (Resolve-Path -LiteralPath $Path).Path
    if ((Split-Path -Leaf $setup) -ine "leafcanvas_${Version}_x64-setup.exe") { throw '설치 파일 이름과 버전이 일치하지 않습니다.' }
    $sha = (Get-FileHash -LiteralPath $setup).Hash
    $extract = Join-Path $testDirectory "nsis-$Stage"
    $null = New-Item -ItemType Directory -Path $extract
    & $ArchiveTool x $setup "-o$extract" 'leafcanvas.exe' $noticeName -y *> $null
    if ($LASTEXITCODE -ne 0 -or (Get-FileHash -LiteralPath $setup).Hash -ne $sha) {
        throw '확인할 설치 파일을 추출하지 못했습니다.'
    }
    $payload = Join-Path $extract 'leafcanvas.exe'
    $info = (Get-Item -LiteralPath $payload).VersionInfo
    $embeddedVersion = [version]::new($info.FileMajorPart, $info.FileMinorPart, $info.FileBuildPart)
    if ($embeddedVersion -ne [version]$Version) { throw '실행 파일의 Windows 버전 정보가 일치하지 않습니다.' }
    [pscustomobject]@{
        Path = $setup; Version = $Version; Sha = $sha
        PayloadSha = (Get-FileHash -LiteralPath $payload).Hash
        NoticesSha = (Get-FileHash -LiteralPath (Join-Path $extract $noticeName)).Hash
    }
}

function Wait-WizardControl([Diagnostics.Process]$Process, [Windows.Automation.ControlType]$Type, [string[]]$Names) {
    $root = [Windows.Automation.AutomationElement]::RootElement
    $byOwner = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ProcessIdProperty, $Process.Id)
    $byType = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ControlTypeProperty, $Type)
    $deadline = (Get-Date).AddSeconds(25)
    while (!$Process.HasExited -and (Get-Date) -lt $deadline) {
        $windows = $root.FindAll([Windows.Automation.TreeScope]::Children, $byOwner)
        foreach ($window in $windows) {
            if ($window.Current.Name -notlike 'leafcanvas 설치*' -or $window.Current.ClassName -ne '#32770') { continue }
            $visible = @($window.FindAll([Windows.Automation.TreeScope]::Descendants, $byType) | Where-Object {
                $_.Current.IsEnabled -and !$_.Current.IsOffscreen
            })
            $controls = @($visible | Where-Object {
                $actual = $_.Current.Name
                @($Names | Where-Object { $actual -like $_ }).Count
            })
            if ($controls.Count -eq 1) { return $controls[0] }
            if ($controls.Count -gt 1) { throw "시험 화면에 같은 컨트롤이 여러 개 있습니다. $Names" }
        }
        Start-Sleep -Milliseconds 100
    }
    if ($Type.Id -eq [Windows.Automation.ControlType]::Button.Id) {
        Write-Verbose ('시험 설치 화면에서 확인한 단추. ' + (($visible | ForEach-Object { $_.Current.Name }) -join ', '))
    }
    throw "시험 설치 화면을 확인하지 못했습니다. $Names"
}

function Get-OwnedControlHandle([Diagnostics.Process]$Process, [Windows.Automation.AutomationElement]$Control) {
    $handle = [IntPtr]::new($Control.Current.NativeWindowHandle)
    [uint32]$owner = 0
    $null = [LcUpgrade.Native]::GetWindowThreadProcessId($handle, [ref]$owner)
    if ($owner -ne $Process.Id) { throw '설치 컨트롤이 시험 프로세스 소유가 아닙니다.' }
    $handle
}

function Click-OwnedControl([Diagnostics.Process]$Process, [Windows.Automation.AutomationElement]$Control) {
    $handle = Get-OwnedControlHandle $Process $Control
    if (![LcUpgrade.Native]::PostMessage($handle, 0x00F5, [UIntPtr]::Zero, [IntPtr]::Zero)) {
        throw '시험 프로세스의 설치 컨트롤을 누르지 못했습니다.'
    }
}

function Get-WizardCheck([Diagnostics.Process]$Process, [Windows.Automation.AutomationElement]$Control) {
    $handle = Get-OwnedControlHandle $Process $Control
    $state = [UIntPtr]::Zero
    $received = [LcUpgrade.Native]::SendMessageTimeout($handle, 0x00F0, [UIntPtr]::Zero, [IntPtr]::Zero, 2, 1000, [ref]$state)
    if ($received -eq [IntPtr]::Zero -or $state.ToUInt64() -gt 1) { throw '설치 옵션 상태를 확인하지 못했습니다.' }
    [bool]$state.ToUInt64()
}

function Set-WizardCheck([Diagnostics.Process]$Process, [Windows.Automation.AutomationElement]$Control, [bool]$Checked) {
    if ((Get-WizardCheck $Process $Control) -eq $Checked) { return }
    Click-OwnedControl $Process $Control
    $deadline = (Get-Date).AddSeconds(3)
    while ((Get-Date) -lt $deadline) {
        if ((Get-WizardCheck $Process $Control) -eq $Checked) { return }
        Start-Sleep -Milliseconds 100
    }
    throw '설치 옵션을 지정한 상태로 바꾸지 못했습니다.'
}

function Click-WizardButton([Diagnostics.Process]$Process, [string]$Name) {
    Write-Verbose "시험 설치 단추 확인. $Name"
    Click-OwnedControl $Process (Wait-WizardControl $Process ([Windows.Automation.ControlType]::Button) $Name)
}

function Close-UpgradeWizard([Diagnostics.Process]$Process) {
    $finish = Wait-WizardControl $Process ([Windows.Automation.ControlType]::Button) '마침'
    $handle = Get-OwnedControlHandle $Process $finish
    $parent = [LcUpgrade.Native]::GetParent($handle)
    $command = [LcUpgrade.Native]::GetDlgCtrlID($handle)
    [uint32]$owner = 0
    $null = [LcUpgrade.Native]::GetWindowThreadProcessId($parent, [ref]$owner)
    if ($owner -ne $Process.Id -or $command -ne 1 -or
        ![LcUpgrade.Native]::PostMessage($parent, 0x0111, [UIntPtr]::new([uint32]$command), $handle)) {
        throw '시험 설치 화면의 마침 명령을 확인하지 못했습니다.'
    }
}

function Complete-UpgradeWizard([Diagnostics.Process]$Process) {
    $text = [Windows.Automation.ControlType]::Text
    $radio = [Windows.Automation.ControlType]::RadioButton
    $checkBox = [Windows.Automation.ControlType]::CheckBox
    $null = Wait-WizardControl $Process $text '*설치를 시작합니다*'
    Click-WizardButton $Process '다음*'
    $removeLabel = if ($SameVersion) { 'leafcanvas 제거하기' } else { '설치하기 전에 제거하기' }
    $keepLabel = if ($SameVersion) { '컴포넌트 추가 및 재설치' } else { '제거하지 않기' }
    $remove = Wait-WizardControl $Process $radio $removeLabel
    $keep = Wait-WizardControl $Process $radio $keepLabel
    Set-WizardCheck $Process $keep $true
    if (Get-WizardCheck $Process $remove) {
        throw '기존 설치를 유지하는 선택을 확인하지 못했습니다.'
    }
    Click-WizardButton $Process '다음*'

    $null = Wait-WizardControl $Process $text '설치 위치 선택'
    $directory = Wait-WizardControl $Process ([Windows.Automation.ControlType]::Edit) '*'
    $shownPath = $directory.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value
    if ($shownPath -ine $install -or (Get-LcCanonicalPath $shownPath) -ine $install) {
        throw '설치 화면이 이전 시험 경로를 복원하지 못했습니다.'
    }
    $proceed = Wait-WizardControl $Process ([Windows.Automation.ControlType]::Button) @('설치*', '다음*')
    Click-OwnedControl $Process $proceed
    $null = Wait-WizardControl $Process $text '설치 완료'
    Click-WizardButton $Process '다음*'

    foreach ($label in 'leafcanvas 실행하기*','바탕화면 바로가기 만들기') {
        $box = Wait-WizardControl $Process $checkBox $label
        Set-WizardCheck $Process $box $false
    }
    Close-UpgradeWizard $Process
}

function Test-SecurityHold {
    # AhnLab V3 can hold a newly written program (the installed files or the
    # uninstaller's temporary copy) behind its "프로그램 실행 알림" window and,
    # left unanswered for about 180 seconds, refuse the launch. The test only observes the window.
    $root = [Windows.Automation.AutomationElement]::RootElement
    foreach ($owner in Get-Process -Name V3UI -ErrorAction SilentlyContinue) {
        $byOwner = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ProcessIdProperty, $owner.Id)
        foreach ($window in $root.FindAll([Windows.Automation.TreeScope]::Children, $byOwner)) {
            if ($window.Current.Name -like '프로그램 실행 알림*') { return $true }
        }
    }
    $false
}

function Wait-HeldStep([scriptblock]$Done, [int]$Seconds) {
    # The ordinary limit counts only the time in which nothing holds the step:
    # it starts again when the security notice leaves the screen. A notice
    # that stays is given $SecurityHoldSeconds at most.
    $total = [Diagnostics.Stopwatch]::StartNew()
    $quiet = [Diagnostics.Stopwatch]::StartNew()
    $held = $false
    while (!(& $Done)) {
        if (Test-SecurityHold) { $held = $true; $quiet.Restart() }
        if ($quiet.Elapsed.TotalSeconds -ge $Seconds -or $total.Elapsed.TotalSeconds -ge $SecurityHoldSeconds + $Seconds) {
            return [pscustomobject]@{ Done = $false; Held = $held }
        }
    }
    [pscustomobject]@{ Done = $true; Held = ($held -or (Test-SecurityHold)) }
}

function Invoke-Installer([string]$Path, [string]$Arguments, [switch]$ShowWizard) {
    if (Get-Process -Name leafcanvas -ErrorAction SilentlyContinue) {
        throw '실행 중인 leafcanvas가 있어 시험 설치 또는 제거를 중단했습니다.'
    }
    $start = [Diagnostics.ProcessStartInfo]::new($Path)
    $start.UseShellExecute = $false
    $start.WindowStyle = if ($ShowWizard) { 'Normal' } else { 'Hidden' }
    $start.Arguments = $Arguments
    $launch = [LcUpgrade.ProcessLauncher]::StartAsync($start)
    $created = Wait-HeldStep { [Threading.Tasks.Task]::WaitAny(@($launch), 200) -ge 0 } 30
    if (!$created.Done) {
        $script:installerPending = $true
        $reason = if ($created.Held) { ' 보안 프로그램의 실행 알림이 프로세스를 보류했습니다.' } else { '' }
        throw "Windows의 시험 설치 또는 제거 프로세스 생성이 30초 안에 끝나지 않았습니다.$reason 시험 경로를 보존합니다. $testDirectory"
    }
    $held = $created.Held
    try { $process = $launch.GetAwaiter().GetResult() }
    catch {
        if (!$held) { throw }
        # A program the notice has blocked is refused again on the next launch,
        # so the step is not repeated.
        $script:securityBlocked = $true
        throw "$blockedMessage $(Split-Path -Leaf $Path)"
    }
    $code = $null
    try {
        if ($ShowWizard) { Complete-UpgradeWizard $process }
        $finished = Wait-HeldStep { $process.WaitForExit(200) } 60
        if ($finished.Held) { $held = $true }
        if (!$finished.Done) {
            $process.Refresh()
            Write-Verbose "시험 설치 프로세스의 남은 창. $($process.MainWindowTitle)"
            $reason = if ($held) { ' 보안 프로그램의 실행 알림이 프로세스를 보류했습니다.' } else { '' }
            throw "시험 설치 또는 제거가 제한 시간 안에 끝나지 않았습니다.$reason"
        }
        $code = $process.ExitCode
    } finally {
        try {
            if (!$process.HasExited) {
                $script:installerPending = $true
                $process.Kill($true)
                # WaitForExit observes this process, while NSIS descendants may still be running.
                $null = $process.WaitForExit(5000)
            }
        } finally { $process.Dispose() }
    }
    if ($held) { $script:securityHolds++ }
    if ($code -eq 0) { return }
    if ($held) {
        $script:securityBlocked = $true
        throw "$blockedMessage $(Split-Path -Leaf $Path) (종료 코드 $code)"
    }
    throw "시험 설치 또는 제거 종료 코드 $code"
}

function Remove-BlockedTestInstallation {
    # The uninstaller could not run. Only this test's own registration, setting
    # and files are removed, after the same ownership checks as the normal path.
    $entry = Get-ItemProperty -LiteralPath $registration -ErrorAction SilentlyContinue
    if (($entry -and ($entry.InstallLocation.Trim('"') -ine $install -or $entry.UninstallString.Trim('"') -ine $uninstaller)) -or
        (Get-LcCanonicalPath $install) -ine $install) { throw '시험 폴더 밖의 설치를 제거할 수 없습니다.' }
    if ($entry) { Remove-Item -LiteralPath $registration -Recurse }
    if (Test-Path -LiteralPath $product) {
        $key = Get-Item -LiteralPath $product
        if ($key.GetValue('') -ine $install -or $key.SubKeyCount -or
            @($key.GetValueNames() | Where-Object { $_ -cnotin '', 'Installer Language' }).Count) {
            throw '시험 설치 외의 설정 항목을 제거할 수 없습니다.'
        }
        Remove-Item -LiteralPath $product
    }
    if (Test-Path -LiteralPath $manufacturer) {
        $key = Get-Item -LiteralPath $manufacturer
        if (!$key.SubKeyCount -and !$key.ValueCount) { Remove-Item -LiteralPath $manufacturer }
    }
    if (Test-Path -LiteralPath $install) { [IO.Directory]::Delete($install, $true) }
    Assert-NoExistingInstallation
}

function Assert-Installed($Bundle) {
    $entry = Get-ItemProperty -LiteralPath $registration
    $location = (Get-Item -LiteralPath $product).GetValue('')
    if ($entry.DisplayName -cne 'leafcanvas' -or $entry.DisplayVersion -ne $Bundle.Version -or
        $entry.InstallLocation.Trim('"') -ine $install -or $entry.UninstallString.Trim('"') -ine $uninstaller -or
        $location -ine $install -or (Get-LcCanonicalPath $install) -ine $install -or
        (Get-FileHash -LiteralPath $binary).Hash -ne $Bundle.PayloadSha -or
        (Get-FileHash -LiteralPath (Join-Path $install $noticeName)).Hash -ne $Bundle.NoticesSha) {
        throw '설치 경로, 버전, 실행 파일 또는 고지가 일치하지 않습니다.'
    }
}

function Remove-TestInstallation {
    $entry = Get-ItemProperty -LiteralPath $registration -ErrorAction SilentlyContinue
    if (($entry -and ($entry.InstallLocation.Trim('"') -ine $install -or $entry.UninstallString.Trim('"') -ine $uninstaller)) -or
        (Get-LcCanonicalPath $install) -ine $install) { throw '시험 폴더 밖의 설치를 제거할 수 없습니다.' }
    if (Test-Path -LiteralPath $uninstaller -PathType Leaf) {
        # Preserve the Windows jump list and user data while removing the test package.
        Invoke-Installer $uninstaller '/S /UPDATE'
        $deadline = (Get-Date).AddSeconds(30)
        while (((Test-Path -LiteralPath $registration) -or (Test-Path -LiteralPath $uninstaller)) -and (Get-Date) -lt $deadline) {
            Start-Sleep -Milliseconds 200
        }
    }
    if ((Test-Path -LiteralPath $registration) -or (Test-Path -LiteralPath $binary)) { throw '시험 설치의 파일 또는 등록이 남았습니다.' }
    if (Test-Path -LiteralPath $product) {
        $key = Get-Item -LiteralPath $product
        if ($key.GetValue('') -ine $install -or $key.SubKeyCount -or
            @($key.GetValueNames() | Where-Object { $_ -cnotin '', 'Installer Language' }).Count) {
            throw '시험 설치 외의 설정 항목을 제거할 수 없습니다.'
        }
        Remove-Item -LiteralPath $product
    }
    if (Test-Path -LiteralPath $manufacturer) {
        $key = Get-Item -LiteralPath $manufacturer
        if (!$key.SubKeyCount -and !$key.ValueCount) { Remove-Item -LiteralPath $manufacturer }
    }
    if (Test-Path -LiteralPath $install) { [IO.Directory]::Delete($install) }
    Assert-NoExistingInstallation
}

function Reserve-UpgradeTest([string]$Root, [long]$BootTicks) {
    # A launch without a returned handle can stay pending until Windows restarts.
    $marker = Join-Path $Root "desktop-upgrade-$BootTicks.active"
    try { $reservation = [IO.File]::Open($marker, 'CreateNew', 'Write', 'None') }
    catch [IO.IOException] {
        if (Test-Path -LiteralPath $marker) { throw '이번 Windows 시작에서 실행 중이거나 종료를 확인하지 못한 설치 시험이 있습니다.' }
        throw
    }
    $reservation.Dispose()
    return $marker
}

Assert-NoExistingInstallation
Add-Type -TypeDefinition @'
using System.Diagnostics;
using System.Threading.Tasks;

namespace LcUpgrade
{
    public static class ProcessLauncher
    {
        public static Task<Process> StartAsync(ProcessStartInfo start) =>
            Task.Run(() => Process.Start(start) ?? throw new System.InvalidOperationException("Installer process was not started."));
    }
}
'@
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
if ($Interactive) {
    Add-Type -Namespace LcUpgrade -Name Native -MemberDefinition @'
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] public static extern IntPtr GetParent(IntPtr window);
    [DllImport("user32.dll")] public static extern int GetDlgCtrlID(IntPtr window);
    [DllImport("user32.dll", SetLastError = true)] public static extern bool PostMessage(IntPtr window, uint message, UIntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll", SetLastError = true)] public static extern IntPtr SendMessageTimeout(IntPtr window, uint message, UIntPtr wParam, IntPtr lParam, uint flags, uint timeout, out UIntPtr result);
'@
}
$null = New-Item -ItemType Directory -Path $testDirectory
$previous = Read-TestBundle $PreviousInstaller $PreviousVersion 'previous'
$next = Read-TestBundle $NextInstaller $NextVersion 'next'
if ($previous.PayloadSha -eq $next.PayloadSha) { throw '비교할 두 설치 파일의 실행 파일이 같습니다.' }
Assert-NoExistingInstallation
$boot = (Get-CimInstance -ClassName Win32_OperatingSystem).LastBootUpTime.ToUniversalTime().Ticks
$upgradeReservation = Reserve-UpgradeTest $target $boot
try {
    # NSIS reads the unquoted /D value all the way to the end of the command line.
    if ((Get-FileHash -LiteralPath $previous.Path).Hash -ne $previous.Sha) { throw '이전 버전 설치 파일이 검증 중 바뀌었습니다.' }
    Invoke-Installer $previous.Path "/S /NS /D=$install"
    Assert-Installed $previous
    & pwsh -NoProfile -File "$PSScriptRoot/Test-DesktopGui.ps1" -Executable $binary -OutputDirectory $userFiles -UseOpenDialog | Out-Host
    if ($LASTEXITCODE -ne 0) { throw '이전 버전의 합성 학습지 저장 검증 실패' }
    $savedSha = (Get-FileHash -LiteralPath $saved).Hash

    # Omitting /D tests the installer's own restoration of the previous directory.
    Assert-Installed $previous
    if ((Get-FileHash -LiteralPath $next.Path).Hash -ne $next.Sha) { throw '다음 버전 설치 파일이 검증 중 바뀌었습니다.' }
    if ($Interactive) {
        Assert-NoMachineInstallation
        Invoke-Installer $next.Path '/NS' -ShowWizard
    }
    else { Invoke-Installer $next.Path '/S /NS' }
    Assert-Installed $next
    if ((Get-FileHash -LiteralPath $saved).Hash -ne $savedSha) { throw '업그레이드 과정에서 합성 편집본이 바뀌었습니다.' }
    & pwsh -NoProfile -File "$PSScriptRoot/Test-DesktopLifecycle.ps1" -Executable $binary -SavedFixture $saved | Out-Host
    if ($LASTEXITCODE -ne 0) { throw '새 버전의 합성 편집본 재열기 검증 실패' }
} finally {
    try {
        if (!$installerPending) {
            try { Remove-TestInstallation }
            catch {
                if (!$securityBlocked -or $installerPending) { throw }
                $blockedError = $_
                Remove-BlockedTestInstallation
                throw $blockedError
            }
        }
    } finally {
        if (!$installerPending) { Remove-Item -LiteralPath $upgradeReservation }
    }
}

if ((Get-FileHash -LiteralPath $saved).Hash -ne $savedSha -or
    (Get-FileHash -LiteralPath $previous.Path).Hash -ne $previous.Sha -or
    (Get-FileHash -LiteralPath $next.Path).Hash -ne $next.Sha) { throw '시험 종료 뒤 편집본 또는 설치 파일 해시가 바뀌었습니다.' }
$mode = if ($Interactive) { 'wizard-in-place' } else { 'silent' }
[pscustomobject]@{
    passed = $true; mode = $mode; previousVersion = $previous.Version; nextVersion = $next.Version
    previousInstallerSha = $previous.Sha; nextInstallerSha = $next.Sha
    previousPayloadSha = $previous.PayloadSha; nextPayloadSha = $next.PayloadSha
    restoredInstallDirectory = $true; savedWorksheetReopened = $true
    worksheetPreservedAfterUninstall = $true; cleanupMode = 'update'; uninstallAndCleanup = $true
    securityHolds = $securityHolds
} | ConvertTo-Json
