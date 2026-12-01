# Authored aggregate results only. No document, application or sample access.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/../scripts/Update-RequiredChecklist.ps1"
$expected = Get-LcRequiredExpectations
$rows = @($expected.Keys | Sort-Object | ForEach-Object {
    $row = [pscustomobject]@{ sha = $_; sheets = $expected[$_]; objects = 1; images = 1; characters = 1 }
    foreach ($n in 1..8) { $row | Add-Member -NotePropertyName "C$n" -NotePropertyValue $true }
    $row
})
$pdf = @($rows | ForEach-Object { [pscustomobject]@{ sha = $_.sha; sheets = $_.sheets; a4_pages = $_.sheets; original_pages = $_.sheets; C9 = $true } })
$checks = 0
function Assert-Throws([scriptblock]$Action) {
    $threw = $false
    try { $null = & $Action } catch { $threw = $true }
    if (!$threw) { throw '거부해야 하는 집계 결과가 통과했습니다.' }
}
$pending = New-LcRequiredChecklist $rows @() $expected
if (($pending -split '호스트 대기').Count -ne 12 -or $pending -match 'C1–C9 자동 통과') { throw '미측정 C9 대기 실패' }; $checks++
$complete = New-LcRequiredChecklist $rows $pdf $expected
if ($complete -notmatch 'C1–C9 자동 통과, C10·C11 사용자 대기' -or $complete -match '\| 호스트 대기 \|') { throw 'C9 성공 반영 실패' }; $checks++
Assert-Throws { New-LcRequiredChecklist $rows $pdf[0..8] $expected }; $checks++
$old = $pdf[0].sha; $pdf[0].sha = $pdf[1].sha
Assert-Throws { New-LcRequiredChecklist $rows $pdf $expected }; $pdf[0].sha = $old; $checks++
$pdf[0].original_pages++
Assert-Throws { New-LcRequiredChecklist $rows $pdf $expected }; $pdf[0].original_pages--; $checks++
$pdf[0].C9 = $false
Assert-Throws { New-LcRequiredChecklist $rows $pdf $expected }; $pdf[0].C9 = $true; $checks++
$rows[0].C3 = $false
Assert-Throws { New-LcRequiredChecklist $rows @() $expected }; $rows[0].C3 = $true; $checks++
$old = $rows[0].sha; $rows[0].sha = '000000000000'
Assert-Throws { New-LcRequiredChecklist $rows @() $expected }; $rows[0].sha = $old; $checks++
Assert-Throws { New-LcRequiredChecklist @() @() $expected }; $checks++

$cliSha = 'A' * 64
$desktopSha = 'B' * 64
$functionalProof = @{
    mode = 'functional'; complete = $true; performance_checked = $false
    cli_sha256 = $cliSha; runner_sha256 = ('C' * 64); rows = $rows
}
$pdfProof = @{ mode = 'pdf'; complete = $true; desktop_sha256 = $desktopSha; rows = $pdf }
if (@(Get-LcEvidenceRows $functionalProof 'functional' 'cli_sha256' $cliSha).Count -ne 10 -or
    @(Get-LcEvidenceRows $pdfProof 'pdf' 'desktop_sha256' $desktopSha).Count -ne 10) {
    throw '현재 빌드 증거를 적용하지 못했습니다.'
}; $checks++
if (@(Get-LcEvidenceRows $functionalProof 'functional' 'cli_sha256' $desktopSha).Count -or
    @(Get-LcEvidenceRows $pdfProof 'pdf' 'desktop_sha256' $cliSha).Count -or
    @(Get-LcEvidenceRows $pdf 'pdf' 'desktop_sha256' $desktopSha).Count) {
    throw '다른 빌드 또는 해시 없는 과거 결과가 적용됐습니다.'
}; $checks++
$pdfProof.complete = $false
if (@(Get-LcEvidenceRows $pdfProof 'pdf' 'desktop_sha256' $desktopSha).Count) {
    throw '완료되지 않은 결과가 적용됐습니다.'
}; $checks++
$functionalPending = New-LcRequiredChecklist @() $pdf $expected -AllowPendingFunctional
if ($functionalPending -notmatch 'C1–C8 대기, C9 통과' -or $functionalPending -match 'C1–C9 자동 통과' -or
    @($functionalPending -split '\n' | Where-Object {$_ -match '^\| [A-F0-9]{12} \| \d+ \| — \| — \| — \| (대기 \| ){8}통과 \|'}).Count -ne 10) {
    throw '현재 CLI 증거가 없을 때 점검 결과를 대기로 표시해야 합니다.'
}; $checks++

