param(
    [string]$Path = (Join-Path $PSScriptRoot '../fixtures/synthetic/model-skeleton.numbers'),
    [string]$Executable = (Join-Path $PSScriptRoot '../target/release/leafcanvas.exe'),
    [string]$NegativePath = (Join-Path $PSScriptRoot '../fixtures/synthetic/geometry.numbers')
)
# All inputs are authored synthetic packages. Sample export is never attempted.
$ErrorActionPreference = 'Stop'
$repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
. (Join-Path $repo 'scripts/Measure-Export.ps1') -Path $Path -Executable $Executable
$fixture = Resolve-LcSyntheticFixture $Path
$negativeFixture = Resolve-LcSyntheticFixture $NegativePath
if (-not (Test-Path -LiteralPath $Executable -PathType Leaf)) { throw 'release 실행 파일이 없습니다.' }
$checks = 0
function Assert-Lc([bool]$Condition, [string]$Label) {
    if (-not $Condition) { throw "실패: $Label" }
    $script:checks++
}
function Invoke-LcChecked([string[]]$Arguments, [int]$ExpectedExit = 0) {
    $run = Invoke-LcExportProcess $Executable $Arguments
    Assert-Lc ($run.ExitCode -eq $ExpectedExit) "CLI 종료 코드 $ExpectedExit"
    return $run
}
function Get-LcSheetCount([string]$InputPath) {
    $info = (Invoke-LcChecked @('info', $InputPath, '--json', '--redact')).Output | ConvertFrom-Json
    $count = [int]$info.'문서'.'시트수'
    Assert-Lc ($count -gt 0) '합성 문서 시트 수'
    return [pscustomobject]@{ Count = $count; Sheets = @($info.'문서'.'시트') }
}
function Assert-LcSheetFiles([string]$Directory, [int[]]$Sheets) {
    $files = @(Get-ChildItem -LiteralPath $Directory -File -Filter '*.svg' | Sort-Object Name)
    $names = @($Sheets | ForEach-Object { 'sheet-{0:D4}.svg' -f $_ } | Sort-Object)
    Assert-Lc ($files.Count -eq $names.Count) '시트 SVG 파일 수'
    for ($i = 0; $i -lt $names.Count; $i++) {
        Assert-Lc ($files[$i].Name -ceq $names[$i]) '1부터 시작하는 시트 파일 이름'
        $null = Read-LcExportSvg $files[$i].FullName
        $script:checks++
    }
}
$tempRoot = Get-LcCanonicalPath ([IO.Path]::GetTempPath())
$temp = Join-Path $tempRoot ('leafcanvas-phase4-' + [guid]::NewGuid().ToString('N'))
try {
    $null = New-Item -ItemType Directory -Path $temp
    $model = Get-LcSheetCount $fixture
    foreach ($media in @('none', 'link', 'embed')) {
        $allDir = Join-Path $temp "all-$media"
        $null = Invoke-LcChecked @('export', $fixture, '--sheet', 'all', '--format', 'svg', '--media', $media, '-o', $allDir)
        Assert-LcSheetFiles $allDir @(1..$model.Count)
        foreach ($sheet in 1..$model.Count) {
            $svgName = 'sheet-{0:D4}.svg' -f $sheet
            $allPath = Join-Path $allDir $svgName
            $allSvg = Read-LcExportSvg $allPath
            foreach ($id in $model.Sheets[$sheet - 1].'그리기목록') {
                Assert-Lc ($allSvg.Ids.Contains([ulong]$id)) '최상위 객체 ID 래퍼 보존'
            }
            $singleDir = Join-Path $temp "single-$media-$sheet"
            $null = Invoke-LcChecked @('export', $fixture, '--sheet', "$sheet", '--format', 'svg', '--media', $media, '-o', $singleDir)
            Assert-LcSheetFiles $singleDir @($sheet)
            $singlePath = Join-Path $singleDir $svgName
            Assert-Lc ((Get-FileHash -LiteralPath $allPath -Algorithm SHA256).Hash -ceq (Get-FileHash -LiteralPath $singlePath -Algorithm SHA256).Hash) '전체·개별 내보내기 결정성'
            $repeatDir = Join-Path $temp "repeat-$media-$sheet"
            $null = Invoke-LcChecked @('export', $fixture, '--sheet', "$sheet", '--format', 'svg', '--media', $media, '-o', $repeatDir)
            Assert-LcSheetFiles $repeatDir @($sheet)
            Assert-Lc ((Get-FileHash -LiteralPath $singlePath -Algorithm SHA256).Hash -ceq (Get-FileHash -LiteralPath (Join-Path $repeatDir $svgName) -Algorithm SHA256).Hash) '반복 내보내기 바이트·ID 안정성'
        }
    }

    $negativeModel = Get-LcSheetCount $negativeFixture
    $negativeDir = Join-Path $temp 'negative'
    $null = Invoke-LcChecked @('export', $negativeFixture, '--sheet', 'all', '--format', 'svg', '--media', 'none', '-o', $negativeDir)
    Assert-LcSheetFiles $negativeDir @(1..$negativeModel.Count)
    $negativeBounds = $false
    foreach ($file in Get-ChildItem -LiteralPath $negativeDir -File -Filter '*.svg') {
        $svg = Read-LcExportSvg $file.FullName
        if ($svg.ViewBox[0] -lt 0 -and $svg.ViewBox[1] -lt 0) { $negativeBounds = $true }
    }
    Assert-Lc $negativeBounds '음수 좌표가 viewBox에 보존됨'

    $badOutput = Join-Path $temp 'invalid'
    foreach ($selection in @('0', '-1', 'abc', "$($model.Count + 1)")) {
        $null = Invoke-LcChecked @('export', $fixture, '--sheet', $selection, '--format', 'svg', '--media', 'none', '-o', $badOutput) 2
    }
    $null = Invoke-LcChecked @('export', $fixture, '--sheet', '1', '--format', 'pdf', '--media', 'none', '-o', $badOutput) 2
    $null = Invoke-LcChecked @('export', $fixture, '--sheet', '1', '--format', 'svg', '--media', 'invalid', '-o', $badOutput) 2
    $null = Invoke-LcChecked @('export', $fixture, '--sheet', '1', '--format', 'svg', '--media', 'none') 2
    Assert-Lc (-not (Test-Path -LiteralPath $badOutput)) '잘못된 옵션은 출력하지 않음'
    Write-Output "Phase 4 합성 검사 $checks 개 통과."
} finally {
    $resolved = Get-LcCanonicalPath $temp
    if (-not (Test-LcWithin $resolved $tempRoot) -or $resolved -eq $tempRoot) { throw '임시 폴더 경계 오류.' }
    if (Test-Path -LiteralPath $resolved) { Remove-Item -LiteralPath $resolved -Recurse -Force }
}
