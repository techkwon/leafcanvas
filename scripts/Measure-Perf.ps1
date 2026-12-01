[CmdletBinding()]
param([switch]$HostChecks)
$ErrorActionPreference='Stop'
if ($HostChecks -and $env:LEAFCANVAS_WEB_PHASES -eq 'blob') {
    throw 'Blob 읽기 진단에는 local-samples --perf-host web을 사용하세요.'
}
$repo=Split-Path $PSScriptRoot -Parent
$env:CARGO_BUILD_JOBS='4'
$runner=Join-Path $repo 'target/release/xtask.exe'
$reportPath=Join-Path $repo 'target/phase18-perf.json'
$artifactPath=Join-Path $repo 'target/phase18-perf-artifacts.json'
$localPath=Join-Path $repo 'target/phase18-local-perf.json'
$hostPath=Join-Path $repo 'target/phase18-host-perf.json'
'[]' | Set-Content -LiteralPath $reportPath -Encoding utf8
'{"verified":false}' | Set-Content -LiteralPath $artifactPath -Encoding utf8

function Get-PerfArtifacts {
    $raw = & node "$PSScriptRoot/perf-size.mjs" 2>$null
    if ($LASTEXITCODE -ne 0) { throw '성능 측정용 CLI, 실행기, 설치 파일과 웹 빌드를 먼저 준비하세요.' }
    $raw | ConvertFrom-Json
}

