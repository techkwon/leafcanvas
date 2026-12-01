[CmdletBinding()]
param(
    [string]$ArchiveTool,
    [switch]$PrepareManual,
    [switch]$CheckAppleReopen,
    [switch]$CheckRequiredManual,
    [switch]$RecordRequiredManual,
    [string]$InstallerPath,
    [string]$WorksheetSha,
    [ValidateSet('통과', '실패', IgnoreCase = $false)]
    [string]$C10,
    [ValidateSet('통과', '실패', IgnoreCase = $false)]
    [string]$C11
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent

function Get-LcRequiredExpectations {
    $expected = @{}
    $current = $null
    foreach ($line in Get-Content -LiteralPath "$repo/tests/local/expected.toml") {
        if ($line -match '^\["([A-F0-9]{12})"\]$') {
            $current = $Matches[1]
            $expected[$current] = @{ required = $false; sheets = 0 }
        } elseif ($current -and $line -match '^required = true$') {
            $expected[$current].required = $true
        } elseif ($current -and $line -match '^sheets = ([0-9]+)$') {
            $expected[$current].sheets = [int]$Matches[1]
        }
    }
    $required = @{}
    foreach ($sha in $expected.Keys) {
        if ($expected[$sha].required) { $required[$sha] = $expected[$sha].sheets }
    }
    if ($required.Count -ne 10) { throw '필수 기대값 10개가 필요합니다.' }
    return $required
}

function Get-LcManualResults($Record, $Expected) {
    if ($Record -isnot [System.Collections.IDictionary] -or
        $Record.installer_sha256 -isnot [string] -or $Record.installer_sha256 -notmatch '^[A-F0-9]{64}$' -or
        $Record.results -isnot [array] -or @($Record.Keys | Where-Object { $_ -cnotin 'installer_sha256','results' }).Count) {
        throw '사용자 확인 기록의 설치 파일 SHA-256 또는 results 형식이 잘못됐습니다.'
    }
    $results = @{}
    foreach ($row in $Record.results) {
        if ($row -isnot [System.Collections.IDictionary] -or $row.sha -isnot [string] -or
            $row.sha -cnotmatch '^[A-F0-9]{12}$' -or !$Expected.ContainsKey($row.sha) -or $results.ContainsKey($row.sha) -or
            @($row.Keys | Where-Object { $_ -cnotin 'sha','C10','C11' }).Count -or $row.Keys.Count -lt 2) {
            throw '사용자 확인 기록에 알 수 없거나 중복된 필수 SHA 또는 잘못된 항목이 있습니다.'
        }
        foreach ($key in $row.Keys | Where-Object { $_ -cin 'C10','C11' }) {
            if ($row[$key] -isnot [string] -or $row[$key] -cnotin '통과','실패') {
                throw '사용자 확인 결과에는 통과 또는 실패를 사용하세요.'
            }
        }
        $results[$row.sha] = $row
    }
    return $results
}

function Set-LcRequiredManualResult([string]$Path, [string]$InstallerSha, [string]$WorksheetSha, $Changes, $Expected) {
    if ($WorksheetSha -cnotmatch '\A[A-F0-9]{12}\z' -or !$Expected.ContainsKey($WorksheetSha)) {
        throw '점검표에 있는 학습지 SHA-256 앞 12자리를 대문자로 지정하세요.'
    }
    if (!(Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw '먼저 -PrepareManual로 필수 학습지 수동 결과 양식을 준비하세요.'
    }

    # Hold the sibling lock across the read, validation and replacement.
    try {
        $lock = [IO.File]::Open("$Path.lock", [IO.FileMode]::OpenOrCreate, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
    } catch [IO.IOException] {
        throw '수동 결과 기록의 잠금을 얻지 못했습니다. 다른 기록 작업이 끝난 뒤 다시 실행하세요.'
    }
    try {
        $record = Read-LcEvidenceRecord $Path
        $results = Get-LcManualResults $record $Expected
        if ($record.installer_sha256 -ne $InstallerSha) { throw '필수 학습지 수동 결과의 설치 파일 SHA-256이 다릅니다.' }
        $row = $results[$WorksheetSha]
        if (!$row) {
            $row = [ordered]@{ sha = $WorksheetSha }
            $record.results += @($row)
        }
        foreach ($key in $Changes.Keys) { $row[$key] = $Changes[$key] }
        $null = Get-LcManualResults $record $Expected

        $temporary = Join-Path (Split-Path $Path -Parent) ('.manual-' + [guid]::NewGuid().ToString('N') + '.tmp')
        try {
            $json = ($record | ConvertTo-Json -Depth 4) + "`n"
            [IO.File]::WriteAllText($temporary, $json, [Text.UTF8Encoding]::new($false))
            [IO.File]::Move($temporary, $Path, $true)
        } finally {
            if (Test-Path -LiteralPath $temporary -PathType Leaf) { Remove-Item -LiteralPath $temporary -Force }
        }
    } finally {
        $lock.Dispose()
    }
}

function Get-LcAppleReopenCases {
    [ordered]@{
        'pages-text' = @('Pages', '빈 워드 프로세서 문서에 짧은 기본 서식 본문을 작성합니다.', '글 편집 시험에서 `본문`을 골라 `글 고치기`로 글자 하나를 같은 인코딩 길이로 바꿉니다. 예를 들어 `가`를 `나`로 바꿉니다.', '바꾼 글자와 그 밖의 본문·서식·배치')
        'keynote-text' = @('Keynote', '일반 슬라이드에 짧은 글을 넣은 독립 글상자나 도형을 직접 삽입합니다.', '글 편집 시험에서 도형 글을 골라 `글 고치기`로 `가`를 `나`로 바꾸는 등 같은 인코딩 길이로 교체합니다.', '바꾼 글자와 글 서식·도형 위치·다른 슬라이드 요소')
        'keynote-move' = @('Keynote', '일반 슬라이드에 자르기·마스크·잠금·그룹 없는 단일 PNG 그림을 삽입합니다.', '`이동 시험 시작`에서 허용된 그림을 끌어 이동합니다.', '바뀐 위치와 기존 크기·그림·다른 슬라이드 요소')
        'keynote-resize' = @('Keynote', '이동 사례와 같은 원본을 다시 엽니다.', '`그림 크기 시험`에서 그림을 고르고 `절반 크기` 또는 `두 배 크기`를 한 번 적용합니다.', '바뀐 크기와 기존 위치·비율·그림·다른 슬라이드 요소')
        'keynote-placement' = @('Keynote', '이동 사례와 같은 원본을 다시 엽니다.', '`그림 배치 시험`에서 같은 그림을 끌어 이동하고 `절반 크기` 또는 `두 배 크기`를 같은 사본에 적용합니다.', '바뀐 위치·크기와 기존 비율·그림·다른 슬라이드 요소')
    }
}

function Get-LcAppleReopenResults($Record, [string]$InstallerSha) {
    if ($Record -isnot [System.Collections.IDictionary] -or $InstallerSha -notmatch '^[A-F0-9]{64}$' -or
        $Record.installer_sha256 -isnot [string] -or $Record.installer_sha256 -ne $InstallerSha -or
        $Record.results -isnot [array] -or @($Record.Keys | Where-Object { $_ -cnotin 'installer_sha256','results' }).Count) {
        throw '원래 앱 재열기 기록의 설치 파일 SHA-256 또는 results 형식이 잘못됐습니다.'
    }

    $cases = Get-LcAppleReopenCases
    $fields = 'case','source_sha','saved_sha','platform','app_version','date','result'
    $results = @{}
    foreach ($row in $Record.results) {
        $date = [datetime]::MinValue
        if ($row -isnot [System.Collections.IDictionary] -or $row.Keys.Count -ne $fields.Count -or
            @($row.Keys | Where-Object { $_ -cnotin $fields }).Count -or
            @($fields | Where-Object { $row[$_] -isnot [string] }).Count -or
            $row.case -cnotin $cases.Keys -or $results.ContainsKey($row.case) -or
            $row.source_sha -cnotmatch '^[A-F0-9]{12}$' -or $row.saved_sha -cnotmatch '^[A-F0-9]{12}$' -or
            $row.source_sha -ceq $row.saved_sha -or $row.platform -cnotin 'macOS','iPadOS','iCloud 웹' -or
            $row.app_version -cnotmatch '^(\d{1,5}(\.\d{1,5}){0,3}|확인 불가)$' -or
            ![datetime]::TryParseExact($row.date, 'yyyy-MM-dd', [Globalization.CultureInfo]::InvariantCulture,
                [Globalization.DateTimeStyles]::None, [ref]$date) -or $row.result -cnotin '통과','실패') {
            throw '원래 앱 재열기 기록의 사례·해시·앱 정보 또는 결과 형식이 잘못됐습니다.'
        }
        $results[$row.case] = $row.result
    }
    return $results
}

function New-LcManualHandoff([string]$OutputRoot, [string]$InstallerSha, $Expected) {
    if ($Expected.Count -ne 10 -or @($Expected.Keys | Where-Object {
        $_ -cnotmatch '^[A-F0-9]{12}$' -or $Expected[$_] -le 0
    }).Count) { throw '필수 학습지 10개의 SHA와 기대 시트 수가 필요합니다.' }

    $installerHash = $InstallerSha.ToUpperInvariant()
    $record = [ordered]@{ installer_sha256 = $installerHash; results = @() }
    $null = Get-LcManualResults $record $Expected
    $directory = Join-Path $OutputRoot $installerHash
    $null = [IO.Directory]::CreateDirectory($directory)

    $worksheet = @(
        '# 필수 학습지 수동 점검표'
        ''
        ('Windows 설치 파일 SHA-256은 `{0}`입니다.' -f $installerHash)
        ''
        '1. 로컬에서 파일의 SHA-256 앞 12자리를 표와 대조하세요.'
        '2. **C10**은 leafcanvas에서 모든 시트의 수와 배치를 확인합니다. 해당 학습지의 글·표·컨트롤을 편집하고, 그림과 기존 펜 획을 확인하세요. 가능한 그림 편집도 확인한 뒤 **편집본 저장**으로 별도 사본을 만드세요.'
        '3. **C11**은 같은 사본을 Apple Numbers에서 직접 열어 확인합니다. 복구 경고가 없고 고친 값과 다른 요소가 유지되는지 확인하세요.'
        '4. 확인한 항목만 `통과` 또는 `실패`로 기록하세요. 함께 생성된 `required-10-user.json`의 `results`에 `sha`와 확인한 `C10`·`C11` 키만 넣으세요. 문서 본문, 원본, 저장본, 파일 경로, 화면을 공유하지 마세요.'
        ''
        '| SHA-256 앞 12자리 | 기대 시트 수 | C10 | C11 |'
        '|---|---:|---|---|'
    )
    $worksheet += foreach ($sha in ($Expected.Keys | Sort-Object)) {
        "| $sha | $($Expected[$sha]) |  |  |"
    }
    $appleWorksheet = @(
        '# Pages·Keynote 편집본 재열기 점검표'
        ''
        ('Windows 설치 파일 SHA-256은 `{0}`입니다.' -f $installerHash)
        ''
        '1. 원래 앱에서 개인정보 없는 단일 `.pages` 또는 `.key` 시험 파일을 직접 만들고, 원본이 열리는 것을 확인한 뒤 보관하세요.'
        '2. leafcanvas에서 아래 조작을 하고 **편집본 저장**으로 사례별 사본을 만드세요. 글을 고친 뒤에는 **반영**을 누르세요. 해당 시험 단추가 없거나 사본을 만들지 못한 사례는 대기로 두세요.'
        '3. Apple 앱에서 사본을 직접 열고 복구 경고와 아래 확인 항목을 본문·슬라이드에서 살펴보세요. 원래 앱에서 별도 사본으로 다시 저장한 다음 닫았다가 열어 편집 결과와 나머지 요소를 대조하세요.'
        '4. 복구·변환 경고 없이 모든 확인 항목을 검증한 경우만 `통과`로 기록하세요. 확인 결과는 `apple-reopen-user.json`에 적으세요. `source_sha`와 `saved_sha`에는 원본과 leafcanvas 사본의 SHA-256 앞 12자리만 넣으세요. 본문, 파일, 폴더 경로와 화면은 로컬에 두세요.'
        ''
        '| 사례 키 | 원래 앱 | 시험 자료 | leafcanvas 조작 | Apple 앱에서 확인 | 결과 |'
        '|---|---|---|---|---|---|'
    )
    $cases = Get-LcAppleReopenCases
    $appleWorksheet += foreach ($case in $cases.Keys) {
        '| `{0}` | {1} | {2} | {3} | {4} |  |' -f @($case, $cases[$case][0], $cases[$case][1], $cases[$case][2], $cases[$case][3])
    }
    $appleWorksheet += @(
        ''
        '`results`에 아래 모양으로 확인한 행만 추가하세요. `platform`은 `macOS`, `iPadOS`, `iCloud 웹` 중 실제 기기를 적습니다. 확인 가능한 앱 버전은 숫자로 쓰고, 버전을 알 수 없으면 `확인 불가`를 적습니다.'
        ''
        '```json'
        '{'
        '  "case": "pages-text",'
        '  "source_sha": "<원본 해시 앞 12자리>",'
        '  "saved_sha": "<leafcanvas 사본 해시 앞 12자리>",'
        '  "platform": "macOS",'
        '  "app_version": "14.2",'
        '  "date": "<YYYY-MM-DD>",'
        '  "result": "통과"'
        '}'
        '```'
    )
    $files = [ordered]@{
        'required-10-user.md' = ($worksheet -join "`n") + "`n"
        'required-10-user.json' = ($record | ConvertTo-Json -Depth 4) + "`n"
        'apple-reopen-user.md' = ($appleWorksheet -join "`n") + "`n"
        'apple-reopen-user.json' = ($record | ConvertTo-Json -Depth 4) + "`n"
    }
    foreach ($name in $files.Keys) {
        $destination = Join-Path $directory $name
        if (Test-Path -LiteralPath $destination -PathType Leaf) { continue }
        $temporary = Join-Path $directory ('.manual-' + [guid]::NewGuid().ToString('N') + '.tmp')
        try {
            [IO.File]::WriteAllText($temporary, $files[$name], [Text.UTF8Encoding]::new($false))
            try { [IO.File]::Move($temporary, $destination) }
            catch [IO.IOException] {
                if (!(Test-Path -LiteralPath $destination -PathType Leaf)) { throw }
            }
        } finally {
            if (Test-Path -LiteralPath $temporary -PathType Leaf) { Remove-Item -LiteralPath $temporary -Force }
        }
    }
    return $directory
}

function Get-LcEvidenceRows($Record, [string]$Mode, [string]$ArtifactField, [string]$ArtifactSha) {
    if ($Record -isnot [System.Collections.IDictionary] -or $Record.mode -cne $Mode -or
        $Record.complete -isnot [bool] -or !$Record.complete -or $Record.rows -isnot [array] -or
        $ArtifactSha -notmatch '^[A-F0-9]{64}$' -or $Record[$ArtifactField] -isnot [string] -or
        $Record[$ArtifactField] -ne $ArtifactSha) { return }
    if ($Mode -eq 'functional' -and ($Record.performance_checked -isnot [bool] -or
        $Record.performance_checked -or $Record.runner_sha256 -notmatch '^[A-F0-9]{64}$')) { return }
    $Record.rows
}

function Read-LcEvidenceRecord([string]$Path) {
    # An interrupted writer may leave truncated JSON. Its result is pending.
    try { Get-Content -LiteralPath $Path -Raw | ConvertFrom-Json -AsHashtable -NoEnumerate }
    catch { return }
}

function New-LcRequiredChecklist($Rows, $PdfRows, $Expected, $ManualResults = $null, [string]$InstallerSha = '', [switch]$AllowPendingFunctional, [string]$CliSha = '') {
    $pendingFunctional = $AllowPendingFunctional -and !$Rows.Count
    if (!$pendingFunctional -and ($Rows.Count -ne 10 -or @($Rows.sha | Sort-Object -Unique).Count -ne 10)) {
        throw '최신 local-samples 성공 결과 10개가 필요합니다.'
    }
    $bySha = @{}
    foreach ($row in $Rows) {
        if ($row.sha -cnotmatch '^[A-F0-9]{12}$' -or !$Expected.ContainsKey($row.sha) -or
            $row.sheets -ne $Expected[$row.sha]) { throw '필수 SHA 또는 시트 기대값 불일치' }
        foreach ($n in 1..8) {
            if ($row.("C$n") -isnot [bool] -or !$row.("C$n")) { throw '필수 자동 항목 실패' }
        }
        foreach ($key in @('sheets','objects','images','characters')) {
            if ($row.$key -isnot [long] -and $row.$key -isnot [int]) { throw '개수는 정수여야 합니다.' }
            if ($row.$key -lt 0) { throw '음수 개수는 허용하지 않습니다.' }
        }
        $bySha[$row.sha] = $row
    }
    $pdf = @{}
    if ($PdfRows.Count) {
        if ($PdfRows.Count -ne 10) { throw 'C9 결과는 필수10개 전체 성공이어야 합니다.' }
        foreach ($row in $PdfRows) {
            if ($row.sha -cnotmatch '^[A-F0-9]{12}$' -or !$Expected.ContainsKey($row.sha) -or
                $pdf.ContainsKey($row.sha) -or $row.sheets -ne $Expected[$row.sha] -or
                $row.a4_pages -ne $row.sheets -or $row.original_pages -ne $row.sheets -or
                $row.C9 -isnot [bool] -or !$row.C9) { throw 'C9 SHA·쪽 수·성공 결과 불일치' }
            $pdf[$row.sha] = $true
        }
    }
    $manual = @{}
    $manualNote = ''
    if ($null -ne $ManualResults) {
        $verifiedRows = Get-LcManualResults $ManualResults $Expected
        if ($InstallerSha -eq $ManualResults.installer_sha256) {
            $manual = $verifiedRows
            $manualNote = '현재 설치 파일 SHA-256과 일치하는 사용자 확인 기록을 반영했다.'
        } elseif (!$InstallerSha) {
            $manualNote = '현재 설치 파일을 확인할 수 없어 사용자 확인 기록의 적용을 보류했다.'
        } else {
            $manualNote = '현재 설치 파일과 사용자 확인 기록의 SHA-256이 달라 기록의 적용을 보류했다.'
        }
    }
    $lines = [Collections.Generic.List[string]]::new()
    $lines.Add('# 필수 학습지 10개 점검표'); $lines.Add('')
    if ($CliSha -match '^[A-F0-9]{64}$') { $lines.Add("대조한 CLI의 SHA-256 앞 12자리는 $($CliSha.Substring(0,12))다.") }
    if ($InstallerSha -match '^[A-F0-9]{64}$') { $lines.Add("대조한 Windows 설치 파일의 SHA-256 앞 12자리는 $($InstallerSha.Substring(0,12))다.") }
    $lines.Add('C1–C8은 local-samples --functional의 전체 성공 기록(target/phase18-functional.json) 중 현재 배포 CLI와 SHA-256이 일치할 때 반영한다. 파일이 없거나 해시가 다르면 대기로 표시한다. 엄격 검사와 공식 성능은 별도다.')
    $lines.Add('C1–C8은 파일별 실제 검사를 통과한 결과다. C4의 PDF는 UI 렌더링 대상으로 분류·참조 확인한 것이며 화면 품질 확인은 C10에 남긴다. 갤러리는 첫 장, HEIF/JP2는 자리 표시 정책을 따른다.')
    $lines.Add('C6은 대상이 있는 기존 편집 연산의 L1–L3, C7은 글상자·합성 PNG 추가와 삭제의 L1–L3다. 새 펜 생성은 사용자 결정으로 v1.1 보류이며 기존 획 렌더링은 C2·C3에서 확인한다.')
    $lines.Add('C9는 local-samples --pdf의 전체 성공 기록(target/phase18-pdf-required.json) 중 현재 NSIS에서 추출한 실행 파일과 SHA-256이 일치할 때 반영한다. A4·원래 크기 두 방식의 쪽 수가 같은 SHA의 시트 수와 같아야 한다. 이 조건을 확인할 수 없으면 호스트 대기다. Phase17에서 허용한 경우만 수동 대체하며 C10·C11은 사용자 전용이다.')
    if ($manualNote) { $lines.Add($manualNote) }
    $lines.Add(''); $lines.Add('| SHA-256 앞12자 | 시트 | 객체 | 이미지 참조 | 글자 | C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8 | C9 | C10 사용자 | C11 사용자 |')
    $lines.Add('|---|---:|---:|---:|---:|---|---|---|---|---|---|---|---|---|---|---|')
    foreach ($sha in ($Expected.Keys | Sort-Object)) {
        $row = $bySha[$sha]
        $objects = $row.objects ?? '—'
        $images = $row.images ?? '—'
        $characters = $row.characters ?? '—'
        $status = if ($row) { '통과' } else { '대기' }
        $c9 = if ($pdf.ContainsKey($sha)) { '통과' } else { '호스트 대기' }
        $c10 = $manual[$sha].C10 ?? '대기'
        $c11 = $manual[$sha].C11 ?? '대기'
        $checks = (@($status) * 8) -join ' | '
        $lines.Add("| $sha | $($Expected[$sha]) | $objects | $images | $characters | $checks | $c9 | $c10 | $c11 |")
    }
    $lines.Add(''); $lines.Add('호스트 명령: scripts/Test-Pdf.ps1, LEAFCANVAS_DESKTOP_EXE 설정 뒤 cargo run --release -p xtask -- local-samples --pdf, 이어 scripts/Update-RequiredChecklist.ps1. C9의 A4/원래 크기 결과는 pdf-export.md에 기록한다. C10은 창에서 글·표·컨트롤·그림·저장, C11은 사용자가 참조 앱에서 편집본을 다시 열어 확인한다. 샘플 화면이나 내용은 외부로 보내지 않는다.')
    $lines.Add('')
    $automatic = if ($pendingFunctional) {
        if ($pdf.Count -eq 10) { 'C1–C8 대기, C9 통과' } else { 'C1–C9 대기' }
    } elseif ($pdf.Count -eq 10) { 'C1–C9 자동 통과' } else { 'C1–C8 자동 통과, C9 대기' }
    if ($manual.Count) {
        $manualCounts = foreach ($key in 'C10','C11') {
            $passed = @($manual.Values | Where-Object { $_[$key] -ceq '통과' }).Count
            $failed = @($manual.Values | Where-Object { $_[$key] -ceq '실패' }).Count
            "$key 사용자 확인 $($passed)개 통과, $($failed)개 실패, $(10 - $passed - $failed)개 대기"
        }
        $lines.Add("판정: $automatic. $($manualCounts -join '. '). 출시 판정은 별도다.")
    } else {
        $lines.Add("판정은 $automatic, C10·C11 사용자 대기다. 출시 판정은 별도다.")
    }
    return ($lines -join "`n") + "`n"
}

if ($MyInvocation.InvocationName -eq '.') { return }
$manualModes = @(@($PrepareManual, $CheckAppleReopen, $CheckRequiredManual, $RecordRequiredManual) | Where-Object IsPresent)
if ($manualModes.Count -gt 1) { throw '수동 점검 모드는 하나만 선택하세요.' }
if ($InstallerPath -and !$manualModes.Count) { throw '-InstallerPath는 수동 점검 모드에서 사용하세요.' }
$changes = [ordered]@{}
foreach ($key in 'C10','C11') {
    if ($PSBoundParameters.ContainsKey($key)) { $changes[$key] = $PSBoundParameters[$key] }
}
if ($RecordRequiredManual) {
    if (!$InstallerPath -or !$WorksheetSha -or !$changes.Count) {
        throw '-RecordRequiredManual에는 -InstallerPath, -WorksheetSha와 -C10 또는 -C11이 필요합니다.'
    }
} elseif ($PSBoundParameters.ContainsKey('WorksheetSha') -or $changes.Count) {
    throw '-WorksheetSha, -C10, -C11은 -RecordRequiredManual에서 사용하세요.'
}
$installer = $InstallerPath
if (!$installer) {
    $config = Get-Content -LiteralPath "$repo/apps/desktop/src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json
    $installer = "$repo/apps/desktop/src-tauri/target/release/bundle/nsis/$($config.productName)_$($config.version)_x64-setup.exe"
}
$installerSha = if (Test-Path -LiteralPath $installer -PathType Leaf) { (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash }
if ($manualModes.Count -and !$installerSha) { throw '수동 점검에 사용할 Windows 설치 파일을 확인할 수 없습니다.' }
if ($PrepareManual) {
    $kit = New-LcManualHandoff "$repo/target/manual-verification" $installerSha (Get-LcRequiredExpectations)
    Write-Output "설치 파일별 수동 점검 자료가 준비됐습니다. $kit"
    return
}
if ($RecordRequiredManual) {
    $recordPath = "$repo/target/manual-verification/$installerSha/required-10-user.json"
    Set-LcRequiredManualResult $recordPath $installerSha $WorksheetSha $changes (Get-LcRequiredExpectations)
    Write-Output "학습지 $WorksheetSha 수동 결과를 기록했습니다."
    return
}
if ($CheckAppleReopen) {
    $recordPath = "$repo/target/manual-verification/$installerSha/apple-reopen-user.json"
    if (!(Test-Path -LiteralPath $recordPath -PathType Leaf)) { throw '먼저 -PrepareManual로 원래 앱 재열기 결과 양식을 준비하세요.' }
    $results = Get-LcAppleReopenResults (Read-LcEvidenceRecord $recordPath) $installerSha
    $cases = @(foreach ($case in (Get-LcAppleReopenCases).Keys) {
        [pscustomobject]@{ case = $case; result = if ($results.ContainsKey($case)) { $results[$case] } else { '대기' } }
    })
    [pscustomobject]@{
        installer_sha256 = $installerSha
        passed = @($cases | Where-Object result -ceq '통과').Count
        failed = @($cases | Where-Object result -ceq '실패').Count
        pending = @($cases | Where-Object result -ceq '대기').Count
        cases = $cases
    } | ConvertTo-Json -Depth 4
    return
}
if ($CheckRequiredManual) {
    $recordPath = "$repo/target/manual-verification/$installerSha/required-10-user.json"
    if (!(Test-Path -LiteralPath $recordPath -PathType Leaf)) { throw '먼저 -PrepareManual로 필수 학습지 수동 결과 양식을 준비하세요.' }
    $record = Read-LcEvidenceRecord $recordPath
    if ($record.installer_sha256 -ne $installerSha) { throw '필수 학습지 수동 결과의 설치 파일 SHA-256이 다릅니다.' }
    $expected = Get-LcRequiredExpectations
    $results = Get-LcManualResults $record $expected
    $summary = [ordered]@{ installer_sha256 = $installerSha }
    foreach ($check in 'C10','C11') {
        $passed = @($results.Values | Where-Object { $_[$check] -ceq '통과' }).Count
        $failed = @($results.Values | Where-Object { $_[$check] -ceq '실패' }).Count
        $summary[$check] = [ordered]@{ passed = $passed; failed = $failed; pending = $expected.Count - $passed - $failed }
    }
    $summary | ConvertTo-Json -Depth 4
    return
}

$cliPath = "$repo/target/release/leafcanvas.exe"
$functionalPath = "$repo/target/phase18-functional.json"
$cliSha = if (Test-Path -LiteralPath $cliPath -PathType Leaf) { (Get-FileHash -LiteralPath $cliPath).Hash }
$rows = @()
if ($cliSha -and (Test-Path -LiteralPath $functionalPath -PathType Leaf)) {
    $functional = Read-LcEvidenceRecord $functionalPath
    $rows = @(Get-LcEvidenceRows $functional 'functional' 'cli_sha256' $cliSha)
}

$pdfPath = "$repo/target/phase18-pdf-required.json"
$pdfRows = @()
if ($installerSha -and (Test-Path -LiteralPath $pdfPath -PathType Leaf)) {
    $pdf = Read-LcEvidenceRecord $pdfPath
    $candidatePdfRows = @(Get-LcEvidenceRows $pdf 'pdf' 'desktop_sha256' $pdf.desktop_sha256)
    if (!$ArchiveTool) {
        $localArchiveTool = "$repo/target/tools/7zip/full/7z.exe"
        $ArchiveTool = if (Test-Path -LiteralPath $localArchiveTool -PathType Leaf) { $localArchiveTool }
            else { (Get-Command 7z -ErrorAction SilentlyContinue).Source }
    }
    if ($ArchiveTool -and $candidatePdfRows.Count) {
        & pwsh -NoProfile -File "$PSScriptRoot/Check-Desktop.ps1" -Installer $installer -ArchiveTool $ArchiveTool `
            -ExpectedPayloadSha256 $pdf.desktop_sha256 *> $null
        if ($LASTEXITCODE -eq 0 -and (Get-FileHash -LiteralPath $installer).Hash -eq $installerSha) {
            $pdfRows = $candidatePdfRows
        }
    }
}
$manualPath = "$repo/docs/verification/required-10-user.json"
$manualRecord = $null
if (Test-Path -LiteralPath $manualPath) {
    $manualRecord = Get-Content -LiteralPath $manualPath -Raw | ConvertFrom-Json -AsHashtable
    if ($null -eq $manualRecord) { throw '사용자 확인 기록이 비어 있습니다.' }
}
$content = New-LcRequiredChecklist $rows $pdfRows (Get-LcRequiredExpectations) $manualRecord $installerSha -AllowPendingFunctional -CliSha $cliSha
[IO.File]::WriteAllText("$repo/docs/verification/required-10.md", $content, [Text.UTF8Encoding]::new($false))
Write-Output '필수10개 점검표 갱신 완료.'
