[CmdletBinding()]
param([switch]$ReopenSavedFixture, [string]$Executable, [string]$SavedFixture)

# Exercise the Windows window-close path on an authored fixture only.
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
if (!$Executable) { $Executable = Join-Path $repo 'apps/desktop/src-tauri/target/release/leafcanvas.exe' }
$exe = (Resolve-Path -LiteralPath $Executable).Path
$fixtureRelative = if ($ReopenSavedFixture) { 'target/phase16-desktop/gui-edited.numbers' } else { 'fixtures/synthetic/text.numbers' }
if ($SavedFixture) {
    . "$PSScriptRoot/Measure-Export.ps1" -Executable $exe
    $target = Get-LcCanonicalPath (Join-Path $repo 'target')
    $fixture = Get-LcCanonicalPath $SavedFixture
    $sampleRoots = @((Join-Path $repo 'samples'), $env:LEAFCANVAS_SAMPLES) | Where-Object { $_ }
    if (!(Test-LcWithin $fixture $target) -or (Split-Path -Leaf $fixture) -cne 'gui-edited.numbers' -or
        @($sampleRoots | Where-Object { Test-LcWithin $fixture (Get-LcCanonicalPath $_) }).Count -or
        !(Test-Path -LiteralPath $fixture -PathType Leaf)) {
        throw '저장소 target 아래의 합성 GUI 저장본을 지정하세요.'
    }
    $ReopenSavedFixture = $true
} else {
    $fixture = (Resolve-Path -LiteralPath (Join-Path $repo $fixtureRelative)).Path
}
$node = (Get-Command node.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
$workspaceTarget = (Resolve-Path -LiteralPath (Join-Path $repo 'target')).Path
$profile = Join-Path $workspaceTarget ('desktop-lifecycle-' + [guid]::NewGuid().ToString('N'))

function Receive-Stage([Diagnostics.Process]$Driver, [string]$Expected, [int]$TimeoutMs) {
    $line = $Driver.StandardOutput.ReadLineAsync()
    if (!$line.Wait($TimeoutMs)) { throw "수명주기 검증 신호 대기 시간 초과: $Expected" }
    if ($line.Result -cne $Expected) { throw "수명주기 검증 신호 불일치: $Expected" }
}

$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
$listener.Start()
try { $port = $listener.LocalEndpoint.Port } finally { $listener.Stop() }

$start = [Diagnostics.ProcessStartInfo]::new($exe)
$start.UseShellExecute = $false
$start.ArgumentList.Add($fixture)
$start.Environment['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] = "--remote-debugging-port=$port --remote-debugging-address=127.0.0.1"
$start.Environment['WEBVIEW2_USER_DATA_FOLDER'] = $profile
$driverStart = [Diagnostics.ProcessStartInfo]::new($node)
$driverStart.UseShellExecute = $false
$driverStart.CreateNoWindow = $true
$driverStart.WindowStyle = 'Hidden'
$driverStart.RedirectStandardOutput = $true
$driverStart.RedirectStandardError = $true
$driverStart.ArgumentList.Add((Join-Path $PSScriptRoot 'desktop-lifecycle.mjs'))
$driverStart.ArgumentList.Add([string]$port)
if ($ReopenSavedFixture) { $driverStart.ArgumentList.Add('--reopen-saved-fixture') }

$app = $null
$driver = $null
$driverError = $null
try {
    $app = [Diagnostics.Process]::Start($start)
    $driver = [Diagnostics.Process]::Start($driverStart)
    $driverError = $driver.StandardError.ReadToEndAsync()
    Receive-Stage $driver 'edited' 60000
    $app.Refresh()
    if (!$app.CloseMainWindow()) { throw '첫 번째 Windows 닫기 요청을 보낼 수 없습니다.' }

    Receive-Stage $driver 'cancelled' 30000
    $app.Refresh()
    if ($app.HasExited) { throw '닫기 취소 뒤 앱이 종료되었습니다.' }
    if (!$app.CloseMainWindow()) { throw '두 번째 Windows 닫기 요청을 보낼 수 없습니다.' }

    Receive-Stage $driver 'discarded' 30000
    if (!$driver.WaitForExit(5000) -or $driver.ExitCode -ne 0) { throw '화면 검증이 정상 종료되지 않았습니다.' }
    if (!$app.WaitForExit(10000) -or $app.ExitCode -ne 0) { throw '변경을 버리고 닫은 뒤 앱이 정상 종료되지 않았습니다.' }
    $result = [ordered]@{ closeCancelled = $true; editPreserved = $true; discardClosedWindow = $true }
    if ($ReopenSavedFixture) { $result.savedFixtureReopened = $true }
    [pscustomobject]$result | ConvertTo-Json -Compress
} catch {
    if ($driverError -and $driverError.IsCompleted -and $driverError.Result) { Write-Warning $driverError.Result.Trim() }
    throw
} finally {
    foreach ($process in @($driver, $app)) {
        if (!$process) { continue }
        if (!$process.HasExited) { $process.Kill($true); $null = $process.WaitForExit(5000) }
        $process.Dispose()
    }
    if (Test-Path -LiteralPath $profile) {
        $profileItem = Get-Item -LiteralPath $profile
        if ($profileItem.Parent.FullName -ceq $workspaceTarget -and !$profileItem.LinkType) {
            Remove-Item -LiteralPath $profileItem.FullName -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}
