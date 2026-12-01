param(
    [string]$Path = (Join-Path $PSScriptRoot '../fixtures/synthetic/media.numbers'),
    [string]$Executable = (Join-Path $PSScriptRoot '../target/release/leafcanvas.exe')
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../scripts/Measure-Export.ps1') -Path $Path -Executable $Executable
$fixture = Resolve-LcSyntheticFixture $Path
$checks = 0
function Assert-Lc([bool]$Condition, [string]$Label) {
    if (-not $Condition) { throw "실패: $Label" }
    $script:checks++
}
$tempRoot = Get-LcCanonicalPath ([IO.Path]::GetTempPath())
$temp = Join-Path $tempRoot ('leafcanvas-phase5-' + [guid]::NewGuid().ToString('N'))
try {
    $null = New-Item -ItemType Directory -Path $temp
    foreach ($mode in @('none','link','embed')) {
        $out = Join-Path $temp $mode
        $run = Invoke-LcExportProcess $Executable @('export',$fixture,'--sheet','all','--format','svg','--media',$mode,'-o',$out)
        Assert-Lc ($run.ExitCode -eq 0) '미디어 내보내기 종료 코드'
        $svg = Read-LcExportSvg (Join-Path $out 'sheet-0001.svg')
        Assert-Lc ($svg.Ids.Count -eq 13) '모든 합성 객체 보존'
        $ns = [Xml.XmlNamespaceManager]::new($svg.Xml.NameTable)
        $ns.AddNamespace('s','http://www.w3.org/2000/svg')
        Assert-Lc ($svg.Xml.SelectNodes('//s:image',$ns).Count -eq 8) '매직 판정 이미지와 포스터 표시'
        Assert-Lc ($svg.Xml.SelectNodes('//s:clipPath',$ns).Count -eq 1) '마스크 잘라내기'
        Assert-Lc ($svg.Xml.SelectNodes('//*[@data-lc-status="decoder-needed"]').Count -eq 3) 'TIFF HEIF 실제 JP2 자리 표시'
        Assert-Lc ($svg.Xml.SelectNodes('//*[@data-lc-status="render-in-ui"]').Count -eq 1) 'PDF 앱 표시 태그'
        Assert-Lc ($svg.Xml.SelectNodes('//*[@data-lc-status="playable-in-ui"]').Count -eq 2) '동영상과 소리 태그'
        Assert-Lc ($svg.Xml.SelectNodes('//*[@data-lc-status="web-video"][@data-lc-url]').Count -eq 1) '웹 비디오 URL 메타데이터'
        foreach ($node in $svg.Xml.SelectNodes('//s:image',$ns)) {
            $href = $node.GetAttribute('href')
            Assert-Lc (-not ($href -match '^https?:')) '외부 이미지 요청 없음'
            switch ($mode) {
                'none' { Assert-Lc ($href -match '^lcmedia:[0-9]+$') '로컬 항목 참조' }
                'link' {
                    Assert-Lc ($href -match '^media/entry-[0-9]{8}\.(png|jpg|gif)$') '안전한 매직 확장자'
                    Assert-Lc (Test-Path -LiteralPath (Join-Path $out $href) -PathType Leaf) '참조한 미디어 파일 존재'
                }
                'embed' {
                    Assert-Lc ($href -match '^data:image/(png|jpeg|gif);base64,') '포함 이미지 MIME'
                    Assert-Lc ([Convert]::FromBase64String(($href -split ',',2)[1]).Length -gt 0) '포함 바이트 해석'
                }
            }
        }
        if ($mode -ne 'link') { Assert-Lc (-not (Test-Path -LiteralPath (Join-Path $out 'media'))) '미디어 추출 폴더 없음' }
        $before = (Get-FileHash -LiteralPath (Join-Path $out 'sheet-0001.svg')).Hash
        $repeat = Invoke-LcExportProcess $Executable @('export',$fixture,'--sheet','all','--format','svg','--media',$mode,'-o',$out)
        Assert-Lc ($repeat.ExitCode -eq 4) '기존 파일 덮어쓰기 거절'
        Assert-Lc ($before -ceq (Get-FileHash -LiteralPath (Join-Path $out 'sheet-0001.svg')).Hash) '기존 출력 바이트 유지'
    }
    $info = Invoke-LcExportProcess $Executable @('info',$fixture,'--json','--redact')
    Assert-Lc ($info.ExitCode -eq 0) '미디어 info 성공'
    $report = $info.Output | ConvertFrom-Json
    foreach ($kind in @('HEIF','JP2','TIFF')) {
        Assert-Lc (@($report.문서.미지원 | Where-Object { $_.종류 -eq $kind -and $_.이유 -eq 'decoder-needed' }).Count -eq 1) '종류와 미지원 이유'
    }
    Assert-Lc (-not ($info.Output -match 'Data/|example\.invalid')) '가림 출력 유지'
    Write-Output "Phase 5 합성 검사 $checks 개 통과."
} finally {
    $resolved = Get-LcCanonicalPath $temp
    if (-not (Test-LcWithin $resolved $tempRoot) -or $resolved -eq $tempRoot) { throw '임시 폴더 경계 오류.' }
    if (Test-Path -LiteralPath $resolved) { Remove-Item -LiteralPath $resolved -Recurse -Force }
}
