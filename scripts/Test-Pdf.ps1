[CmdletBinding()]
param([string]$Executable='apps/desktop/src-tauri/target/release/leafcanvas.exe',
      [string]$ResultPath='target/phase17-pdf-host.json')
# Synthetic fixtures only; the sample runner has a separate, redacted path.
$ErrorActionPreference='Stop'
# Expected nonzero child exits are checked explicitly below, including the
# malformed-input case. Do not inherit a host preference that throws first.
$PSNativeCommandUseErrorActionPreference=$false
$repo=Split-Path $PSScriptRoot -Parent
$results=[Collections.Generic.List[object]]::new()
$resultFile=[IO.Path]::GetFullPath($(if([IO.Path]::IsPathRooted($ResultPath)){$ResultPath}else{Join-Path $repo $ResultPath}))
if(!$resultFile.StartsWith((Join-Path $repo 'target')+[IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase)){throw '검증 기록은 target 폴더에 저장해 주세요.'}
New-Item -ItemType Directory -Force (Split-Path $resultFile -Parent)|Out-Null
'{"pass":false,"status":"검사 중"}'|Set-Content -LiteralPath $resultFile -Encoding utf8
$exe=(Resolve-Path -LiteralPath $(if([IO.Path]::IsPathRooted($Executable)){$Executable}else{Join-Path $repo $Executable})).Path
$tempRoot=[IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$out=Join-Path $tempRoot ('lc-pdf-test-'+[guid]::NewGuid().ToString('N'))
if([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($out)).TrimEnd('\') -cne $tempRoot.TrimEnd('\')){throw '임시 경로 확인 실패'}
New-Item -ItemType Directory -Path $out | Out-Null
$protected=$false
try {
 # A failed parse must leave the existing output untouched and no sibling tmp.
 $guard=Join-Path $out 'protected.pdf'
 [IO.File]::WriteAllText($guard,'합성 기존 출력 보호')
 $before=(Get-FileHash -LiteralPath $guard -Algorithm SHA256).Hash
 & pwsh -NoProfile -File "$PSScriptRoot/Export-DesktopPdf.ps1" -Executable $exe -InputPath (Join-Path $repo 'fixtures/synthetic/truncated.numbers') -OutputPath $guard *> $null
 $protected=$LASTEXITCODE -ne 0 -and (Get-FileHash -LiteralPath $guard -Algorithm SHA256).Hash -eq $before -and @(Get-ChildItem -LiteralPath $out -Filter '.lc-pdf-*.tmp' -Force).Count -eq 0
 Write-Output "합성실패시기존출력보존=$protected"
 foreach($fixture in @('model-skeleton.numbers','geometry.numbers','text.numbers','tables.numbers','media.numbers','legacy-model.numbers','estimated.pages','estimated.key')) {
  $inputPath=Join-Path $repo "fixtures/synthetic/$fixture"
  $raw=& (Join-Path $repo 'target/release/leafcanvas.exe') info $inputPath --json --redact
  if($LASTEXITCODE -ne 0){throw '합성 문서 검사 실패'}
  $sheets=($raw|ConvertFrom-Json).'문서'.'시트수'
  if(!$sheets){throw '시트 수 누락'}
  foreach($mode in @('a4','original')) {
   $pdf=Join-Path $out "$fixture-$mode.pdf"
   try {
    # Exercise replacement as well as creation: a successful export must
    # replace this synthetic sentinel with a validated PDF, never append to it.
    [IO.File]::WriteAllText($pdf,'합성 기존 출력')
    & pwsh -NoProfile -File "$PSScriptRoot/Export-DesktopPdf.ps1" -Executable $exe -InputPath $inputPath -OutputPath $pdf -Mode $mode *> $null
    if($LASTEXITCODE -ne 0){throw '합성 PDF 생성 실패'}
    $check=& node "$PSScriptRoot/pdf-check.mjs" $pdf $sheets
    if($LASTEXITCODE -ne 0){throw '합성 PDF 쪽 수 실패'}
    $checked=$check|ConvertFrom-Json
    if(!$checked.pass -or $checked.pages -ne $sheets){throw '합성 PDF 검사 결과 불일치'}
    $results.Add([pscustomobject]@{fixture=$fixture;mode=$mode;sheets=$sheets;pages=$checked.pages;pass=$true})
    Write-Output "합성=$fixture 방식=$mode 시트수=$sheets PDF=통과"
   } catch {
    $results.Add([pscustomobject]@{fixture=$fixture;mode=$mode;sheets=$sheets;pass=$false})
    Write-Output "합성=$fixture 방식=$mode PDF=실패"
   } finally {Remove-Item -LiteralPath $pdf -ErrorAction SilentlyContinue}
  }
 }
} finally {
 Remove-Item -LiteralPath $out -Recurse -Force
 New-Item -ItemType Directory -Force (Split-Path $resultFile -Parent)|Out-Null
 [pscustomobject]@{checks=$results.ToArray();failurePreservesOutput=$protected;pass=($protected -and $results.Count -eq 16 -and @($results|Where-Object {!$_.pass}).Count -eq 0)}|ConvertTo-Json -Depth 5|Set-Content -LiteralPath $resultFile -Encoding utf8
}
if(!$protected -or $results.Count -ne 16 -or @($results|Where-Object {!$_.pass}).Count -ne 0){exit 1}
