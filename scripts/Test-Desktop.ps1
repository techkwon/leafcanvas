[CmdletBinding()]
param([switch]$VerifyOnly)
$ErrorActionPreference='Stop'
$repo=Split-Path $PSScriptRoot -Parent
$env:CARGO_BUILD_JOBS='4'
$output=Join-Path $repo 'target/phase16-desktop'
$fixture=Join-Path $repo 'fixtures/synthetic/text.numbers'
$edited=Join-Path $output 'edited.numbers'
$ops=Join-Path $output 'ops.json'
$exe=Join-Path $repo 'apps/desktop/src-tauri/target/release/leafcanvas.exe'
if(!$VerifyOnly){
    New-Item -ItemType Directory -Force $output | Out-Null
    $start=[Diagnostics.ProcessStartInfo]::new($exe)
    $start.ArgumentList.Add($fixture)
    $start.UseShellExecute=$false
    $start.WindowStyle='Hidden'
    $start.Environment['WEBVIEW2_USER_DATA_FOLDER']=Join-Path $output 'profile'
    $process=[Diagnostics.Process]::Start($start)
    if($process.WaitForExit(1500)){throw "앱이 창 확인 전에 종료했습니다. 종료 코드: $($process.ExitCode)"}
    Write-Output "합성 실행 인자 표시를 확인하세요. 글/위치를 고친 뒤 $edited 에 저장하고 편집 기록을 $ops 에 보관하세요."
    Write-Output '파일 열기 대화 상자와 창 드롭도 합성 자료로 확인하세요. 종료 후 -VerifyOnly로 저장 결과를 검증하세요.'
    exit 0
}
if(!(Test-Path -LiteralPath $edited) -or !(Test-Path -LiteralPath $ops)){throw '실제 GUI 저장본 또는 편집 기록이 없습니다.'}
$parsed=Get-Content -LiteralPath $ops -Raw | ConvertFrom-Json
# The CLI is authoritative about operation semantics; require a nonempty history.
if(@($parsed).Count -eq 0){throw '편집 연산이 비었습니다.'}
& "$repo/target/release/leafcanvas.exe" verify $fixture $edited --expect $ops --json
exit $LASTEXITCODE
