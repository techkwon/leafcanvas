param([string]$Executable=(Join-Path $PSScriptRoot '../target/release/leafcanvas.exe'))
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot '../scripts/Measure-Export.ps1') -Path (Join-Path $PSScriptRoot '../fixtures/synthetic/text.numbers') -Executable $Executable
$fixture=Resolve-LcSyntheticFixture (Join-Path $PSScriptRoot '../fixtures/synthetic/text.numbers')
$checks=0
function Assert-Lc([bool]$Condition,[string]$Label) {if(-not $Condition){throw "실패: $Label"};$script:checks++}
$tempRoot=Get-LcCanonicalPath ([IO.Path]::GetTempPath())
$temp=Join-Path $tempRoot ('leafcanvas-phase6-'+[guid]::NewGuid().ToString('N'))
try {
 $null=New-Item -ItemType Directory -Path $temp
 $text=Invoke-LcExportProcess $Executable @('text',$fixture,'--json')
 Assert-Lc ($text.ExitCode -eq 0) '글 추출 성공'
 $actual=$text.Output|ConvertFrom-Json
 $golden=Get-Content (Join-Path $PSScriptRoot '../fixtures/golden/text.json') -Raw|ConvertFrom-Json
 Assert-Lc (($actual|ConvertTo-Json -Depth 12 -Compress) -ceq ($golden|ConvertTo-Json -Depth 12 -Compress)) '글 JSON 골든'
 Assert-Lc ($actual.글목록.Count -eq 5) '글 저장소 연결'
 Assert-Lc (@($actual.글목록.편집등급|Select-Object -Unique).Count -eq 3) '세 편집 등급'
 Assert-Lc ($actual.글목록[0].글.Contains('😀')) '이모지 보존'
 Assert-Lc ($actual.글목록[3].글 -ceq '') '빈 글 보존'
 foreach($n in 1,2) {
  $single=Invoke-LcExportProcess $Executable @('text',$fixture,'--sheet',"$n",'--json')
  Assert-Lc ($single.ExitCode -eq 0) '시트 선택 성공'
  $rows=($single.Output|ConvertFrom-Json).글목록
  Assert-Lc (@($rows|Where-Object 시트번호 -NE $n).Count -eq 0) '선택 시트만 추출'
 }
 $plain=Invoke-LcExportProcess $Executable @('text',$fixture)
 Assert-Lc ($plain.ExitCode -eq 0 -and $plain.Output.Contains('한글 Latin 😀')) '일반 글 추출'
 $export=Invoke-LcExportProcess $Executable @('export',$fixture,'--sheet','all','--format','svg','--media','none','-o',(Join-Path $temp 'svg'))
 Assert-Lc ($export.ExitCode -eq 0) 'SVG 내보내기 성공'
 foreach($n in 1,2) {
  $file=Join-Path $temp ('svg/sheet-{0:d4}.svg' -f $n)
  $svg=Read-LcExportSvg $file
  Assert-Lc ($svg.Ids.Count -eq $(if($n -eq 1){4}else{1})) '안정적 객체 식별자'
  $expected=Join-Path $PSScriptRoot ('../fixtures/golden/text-{0:d4}.svg' -f $n)
  Assert-Lc ((Get-FileHash $file).Hash -ceq (Get-FileHash $expected).Hash) 'SVG 바이트 골든'
  $ns=[Xml.XmlNamespaceManager]::new($svg.Xml.NameTable)
  $ns.AddNamespace('s','http://www.w3.org/2000/svg');$ns.AddNamespace('h','http://www.w3.org/1999/xhtml')
  Assert-Lc ($svg.Xml.SelectNodes('//s:foreignObject',$ns).Count -eq $(if($n -eq 1){4}else{1})) '글 XHTML 표시'
  Assert-Lc ($svg.Xml.SelectNodes('//h:p',$ns).Count -ge 1) '문단 XHTML 네임스페이스'
  Assert-Lc ($svg.Xml.SelectNodes('//h:a|//h:script|//h:iframe|//h:img',$ns).Count -eq 0) '비활성 링크와 안전한 본문'
  Assert-Lc ($svg.Xml.SelectNodes('//@href|//@src|//@onload').Count -eq 0) '외부 자원 요청 없음'
 }
 foreach($args in @(@('text',$fixture,'--sheet','0'),@('text',$fixture,'--show-content'),@('text',$fixture,'--sheet','all'))) {
  $bad=Invoke-LcExportProcess $Executable $args
  Assert-Lc ($bad.ExitCode -eq 2) '잘못된 인수 거절'
 }
 Write-Output "Phase 6 합성 검사 $checks 개 통과."
} finally {
 $resolved=Get-LcCanonicalPath $temp
 if(-not(Test-LcWithin $resolved $tempRoot) -or $resolved -eq $tempRoot){throw '임시 폴더 경계 오류.'}
 if(Test-Path -LiteralPath $resolved){Remove-Item -LiteralPath $resolved -Recurse -Force}
}
