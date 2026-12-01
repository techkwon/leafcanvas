param([Parameter(Mandatory)][string]$Installer,[Parameter(Mandatory)][string]$ArchiveTool)
$ErrorActionPreference='Stop'
$repo=Split-Path $PSScriptRoot -Parent
'{"pass":false,"status":"검사 중"}'|Set-Content -LiteralPath "$repo/target/phase18-clean-product.json" -Encoding utf8
$webNotice="$repo/apps/ui/dist/THIRD_PARTY_LICENSES.md"
if(!(Test-Path -LiteralPath $webNotice -PathType Leaf) -or (Get-Item -LiteralPath $webNotice).Length -eq 0){throw '웹 배포용 제삼자 고지가 없습니다.'}
$webNoticeSha=(Get-FileHash -LiteralPath $webNotice).Hash
if($webNoticeSha -ne (Get-FileHash -LiteralPath "$repo/THIRD_PARTY_LICENSES.md").Hash){throw '웹 배포용 제삼자 고지가 생성한 원본과 다릅니다.'}
$files=@()
foreach($folder in @('crates','apps/ui/src','apps/desktop/src-tauri/src')){
    $files+=@(Get-ChildItem -LiteralPath (Join-Path $repo $folder) -Recurse -File|Where-Object Extension -In @('.rs','.ts','.tsx'))
}
$hits=@($files|Select-String -Pattern '\b(fetch|XMLHttpRequest|WebSocket|EventSource|sendBeacon)\s*\(|\b(TcpStream|UdpSocket|reqwest|ureq)::')
if($hits.Count){throw '제품 코드에서 검토되지 않은 네트워크 API를 찾았습니다.'}
$names=@()
foreach($lock in @('Cargo.lock','apps/desktop/src-tauri/Cargo.lock')){
    $names+=@(Get-Content -LiteralPath (Join-Path $repo $lock)|Where-Object {$_ -match '^name = "([^"]+)"$'}|ForEach-Object {$Matches[1]})
}
$npm=Get-Content -LiteralPath "$repo/apps/ui/package-lock.json" -Raw|ConvertFrom-Json -AsHashtable
$names+=@($npm.packages.Keys)
$blocked=@($names|Where-Object {$_ -match '(?i)(^|[/_-])(sentry|analytics|telemetry|admob|adsense|doubleclick|mixpanel|amplitude|posthog|segment|firebase|appcenter|crashlytics|updater)([/_-]|$)'})
if($blocked.Count){throw '광고·추적·자동 갱신 후보 의존성이 있습니다.'}
& pwsh -NoProfile -File "$PSScriptRoot/Check-Hygiene.ps1"
if($LASTEXITCODE -ne 0){throw '위생 검사 실패'}
& pwsh -NoProfile -File "$PSScriptRoot/Check-Desktop.ps1" -Installer $Installer -ArchiveTool $ArchiveTool
if($LASTEXITCODE -ne 0){throw '설치 파일 검사 실패'}
$web=Get-Content -LiteralPath "$repo/apps/ui/index.html" -Raw
if($web -notmatch "default-src 'none'" -or $web -notmatch "connect-src 'self'" -or $web -notmatch "object-src 'none'" -or $web -match 'https?://'){throw '웹 CSP 검증 실패'}
[pscustomobject]@{source_files=$files.Count;network_api_hits=$hits.Count;dependency_names=$names.Count;blocked_dependencies=$blocked.Count;installer_bytes=(Get-Item -LiteralPath $Installer).Length;web_notice_sha256=$webNoticeSha;pass=$true}|ConvertTo-Json|Set-Content "$repo/target/phase18-clean-product.json" -Encoding utf8
Write-Output '제품 네트워크 API·의존성 이름·웹 CSP·배포 고지·NSIS 내용의 정적 검사 통과.'