function Assert-ManualRow($Checklist, $Sha, $C10, $C11) {
    $pattern = '(?m)^\| {0} \| [^\n]*\| {1} \| {2} \|$' -f $Sha, $C10, $C11
    if ($Checklist -cnotmatch $pattern) { throw '수동 판정의 파일별 반영이 일치하지 않습니다.' }
}

$installer = 'a' * 64
$manual = @{
    installer_sha256 = $installer
    results = @(
        @{ sha = $rows[0].sha; C10 = '통과'; C11 = '실패' },
        @{ sha = $rows[1].sha; C11 = '통과' }
    )
}
$merged = New-LcRequiredChecklist $rows $pdf $expected $manual ($installer.ToUpperInvariant())
Assert-ManualRow $merged $rows[0].sha '통과' '실패'
Assert-ManualRow $merged $rows[1].sha '대기' '통과'
Assert-ManualRow $merged $rows[2].sha '대기' '대기'
$checks++

$persisted = $manual | ConvertTo-Json -Depth 4 | ConvertFrom-Json -AsHashtable
$regenerated = New-LcRequiredChecklist $rows $pdf $expected $persisted ($installer.ToUpperInvariant())
if ($regenerated -cne $merged) { throw '재생성 뒤 수동 판정이 사라졌습니다.' }
$checks++

$stale = New-LcRequiredChecklist $rows $pdf $expected $manual ('b' * 64)
if ($stale -notmatch '설치[^\n]*(불일치|달라)') { throw '설치 파일 불일치 상태를 표시해야 합니다.' }
$missing = New-LcRequiredChecklist $rows $pdf $expected $manual
if ($missing -notmatch '설치[^\n]*(없|누락|확인할 수)') { throw '설치 파일 누락 상태를 표시해야 합니다.' }
foreach ($checklist in @($stale, $missing)) {
    foreach ($row in $rows) { Assert-ManualRow $checklist $row.sha '대기' '대기' }
    $checks++
}

foreach ($badRow in @(
    @{ sha = $rows[1].sha; C10 = '대기' },
    @{ sha = '000000000000'; C10 = '통과' },
    @{ sha = $rows[0].sha; C10 = '통과' },
    @{ sha = $rows[1].sha; C10 = '통과'; C12 = '통과' }
)) {
    $malformed = @{ installer_sha256 = $installer; results = @($manual.results[0], $badRow) }
    Assert-Throws { New-LcRequiredChecklist $rows $pdf $expected $malformed $installer }
    $checks++
}