try { $before = Get-PerfArtifacts }
catch {
    if ($HostChecks) { throw }
    $before = $null
}
$previousDesktop = $env:LEAFCANVAS_DESKTOP_EXE
$desktopSha = $null
$desktop = $null
$temp = $null
$hostRows = @()
$hostExit = 1
try {
    if ($HostChecks) {
        . "$PSScriptRoot/Measure-Export.ps1"
        $archiveTool = "$repo/target/tools/7zip/full/7z.exe"
        if (!(Test-Path -LiteralPath $archiveTool -PathType Leaf)) {
            $archiveTool = (Get-Command 7z -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source
        }
        if (!$archiveTool) { throw '호스트 성능 검증에는 설치 파일을 풀 7-Zip이 필요합니다.' }
        $installer = Join-Path "$repo/apps/desktop/src-tauri/target/release/bundle/nsis" $before.installer_name
        $tempRoot = Get-LcCanonicalPath "$repo/target"
        $candidate = Join-Path $tempRoot ('lc-perf-payload-' + [guid]::NewGuid().ToString('N'))
        $null = New-Item -ItemType Directory -Path $candidate
        $temp = $candidate
        & $archiveTool x $installer "-o$temp" 'leafcanvas.exe' -y *> $null
        $desktop = Join-Path $temp 'leafcanvas.exe'
        if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $desktop -PathType Leaf) -or
            (Get-FileHash -LiteralPath $installer).Hash -ne $before.installer_sha256) {
            throw '측정할 설치 파일에서 Windows 실행 파일을 확인하지 못했습니다.'
        }
        $desktopSha = (Get-FileHash -LiteralPath $desktop).Hash
        if ($previousDesktop) {
            if (!(Test-Path -LiteralPath $previousDesktop -PathType Leaf)) { throw '지정한 Windows 실행 파일이 없습니다.' }
            if ((Get-FileHash -LiteralPath $previousDesktop).Hash -ne $desktopSha) {
                # The old invocation used the pre-bundle build, which has a different Tauri marker.
                & node "$PSScriptRoot/check-bundle-binary.mjs" $previousDesktop $desktop *> $null
                if ($LASTEXITCODE -ne 0) { throw '지정한 Windows 실행 파일이 현재 NSIS 설치 파일의 실행 파일과 다릅니다.' }
            }
        }
        $env:LEAFCANVAS_DESKTOP_EXE = $desktop
    }

    # Only the permitted local-samples commands read samples or produce temporary exports.
    '[]' | Set-Content -LiteralPath $localPath -Encoding utf8
    & $runner local-samples --perf
    $localExit = $LASTEXITCODE
    $local = @(Get-Content -LiteralPath $localPath -Raw | ConvertFrom-Json)
    if ($HostChecks) {
        '[]' | Set-Content -LiteralPath $hostPath -Encoding utf8
        & $runner local-samples --perf-host
        $hostExit = $LASTEXITCODE
        $hostRows = @(Get-Content -LiteralPath $hostPath -Raw | ConvertFrom-Json)
    }
    if ($before) {
        $after = Get-PerfArtifacts
        foreach ($key in @('cli_sha256','runner_sha256','installer_sha256','web_dist_sha256','installer_name')) {
            if ($before.$key -cne $after.$key) { throw '성능을 측정하는 동안 빌드 산출물이 바뀌었습니다.' }
        }
    }
    if ($desktop -and (Get-FileHash -LiteralPath $desktop).Hash -ne $desktopSha) {
        throw '성능을 측정하는 동안 추출한 Windows 실행 파일이 바뀌었습니다.'
    }
} finally {
    if ($HostChecks) { $env:LEAFCANVAS_DESKTOP_EXE = $previousDesktop }
    if ($temp) {
        $resolved = Get-LcCanonicalPath $temp
        if ($resolved -ine $temp -or $resolved -eq $tempRoot -or !(Test-LcWithin $resolved $tempRoot)) {
            throw '성능 시험 임시 폴더 경계 오류'
        }
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}

$results=[Collections.Generic.List[object]]::new()
function Add-Result($Id,$Label,$Value,$Limit,$Unit,$Status){
    $results.Add([pscustomobject]@{id=$Id;label=$Label;value=$Value;limit=$Limit;unit=$Unit;status=$Status})
}
foreach($entry in @(
    @('info','CLI info 92MB',3000),@('legacy-info','CLI info 구형 XML',3000),
    @('svg','CLI SVG 시트 1장',3000),@('save','무변경 저장 92MB',1500),
    @('move','객체 1개 이동 후 저장 92MB',2000),@('legacy-edit','구형 글 고쳐 저장',1500))) {
    $row=@($local|Where-Object id -EQ $entry[0])
    $status=if($row.Count -eq 1 -and $null -ne $row[0].median_ms){if($row[0].pass){'통과'}else{'실패'}}else{'미검증'}
    Add-Result $entry[0] $entry[1] $(if($row.Count -eq 1){$row[0].median_ms}else{$null}) $entry[2] 'ms' $status
}
foreach($entry in @(@('info','CLI info 최대 메모리',41943040),@('legacy-info','구형 info 최대 메모리',134217728),@('save','무변경 저장 최대 메모리',67108864))){
    $row=@($local|Where-Object id -EQ $entry[0]);$value=if($row.Count -eq 1){$row[0].peak_bytes}else{$null}
    Add-Result "$($entry[0])-memory" $entry[1] $value $entry[2] '바이트' $(if($null -eq $value){'미검증'}elseif($value -le $entry[2]){'통과'}else{'실패'})
}
foreach($entry in @(@('cli','CLI 실행 파일',5000000),@('core','WASM 코어 gzip',650000),@('codecs','WASM 코덱 gzip',400000),@('js','첫 화면 JS gzip',200000),@('installer','NSIS 설치 파일',15000000))){
    $value=if($before){$before.($entry[0])}else{$null}
    Add-Result $entry[0] $entry[1] $value $entry[2] '바이트' $(if($null -eq $value){'미검증'}elseif($value -le $entry[2]){'통과'}else{'실패'})
}
Add-Result 'strokes-save' '획 100개 추가 후 저장 48MB' $null 2000 'ms' 'v1.1 보류'
Add-Result 'pen' '600획 시트 펜 입력 지연' $null 16 'ms' 'v1.1 보류'
foreach($entry in @(@('web','웹 파일 선택 → 첫 시트 92MB',3000,'ms'),@('startup','데스크톱 실행 → 빈 화면',3000,'ms'),@('desktop','데스크톱 열기 → 첫 시트 92MB',1000,'ms'),@('desktop-memory','데스크톱 Rust 메모리',100663296,'바이트'),@('pdf','PDF 13시트 92MB (기록용)',20000,'ms'))){
    $row=@($hostRows|Where-Object id -EQ $entry[0]);$value=if($row.Count -eq 1){$row[0].value}else{$null}
    Add-Result $entry[0] $entry[1] $value $entry[2] $entry[3] $(if($entry[0] -eq 'pdf'){if($null -eq $value){'기록 대기'}else{'기록용'}}elseif($null -eq $value){'호스트 미검증'}elseif($value -le $entry[2]){'통과'}else{'실패'})
}
$webview=@($hostRows|Where-Object id -EQ 'webview-memory')
$webviewValue=if($webview.Count -eq 1){$webview[0].value}else{$null}
Add-Result 'webview-memory' 'WebView2 별도 메모리 (예산 제외)' $webviewValue $null '바이트' $(if($null -eq $webviewValue){'기록 대기'}else{'기록용'})
$launch=@($hostRows|Where-Object id -EQ 'desktop-launch-to-sheet')
$launchValue=if($launch.Count -eq 1){$launch[0].value}else{$null}
Add-Result 'desktop-launch-to-sheet' '데스크톱 문서 실행 → 첫 시트 92MB' $launchValue $null 'ms' $(if($null -eq $launchValue){'기록 대기'}else{'기록용'})
$lines=[Collections.Generic.List[string]]::new()
$date=Get-Date -Format 'yyyy-MM-dd'
$lines.Add("# 성능 측정 ($date)");$lines.Add('')
$lines.Add('명령: cargo run --release -p xtask -- perf (창 없는 검사), 호스트에서 perf --host (창 포함).')
$lines.Add('시간은 준비 1회 후 5회 중앙값, 메모리는 같은 5회 최대 PeakWorkingSet64다. CLI 저장은 프로세스 시작·입력 해시 확인·임시 파일 삭제까지 포함하므로 더 엄격한 구간이다.')
$lines.Add('크기는 현재 디스크의 빌드 산출물을 측정한다. 웹 JS는 Vite 정적 import 그래프만 포함하며 pdf.js 동적 청크는 제외한다. 크기 예산은 기존 빌드 검사와 같은 십진 바이트, 메모리 예산은 MiB다.')
$lines.Add('info는 §7-2 결정10 승인에 따라 300ms. 펜 생성과 획100개 추가는 사용자 지시로 v1.1 보류이며 기존 획 렌더링은 유지한다.')
$lines.Add('GUI 미측정은 통과가 아니다. PDF는 기록용이며 필수10개 C9와 별개의 검사다. WebView2 별도 메모리는 예산에서 제외한다.')
$pdfDiagnostic=@($hostRows|Where-Object id -EQ 'pdf')
if ($pdfDiagnostic.Count -eq 1) {
    switch -CaseSensitive ($pdfDiagnostic[0].temporary_error) {
        'setup' { $lines.Add('기록용 PDF 계측의 임시 폴더를 만들지 못했다. 웹과 Windows에 이미 측정된 값은 표에 남겼다.') }
        'cleanup' { $lines.Add('기록용 PDF 계측의 임시 폴더를 정리하지 못했다. 웹과 Windows에 이미 측정된 값은 표에 남겼다.') }
    }
}
$lines.Add('WebView2 메모리는 호스트 검사 앱의 하위 프로세스별 최대 작업 집합 합계이며 동시 순간값보다 보수적인 별도 기록이다.')
$lines.Add('데스크톱 실행 → 빈 화면은 준비 실행이 만든 WebView2 프로필을 이어 쓰는 재실행 시간이다(다시 여는 사용자 조건). 설치 직후 첫 실행처럼 프로필을 새로 만들면 더 걸린다. 웹은 매번 새 브라우저 프로필이다.')
$lines.Add('데스크톱 문서 실행 → 첫 시트는 Windows 앱 실행부터 첫 시트 SVG를 삽입하고 웹 화면에 준비 시각을 기록할 때까지의 전체 시간이다. 문서 열기 직전에 시작하는 기존 1,000ms 검사와 함께 기록한다.')
if ($before) {
    $identity = "CLI $($before.cli_sha256.Substring(0,12)), 실행기 $($before.runner_sha256.Substring(0,12)), NSIS $($before.installer_sha256.Substring(0,12)), 웹 배포 빌드 $($before.web_dist_sha256.Substring(0,12))"
    if ($desktopSha) { $identity += ", NSIS 추출 실행 파일 $($desktopSha.Substring(0,12))" }
    $lines.Add("실행 전후 대조한 SHA-256 앞 12자리. $identity.")
}
$lines.Add('');$lines.Add('| 항목 | 측정 | 예산 | 단위 | 판정 |');$lines.Add('|---|---:|---:|---|---|')
foreach($row in $results){$lines.Add("| $($row.label) | $($row.value) | $($row.limit) | $($row.unit) | $($row.status) |")}
$lines.Add('');$lines.Add("실행 환경: $([Environment]::OSVersion.VersionString), 논리 CPU $([Environment]::ProcessorCount). 빌드는 CARGO_BUILD_JOBS=4. 입력 원문·미디어·경로는 보고서에 포함하지 않는다.")
$reportDocument='target/phase18-perf.md'
[IO.File]::WriteAllText("$repo/$reportDocument",($lines -join "`n")+"`n",[Text.UTF8Encoding]::new($false))
# A dated report may already contain the user's annotated verification history.
$datedDocument="docs/verification/perf-$date.md"
if (!(Test-Path -LiteralPath "$repo/$datedDocument")) {
    [IO.File]::Copy("$repo/$reportDocument","$repo/$datedDocument")
    $reportDocument=$datedDocument
}
$results|ConvertTo-Json -Depth 5|Set-Content -LiteralPath $reportPath -Encoding utf8
if ($before) {
    [ordered]@{
        verified = $true
        host_checks_requested = [bool]$HostChecks
        cli_sha256 = $before.cli_sha256
        runner_sha256 = $before.runner_sha256
        installer_sha256 = $before.installer_sha256
        web_dist_sha256 = $before.web_dist_sha256
        desktop_sha256 = $desktopSha
    } | ConvertTo-Json | Set-Content -LiteralPath $artifactPath -Encoding utf8
}
Write-Output "성능 보고서: $reportDocument"
if($localExit -ne 0 -or $hostExit -ne 0 -or @($results|Where-Object status -In @('실패','미검증','호스트 미검증')).Count){exit 1}
