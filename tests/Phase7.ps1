param([string]$Executable=(Join-Path $PSScriptRoot '../target/release/leafcanvas.exe'))
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot '../scripts/Measure-Export.ps1') -Path (Join-Path $PSScriptRoot '../fixtures/synthetic/tables.numbers') -Executable $Executable
$fixture=Resolve-LcSyntheticFixture (Join-Path $PSScriptRoot '../fixtures/synthetic/tables.numbers')
$checks=0
function Assert-Lc([bool]$Condition,[string]$Label) {if(-not $Condition){throw "실패: $Label"};$script:checks++}
$tempRoot=Get-LcCanonicalPath ([IO.Path]::GetTempPath())
$temp=Join-Path $tempRoot ('leafcanvas-phase7-'+[guid]::NewGuid().ToString('N'))
try {
 $null=New-Item -ItemType Directory -Path $temp
 $info=Invoke-LcExportProcess $Executable @('info',$fixture,'--json','--redact')
 Assert-Lc ($info.ExitCode -eq 0) '표 합성 파일 열기 성공'
 $null=$info.Output|ConvertFrom-Json
 $export=Invoke-LcExportProcess $Executable @('export',$fixture,'--sheet','all','--format','svg','--media','none','-o',(Join-Path $temp 'svg'))
 Assert-Lc ($export.ExitCode -eq 0) '표 SVG 내보내기 성공'
 $file=Join-Path $temp 'svg/sheet-0001.svg'
 $svg=Read-LcExportSvg $file
 $ns=[Xml.XmlNamespaceManager]::new($svg.Xml.NameTable)
 $ns.AddNamespace('s','http://www.w3.org/2000/svg');$ns.AddNamespace('h','http://www.w3.org/1999/xhtml')
 $table=$svg.Xml.SelectSingleNode('//s:g[@data-lc-table="101"]',$ns)
 Assert-Lc ($null -ne $table) '표 객체 식별자 유지'
 Assert-Lc ($table.GetAttribute('data-lc-rows') -ceq '4' -and $table.GetAttribute('data-lc-columns') -ceq '4') '행·열 개수 유지'
 Assert-Lc ($table.SelectNodes('.//s:g[@data-lc-row]',$ns).Count -eq 15) '병합으로 덮인 셀 생략'
 $merged=$table.SelectSingleNode('.//s:g[@data-lc-row="0" and @data-lc-column="0"]',$ns)
 Assert-Lc ($merged.GetAttribute('data-lc-colspan') -ceq '2') '병합 열 범위 유지'
 Assert-Lc ($merged.SelectSingleNode('s:rect',$ns).GetAttribute('width') -ceq '180') '서로 다른 열 너비 반영'
 Assert-Lc ($table.SelectSingleNode('.//s:g[@data-lc-row="1" and @data-lc-column="2"]',$ns).GetAttribute('transform') -ceq 'translate(180 25)') '행 높이와 열 위치 반영'
 $checkbox=$table.SelectNodes('.//s:g[@data-lc-control="checkbox"]',$ns)
 $rating=$table.SelectNodes('.//s:g[@data-lc-control="rating"]',$ns)
 $popup=$table.SelectNodes('.//s:g[@data-lc-control="popup"]',$ns)
 Assert-Lc ($checkbox.Count -ge 1 -and $rating.Count -ge 1 -and $popup.Count -ge 1) '체크박스·별점·팝업 표시'
 foreach($node in $checkbox) {Assert-Lc ($node.GetAttribute('data-lc-domain') -ceq 'bool' -and $node.GetAttribute('data-lc-checked') -cin @('true','false')) '체크박스 불리언 도메인'}
 foreach($node in $rating) {Assert-Lc ($node.GetAttribute('data-lc-min') -ceq '0' -and $node.GetAttribute('data-lc-max') -ceq '5' -and [int]$node.GetAttribute('data-lc-value') -in 0..5) '별점 0~5 도메인'}
 foreach($node in $popup) {
  $count=[uint32]$node.GetAttribute('data-lc-option-count');$selected=$node.GetAttribute('data-lc-selected')
  Assert-Lc ($selected -ceq '' -or [uint32]$selected -lt $count) '팝업 선택 인덱스 도메인'
 }
 Assert-Lc ($table.SelectNodes('.//s:g[@data-lc-value-kind="formula-result"]',$ns).Count -ge 1) '수식의 저장된 결과 표시'
 Assert-Lc ($table.SelectNodes('.//h:div',$ns).Count -ge 1) '셀 본문 XHTML 네임스페이스'
 $malicious=$table.SelectSingleNode('.//s:g[@data-lc-row="3" and @data-lc-column="0"]/s:foreignObject/h:div',$ns)
 Assert-Lc ($null -ne $malicious -and $malicious.InnerText -ceq ('<script>"'+[char]39+'&�')) 'XML 특수문자 보존과 금지 문자 치환'
 Assert-Lc ($svg.Xml.SelectNodes('//h:script|//s:script|//h:iframe|//h:img|//h:a',$ns).Count -eq 0) '셀 본문 비활성 XML'
 Assert-Lc ($svg.Xml.SelectNodes('//@href|//@src|//@onload|//@onclick').Count -eq 0) '외부 자원·이벤트 속성 없음'
 $again=Invoke-LcExportProcess $Executable @('export',$fixture,'--sheet','all','--format','svg','--media','none','-o',(Join-Path $temp 'again'))
 Assert-Lc ($again.ExitCode -eq 0) '표 반복 내보내기 성공'
 Assert-Lc ((Get-FileHash $file).Hash -ceq (Get-FileHash (Join-Path $temp 'again/sheet-0001.svg')).Hash) '결정적 표 SVG 바이트'
 Write-Output "Phase 7 합성 검사 $checks 개 통과."
} finally {
 $resolved=Get-LcCanonicalPath $temp
 if(-not(Test-LcWithin $resolved $tempRoot) -or $resolved -eq $tempRoot){throw '임시 폴더 경계 오류.'}
 if(Test-Path -LiteralPath $resolved){Remove-Item -LiteralPath $resolved -Recurse -Force}
}