$kitRoot = [IO.Directory]::CreateTempSubdirectory('lc-manual-handoff-')
try {
    $kitSha = 'D' * 64
    $kit = New-LcManualHandoff $kitRoot.FullName $kitSha $expected
    if ($kit -cne (Join-Path $kitRoot.FullName $kitSha)) { throw '설치 파일 해시별 점검 폴더가 잘못됐습니다.' }
    $worksheetPath = Join-Path $kit 'required-10-user.md'
    $ledgerPath = Join-Path $kit 'required-10-user.json'
    $worksheet = Get-Content -LiteralPath $worksheetPath
    if ($worksheet.Count -lt 10 -or !$worksheet.Contains(('Windows 설치 파일 SHA-256은 `{0}`입니다.' -f $kitSha))) {
        throw '점검표의 설치 파일 식별자가 잘못됐습니다.'
    }
    $worksheetRows = @($worksheet | Where-Object { $_ -cmatch '^\| [A-F0-9]{12} \| ' })
    if ($worksheetRows.Count -ne 10) { throw '수동 점검표에 필수 학습지 10개가 필요합니다.' }
    foreach ($sha in $expected.Keys) {
        if (!$worksheetRows.Contains("| $sha | $($expected[$sha]) |  |  |")) {
            throw '수동 점검표의 SHA·시트 수·빈 결과가 일치하지 않습니다.'
        }
    }
    $checks++

    $ledger = Get-Content -LiteralPath $ledgerPath -Raw | ConvertFrom-Json -AsHashtable
    if ($ledger.installer_sha256 -cne $kitSha -or (Get-LcManualResults $ledger $expected).Count -ne 0) {
        throw '빈 결과 양식이 현재 설치 파일의 검증 계약과 일치하지 않습니다.'
    }
    $checks++

    $appleSheet = Join-Path $kit 'apple-reopen-user.md'
    $appleLedger = Join-Path $kit 'apple-reopen-user.json'
    $cases = Get-LcAppleReopenCases
    $instructions = Get-Content -LiteralPath $appleSheet -Raw
    $apple = Get-Content -LiteralPath $appleLedger -Raw | ConvertFrom-Json -AsHashtable
    if ($cases.Count -ne 5 -or !$instructions.Contains($kitSha) -or
        @($cases.Keys | Where-Object { !$instructions.Contains(('`{0}`' -f $_)) }).Count -or
        (Get-LcAppleReopenResults $apple $kitSha).Count) {
        throw '재열기 점검표 또는 빈 양식이 현재 시험 사례와 다릅니다.'
    }
    $checks++

    $appleRow = @{
        case = 'pages-text'; source_sha = ('A' * 12); saved_sha = ('B' * 12)
        platform = 'macOS'; app_version = '14.2'; date = '2026-11-27'; result = '통과'
    }
    $failedAppleRow = $appleRow.Clone()
    $failedAppleRow.case = 'keynote-resize'
    $failedAppleRow.result = '실패'
    $apple.results = @($appleRow, $failedAppleRow)
    $validated = Get-LcAppleReopenResults $apple $kitSha
    if ($validated.Count -ne 2 -or $validated['pages-text'] -cne '통과' -or
        $validated['keynote-resize'] -cne '실패' -or $validated.ContainsKey('keynote-text')) {
        throw '확인한 재열기 결과만 사례별로 읽어야 합니다.'
    }
    $checks++
    Assert-Throws { Get-LcAppleReopenResults $apple ('F' * 64) }; $checks++
    Assert-Throws { Get-LcAppleReopenResults @{ installer_sha256=$kitSha; results=@($appleRow,$appleRow) } $kitSha }; $checks++
    foreach ($changes in @(
        @{ case = 'numbers-text' }, @{ saved_sha = ('A' * 12) }, @{ date = '2026-02-31' },
        @{ app_version = 'path-like input' }, @{ notes = 'synthetic private field' }
    )) {
        $invalidRow = $appleRow.Clone()
        foreach ($key in $changes.Keys) { $invalidRow[$key] = $changes[$key] }
        Assert-Throws { Get-LcAppleReopenResults @{ installer_sha256=$kitSha; results=@($invalidRow) } $kitSha }
        $checks++
    }
    Add-Content -LiteralPath $appleSheet -Value '재열기 사용자 확인 메모'
    $apple | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $appleLedger
    $appleSheetHash = (Get-FileHash -LiteralPath $appleSheet).Hash
    $appleLedgerHash = (Get-FileHash -LiteralPath $appleLedger).Hash

    $ledger.results = @(@{ sha = $rows[0].sha; C10 = '통과' })
    Add-Content -LiteralPath $worksheetPath -Value '사용자가 남긴 확인 메모'
    $ledger | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $ledgerPath
    $worksheetHash = (Get-FileHash -LiteralPath $worksheetPath).Hash
    $ledgerHash = (Get-FileHash -LiteralPath $ledgerPath).Hash
    if ((New-LcManualHandoff $kitRoot.FullName $kitSha $expected) -cne $kit -or
        (Get-FileHash -LiteralPath $worksheetPath).Hash -cne $worksheetHash -or
        (Get-FileHash -LiteralPath $ledgerPath).Hash -cne $ledgerHash -or
        (Get-FileHash -LiteralPath $appleSheet).Hash -cne $appleSheetHash -or
        (Get-FileHash -LiteralPath $appleLedger).Hash -cne $appleLedgerHash) {
        throw '점검 자료 재생성이 사용자 기록을 바꿨습니다.'
    }
    $checks++

    $otherKit = New-LcManualHandoff $kitRoot.FullName ('E' * 64) $expected
    $otherLedger = Get-Content -LiteralPath (Join-Path $otherKit 'required-10-user.json') -Raw | ConvertFrom-Json -AsHashtable
    $otherApple = Get-Content -LiteralPath (Join-Path $otherKit 'apple-reopen-user.json') -Raw | ConvertFrom-Json -AsHashtable
    if ($otherKit -ceq $kit -or (Get-LcManualResults $otherLedger $expected).Count -ne 0 -or
        (Get-LcAppleReopenResults $otherApple ('E' * 64)).Count) {
        throw '새 설치 파일에 이전 사용자 확인을 이월할 수 없습니다.'
    }
    $checks++

    $isolated = Join-Path $kitRoot.FullName 'candidate-check'
    $null = New-Item -ItemType Directory -Path "$isolated/scripts", "$isolated/tests/local"
    $checker = "$isolated/scripts/Update-RequiredChecklist.ps1"
    Copy-Item -LiteralPath "$PSScriptRoot/../scripts/Update-RequiredChecklist.ps1" -Destination $checker
    Copy-Item -LiteralPath "$PSScriptRoot/local/expected.toml" -Destination "$isolated/tests/local/expected.toml"
    $trialInstaller = "$isolated/local-candidate.exe"
    Set-Content -LiteralPath $trialInstaller -Value '합성 설치 파일 식별자'
    $trialSha = (Get-FileHash -LiteralPath $trialInstaller).Hash
    $command = @('-NoProfile', '-File', $checker, '-InstallerPath', $trialInstaller)
    & pwsh @command -PrepareManual *> $null
    $trialKit = "$isolated/target/manual-verification/$trialSha"
    if ($LASTEXITCODE -or !(Test-Path -LiteralPath "$trialKit/required-10-user.json") -or
        !(Test-Path -LiteralPath "$trialKit/apple-reopen-user.json")) { throw '명시한 설치 파일의 점검 자료 준비가 실패했습니다.' }
    $checks++

    $trialLedger = "$trialKit/required-10-user.json"
    $trial = @{ installer_sha256 = $trialSha; results = @(@{ sha = $rows[0].sha; C10 = '통과'; C11 = '실패' }) }
    $trial | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $trialLedger
    $requiredResult = (& pwsh @command -CheckRequiredManual) | ConvertFrom-Json
    if ($LASTEXITCODE -or $requiredResult.installer_sha256 -cne $trialSha -or
        $requiredResult.C10.passed -ne 1 -or $requiredResult.C11.failed -ne 1 -or
        $requiredResult.C10.pending -ne 9 -or $requiredResult.C11.pending -ne 9) { throw '명시한 설치 파일의 C10·C11 집계가 다릅니다.' }
    $appleResult = (& pwsh @command -CheckAppleReopen) | ConvertFrom-Json
    if ($LASTEXITCODE -or $appleResult.installer_sha256 -cne $trialSha -or $appleResult.pending -ne 5) {
        throw '명시한 설치 파일의 원래 앱 재열기 집계가 다릅니다.'
    }
    $checks++

    $trial.installer_sha256 = '0' * 64
    $trial | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $trialLedger
    $PSNativeCommandUseErrorActionPreference = $false
    $null = & pwsh @command -CheckRequiredManual 2>&1
    if ($LASTEXITCODE -eq 0 -or (Test-Path -LiteralPath "$isolated/docs/verification/required-10.md")) {
        throw '다른 설치 파일의 기록을 거부하고 공식 점검표를 보호해야 합니다.'
    }
    $checks++
} finally {
    $ownedRoot = Get-Item -LiteralPath $kitRoot.FullName -Force
    if ($ownedRoot.FullName -cne $kitRoot.FullName -or $ownedRoot.LinkType) { throw '시험 폴더 경계 오류' }
    Remove-Item -LiteralPath $ownedRoot.FullName -Recurse -Force
}
Write-Output "Phase18 집계 회귀 검사 $checks 개 통과. 창·샘플 접근 없음."
